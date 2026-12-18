//! Service desks end to end: the portal's access rules, requests and their replies, and mail
//! taken in. They need a Postgres (`DATABASE_URL`).

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    services::service_desk::{
        inbound::{self, Outcome},
        load_desk,
    },
    tests::harness::Client,
};

struct World {
    owner: String,
    project: String,
    desk: String,
}

async fn world(c: &Client) -> World {
    let (owner, _, _) = c.register("owner@example.test").await;
    let project = c.first_project(&owner).await;
    let ws = c
        .ok(
            "POST",
            &format!("/projects/{project}/workspaces"),
            &owner,
            Some(json!({"name": "Help"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let space = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/spaces"),
            &owner,
            Some(json!({"name": "Support"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let desk = c
        .ok(
            "POST",
            &format!("/spaces/{space}/lists"),
            &owner,
            Some(json!({"name": "IT Support", "type": "service_desk"})),
        )
        .await;
    assert_eq!(desk["type"], "service_desk");
    let stages: Vec<&str> = desk["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        stages,
        [
            "Waiting for support",
            "In Progress",
            "Waiting for customer",
            "Resolved"
        ]
    );
    assert_eq!(desk["views"][0]["name"], "Queue");
    World {
        owner,
        project,
        desk: desk["id"].as_str().unwrap().to_owned(),
    }
}

fn mail(from: &str, subject: &str, body: &str, id: &str) -> inbound::Mail {
    inbound::Mail {
        message_id: id.into(),
        from_email: from.into(),
        from_name: "Mail Sender".into(),
        subject: subject.into(),
        body: body.into(),
        recipients: vec!["it-support@help.example.test".into()],
        automatic: false,
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_portal_is_for_customers_and_agents_only(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let (outsider, _, outsider_id) = c.register("customer@example.test").await;

    // Closed to everyone but customers by default.
    let settings = c
        .ok(
            "GET",
            &format!("/lists/{}/service-desk", w.desk),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(settings["portal_access"], "customers");
    assert_eq!(
        c.ok("GET", "/portal/desks", &outsider, None).await,
        json!([])
    );
    let (st, _) = c
        .api("GET", &format!("/portal/desks/{}", w.desk), &outsider, None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = c
        .api(
            "POST",
            &format!("/portal/desks/{}/requests", w.desk),
            &outsider,
            Some(json!({"summary": "Printer"})),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // The board's settings are not theirs either.
    let (st, _) = c
        .api(
            "GET",
            &format!("/lists/{}/service-desk", w.desk),
            &outsider,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Given the customer role, they can raise a request.
    c.ok(
        "POST",
        &format!("/lists/{}/service-desk/customers", w.desk),
        &w.owner,
        Some(json!({"email": "customer@example.test"})),
    )
    .await;
    let desks = c.ok("GET", "/portal/desks", &outsider, None).await;
    assert_eq!(desks[0]["id"], w.desk.as_str());
    assert_eq!(desks[0]["role"], "customer");
    // The owner sees it as an agent.
    let desks = c.ok("GET", "/portal/desks", &w.owner, None).await;
    assert_eq!(desks[0]["role"], "agent");

    let req = c
        .ok(
            "POST",
            &format!("/portal/desks/{}/requests", w.desk),
            &outsider,
            Some(json!({"summary": "Printer is broken", "description": "It jams.\n\nOn every page."})),
        )
        .await;
    let key = req["key"].as_str().unwrap().to_owned();
    let card = req["id"].as_str().unwrap().to_owned();
    assert_eq!(req["summary"], "Printer is broken");
    assert_eq!(req["status"]["name"], "Waiting for support");

    // It is an ordinary issue on the board, with its reporter.
    let issue = c.ok("GET", &format!("/cards/{card}"), &w.owner, None).await;
    assert_eq!(issue["lists"][0]["list_id"], w.desk.as_str());
    let who = c
        .ok(
            "GET",
            &format!("/cards/{card}/service-request"),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(who["reporter_id"], outsider_id.as_str());
    assert_eq!(who["channel"], "portal");
    // The customer is no member of the project: the board's issue stays closed to them.
    let (st, _) = c
        .api("GET", &format!("/cards/{card}"), &outsider, None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // A reply to the customer shows in the portal, an internal note does not.
    let doc = |t: &str| json!([{"type": "p", "children": [{"text": t}]}]);
    c.ok(
        "POST",
        &format!("/cards/{card}/activities"),
        &w.owner,
        Some(json!({"type": "comment", "content": {"content": doc("Restarted it."), "public": true}})),
    )
    .await;
    c.ok(
        "POST",
        &format!("/cards/{card}/activities"),
        &w.owner,
        Some(json!({"type": "comment", "content": {"content": doc("Probably the fuser.")}})),
    )
    .await;
    // Nobody posts in a customer's name.
    let (st, _) = c
        .api(
            "POST",
            &format!("/cards/{card}/activities"),
            &w.owner,
            Some(json!({"type": "comment", "content": {"content": doc("x"), "author": {"name": "Customer"}, "via": "portal"}})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    c.ok(
        "POST",
        &format!("/portal/requests/{key}/comments"),
        &outsider,
        Some(json!({"text": "Thanks, works again."})),
    )
    .await;
    let full = c
        .ok("GET", &format!("/portal/requests/{key}"), &outsider, None)
        .await;
    assert_eq!(full["description"], "It jams.\n\nOn every page.");
    let comments: Vec<(&str, bool)> = full["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["text"].as_str().unwrap(),
                c["from_support"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        comments,
        [("Restarted it.", true), ("Thanks, works again.", false)]
    );
    // Agents see the customer's comment on the issue, with its author.
    let acts = c
        .ok("GET", &format!("/cards/{card}/activities"), &w.owner, None)
        .await;
    let from_customer = acts
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["content"]["via"] == "portal")
        .expect("the customer's comment");
    assert_eq!(from_customer["content"]["public"], true);
    assert_eq!(
        from_customer["content"]["author"]["email"],
        "customer@example.test"
    );

    // Status changes show in the portal.
    let resolved = c
        .ok("GET", &format!("/lists/{}", w.desk), &w.owner, None)
        .await["stages"][3]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "PUT",
        &format!("/cards/{card}/lists/{}", w.desk),
        &w.owner,
        Some(json!({"stage_id": resolved})),
    )
    .await;
    let mine = c.ok("GET", "/portal/requests", &outsider, None).await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(mine[0]["status"]["name"], "Resolved");
    assert_eq!(mine[0]["status"]["is_completed"], true);

    // Open to everyone: others may raise requests, but not read this one.
    c.ok(
        "PATCH",
        &format!("/lists/{}/service-desk", w.desk),
        &w.owner,
        Some(json!({"portal_access": "everyone"})),
    )
    .await;
    let (other, _, _) = c.register("other@example.test").await;
    assert_eq!(
        c.ok("GET", "/portal/desks", &other, None).await[0]["role"],
        "customer"
    );
    let (st, _) = c
        .api("GET", &format!("/portal/requests/{key}"), &other, None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = c
        .api(
            "POST",
            &format!("/portal/requests/{key}/comments"),
            &other,
            Some(json!({"text": "me too"})),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(
        c.ok("GET", "/portal/requests", &other, None).await,
        json!([])
    );

    // Customers only again, and the role taken away: the request is out of reach.
    c.ok(
        "PATCH",
        &format!("/lists/{}/service-desk", w.desk),
        &w.owner,
        Some(json!({"portal_access": "customers"})),
    )
    .await;
    c.ok(
        "DELETE",
        &format!("/lists/{}/service-desk/customers/{outsider_id}", w.desk),
        &w.owner,
        None,
    )
    .await;
    let (st, _) = c
        .api("GET", &format!("/portal/requests/{key}"), &outsider, None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(
        c.ok("GET", "/portal/requests", &outsider, None).await,
        json!([])
    );
    let _ = w.project;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn viewers_are_no_agents_and_settings_need_an_admin(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let (viewer, _) = c
        .join(&w.owner, &w.project, "viewer@example.test", "viewer")
        .await;
    // A viewer of the project is neither agent nor customer of a closed desk.
    assert_eq!(c.ok("GET", "/portal/desks", &viewer, None).await, json!([]));
    let (st, _) = c
        .api(
            "PATCH",
            &format!("/lists/{}/service-desk", w.desk),
            &viewer,
            Some(json!({"portal_access": "everyone"})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = c
        .api(
            "POST",
            &format!("/lists/{}/service-desk/customers", w.desk),
            &w.owner,
            Some(json!({"email": "nobody@example.test"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // Without a mail domain on the instance a desk has no address of its own.
    let (st, _) = c
        .api(
            "PATCH",
            &format!("/lists/{}/service-desk", w.desk),
            &w.owner,
            Some(json!({"email_local": "it"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // A board of another type is no desk.
    let space = c
        .ok("GET", &format!("/lists/{}", w.desk), &w.owner, None)
        .await["space_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let board = c
        .ok(
            "POST",
            &format!("/spaces/{space}/lists"),
            &w.owner,
            Some(json!({"name": "Dev"})),
        )
        .await;
    assert_eq!(board["stages"][0]["name"], "To Do");
    let (st, _) = c
        .api(
            "GET",
            &format!("/lists/{}/service-desk", board["id"].as_str().unwrap()),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn mail_opens_requests_and_replies_become_comments(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let s = &c.state;
    let desk = load_desk(s, Uuid::parse_str(&w.desk).unwrap())
        .await
        .unwrap();

    let first = mail(
        "ext@customer.test",
        "VPN down",
        "Since this morning.",
        "<1@x>",
    );
    let Outcome::Created(card) = inbound::deliver(s, &desk, &first).await.unwrap() else {
        panic!("a request");
    };
    // Read twice (two instances, a crash): still one request.
    assert_eq!(
        inbound::deliver(s, &desk, &first).await.unwrap(),
        Outcome::Duplicate
    );
    let who = c
        .ok(
            "GET",
            &format!("/cards/{card}/service-request"),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(who["channel"], "email");
    assert_eq!(who["reporter_email"], "ext@customer.test");
    assert_eq!(who["reporter_id"], Value::Null);
    let issue = c.ok("GET", &format!("/cards/{card}"), &w.owner, None).await;
    let key = issue["key"].as_str().unwrap().to_owned();
    assert_eq!(issue["data"]["title"], "VPN down");

    // The reporter answering by mail: a comment from the customer.
    let reply = mail(
        "EXT@customer.test",
        &format!("Re: [{key}] VPN down"),
        "Still down.",
        "<2@x>",
    );
    assert_eq!(
        inbound::deliver(s, &desk, &reply).await.unwrap(),
        Outcome::Commented(card)
    );
    let acts = c
        .ok("GET", &format!("/cards/{card}/activities"), &w.owner, None)
        .await;
    assert!(acts
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["content"]["via"] == "email"
            && a["content"]["author"]["email"]
                .as_str()
                .is_some_and(|e| e.eq_ignore_ascii_case("ext@customer.test"))));

    // Somebody else naming the key opens a request of their own.
    let stranger = mail(
        "else@other.test",
        &format!("Re: [{key}] VPN down"),
        "Me too",
        "<3@x>",
    );
    let Outcome::Created(other) = inbound::deliver(s, &desk, &stranger).await.unwrap() else {
        panic!("a request of their own");
    };
    assert_ne!(other, card);

    // Machines are not answered.
    let mut auto = mail("ext@customer.test", "Out of office", "Away", "<4@x>");
    auto.automatic = true;
    assert!(matches!(
        inbound::deliver(s, &desk, &auto).await.unwrap(),
        Outcome::Ignored(_)
    ));

    // A desk closed to strangers ignores mail from them.
    c.ok(
        "PATCH",
        &format!("/lists/{}/service-desk", w.desk),
        &w.owner,
        Some(json!({"email_open": false})),
    )
    .await;
    let desk = load_desk(s, desk.list_id).await.unwrap();
    assert!(matches!(
        inbound::deliver(s, &desk, &mail("new@other.test", "Hi", "x", "<5@x>"))
            .await
            .unwrap(),
        Outcome::Ignored(_)
    ));
    // The owner is an agent, so their mail still counts.
    assert!(matches!(
        inbound::deliver(
            s,
            &desk,
            &mail("owner@example.test", "Laptop", "x", "<6@x>")
        )
        .await
        .unwrap(),
        Outcome::Created(_)
    ));
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn service_level_targets_run_from_the_request_to_the_first_agent_answer(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let s = &c.state;
    let desk = load_desk(s, Uuid::parse_str(&w.desk).unwrap())
        .await
        .unwrap();
    let Outcome::Created(card) = inbound::deliver(
        s,
        &desk,
        &mail("ext@customer.test", "VPN down", "Since today.", "<sla@x>"),
    )
    .await
    .unwrap() else {
        panic!("a request");
    };
    let url = format!("/cards/{card}/service-request");

    // A desk without targets has no goals.
    let r = c.ok("GET", &url, &w.owner, None).await;
    assert_eq!(r["first_response"], Value::Null);
    assert_eq!(r["resolution"], Value::Null);

    let settings = c
        .ok(
            "PATCH",
            &format!("/lists/{}/service-desk", w.desk),
            &w.owner,
            Some(json!({"sla_first_response_minutes": 60, "sla_resolution_minutes": 480})),
        )
        .await;
    assert_eq!(settings["sla_first_response_minutes"], 60);
    let (st, _) = c
        .api(
            "PATCH",
            &format!("/lists/{}/service-desk", w.desk),
            &w.owner,
            Some(json!({"sla_resolution_minutes": 999_999_999})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let r = c.ok("GET", &url, &w.owner, None).await;
    assert_eq!(r["first_response"]["target_minutes"], 60);
    assert_eq!(r["first_response"]["met_at"], Value::Null);
    assert_eq!(r["resolution"]["target_minutes"], 480);

    // An internal note is no answer; a reply to the customer is.
    let doc = |t: &str| json!([{"type": "p", "children": [{"text": t}]}]);
    let acts = format!("/cards/{card}/activities");
    let post = |public: bool| {
        c.ok(
            "POST",
            &acts,
            &w.owner,
            Some(json!({"type": "comment", "content": {"content": doc("x"), "public": public}})),
        )
    };
    post(false).await;
    let r = c.ok("GET", &url, &w.owner, None).await;
    assert_eq!(r["first_response"]["met_at"], Value::Null);
    post(true).await;
    let r = c.ok("GET", &url, &w.owner, None).await;
    assert!(r["first_response"]["met_at"].is_string());

    // Zero removes a target again.
    let settings = c
        .ok(
            "PATCH",
            &format!("/lists/{}/service-desk", w.desk),
            &w.owner,
            Some(json!({"sla_first_response_minutes": 0})),
        )
        .await;
    assert_eq!(settings["sla_first_response_minutes"], Value::Null);
    assert_eq!(settings["sla_resolution_minutes"], 480);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_approval_is_decided_by_the_person_asked_and_only_once(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let s = &c.state;
    let desk = load_desk(s, Uuid::parse_str(&w.desk).unwrap())
        .await
        .unwrap();
    let Outcome::Created(card) = inbound::deliver(
        s,
        &desk,
        &mail("ext@customer.test", "New laptop", "For a hire.", "<ap@x>"),
    )
    .await
    .unwrap() else {
        panic!("a request");
    };
    let (boss, boss_id) = c
        .join(&w.owner, &w.project, "boss@example.test", "member")
        .await;
    let (stranger, stranger_id) = {
        let (t, _, id) = c.register("stranger@example.test").await;
        (t, id)
    };
    let url = format!("/cards/{card}/approvals");

    // Somebody without access to the issue cannot judge it.
    let (st, _) = c
        .api(
            "POST",
            &url,
            &w.owner,
            Some(json!({"approver_id": stranger_id})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let _ = stranger;

    let list = c
        .ok(
            "POST",
            &url,
            &w.owner,
            Some(json!({"approver_id": boss_id})),
        )
        .await;
    assert_eq!(list[0]["status"], "pending");
    assert_eq!(list[0]["approver_id"], boss_id);
    let id = list[0]["id"].as_str().unwrap().to_owned();

    // Asking the same person twice is a conflict.
    let (st, _) = c
        .api(
            "POST",
            &url,
            &w.owner,
            Some(json!({"approver_id": boss_id})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Only the approver decides.
    let decision = format!("/approvals/{id}/decision");
    let (st, _) = c
        .api("POST", &decision, &w.owner, Some(json!({"approved": true})))
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let list = c
        .ok(
            "POST",
            &decision,
            &boss,
            Some(json!({"approved": false, "comment": "Not in budget."})),
        )
        .await;
    assert_eq!(list[0]["status"], "declined");
    assert_eq!(list[0]["comment"], "Not in budget.");
    assert!(list[0]["decided_at"].is_string());

    // A decision is final.
    let (st, _) = c
        .api("POST", &decision, &boss, Some(json!({"approved": true})))
        .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // The one who asked can take the request back.
    let list = c
        .ok("DELETE", &format!("/approvals/{id}"), &w.owner, None)
        .await;
    assert_eq!(list, json!([]));
}
