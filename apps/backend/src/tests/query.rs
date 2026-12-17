//! The query language end to end: searching, history (WAS/CHANGED), visibility, checking,
//! the catalog and saved filters. They need a Postgres (`DATABASE_URL`).

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::tests::harness::Client;

struct World {
    owner: String,
    owner_id: String,
    project: String,
    space: String,
    list: String,
    /// To Do, In Progress, Done.
    stages: Vec<String>,
}

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}

async fn world(c: &Client) -> World {
    let (owner, _, owner_id) = c.register("owner@example.test").await;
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
            Some(json!({"name": "Board", "methodology": "scrum"})),
        )
        .await;
    let stages = list["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_owned())
        .collect();
    World {
        owner,
        owner_id,
        project,
        space,
        list: id(&list),
        stages,
    }
}

async fn card(c: &Client, token: &str, list: &str, data: Value) -> Value {
    c.ok(
        "POST",
        &format!("/lists/{list}/cards"),
        token,
        Some(json!({ "data": data })),
    )
    .await
}

/// Titles of the issues a query finds, in order.
async fn titles(c: &Client, w: &World, token: &str, q: &str) -> Vec<String> {
    let r = c
        .ok(
            "POST",
            &format!("/projects/{}/issues/query", w.project),
            token,
            Some(json!({ "query": q, "limit": 100 })),
        )
        .await;
    assert_eq!(
        r["total"].as_i64().unwrap() as usize,
        r["issues"].as_array().unwrap().len(),
        "{q}"
    );
    r["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["data"]["title"].as_str().unwrap_or("").to_owned())
        .collect()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn queries_find_issues_by_every_kind_of_field(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let me = w.owner_id.clone();
    let (_, alan_id) = c
        .join(&w.owner, &w.project, "alan@example.test", "member")
        .await;
    let a = card(
        &c,
        &w.owner,
        &w.list,
        json!({"title": "Login fails on Safari", "priority": "Highest", "labels": ["frontend", "bug"],
               "story_points": 5, "due_at": "2026-12-24", "assignee": [me]}),
    )
    .await;
    let b = card(
        &c,
        &w.owner,
        &w.list,
        json!({"title": "Deployment pipeline", "priority": "Low", "labels": ["ops"], "story_points": 2,
               "assignee": [alan_id]}),
    )
    .await;
    card(
        &c,
        &w.owner,
        &w.list,
        json!({"title": "Write docs", "story_points": 1}),
    )
    .await;
    let child = c
        .ok(
            "POST",
            &format!("/lists/{}/cards", w.list),
            &w.owner,
            Some(json!({"data": {"title": "Fix cookie"}, "parent_id": id(&a)})),
        )
        .await;
    c.ok(
        "POST",
        &format!("/cards/{}/links", id(&b)),
        &w.owner,
        Some(json!({"target_id": id(&a), "link_type": "blocks"})),
    )
    .await;
    // B done.
    c.ok(
        "PUT",
        &format!("/cards/{}/lists/{}", id(&b), w.list),
        &w.owner,
        Some(json!({"stage_id": w.stages[2]})),
    )
    .await;
    let key_a = a["key"].as_str().unwrap();
    let (by_parent, by_key, by_link) = (
        format!("parent = {key_a}"),
        format!("key = {key_a}"),
        format!("key in linkedIssues({key_a}, \"is blocked by\")"),
    );

    let cases: Vec<(&str, Vec<&str>)> = vec![
        (
            "project = WEB AND type = Task",
            vec![
                "Deployment pipeline",
                "Fix cookie",
                "Login fails on Safari",
                "Write docs",
            ],
        ),
        ("priority >= High", vec!["Login fails on Safari"]),
        (
            "priority in (low, Lowest) OR priority is empty",
            vec!["Deployment pipeline", "Fix cookie", "Write docs"],
        ),
        ("priority != Highest", vec!["Deployment pipeline"]),
        ("labels = frontend", vec!["Login fails on Safari"]),
        ("labels not in (frontend)", vec!["Deployment pipeline"]),
        ("labels ~ fro*", vec!["Login fails on Safari"]),
        (
            "\"Story points\" > 1 AND story_points <= 5",
            vec!["Deployment pipeline", "Login fails on Safari"],
        ),
        ("due_at = 2026-12-24", vec!["Login fails on Safari"]),
        ("due_at < 2026-12-24", vec![]),
        (
            "due_at <= 2026-12-24 AND due_at >= 2026-12-24",
            vec!["Login fails on Safari"],
        ),
        ("assignee = currentUser()", vec!["Login fails on Safari"]),
        (
            "assignee in (alan@example.test, EMPTY)",
            vec!["Deployment pipeline", "Fix cookie", "Write docs"],
        ),
        ("assignee != currentUser()", vec!["Deployment pipeline"]),
        (
            "NOT assignee = currentUser()",
            vec!["Deployment pipeline", "Fix cookie", "Write docs"],
        ),
        ("summary ~ login", vec!["Login fails on Safari"]),
        ("text ~ \"deploy\"", vec!["Deployment pipeline"]),
        ("status = Done", vec!["Deployment pipeline"]),
        (
            "statusCategory != Done",
            vec!["Fix cookie", "Login fails on Safari", "Write docs"],
        ),
        (
            "status in (\"to do\") AND parent is not empty",
            vec!["Fix cookie"],
        ),
        (by_parent.as_str(), vec!["Fix cookie"]),
        (by_key.as_str(), vec!["Login fails on Safari"]),
        (by_link.as_str(), vec!["Deployment pipeline"]),
        ("issueLinkType = blocks", vec!["Deployment pipeline"]),
        (
            "issueLinkType = \"is blocked by\"",
            vec!["Login fails on Safari"],
        ),
        (
            "list = Board AND space = Team AND created >= -1d AND creator = currentUser()",
            vec![
                "Deployment pipeline",
                "Fix cookie",
                "Login fails on Safari",
                "Write docs",
            ],
        ),
        (
            "sprint is empty",
            vec![
                "Deployment pipeline",
                "Fix cookie",
                "Login fails on Safari",
                "Write docs",
            ],
        ),
        (
            "(priority = Highest OR priority = Low) AND NOT labels = ops",
            vec!["Login fails on Safari"],
        ),
    ];
    for (q, want) in cases {
        assert_eq!(
            sorted(titles(&c, &w, &w.owner, q).await),
            want.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            "{q}"
        );
    }
    // ORDER BY: the first option ranks highest.
    assert_eq!(
        titles(
            &c,
            &w,
            &w.owner,
            "priority is not empty ORDER BY priority DESC"
        )
        .await,
        ["Login fails on Safari", "Deployment pipeline"]
    );
    assert_eq!(
        titles(&c, &w, &w.owner, "story_points > 0 ORDER BY story_points").await,
        ["Write docs", "Deployment pipeline", "Login fails on Safari"]
    );
    let _ = child;

    // Paging: total counts all matches.
    let page = c
        .ok(
            "POST",
            &format!("/projects/{}/issues/query", w.project),
            &w.owner,
            Some(json!({"query": "ORDER BY created", "start_at": 1, "limit": 2})),
        )
        .await;
    assert_eq!(page["total"], 4);
    assert_eq!(page["issues"].as_array().unwrap().len(), 2);
    let past = c
        .ok(
            "POST",
            &format!("/projects/{}/issues/query", w.project),
            &w.owner,
            Some(json!({"query": "", "start_at": 10})),
        )
        .await;
    assert_eq!(past["total"], 4);

    // A mistake is a 400 naming the problem.
    let (st, body) = c
        .api(
            "POST",
            &format!("/projects/{}/issues/query", w.project),
            &w.owner,
            Some(json!({"query": "status = Shipped"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("no status `Shipped`"), "{body}");

    // The list search takes a query as well, and its ORDER BY.
    let r = c
        .ok(
            "POST",
            &format!("/lists/{}/cards/search", w.list),
            &w.owner,
            Some(json!({"query": "story_points >= 2 ORDER BY story_points DESC"})),
        )
        .await;
    let found: Vec<&str> = r["cards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["data"]["title"].as_str().unwrap())
        .collect();
    assert_eq!(found, ["Login fails on Safari", "Deployment pipeline"]);
    assert_eq!(r["total"], 2);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn history_answers_was_and_changed(db: PgPool) {
    let c = Client::new(db.clone());
    let w = world(&c).await;
    let (alan, alan_id) = c
        .join(&w.owner, &w.project, "alan@example.test", "member")
        .await;
    let a = card(
        &c,
        &w.owner,
        &w.list,
        json!({"title": "Moved twice", "priority": "Low"}),
    )
    .await;
    card(&c, &w.owner, &w.list, json!({"title": "Never moved"})).await;
    let move_to = |stage: usize, token: String| {
        let c = c.clone_client();
        let (card, list, stage) = (id(&a), w.list.clone(), w.stages[stage].clone());
        async move {
            c.ok(
                "PUT",
                &format!("/cards/{card}/lists/{list}"),
                &token,
                Some(json!({ "stage_id": stage })),
            )
            .await;
        }
    };
    move_to(1, w.owner.clone()).await;
    move_to(2, alan.clone()).await;
    c.ok(
        "PATCH",
        &format!("/cards/{}", id(&a)),
        &alan,
        Some(json!({"data": {"priority": "Highest", "assignee": [alan_id]}})),
    )
    .await;

    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("status was \"In Progress\"", vec!["Moved twice"]),
        ("status was \"To Do\"", vec!["Moved twice", "Never moved"]),
        ("status was not \"To Do\"", vec![]),
        ("status was Done", vec!["Moved twice"]),
        ("status was Done before -1d", vec![]),
        (
            "status was \"To Do\" by currentUser()",
            vec!["Moved twice", "Never moved"],
        ),
        ("status changed", vec!["Moved twice"]),
        (
            "status changed from \"In Progress\" to Done by alan@example.test",
            vec!["Moved twice"],
        ),
        ("status changed to Done by currentUser()", vec![]),
        ("status changed after -1h", vec!["Moved twice"]),
        ("status changed before -1h", vec![]),
        ("status changed on now()", vec!["Moved twice"]),
        ("priority was Low", vec!["Moved twice"]),
        (
            "priority was in (Low, Highest) during (-1d, now())",
            vec!["Moved twice"],
        ),
        ("priority changed from Low to Highest", vec!["Moved twice"]),
        (
            "assignee changed from EMPTY to alan@example.test",
            vec!["Moved twice"],
        ),
        ("assignee was EMPTY", vec!["Moved twice", "Never moved"]),
        ("NOT priority changed", vec!["Never moved"]),
    ];
    for (q, want) in cases {
        assert_eq!(
            sorted(titles(&c, &w, &w.owner, q).await),
            want.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            "{q}"
        );
    }
    // Moving a sprint's issues keeps their history too.
    let sprint = id(&c
        .ok(
            "POST",
            &format!("/lists/{}/sprints", w.list),
            &w.owner,
            Some(json!({"name": "Sprint 1"})),
        )
        .await);
    c.ok(
        "PUT",
        &format!("/cards/{}/sprint", id(&a)),
        &w.owner,
        Some(json!({"list_id": w.list, "sprint_id": sprint})),
    )
    .await;
    assert_eq!(
        titles(&c, &w, &w.owner, "sprint changed to \"Sprint 1\"").await,
        ["Moved twice"]
    );
    assert_eq!(titles(&c, &w, &w.owner, "sprint was empty").await.len(), 2);
    let rows: (i64,) = sqlx::query_as("SELECT count(*) FROM card_history WHERE field = 'sprint'")
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(rows.0, 1);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn queries_only_see_what_the_caller_may_see(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let secret = id(&c
        .ok(
            "POST",
            &format!("/spaces/{}/lists", w.space),
            &w.owner,
            Some(json!({"name": "Secret Plans", "access_type": "private"})),
        )
        .await);
    card(&c, &w.owner, &w.list, json!({"title": "Open issue"})).await;
    card(&c, &w.owner, &secret, json!({"title": "Hidden issue"})).await;
    let (member, _) = c
        .join(&w.owner, &w.project, "m@example.test", "member")
        .await;
    assert_eq!(titles(&c, &w, &w.owner, "").await.len(), 2);
    assert_eq!(titles(&c, &w, &member, "").await, ["Open issue"]);
    assert_eq!(
        titles(&c, &w, &member, "text ~ hidden").await,
        Vec::<String>::new()
    );
    // A list the caller cannot see cannot be named either: no hint that it exists.
    let (st, body) = c
        .api(
            "POST",
            &format!("/projects/{}/issues/query", w.project),
            &member,
            Some(json!({"query": "list = \"Secret Plans\""})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("no list"), "{body}");
    let cat = c
        .ok(
            "GET",
            &format!("/projects/{}/issues/query/catalog", w.project),
            &member,
            None,
        )
        .await;
    assert!(!cat.to_string().contains("Secret Plans"));
    // Not a member: nothing at all.
    let (stranger, _, _) = c.register("stranger@example.test").await;
    let (st, _) = c
        .api(
            "POST",
            &format!("/projects/{}/issues/query", w.project),
            &stranger,
            Some(json!({"query": ""})),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn validation_catalog_and_saved_filters(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let base = format!("/projects/{}", w.project);

    let ok = c
        .ok(
            "POST",
            &format!("{base}/issues/query/validate"),
            &w.owner,
            Some(json!({"query": "assignee = currentUser() ORDER BY priority DESC"})),
        )
        .await;
    assert_eq!(ok["valid"], true);
    let bad = c
        .ok(
            "POST",
            &format!("{base}/issues/query/validate"),
            &w.owner,
            Some(json!({"query": "priority = Urgent"})),
        )
        .await;
    assert_eq!(bad["valid"], false);
    assert_eq!(bad["errors"][0]["start"], 11);
    assert_eq!(bad["errors"][0]["end"], 17);

    let cat = c
        .ok(
            "GET",
            &format!("{base}/issues/query/catalog"),
            &w.owner,
            None,
        )
        .await;
    let field = |name: &str| {
        cat["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .cloned()
            .unwrap_or_else(|| panic!("no field {name}: {cat}"))
    };
    assert_eq!(
        field("status")["values"],
        json!(["To Do", "In Progress", "Done"])
    );
    assert_eq!(field("Priority")["values"][0], "Highest");
    assert_eq!(field("Story points")["type"], "number");
    assert_eq!(field("project")["values"], json!(["WEB"]));
    assert!(cat["functions"].to_string().contains("startOfWeek"));
    assert_eq!(cat["statuses"].as_array().unwrap().len(), 3);
    assert_eq!(cat["statuses"][0]["first"], true);
    let task = cat["issue_types"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "Task")
        .unwrap();
    assert_eq!(task["title_field"], "title");
    assert_eq!(task["assignee_field"], "assignee");
    assert_eq!(cat["users"][0]["email"], "owner@example.test");

    // Saved filters: private until shared; only the owner changes them.
    let (member, _) = c
        .join(&w.owner, &w.project, "m@example.test", "member")
        .await;
    let (st, _) = c
        .api(
            "POST",
            &format!("{base}/filters"),
            &w.owner,
            Some(json!({"name": "Broken", "query": "nope = 1"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let f = c
        .ok(
            "POST",
            &format!("{base}/filters"),
            &w.owner,
            Some(json!({"name": "My open bugs", "query": "assignee = currentUser() AND status != Done"})),
        )
        .await;
    assert_eq!(f["mine"], true);
    assert_eq!(f["shared"], false);
    let fid = id(&f);
    let listed = c.ok("GET", &format!("{base}/filters"), &member, None).await;
    assert_eq!(listed.as_array().unwrap().len(), 0);
    let (st, _) = c
        .api("PUT", &format!("/filters/{fid}/favourite"), &member, None)
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    c.ok(
        "PATCH",
        &format!("/filters/{fid}"),
        &w.owner,
        Some(json!({"shared": true, "description": "Mine"})),
    )
    .await;
    let listed = c.ok("GET", &format!("{base}/filters"), &member, None).await;
    assert_eq!(listed[0]["mine"], false);
    assert_eq!(listed[0]["owner_name"], "T U");
    let fav = c
        .ok("PUT", &format!("/filters/{fid}/favourite"), &member, None)
        .await;
    assert_eq!(fav["favourite"], true);
    let (st, _) = c
        .api(
            "PATCH",
            &format!("/filters/{fid}"),
            &member,
            Some(json!({"name": "Hijacked"})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = c
        .api("DELETE", &format!("/filters/{fid}"), &member, None)
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    c.ok("DELETE", &format!("/filters/{fid}"), &w.owner, None)
        .await;
    let listed = c.ok("GET", &format!("{base}/filters"), &member, None).await;
    assert_eq!(listed.as_array().unwrap().len(), 0);

    // Views keep a query; a broken one is refused, an empty one removes it.
    let view = c
        .ok(
            "POST",
            &format!("/lists/{}/views", w.list),
            &w.owner,
            Some(json!({"name": "Mine", "type": "table", "query": "assignee = currentUser()"})),
        )
        .await;
    assert_eq!(view["query"], "assignee = currentUser()");
    let (st, _) = c
        .api(
            "PATCH",
            &format!("/views/{}", id(&view)),
            &w.owner,
            Some(json!({"query": "assignee = "})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let cleared = c
        .ok(
            "PATCH",
            &format!("/views/{}", id(&view)),
            &w.owner,
            Some(json!({"query": ""})),
        )
        .await;
    assert_eq!(cleared["query"], Value::Null);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_mcp_server_answers_queries(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    card(
        &c,
        &w.owner,
        &w.list,
        json!({"title": "Found", "priority": "High"}),
    )
    .await;
    card(&c, &w.owner, &w.list, json!({"title": "Not found"})).await;
    let token = c
        .ok(
            "POST",
            "/me/api-tokens",
            &w.owner,
            Some(json!({"name": "agent", "scope": "read"})),
        )
        .await["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let call = |args: Value| {
        let c = c.clone_client();
        let token = token.clone();
        async move {
            let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                             "params": {"name": "query_issues", "arguments": args}});
            let r = c.ok("POST", "/mcp", &token, Some(msg)).await;
            (
                r["result"]["isError"].as_bool().unwrap(),
                r["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            )
        }
    };
    let (err, text) = call(json!({"workspace": "web", "query": "priority = High"})).await;
    assert!(!err, "{text}");
    let out: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(out["total"], 1);
    assert!(
        text.contains("Found") && !text.contains("Not found"),
        "{text}"
    );
    let (err, text) = call(json!({"workspace": "WEB", "query": "priority = Urgent"})).await;
    assert!(err && text.contains("not an option"), "{text}");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn queries_filter_by_component_and_release(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let a = card(&c, &w.owner, &w.list, json!({"title": "Login"})).await;
    let b = card(&c, &w.owner, &w.list, json!({"title": "Search"})).await;
    card(&c, &w.owner, &w.list, json!({"title": "Plain"})).await;
    let ws = a["workspace_id"].as_str().unwrap().to_owned();
    let api = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/components"),
            &w.owner,
            Some(json!({"name": "API"})),
        )
        .await);
    let r1 = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/releases"),
            &w.owner,
            Some(json!({"name": "1.0"})),
        )
        .await);
    let r2 = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/releases"),
            &w.owner,
            Some(json!({"name": "2.0"})),
        )
        .await);
    c.ok(
        "PUT",
        &format!("/cards/{}/components", id(&a)),
        &w.owner,
        Some(json!({"component_ids": [api]})),
    )
    .await;
    c.ok(
        "PUT",
        &format!("/cards/{}/releases", id(&a)),
        &w.owner,
        Some(json!({"release_ids": [r1]})),
    )
    .await;
    c.ok(
        "PUT",
        &format!("/cards/{}/releases", id(&b)),
        &w.owner,
        Some(json!({"release_ids": [r2]})),
    )
    .await;
    // Ship 1.0 so `releasedReleases()` has something to find.
    c.ok(
        "POST",
        &format!("/releases/{r1}/ship"),
        &w.owner,
        Some(json!({})),
    )
    .await;
    let t = |q: &'static str| {
        let (c, w) = (&c, &w);
        async move { sorted(titles(c, w, &w.owner, q).await) }
    };
    assert_eq!(t("component = API").await, ["Login"]);
    assert_eq!(t("component is empty").await, ["Plain", "Search"]);
    // As with every field, `not in` leaves out the issues that have no value at all.
    assert!(t("component not in (API)").await.is_empty());
    assert_eq!(
        t("component not in (API) OR component is empty").await,
        ["Plain", "Search"]
    );
    assert_eq!(t("release = 2.0").await, ["Search"]);
    assert_eq!(t("fixVersion in releasedReleases()").await, ["Login"]);
    assert_eq!(t("release in unreleasedReleases()").await, ["Search"]);
    assert_eq!(t("release is empty").await, ["Plain"]);
    assert_eq!(
        t("release in (1.0, 2.0) AND component is not empty").await,
        ["Login"]
    );
    // The board's filter builder reaches the same links.
    let on_board = |f: Value| {
        let (c, w) = (&c, &w);
        async move {
            let page = c
                .ok(
                    "POST",
                    &format!("/lists/{}/cards/search", w.list),
                    &w.owner,
                    Some(json!({ "filters": f })),
                )
                .await;
            sorted(
                page["cards"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x["data"]["title"].as_str().unwrap().to_owned())
                    .collect(),
            )
        }
    };
    assert_eq!(
        on_board(json!({"and":[{"field":"component","operator":"in","value":[api]}]})).await,
        ["Login"]
    );
    assert_eq!(
        on_board(json!({"and":[{"field":"release","operator":"isNull"}]})).await,
        ["Plain"]
    );
    assert_eq!(
        on_board(json!({"and":[{"field":"release","operator":"nin","value":[r2]}]})).await,
        ["Login", "Plain"]
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_stale_tile_does_not_lock_the_dashboard(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let a = card(&c, &w.owner, &w.list, json!({"title": "Login"})).await;
    let ws = a["workspace_id"].as_str().unwrap().to_owned();
    let api = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/components"),
            &w.owner,
            Some(json!({"name": "API"})),
        )
        .await);
    let d = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/dashboards"),
            &w.owner,
            Some(json!({"name": "D", "widgets": [
                {"kind": "count", "title": "api", "query": "component = API"},
            ]})),
        )
        .await;
    c.ok("DELETE", &format!("/components/{api}"), &w.owner, None)
        .await;
    let path = format!("/dashboards/{}", id(&d));
    let stale = d["widgets"][0].clone();
    // The stored query stays; a tile can be added next to it.
    c.ok(
        "PATCH",
        &path,
        &w.owner,
        Some(json!({"widgets": [stale, {"kind": "count", "title": "all", "query": ""}]})),
    )
    .await;
    // Changing it is checked as before.
    let mut changed = d["widgets"][0].clone();
    changed["query"] = json!("component = API AND status = x");
    assert_eq!(
        c.api(
            "PATCH",
            &path,
            &w.owner,
            Some(json!({"widgets": [changed]}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn dashboards_keep_checked_widgets_and_stats_group_the_issues(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let a = card(&c, &w.owner, &w.list, json!({"title": "Login"})).await;
    let b = card(&c, &w.owner, &w.list, json!({"title": "Search"})).await;
    card(&c, &w.owner, &w.list, json!({"title": "Plain"})).await;
    let ws = a["workspace_id"].as_str().unwrap().to_owned();
    let api = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/components"),
            &w.owner,
            Some(json!({"name": "API"})),
        )
        .await);
    let web = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/components"),
            &w.owner,
            Some(json!({"name": "Web"})),
        )
        .await);
    // One issue in two components: counted in both groups, once in the total.
    c.ok(
        "PUT",
        &format!("/cards/{}/components", id(&a)),
        &w.owner,
        Some(json!({"component_ids": [api, web]})),
    )
    .await;
    c.ok(
        "PUT",
        &format!("/cards/{}/components", id(&b)),
        &w.owner,
        Some(json!({"component_ids": [api]})),
    )
    .await;
    let stats = format!("/projects/{}/issues/stats", w.project);
    let s = c
        .ok(
            "POST",
            &stats,
            &w.owner,
            Some(json!({"query": "", "group_by": "component"})),
        )
        .await;
    assert_eq!(s["total"], 3);
    assert_eq!(s["buckets"][0], json!({"label": "API", "count": 2}));
    assert_eq!(s["buckets"][2], json!({"label": null, "count": 1}));
    let by_status = c
        .ok(
            "POST",
            &stats,
            &w.owner,
            Some(json!({"query": "component = API", "group_by": "status"})),
        )
        .await;
    assert_eq!(by_status["total"], 2);
    for bad in [
        json!({"query": "", "group_by": "password"}),
        json!({"query": "nope = 1", "group_by": "status"}),
    ] {
        assert_eq!(
            c.api("POST", &stats, &w.owner, Some(bad)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    // Dashboards: widgets are validated and get ids.
    let path = format!("/workspaces/{ws}/dashboards");
    for bad in [
        json!({"name": "D", "widgets": [{"kind": "pie", "title": "x"}]}),
        json!({"name": "D", "widgets": [{"kind": "breakdown", "title": "x", "query": ""}]}),
        json!({"name": "D", "widgets": [{"kind": "count", "title": "x", "query": "status ="}]}),
        json!({"widgets": []}),
    ] {
        assert_eq!(
            c.api("POST", &path, &w.owner, Some(bad)).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    let d = c
        .ok(
            "POST",
            &path,
            &w.owner,
            Some(json!({"name": "Team", "widgets": [
                {"kind": "count", "title": "Open", "query": "statusCategory != Done"},
                {"kind": "breakdown", "title": "By component", "query": "", "group_by": "component"},
                {"kind": "goals", "title": "Goals", "query": "ignored"}
            ]})),
        )
        .await;
    let widgets = d["widgets"].as_array().unwrap();
    assert!(widgets
        .iter()
        .all(|x| !x["id"].as_str().unwrap().is_empty()));
    assert_eq!(widgets[2]["query"], "");
    let did = id(&d);
    let up = c
        .ok(
            "PATCH",
            &format!("/dashboards/{did}"),
            &w.owner,
            Some(json!({"name": "Renamed"})),
        )
        .await;
    assert_eq!(up["name"], "Renamed");
    assert_eq!(up["widgets"].as_array().unwrap().len(), 3);
    assert_eq!(
        c.ok("GET", &path, &w.owner, None)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    c.ok("DELETE", &format!("/dashboards/{did}"), &w.owner, None)
        .await;
    assert_eq!(
        c.ok("GET", &path, &w.owner, None)
            .await
            .as_array()
            .unwrap()
            .len(),
        0
    );
}
