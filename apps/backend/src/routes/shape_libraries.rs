//! Shape libraries for the diagram editor. An admin adds draw.io libraries (`<mxlibrary>` files, as
//! draw.io exports them); everybody who is signed in gets them in the editor's sidebar. The editor
//! receives the content from the page (which sends its own token), never through a public link.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderValue},
    response::Response,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

use super::{
    admin::{audit, require_admin},
    OkOut,
};
use crate::{
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    state::AppState,
};

const MAX_LIBRARY: usize = 2 * 1024 * 1024;
const MAX_SHAPES: usize = 1000;
const MAX_LIBRARIES: i64 = 30;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_libraries))
        .routes(routes!(get_library))
        .routes(routes!(add_library).layer(DefaultBodyLimit::max(MAX_LIBRARY + 1024)))
        .routes(routes!(delete_library))
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ShapeLibraryOut {
    pub id: Uuid,
    pub name: String,
    pub shapes: i32,
    /// Changes when the library does.
    pub version: i64,
}

/// The number of shapes in a draw.io library file, or `None` when it is none: `<mxlibrary>` around a
/// JSON list whose entries each carry a drawing (`xml`) or a picture (`data`).
pub fn count_shapes(text: &str) -> Option<usize> {
    let t = text.trim();
    let inner = t
        .strip_prefix("<mxlibrary>")?
        .strip_suffix("</mxlibrary>")?
        .trim();
    // draw.io writes the shapes' XML escaped (`&lt;`); the editor cannot read a file where it is not.
    if inner.contains('<') {
        return None;
    }
    let list: Value = serde_json::from_str(inner).ok()?;
    let items = list.as_array()?;
    let ok = !items.is_empty()
        && items.len() <= MAX_SHAPES
        && items.iter().all(|i| {
            i.get("xml").is_some_and(Value::is_string)
                || i.get("data").is_some_and(Value::is_string)
        });
    ok.then_some(items.len())
}

/// Every signed-in person gets the libraries for the editor.
#[utoipa::path(get, operation_id = "listShapeLibraries", path = "/shape-libraries", tag = "diagrams",
    responses((status = 200, body = Vec<ShapeLibraryOut>)), security(("bearer" = [])))]
async fn list_libraries(
    State(s): State<AppState>,
    _user: AuthUser,
) -> ApiResult<Json<Vec<ShapeLibraryOut>>> {
    let rows = sqlx::query_as(
        "SELECT id, name, shapes, (extract(epoch FROM updated_at) * 1000)::bigint AS version
           FROM shape_libraries ORDER BY name",
    )
    .fetch_all(&s.db)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(get, operation_id = "getShapeLibrary", path = "/shape-libraries/{id}/content", tag = "diagrams",
    params(("id" = Uuid, Path)),
    responses((status = 200, description = "the library file", content_type = "text/plain"), (status = 404)),
    security(("bearer" = [])))]
async fn get_library(
    State(s): State<AppState>,
    _user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    let (xml,): (String,) = sqlx::query_as("SELECT xml FROM shape_libraries WHERE id = $1")
        .bind(id)
        .fetch_optional(&s.db)
        .await?
        .ok_or(ApiError::NotFound)?;
    let mut resp = Response::new(axum::body::Body::from(xml));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=60"),
    );
    Ok(resp)
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct NameQuery {
    name: String,
}

#[utoipa::path(post, operation_id = "addShapeLibrary", path = "/admin/shape-libraries", tag = "diagrams",
    params(NameQuery),
    request_body(content = String, content_type = "application/octet-stream", description = "a draw.io library file (<mxlibrary>), at most 2 MB"),
    responses((status = 200, body = ShapeLibraryOut), (status = 400), (status = 404)),
    security(("bearer" = [])))]
async fn add_library(
    State(s): State<AppState>,
    user: AuthUser,
    Query(q): Query<NameQuery>,
    body: Bytes,
) -> ApiResult<Json<ShapeLibraryOut>> {
    require_admin(&s, &user).await?;
    let name = q.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(ApiError::BadRequest(
            "give the library a name of up to 60 characters".into(),
        ));
    }
    if body.is_empty() || body.len() > MAX_LIBRARY {
        return Err(ApiError::BadRequest(
            "the library must be between 1 byte and 2 MB".into(),
        ));
    }
    let text = String::from_utf8(body.to_vec())
        .map_err(|_| ApiError::BadRequest("the library is not text".into()))?;
    let shapes = count_shapes(&text).ok_or_else(|| {
        ApiError::BadRequest(
            "this is not a draw.io library (export one with File > Export as > Library)".into(),
        )
    })?;
    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM shape_libraries")
        .fetch_one(&s.db)
        .await?;
    if count >= MAX_LIBRARIES {
        return Err(ApiError::BadRequest(format!(
            "at most {MAX_LIBRARIES} libraries"
        )));
    }
    let row: ShapeLibraryOut = sqlx::query_as(
        "INSERT INTO shape_libraries (name, xml, shapes, created_by) VALUES ($1, $2, $3, $4)
         RETURNING id, name, shapes, (extract(epoch FROM updated_at) * 1000)::bigint AS version",
    )
    .bind(name)
    .bind(text)
    .bind(shapes as i32)
    .bind(user.id)
    .fetch_one(&s.db)
    .await?;
    audit(
        &s,
        user.id,
        "diagrams.library_added",
        Some(row.id.to_string()),
        json!({"name": name, "shapes": shapes}),
    )
    .await?;
    Ok(Json(row))
}

#[utoipa::path(delete, operation_id = "deleteShapeLibrary", path = "/admin/shape-libraries/{id}", tag = "diagrams",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = OkOut), (status = 404)), security(("bearer" = [])))]
async fn delete_library(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    require_admin(&s, &user).await?;
    let gone = sqlx::query("DELETE FROM shape_libraries WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(ApiError::NotFound);
    }
    audit(
        &s,
        user.id,
        "diagrams.library_removed",
        Some(id.to_string()),
        json!({}),
    )
    .await?;
    Ok(Json(OkOut { ok: true }))
}

#[cfg(test)]
mod tests {
    use super::count_shapes;

    #[test]
    fn reads_a_draw_io_library() {
        let lib = r#"<mxlibrary>[{"xml":"&lt;mxGraphModel/&gt;","w":80,"h":40,"title":"Box"},{"data":"data:image/png;base64,AA==","w":10,"h":10}]</mxlibrary>"#;
        assert_eq!(count_shapes(lib), Some(2));
        assert_eq!(count_shapes(&format!("\n {lib} \n")), Some(2));
    }

    #[test]
    fn anything_else_is_no_library() {
        assert_eq!(count_shapes("<mxfile></mxfile>"), None);
        assert_eq!(count_shapes("<mxlibrary>[]</mxlibrary>"), None);
        assert_eq!(count_shapes("<mxlibrary>not json</mxlibrary>"), None);
        assert_eq!(
            count_shapes(r#"<mxlibrary>[{"title":"x"}]</mxlibrary>"#),
            None
        );
        assert_eq!(count_shapes(r#"<mxlibrary>{"xml":"a"}</mxlibrary>"#), None);
        // Not escaped: draw.io would not open it.
        assert_eq!(
            count_shapes(r#"<mxlibrary>[{"xml":"<mxGraphModel/>"}]</mxlibrary>"#),
            None
        );
    }
}
