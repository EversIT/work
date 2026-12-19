//! The HTTP application: the route table, the security headers every response carries, and the
//! server loop. Handlers live in `routes/` and the domain modules; this file only assembles them.

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    extract::DefaultBodyLimit,
    http::{HeaderName, HeaderValue, StatusCode},
    Json, Router,
};
use tower_http::{
    compression::CompressionLayer, set_header::SetResponseHeaderLayer, trace::TraceLayer,
};
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::{
    domain, identity,
    security::ratelimit,
    services::{
        self,
        events::{self, EventReceiver},
    },
    state::AppState,
};

/// All API routes plus the generated OpenAPI document. Paths are nested under `/api/v1`,
/// which is the prefix the frontend proxy forwards. The backend itself is never exposed
/// directly: it binds to loopback and is reached only through the frontend.
pub fn api(max_upload: usize) -> (Router<AppState>, utoipa::openapi::OpenApi) {
    let (router, spec) = OpenApiRouter::with_openapi(crate::openapi::ApiDoc::openapi())
        .merge(crate::routes::auth::router())
        .merge(crate::routes::admin::router())
        .merge(crate::routes::logos::router())
        .merge(crate::routes::shape_libraries::router())
        .merge(crate::routes::backups::router())
        .merge(crate::routes::extensions::router())
        .merge(crate::routes::extension_pages::router())
        .merge(crate::routes::extension_runtime::router())
        .merge(crate::routes::extension_listing::router())
        .merge(crate::routes::extension_credentials::router())
        .merge(crate::routes::extension_service::router())
        .merge(crate::routes::version::router())
        .merge(crate::routes::imports::router())
        .merge(crate::routes::ai::router())
        .merge(crate::routes::ai_reports::router())
        .merge(crate::routes::archive::router())
        .merge(crate::routes::mcp::router())
        .merge(crate::routes::users::router())
        .merge(crate::routes::mfa::router())
        .merge(crate::routes::passkeys::router())
        .merge(crate::routes::api_tokens::router())
        .merge(crate::routes::sessions::router())
        .merge(crate::routes::account_mail::router())
        .merge(crate::routes::components::router())
        .merge(crate::routes::dashboards::router())
        .merge(crate::routes::docs::router())
        .merge(crate::routes::forms::router())
        .merge(crate::routes::goals::router())
        .merge(crate::routes::metrics::router())
        .merge(crate::routes::shortcuts::router())
        .merge(crate::routes::releases::router())
        .merge(crate::routes::sprints::router())
        .merge(crate::routes::projects::router())
        .merge(crate::routes::workspaces::router())
        .merge(crate::routes::spaces::router())
        .merge(crate::routes::lists::router())
        .merge(crate::routes::service_desk::router())
        .merge(crate::routes::ops::router())
        .merge(crate::routes::ops_alerts::router())
        .merge(crate::routes::ops_intake::router())
        .merge(crate::routes::card_types::router())
        .merge(crate::routes::cards::router())
        .merge(crate::routes::links::router())
        .merge(crate::routes::query::router())
        .merge(crate::routes::assets::router())
        .merge(services::collab::router())
        .merge(crate::routes::wiki::router())
        .merge(crate::routes::wiki_extras::router())
        .merge(crate::routes::checklists::router())
        .merge(crate::routes::time_tracking::router())
        .merge(crate::routes::approvals::router())
        .merge(crate::routes::board_import::router())
        .merge(crate::routes::card_files::router())
        .merge(crate::routes::wiki_templates::router())
        .merge(crate::routes::wiki_properties::router())
        .merge(crate::routes::wiki_social::router())
        .merge(crate::routes::wiki_share::router())
        .merge(crate::routes::activities::router())
        .merge(crate::routes::home::router())
        .merge(crate::routes::notifications::router())
        .merge(crate::routes::files::router(max_upload))
        .merge(domain::automations::router())
        .merge(services::integrations::router())
        .merge(identity::oauth::router())
        .split_for_parts();
    let mut spec = with_response_descriptions(spec);
    // What apps may call is decided by one table; the description shows it.
    services::extensions::api_scopes::annotate(&mut spec);
    (router, spec)
}

/// OpenAPI requires a description on every response; utoipa leaves it out when the route gives
/// none. The status text is a fair one ("OK", "Not Found").
fn with_response_descriptions(mut spec: utoipa::openapi::OpenApi) -> utoipa::openapi::OpenApi {
    use utoipa::openapi::RefOr;
    for item in spec.paths.paths.values_mut() {
        let operations = [
            &mut item.get,
            &mut item.put,
            &mut item.post,
            &mut item.delete,
            &mut item.options,
            &mut item.head,
            &mut item.patch,
            &mut item.trace,
        ];
        for op in operations.into_iter().flatten() {
            for (status, response) in &mut op.responses.responses {
                if let RefOr::T(r) = response {
                    if r.description.is_empty() {
                        r.description = status
                            .parse::<u16>()
                            .ok()
                            .and_then(|c| StatusCode::from_u16(c).ok())
                            .and_then(|c| c.canonical_reason())
                            .unwrap_or("Response")
                            .to_owned();
                    }
                }
            }
        }
    }
    spec
}

/// `DENY` for every response, `SAMEORIGIN` for one that marked itself as an app page.
async fn frame_options(mut resp: axum::response::Response) -> axum::response::Response {
    let framed = resp
        .extensions_mut()
        .remove::<crate::routes::extension_pages::AllowFraming>()
        .is_some();
    resp.headers_mut().insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static(if framed { "SAMEORIGIN" } else { "DENY" }),
    );
    resp
}

/// Request bodies larger than this are refused, except where a route sets its own limit.
const MAX_BODY_BYTES: usize = 1024 * 1024;

pub fn app(state: AppState) -> Router {
    let sec = |name: &'static str, value: &'static str| {
        SetResponseHeaderLayer::overriding(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        )
    };
    let (api_routes, spec) = api(state.config.max_upload_bytes);
    let spec = Arc::new(spec);
    // The calls apps make for a person run through the API's routes, without the layers around them
    // (compression, headers): they need the answer as it is.
    let _ = state.api_router.set(api_routes.clone());

    // Same-origin through the proxy, so there is deliberately no CORS layer:
    // browsers from other origins get no cross-origin access.
    Router::new()
        .nest("/api/v1", api_routes)
        .route(
            "/api/v1/openapi.json",
            axum::routing::get(move || {
                let spec = spec.clone();
                async move { Json((*spec).clone()) }
            }),
        )
        .route(
            "/api/v1/health",
            axum::routing::get(|| async { Json(serde_json::json!({ "status": "ok" })) }),
        )
        // Whether this instance can serve: it can reach the database. For a load balancer or an orchestrator
        // (a Kubernetes readiness probe), which stops sending requests here while it cannot and does not
        // restart it for that; `health` only says the process is alive.
        .route("/api/v1/ready", axum::routing::get(ready))
        .with_state(state)
        .layer(sec("x-content-type-options", "nosniff"))
        // Never framed, except the pages of apps, which work's own pages frame (they say so themselves).
        .layer(axum::middleware::map_response(frame_options))
        .layer(sec("referrer-policy", "no-referrer"))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("cache-control"),
            HeaderValue::from_static("no-store"),
        ))
        // A handler that serves files sets a stricter, sandboxed policy of its own; this is the default.
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
        ))
        // The default cap for request bodies. It is enforced by the body extractors (`Json`, `Bytes`,
        // `Multipart`), so a route can raise it with its own `DefaultBodyLimit`, as the upload
        // route does. A `RequestBodyLimitLayer` here would win over every route and cap uploads too.
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        // gzip or brotli, as the browser asks. The default predicate leaves out what must not or
        // need not be compressed: server-sent events (they would be buffered), images, and
        // bodies of a few bytes.
        .layer(CompressionLayer::new())
        .layer(axum::middleware::from_fn(time_limit))
        // Method and path only: query strings can carry one-time codes (SSO callbacks, links).
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &axum::http::Request<_>| {
                tracing::info_span!("request", method = %req.method(), path = %req.uri().path())
            }),
        )
}

/// Starts the background workers and serves until the process is told to stop.
pub async fn serve(state: AppState, events: EventReceiver) {
    let bind = state.config.bind_addr;
    tokio::spawn(events::run_worker(state.clone(), events));
    // Live updates reach readers connected to any instance.
    tokio::spawn(services::hub::relay(state.hub.clone(), state.db.clone()));
    tokio::spawn(services::version::run(state.clone()));
    // Imports run in the background; several instances share the work through the job table.
    tokio::spawn(services::import::run(state.clone()));
    if state.config.scheduler {
        tokio::spawn(services::scheduler::run(state.clone()));
        // Requests by e-mail: reads the service desk mailboxes once a minute.
        tokio::spawn(services::service_desk::mailbox::run(state.clone()));
        // Operations: escalation steps and snoozed alerts.
        tokio::spawn(services::ops::run(state.clone()));
        // The nightly backup, when switched on.
        tokio::spawn(services::backup::run(state.clone()));
        // Reads the indices of the app repositories now and then, so a revocation takes effect.
        tokio::spawn(services::extensions::updates::run(state.clone()));
        tokio::spawn(services::extensions::events::run(state.clone()));
    }
    if state.config.shared_rate_limit {
        let db = state.db.clone();
        tokio::spawn(async move {
            loop {
                ratelimit::purge_shared(&db).await;
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
        });
    }
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .expect("cannot bind");
    tracing::info!(%bind, "work backend listening");
    axum::serve(
        listener,
        app(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .expect("server error");
}

/// Ready when the database answers within two seconds. Says nothing else: no version, no detail.
async fn ready(
    axum::extract::State(s): axum::extract::State<AppState>,
) -> (StatusCode, Json<serde_json::Value>) {
    let ok = matches!(
        tokio::time::timeout(
            Duration::from_secs(2),
            sqlx::query("SELECT 1").execute(&s.db)
        )
        .await,
        Ok(Ok(_))
    );
    if ok {
        (
            StatusCode::OK,
            Json(serde_json::json!({ "status": "ready" })),
        )
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "status": "unavailable" })),
        )
    }
}

/// Stops taking new requests and lets the running ones finish on Ctrl-C (SIGINT) and on SIGTERM, which is what
/// a container runtime and Kubernetes send when a pod is stopped. Without SIGTERM a rolling update would cut
/// the requests that are running.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = term => {},
    }
    tracing::info!("shutting down: finishing the requests that are running");
}

/// How long one request may take: 30 seconds, and for the ones that wait for a language model on
/// a small CPU (a whole rule as JSON) three minutes, like the model client itself.
async fn time_limit(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let slow = req.uri().path().ends_with("/ai/automation");
    let limit = Duration::from_secs(if slow { 190 } else { 30 });
    match tokio::time::timeout(limit, next.run(req)).await {
        Ok(r) => r,
        Err(_) => StatusCode::REQUEST_TIMEOUT.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    fn test_state() -> AppState {
        // A lazy pool never connects: authentication fails before any query runs.
        let db =
            sqlx::PgPool::connect_lazy("postgres://unused@127.0.0.1:1/none").expect("lazy pool");
        AppState::for_tests(Config::for_tests(), db).0
    }

    /// Every operation the OpenAPI spec marks as secured must reject a request without a
    /// token. Derived from the spec, so new routes are covered automatically.
    #[tokio::test]
    async fn secured_routes_reject_anonymous_and_garbage_tokens() {
        let (_, spec) = api(1024);
        let spec = serde_json::to_value(&spec).unwrap();
        let app = app(test_state());
        let id = "00000000-0000-0000-0000-000000000001";
        let mut checked = 0;

        for (path, ops) in spec["paths"].as_object().unwrap() {
            for (method, op) in ops.as_object().unwrap() {
                if op.get("security").is_none() {
                    continue;
                }
                let uri = format!(
                    "/api/v1{}",
                    path.replace("{id}", id).replace("{user_id}", id)
                );
                for auth in [None, Some("Bearer not-a-jwt"), Some("Basic abc")] {
                    let mut req = Request::builder()
                        .method(method.to_uppercase().as_str())
                        .uri(&uri);
                    if let Some(a) = auth {
                        req = req.header("authorization", a);
                    }
                    let resp = app
                        .clone()
                        .oneshot(req.body(Body::empty()).unwrap())
                        .await
                        .unwrap();
                    assert_eq!(
                        resp.status(),
                        StatusCode::UNAUTHORIZED,
                        "{method} {uri} auth={auth:?}"
                    );
                }
                checked += 1;
            }
        }
        assert!(
            checked >= 12,
            "expected to check the secured routes, checked {checked}"
        );
    }

    #[tokio::test]
    async fn api_has_security_headers_and_no_cors() {
        let resp = app(test_state())
            .oneshot(
                Request::builder()
                    .uri("/api/v1/health")
                    .header("origin", "https://evil.test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["x-content-type-options"], "nosniff");
        assert!(resp.headers().get("access-control-allow-origin").is_none());
    }

    /// The process is alive without a database (`health`), but not ready (`ready`); the answer says nothing
    /// about why.
    #[tokio::test]
    async fn ready_needs_the_database_and_health_does_not() {
        for (uri, status) in [
            ("/api/v1/health", StatusCode::OK),
            ("/api/v1/ready", StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let resp = app(test_state())
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(resp.status(), status, "{uri}");
            let body = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
            assert!(!String::from_utf8_lossy(&body).contains("127.0.0.1"));
        }
    }

    async fn post_big(app: Router, uri: &str, content_type: &str) -> StatusCode {
        let body = vec![b'a'; 2 * MAX_BODY_BYTES];
        let mut req = Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", content_type)
            .header("content-length", body.len())
            .body(Body::from(body))
            .unwrap();
        // What `into_make_service_with_connect_info` provides in production.
        req.extensions_mut()
            .insert(axum::extract::ConnectInfo(SocketAddr::from((
                [127, 0, 0, 1],
                1,
            ))));
        app.oneshot(req).await.unwrap().status()
    }

    /// The global body limit applies to ordinary routes but must not cap uploads, which have
    /// their own, larger limit (`WORK_MAX_UPLOAD_BYTES`).
    #[tokio::test]
    async fn body_limit_is_global_but_uploads_have_their_own() {
        let mut config = Config::for_tests();
        config.max_upload_bytes = 8 * MAX_BODY_BYTES;
        let db =
            sqlx::PgPool::connect_lazy("postgres://unused@127.0.0.1:1/none").expect("lazy pool");
        let app = app(AppState::for_tests(config, db).0);

        assert_eq!(
            post_big(app.clone(), "/api/v1/auth/login", "application/json").await,
            StatusCode::PAYLOAD_TOO_LARGE
        );
        // Not refused for its size: the request gets as far as authentication.
        let id = "00000000-0000-0000-0000-000000000001";
        assert_eq!(
            post_big(
                app,
                &format!("/api/v1/projects/{id}/files"),
                "multipart/form-data; boundary=x"
            )
            .await,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn responses_are_compressed_when_the_client_asks() {
        let get = |encoding: Option<&'static str>| async move {
            let mut req = Request::builder().uri("/api/v1/openapi.json");
            if let Some(e) = encoding {
                req = req.header("accept-encoding", e);
            }
            app(test_state())
                .oneshot(req.body(Body::empty()).unwrap())
                .await
                .unwrap()
        };
        let plain = get(None).await;
        assert!(plain.headers().get("content-encoding").is_none());
        for enc in ["br", "gzip"] {
            let resp = get(Some(enc)).await;
            assert_eq!(resp.status(), StatusCode::OK);
            assert_eq!(resp.headers()["content-encoding"], enc);
        }
    }

    #[tokio::test]
    async fn serves_openapi_document() {
        let resp = app(test_state())
            .oneshot(
                Request::builder()
                    .uri("/api/v1/openapi.json")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }
}
