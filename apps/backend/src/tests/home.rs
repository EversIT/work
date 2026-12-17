//! Home's feed shows what happened in projects and the wiki, but only what the reader may open.

use serde_json::{json, Value};
use sqlx::PgPool;

use crate::tests::harness::Client;

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}

fn titles(feed: &Value) -> Vec<String> {
    feed.as_array()
        .unwrap()
        .iter()
        .map(|e| {
            format!(
                "{}:{}",
                e["kind"].as_str().unwrap(),
                e["title"].as_str().unwrap()
            )
        })
        .collect()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_feed_shows_only_what_the_reader_may_open(db: PgPool) {
    let c = Client::new(db);
    let (owner, _, _) = c.register("owner@example.test").await;
    let project = c.first_project(&owner).await;
    let ws = id(&c
        .ok(
            "POST",
            &format!("/projects/{project}/workspaces"),
            &owner,
            Some(json!({"name": "Acme"})),
        )
        .await);
    let (member, _) = c
        .join(&owner, &project, "member@example.test", "member")
        .await;
    let (_, me) = c.api("GET", "/me", &owner, None).await;
    let owner_id = me["id"].as_str().unwrap().to_owned();

    // A public project and a private one, each with an issue.
    let team = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/spaces"),
            &owner,
            Some(json!({"name": "Team"})),
        )
        .await);
    let open = id(&c
        .ok(
            "POST",
            &format!("/spaces/{team}/lists"),
            &owner,
            Some(json!({"name": "Open"})),
        )
        .await);
    let hidden = id(&c
        .ok(
            "POST",
            &format!("/spaces/{team}/lists"),
            &owner,
            Some(json!({"name": "Hidden", "access_type": "private"})),
        )
        .await);
    for (list, title) in [(&open, "Fix the login"), (&hidden, "Salary review")] {
        c.ok(
            "POST",
            &format!("/lists/{list}/cards"),
            &owner,
            Some(json!({"data": {"title": title}})),
        )
        .await;
    }

    // A wiki page everyone can read, and one only the owner may see.
    let docs = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/wiki/spaces"),
            &owner,
            Some(json!({"key": "DOCS", "name": "Docs"})),
        )
        .await);
    let doc = json!([{"type": "p", "children": [{"text": "x"}]}]);
    c.ok(
        "POST",
        &format!("/wiki/spaces/{docs}/pages"),
        &owner,
        Some(json!({"title": "Onboarding", "body": doc})),
    )
    .await;
    let secret = id(&c
        .ok(
            "POST",
            &format!("/wiki/spaces/{docs}/pages"),
            &owner,
            Some(json!({"title": "Layoffs", "body": doc})),
        )
        .await);
    c.ok(
        "PUT",
        &format!("/pages/{secret}/restrictions"),
        &owner,
        Some(json!({"view": [owner_id], "edit": []})),
    )
    .await;

    let mine = titles(&c.ok("GET", "/home/activity", &owner, None).await);
    for t in [
        "issue_created:Fix the login",
        "issue_created:Salary review",
        "page_created:Onboarding",
        "page_created:Layoffs",
    ] {
        assert!(mine.contains(&t.to_owned()), "{t} missing in {mine:?}");
    }
    // One app's entries only.
    let wiki = titles(&c.ok("GET", "/home/activity?app=wiki", &owner, None).await);
    assert!(wiki.iter().all(|t| t.starts_with("page_")), "{wiki:?}");
    assert!(
        wiki.contains(&"page_created:Onboarding".to_owned()),
        "{wiki:?}"
    );
    let issues = titles(&c.ok("GET", "/home/activity?app=issues", &owner, None).await);
    assert!(issues.iter().all(|t| t.starts_with("issue_")), "{issues:?}");
    // One wiki space, or one project: the filter happens before the page limit.
    let in_docs = titles(
        &c.ok(
            "GET",
            &format!("/home/activity?space_id={docs}"),
            &owner,
            None,
        )
        .await,
    );
    assert!(
        in_docs.iter().all(|t| t.starts_with("page_")),
        "{in_docs:?}"
    );
    assert!(in_docs.contains(&"page_created:Onboarding".to_owned()));
    let elsewhere = titles(
        &c.ok(
            "GET",
            &format!("/home/activity?space_id={}", uuid::Uuid::new_v4()),
            &owner,
            None,
        )
        .await,
    );
    assert!(elsewhere.is_empty(), "{elsewhere:?}");
    let in_project = titles(
        &c.ok(
            "GET",
            &format!("/home/activity?workspace_id={ws}"),
            &owner,
            None,
        )
        .await,
    );
    assert!(in_project.len() >= 4, "{in_project:?}");
    let other_project = titles(
        &c.ok(
            "GET",
            &format!("/home/activity?workspace_id={}", uuid::Uuid::new_v4()),
            &owner,
            None,
        )
        .await,
    );
    assert!(other_project.is_empty());
    // Page restrictions still apply inside a space.
    let member_docs = titles(
        &c.ok(
            "GET",
            &format!("/home/activity?space_id={docs}"),
            &member,
            None,
        )
        .await,
    );
    assert!(!member_docs.contains(&"page_created:Layoffs".to_owned()));
    let (st, _) = c.api("GET", "/home/activity?app=other", &owner, None).await;
    assert_eq!(st, axum::http::StatusCode::BAD_REQUEST);
    let theirs = titles(&c.ok("GET", "/home/activity", &member, None).await);
    assert!(
        theirs.contains(&"issue_created:Fix the login".to_owned()),
        "{theirs:?}"
    );
    assert!(
        theirs.contains(&"page_created:Onboarding".to_owned()),
        "{theirs:?}"
    );
    assert!(
        !theirs
            .iter()
            .any(|t| t.contains("Salary") || t.contains("Layoffs")),
        "{theirs:?}"
    );

    // Someone outside the project sees nothing of it.
    let (stranger, _, _) = c.register("stranger@example.test").await;
    assert_eq!(
        c.ok("GET", "/home/activity", &stranger, None).await,
        json!([])
    );
    // Paging: nothing is older than the oldest entry.
    let feed = c.ok("GET", "/home/activity", &owner, None).await;
    let oldest = feed.as_array().unwrap().last().unwrap()["at"]
        .as_str()
        .unwrap()
        .to_owned();
    let older = c
        .ok(
            "GET",
            &format!("/home/activity?before={}", oldest.replace('+', "%2B")),
            &owner,
            None,
        )
        .await;
    assert!(older
        .as_array()
        .unwrap()
        .iter()
        .all(|e| e["at"].as_str().unwrap() < oldest.as_str()));
}
