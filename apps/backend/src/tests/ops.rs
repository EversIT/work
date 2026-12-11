//! Operations end to end: set-up, alerts through the Opsgenie-compatible API, deduplication,
//! on-call routing, escalation, snoozing, incidents and the post-incident review. They need a
//! Postgres (`DATABASE_URL`).

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{services::ops, tests::harness::Client};

struct World {
    owner: String,
    owner_id: String,
    member: String,
    member_id: String,
    viewer: String,
    project: String,
    ws: String,
}

async fn world(c: &Client) -> World {
    let (owner, _, owner_id) = c.register("owner@example.test").await;
    let project = c.first_project(&owner).await;
    let ws = c
        .ok(
            "POST",
            &format!("/projects/{project}/workspaces"),
            &owner,
            Some(json!({"name": "Ops"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (member, member_id) = c
        .join(&owner, &project, "member@example.test", "member")
        .await;
    let (viewer, _) = c
        .join(&owner, &project, "viewer@example.test", "viewer")
        .await;
    World {
        owner,
        owner_id,
        member,
        member_id,
        viewer,
        project,
        ws,
    }
}

async fn intake(c: &Client, key: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let (st, v, _) = c
        .call(
            "POST",
            &format!("/ops/v2/{path}"),
            Some(key),
            None,
            Some(body),
        )
        .await;
    (st, v)
}

async fn alert(c: &Client, token: &str, ws: &str, number: i64) -> Value {
    c.ok(
        "GET",
        &format!("/workspaces/{ws}/ops/alerts/by-number/{number}"),
        token,
        None,
    )
    .await
}

fn kinds(a: &Value) -> Vec<String> {
    a["log"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["kind"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn alerts_route_to_whoever_is_on_call_and_escalate(db: PgPool) {
    let c = Client::new(db.clone());
    let w = world(&c).await;
    let ws = &w.ws;

    // Set-up is for admins.
    let (st, _) = c
        .api(
            "POST",
            &format!("/workspaces/{ws}/ops/teams"),
            &w.member,
            Some(json!({"name": "SRE"})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let team = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/ops/teams"),
            &w.owner,
            Some(json!({"name": "SRE"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "PUT",
        &format!("/ops/teams/{team}/members"),
        &w.owner,
        Some(json!({"user_ids": [w.owner_id, w.member_id]})),
    )
    .await;
    // Nobody outside the project.
    let (_, _, stranger) = c.register("stranger@example.test").await;
    let (st, _) = c
        .api(
            "PUT",
            &format!("/ops/teams/{team}/members"),
            &w.owner,
            Some(json!({"user_ids": [stranger]})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // A weekly rotation that started a day ago: the member is on call now.
    let start =
        chrono::Timelike::with_nanosecond(&(chrono::Utc::now() - chrono::Duration::days(1)), 0)
            .unwrap();
    let schedule = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/ops/schedules"),
            &w.owner,
            Some(json!({"name": "Primary", "team_id": team})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let sch = c
        .ok(
            "POST",
            &format!("/ops/schedules/{schedule}/rotations"),
            &w.owner,
            Some(
                json!({"name": "Weekly", "starts_at": start, "length_minutes": 10080,
                        "participants": [w.member_id, w.owner_id]}),
            ),
        )
        .await;
    assert_eq!(sch["on_call"], json!([w.member_id]));
    let now = c
        .ok(
            "GET",
            &format!("/workspaces/{ws}/ops/on-call"),
            &w.viewer,
            None,
        )
        .await;
    assert_eq!(now[0]["user_ids"], json!([w.member_id]));
    let shifts = c
        .ok(
            "GET",
            &format!(
                "/ops/schedules/{schedule}/timeline?from={}&to={}",
                urlencode(start),
                urlencode(start + chrono::Duration::days(14))
            ),
            &w.viewer,
            None,
        )
        .await;
    assert_eq!(shifts.as_array().unwrap().len(), 2);
    assert_eq!(shifts[1]["user_ids"], json!([w.owner_id]));

    // First the schedule, after 10 minutes the owner directly.
    let esc = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/ops/escalations"),
            &w.owner,
            Some(json!({"name": "Default", "steps": [
                {"delay_minutes": 0, "target_type": "schedule", "target_id": schedule},
                {"delay_minutes": 10, "target_type": "user", "target_id": w.owner_id}
            ]})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let integ = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/ops/integrations"),
            &w.owner,
            Some(json!({"name": "Prometheus", "team_id": team, "escalation_id": esc, "default_priority": "P2"})),
        )
        .await;
    let key = integ["api_key"].as_str().unwrap().to_owned();
    assert!(key.starts_with("ops_"));
    // The key is shown once only.
    let list = c
        .ok(
            "GET",
            &format!("/workspaces/{ws}/ops/integrations"),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(list[0]["api_key"], Value::Null);

    // Bad keys are turned away, in Opsgenie's header form too.
    let (st, _) = intake(&c, "ops_wrong", "alerts", json!({"message": "x"})).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(
        c.basic("POST", "/ops/v2/alerts", "GenieKey ops_wrong")
            .await,
        StatusCode::UNAUTHORIZED
    );

    let (st, body) = intake(
        &c,
        &key,
        "alerts",
        json!({"message": "CPU high on db-1", "alias": "cpu-db-1", "source": "prometheus",
               "tags": ["db"], "details": {"value": "97%"}}),
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{body}");
    assert_eq!(body["result"], "Request will be processed");
    // The same alias again counts up instead of paging anew.
    intake(
        &c,
        &key,
        "alerts",
        json!({"message": "CPU high on db-1", "alias": "cpu-db-1"}),
    )
    .await;
    let a = alert(&c, &w.viewer, ws, 1).await;
    assert_eq!(a["occurrences"], 2);
    assert_eq!(a["priority"], "P2");
    assert_eq!(a["team_id"], team.as_str());
    let k = kinds(&a);
    assert_eq!(k.iter().filter(|x| *x == "notified").count(), 1, "{k:?}");
    assert!(k.contains(&"repeated".to_owned()));
    // The on-call member was paged; the owner not yet.
    let paged: Vec<(Uuid,)> = sqlx::query_as(
        "SELECT recipient_id FROM notifications WHERE type = 'ops_alert' AND related_resource_type = 'ops_alert'",
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert_eq!(paged, vec![(Uuid::parse_str(&w.member_id).unwrap(),)]);
    assert!(a["next_escalation_at"].is_string());

    // Ten minutes pass without an answer: the second step pages the owner.
    let id = Uuid::parse_str(a["id"].as_str().unwrap()).unwrap();
    sqlx::query(
        "UPDATE ops_alerts SET next_escalation_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(id)
    .execute(&db)
    .await
    .unwrap();
    ops::tick(&c.state).await.unwrap();
    let a = alert(&c, &w.viewer, ws, 1).await;
    assert_eq!(kinds(&a).iter().filter(|x| *x == "escalated").count(), 2);
    assert_eq!(a["next_escalation_at"], Value::Null);
    let (owner_paged,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM notifications WHERE type = 'ops_alert' AND recipient_id = $1",
    )
    .bind(Uuid::parse_str(&w.owner_id).unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(owner_paged, 1);

    // Viewers watch, members act.
    let (st, _) = c
        .api(
            "POST",
            &format!("/ops/alerts/{id}/acknowledge"),
            &w.viewer,
            Some(json!({})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let a = c
        .ok(
            "POST",
            &format!("/ops/alerts/{id}/acknowledge"),
            &w.member,
            Some(json!({"note": "on it"})),
        )
        .await;
    assert_eq!(a["acknowledged_by"], w.member_id.as_str());
    // The tool says it is resolved: closed by alias.
    let (st, _) = intake(
        &c,
        &key,
        "alerts/cpu-db-1/close?identifierType=alias",
        json!({"note": "resolved"}),
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED);
    let a = alert(&c, &w.viewer, ws, 1).await;
    assert_eq!(a["status"], "closed");
    // A second resolve is no error.
    let (st, _) = intake(
        &c,
        &key,
        "alerts/cpu-db-1/close?identifierType=alias",
        json!({}),
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED);
    // After closing, the same alias is a new alert.
    intake(
        &c,
        &key,
        "alerts",
        json!({"message": "CPU high on db-1", "alias": "cpu-db-1"}),
    )
    .await;
    assert_eq!(alert(&c, &w.viewer, ws, 2).await["status"], "open");

    // Snoozed alerts escalate again when the snooze is over.
    let a2 = alert(&c, &w.viewer, ws, 2).await;
    let id2 = a2["id"].as_str().unwrap().to_owned();
    let a2 = c
        .ok(
            "POST",
            &format!("/ops/alerts/{id2}/snooze"),
            &w.member,
            Some(json!({"minutes": 30})),
        )
        .await;
    assert_eq!(a2["next_escalation_at"], Value::Null);
    sqlx::query("UPDATE ops_alerts SET snoozed_until = now() - interval '1 second' WHERE id = $1")
        .bind(Uuid::parse_str(&id2).unwrap())
        .execute(&db)
        .await
        .unwrap();
    ops::tick(&c.state).await.unwrap();
    let a2 = alert(&c, &w.viewer, ws, 2).await;
    assert_eq!(a2["snoozed_until"], Value::Null);
    assert!(kinds(&a2).iter().filter(|x| *x == "escalated").count() >= 2);

    // The alert list: open first, filtered by priority.
    let page = c
        .ok(
            "GET",
            &format!("/workspaces/{ws}/ops/alerts?status=all&priority=P2"),
            &w.viewer,
            None,
        )
        .await;
    assert_eq!(page["total"], 2);
    // Somebody outside the project sees nothing.
    let (st, _) = c
        .api(
            "GET",
            &format!("/workspaces/{ws}/ops/alerts"),
            &c.register("x@example.test").await.0,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let _ = w.project;
}

fn urlencode(t: chrono::DateTime<chrono::Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
        .replace(':', "%3A")
        .replace('+', "%2B")
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn incidents_keep_stakeholders_informed_and_get_a_review(db: PgPool) {
    let c = Client::new(db.clone());
    let w = world(&c).await;
    let ws = &w.ws;
    let a = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/ops/alerts"),
            &w.member,
            Some(json!({"message": "Checkout down", "priority": "P1"})),
        )
        .await;
    let alert_id = a["id"].as_str().unwrap().to_owned();
    let inc = c
        .ok(
            "POST",
            &format!("/ops/alerts/{alert_id}/incident"),
            &w.member,
            Some(json!({})),
        )
        .await;
    assert_eq!(inc["title"], "Checkout down");
    assert_eq!(inc["priority"], "P1");
    assert_eq!(inc["commander_id"], w.member_id.as_str());
    assert_eq!(inc["alerts"][0]["id"], alert_id.as_str());
    let id = inc["id"].as_str().unwrap().to_owned();
    c.ok(
        "PUT",
        &format!("/ops/incidents/{id}/stakeholders"),
        &w.member,
        Some(json!({"user_ids": [w.owner_id]})),
    )
    .await;
    c.ok(
        "POST",
        &format!("/ops/incidents/{id}/updates"),
        &w.member,
        Some(json!({"text": "Payment provider times out; failing over."})),
    )
    .await;
    let inc = c
        .ok(
            "PATCH",
            &format!("/ops/incidents/{id}"),
            &w.member,
            Some(json!({"status": "resolved"})),
        )
        .await;
    assert_eq!(inc["status"], "resolved");
    assert!(inc["resolved_at"].is_string());
    let kinds: Vec<&str> = inc["updates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["created", "alert", "update", "status"]);
    // The stakeholder heard about the update and the resolution.
    let (told,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM notifications WHERE type = 'ops_incident' AND recipient_id = $1",
    )
    .bind(Uuid::parse_str(&w.owner_id).unwrap())
    .fetch_one(&db)
    .await
    .unwrap();
    // Made a stakeholder after the incident was opened: the update and the resolution.
    assert_eq!(told, 2);

    // The review is a wiki page with the timeline filled in.
    let space = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/wiki/spaces"),
            &w.owner,
            Some(json!({"key": "OPS", "name": "Operations"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let inc = c
        .ok(
            "POST",
            &format!("/ops/incidents/{id}/postmortem"),
            &w.member,
            Some(json!({"space_id": space})),
        )
        .await;
    assert_eq!(inc["postmortem_space_key"], "OPS");
    let n = inc["postmortem_page_number"].as_i64().unwrap();
    let page = c
        .ok(
            "GET",
            &format!("/wiki/spaces/{space}/pages/by-number/{n}"),
            &w.owner,
            None,
        )
        .await;
    assert!(page["title"].as_str().unwrap().contains("Checkout down"));
    let text = page.to_string();
    assert!(text.contains("Payment provider times out"), "{text}");
    // One review per incident.
    let (st, _) = c
        .api(
            "POST",
            &format!("/ops/incidents/{id}/postmortem"),
            &w.member,
            Some(json!({"space_id": space})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    // Viewers cannot change incidents.
    let (st, _) = c
        .api(
            "PATCH",
            &format!("/ops/incidents/{id}"),
            &w.viewer,
            Some(json!({"status": "closed"})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}
