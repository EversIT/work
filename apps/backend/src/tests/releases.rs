//! Releases: planned versions, the issues in them, and shipping with a carry-over. They need a
//! Postgres (`DATABASE_URL`).

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::tests::harness::Client;

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn releases_collect_issues_and_ship_with_a_carry_over(db: PgPool) {
    let c = Client::new(db);
    let (owner, _, _) = c.register("owner@example.test").await;
    let project = c.first_project(&owner).await;
    let ws = id(&c
        .ok(
            "POST",
            &format!("/projects/{project}/workspaces"),
            &owner,
            Some(json!({"name": "Web"})),
        )
        .await);
    let space = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/spaces"),
            &owner,
            Some(json!({"name": "Team"})),
        )
        .await);
    let list = c
        .ok(
            "POST",
            &format!("/spaces/{space}/lists"),
            &owner,
            Some(json!({"name": "Board", "methodology": "kanban"})),
        )
        .await;
    let (list_id, done_stage) = (
        id(&list),
        list["stages"].as_array().unwrap()[2]["id"]
            .as_str()
            .unwrap()
            .to_owned(),
    );
    let mut cards = vec![];
    for t in ["Login", "Search", "Export"] {
        cards.push(id(&c
            .ok(
                "POST",
                &format!("/lists/{list_id}/cards"),
                &owner,
                Some(json!({"data": {"title": t}})),
            )
            .await));
    }
    // Login is finished.
    c.ok(
        "PUT",
        &format!("/cards/{}/lists/{list_id}", cards[0]),
        &owner,
        Some(json!({"stage_id": done_stage})),
    )
    .await;

    let r1 = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/releases"),
            &owner,
            Some(json!({"name": "1.0", "starts_on": "2026-12-01", "due_on": "2026-12-20"})),
        )
        .await;
    let r2 = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/releases"),
            &owner,
            Some(json!({"name": "1.1"})),
        )
        .await);
    let r1 = id(&r1);
    // Names are unique (in any case), and dates must be in order.
    assert_eq!(
        c.api(
            "POST",
            &format!("/workspaces/{ws}/releases"),
            &owner,
            Some(json!({"name": "1.0"}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        c.api(
            "POST",
            &format!("/workspaces/{ws}/releases"),
            &owner,
            Some(json!({"name": "x", "starts_on": "2026-12-20", "due_on": "2026-12-01"}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    for card in &cards {
        let (st, _) = c
            .api(
                "PUT",
                &format!("/cards/{card}/releases"),
                &owner,
                Some(json!({"release_ids": [r1]})),
            )
            .await;
        assert_eq!(st, StatusCode::OK);
    }
    let list_all = c
        .ok("GET", &format!("/workspaces/{ws}/releases"), &owner, None)
        .await;
    let one = &list_all.as_array().unwrap()[0];
    assert_eq!(one["name"], "1.0");
    assert_eq!(
        (one["issue_count"].as_i64(), one["done_count"].as_i64()),
        (Some(3), Some(1))
    );
    let issues = c
        .ok("GET", &format!("/releases/{r1}/issues"), &owner, None)
        .await;
    assert_eq!(issues["issues"].as_array().unwrap().len(), 3);
    assert_eq!(issues["done"].as_array().unwrap().len(), 1);

    // A release from another project cannot be attached.
    let (stranger, _, _) = c.register("stranger@example.test").await;
    assert_eq!(
        c.api("GET", &format!("/releases/{r1}/issues"), &stranger, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // Shipping carries the two unfinished issues over to 1.1 and keeps the finished one.
    let shipped = c
        .ok(
            "POST",
            &format!("/releases/{r1}/ship"),
            &owner,
            Some(json!({"carry_over_to": r2})),
        )
        .await;
    assert!(shipped["released_at"].is_string());
    assert_eq!(shipped["issue_count"], 1);
    let next = c
        .ok("GET", &format!("/releases/{r2}/issues"), &owner, None)
        .await;
    assert_eq!(next["issues"].as_array().unwrap().len(), 2);
    // Shipped releases list after the open ones.
    let all = c
        .ok("GET", &format!("/workspaces/{ws}/releases"), &owner, None)
        .await;
    assert_eq!(all[0]["name"], "1.1");
    // It cannot carry over to a release that has shipped.
    assert_eq!(
        c.api(
            "POST",
            &format!("/releases/{r2}/ship"),
            &owner,
            Some(json!({"carry_over_to": r1}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // Taken back, it is open again.
    let reopened = c
        .ok(
            "POST",
            &format!("/releases/{r1}/ship"),
            &owner,
            Some(json!({"shipped": false})),
        )
        .await;
    assert!(reopened["released_at"].is_null());
    // Deleting removes it from its issues.
    c.ok("DELETE", &format!("/releases/{r2}"), &owner, None)
        .await;
    let card_rel = c
        .ok(
            "GET",
            &format!("/cards/{}/releases", cards[1]),
            &owner,
            None,
        )
        .await;
    assert!(card_rel["release_ids"].as_array().unwrap().is_empty());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_admin_adds_an_existing_account_without_an_invitation(db: PgPool) {
    let c = Client::new(db);
    let (owner, _, _) = c.register("owner@example.test").await;
    let (other, _, _) = c.register("other@example.test").await;
    let project = c.first_project(&owner).await;
    let path = format!("/projects/{project}/members");
    // Known address: a member at once, and the second time it is a conflict.
    let m = c
        .ok(
            "POST",
            &path,
            &owner,
            Some(json!({"email": " Other@Example.test ", "role": "member"})),
        )
        .await;
    assert_eq!(m["role"], "member");
    assert_eq!(
        c.api(
            "POST",
            &path,
            &owner,
            Some(json!({"email": "other@example.test", "role": "member"}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    // Unknown address, the owner role and a non-admin are all refused.
    assert_eq!(
        c.api(
            "POST",
            &path,
            &owner,
            Some(json!({"email": "nobody@example.test", "role": "member"}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        c.api(
            "POST",
            &path,
            &owner,
            Some(json!({"email": "other@example.test", "role": "owner"}))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        c.api(
            "POST",
            &path,
            &other,
            Some(json!({"email": "owner@example.test", "role": "viewer"}))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn archived_issues_disappear_listed_and_come_back(db: PgPool) {
    let c = Client::new(db);
    let (owner, _, _) = c.register("owner@example.test").await;
    let project = c.first_project(&owner).await;
    let ws = id(&c
        .ok(
            "POST",
            &format!("/projects/{project}/workspaces"),
            &owner,
            Some(json!({"name": "Web"})),
        )
        .await);
    let space = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/spaces"),
            &owner,
            Some(json!({"name": "Team"})),
        )
        .await);
    let list = id(&c
        .ok(
            "POST",
            &format!("/spaces/{space}/lists"),
            &owner,
            Some(json!({"name": "Board", "methodology": "kanban"})),
        )
        .await);
    let parent = id(&c
        .ok(
            "POST",
            &format!("/lists/{list}/cards"),
            &owner,
            Some(json!({"data": {"title": "Old"}})),
        )
        .await);
    let child = id(&c
        .ok(
            "POST",
            &format!("/lists/{list}/cards"),
            &owner,
            Some(json!({"data": {"title": "Old child"}, "parent_id": parent})),
        )
        .await);
    c.ok("POST", &format!("/cards/{parent}/archive"), &owner, None)
        .await;
    // Hidden like a deletion, and listed in the archive with its sub-issue.
    assert_eq!(
        c.api("GET", &format!("/cards/{parent}"), &owner, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let archived = c
        .ok("GET", &format!("/lists/{list}/archived"), &owner, None)
        .await;
    assert_eq!(archived.as_array().unwrap().len(), 2);
    assert_eq!(archived[0]["title"].as_str().is_some(), true);
    // Restoring the parent brings the child back too.
    c.ok("POST", &format!("/cards/{parent}/restore"), &owner, None)
        .await;
    assert_eq!(
        c.api("GET", &format!("/cards/{child}"), &owner, None)
            .await
            .0,
        StatusCode::OK
    );
    assert!(c
        .ok("GET", &format!("/lists/{list}/archived"), &owner, None)
        .await
        .as_array()
        .unwrap()
        .is_empty());
    // A plain deletion is not in the archive and cannot be restored.
    c.ok("DELETE", &format!("/cards/{child}"), &owner, None)
        .await;
    assert_eq!(
        c.api("POST", &format!("/cards/{child}/restore"), &owner, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}
