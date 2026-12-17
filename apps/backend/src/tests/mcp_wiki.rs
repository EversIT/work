//! The wiki through the MCP server: an agent reads and writes pages with its owner's rights.

use serde_json::{json, Value};
use sqlx::PgPool;

use crate::tests::harness::Client;

async fn token(c: &Client, session: &str, scope: &str) -> String {
    c.ok(
        "POST",
        "/me/api-tokens",
        session,
        Some(json!({"name": scope, "scope": scope})),
    )
    .await["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// One tool call; returns (is_error, text).
async fn tool(c: &Client, token: &str, name: &str, args: Value) -> (bool, String) {
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}});
    let r = c.ok("POST", "/mcp", token, Some(msg)).await;
    (
        r["result"]["isError"].as_bool().unwrap(),
        r["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned(),
    )
}

async fn ok(c: &Client, token: &str, name: &str, args: Value) -> Value {
    let (err, text) = tool(c, token, name, args).await;
    assert!(!err, "{name}: {text}");
    serde_json::from_str(&text).unwrap_or(Value::String(text))
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_agent_reads_and_writes_the_wiki_within_its_owners_rights(db: PgPool) {
    let c = Client::new(db);
    let (owner, _, _) = c.register("owner@example.test").await;
    let project = c.first_project(&owner).await;
    let ws = c
        .ok(
            "POST",
            &format!("/projects/{project}/workspaces"),
            &owner,
            Some(json!({"name": "Main"})),
        )
        .await;
    let (wid, key) = (
        ws["id"].as_str().unwrap().to_owned(),
        ws["key_prefix"].as_str().unwrap().to_owned(),
    );
    c.ok(
        "POST",
        &format!("/workspaces/{wid}/wiki/spaces"),
        &owner,
        Some(json!({"key": "ENG", "name": "Engineering"})),
    )
    .await;
    let (member, member_id) = c
        .join(&owner, &project, "member@example.test", "member")
        .await;
    let write = token(&c, &member, "write").await;
    let read = token(&c, &member, "read").await;

    // The agent finds the space and creates a page from Markdown.
    let spaces = ok(&c, &read, "list_wiki_spaces", json!({"workspace": key})).await;
    assert_eq!(spaces[0]["key"], "ENG");
    let created = ok(
        &c,
        &write,
        "create_wiki_page",
        json!({"workspace": key, "space": "eng", "title": "Runbook",
               "markdown": "## Restart\n\n- [ ] drain traffic\n- [ ] restart"}),
    )
    .await;
    let page = created["id"].as_str().unwrap().to_owned();

    // Read back as Markdown, found by search, listed in the tree.
    let got = ok(&c, &read, "get_wiki_page", json!({"page_id": page})).await;
    assert_eq!(
        got["markdown"],
        "## Restart\n\n- [ ] drain traffic\n- [ ] restart"
    );
    let hits = ok(
        &c,
        &read,
        "search_wiki",
        json!({"workspace": key, "query": "drain"}),
    )
    .await;
    assert_eq!(hits[0]["title"], "Runbook");
    let tree = ok(
        &c,
        &read,
        "list_wiki_pages",
        json!({"workspace": key, "space": "ENG"}),
    )
    .await;
    assert!(tree
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["title"] == "Runbook"));

    // An agent's change is its own version, marked in the history.
    ok(
        &c,
        &write,
        "update_wiki_page",
        json!({"page_id": page, "markdown": "## Restart\n\n- [x] drain traffic", "message": "Checked off"}),
    )
    .await;
    let versions = c
        .ok("GET", &format!("/pages/{page}/versions"), &member, None)
        .await;
    assert_eq!(versions[0]["message"], "Checked off (Changed through MCP)");
    assert_eq!(versions.as_array().unwrap().len(), 2);
    ok(
        &c,
        &write,
        "add_wiki_comment",
        json!({"page_id": page, "text": "Updated after the incident."}),
    )
    .await;
    let comments = c
        .ok("GET", &format!("/pages/{page}/comments"), &member, None)
        .await;
    assert_eq!(comments.as_array().unwrap().len(), 1);

    // A read token cannot write; a restricted page is invisible to someone not listed.
    let (err, text) = tool(
        &c,
        &read,
        "update_wiki_page",
        json!({"page_id": page, "title": "x"}),
    )
    .await;
    assert!(err && text.contains("read-only"), "{text}");
    let (_, me) = c.api("GET", "/me", &owner, None).await;
    c.ok(
        "PUT",
        &format!("/pages/{page}/restrictions"),
        &owner,
        Some(json!({"view": [me["id"]], "edit": []})),
    )
    .await;
    let (err, text) = tool(&c, &read, "get_wiki_page", json!({"page_id": page})).await;
    assert!(err && text.contains("Not found"), "{text}");
    let hits = ok(
        &c,
        &read,
        "search_wiki",
        json!({"workspace": key, "query": "drain"}),
    )
    .await;
    assert!(hits.as_array().unwrap().is_empty());
    let (err, _) = tool(&c, &read, "get_wiki_page", json!({"page_id": "not-an-id"})).await;
    assert!(err);
    let _ = member_id;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn an_agent_finds_tools_and_uses_them_within_its_owners_rights(db: PgPool) {
    let c = Client::new(db);
    let (owner, _, _) = c.register("owner@example.test").await;
    let project = c.first_project(&owner).await;
    let ws = c
        .ok(
            "POST",
            &format!("/projects/{project}/workspaces"),
            &owner,
            Some(json!({"name": "Main"})),
        )
        .await;
    let key = ws["key_prefix"].as_str().unwrap().to_owned();
    let write = token(&c, &owner, "write").await;

    let task = ok(
        &c,
        &write,
        "change_with_tool",
        json!({"name": "add_task", "arguments": {"text": "Renew the certificate"}}),
    )
    .await;
    let mine = ok(&c, &write, "use_tool", json!({"name": "list_my_tasks"})).await;
    assert_eq!(mine[0]["id"], task["task_id"]);

    ok(
        &c,
        &write,
        "create_alert",
        json!({"workspace": key, "message": "Disk full"}),
    )
    .await;
    let alerts = ok(&c, &write, "list_alerts", json!({"workspace": key})).await;
    assert_eq!(alerts["alerts"][0]["message"], "Disk full");
    assert!(alerts["alerts"][0]["id"].is_null(), "addressed by number");

    // Somebody outside the project gets nothing.
    let (other, _, _) = c.register("other@example.test").await;
    let theirs = token(&c, &other, "write").await;
    let (err, _) = tool(&c, &theirs, "list_alerts", json!({"workspace": key})).await;
    assert!(err);
}
