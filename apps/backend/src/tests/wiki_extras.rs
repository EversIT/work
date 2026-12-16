//! Comments, attachments and labels of wiki pages.

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::{routes::wiki_extras::comments_room, tests::harness::Client};

const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];

struct Fixture {
    c: Client,
    owner: String,
    member: String,
    member_id: String,
    other: String,
    other_id: String,
    viewer: String,
    project: String,
    ws: String,
    space: String,
}

async fn fixture(db: PgPool) -> Fixture {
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
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (member, member_id) = c
        .join(&owner, &project, "member@example.test", "member")
        .await;
    let (other, other_id) = c
        .join(&owner, &project, "other@example.test", "member")
        .await;
    let (viewer, _) = c
        .join(&owner, &project, "viewer@example.test", "viewer")
        .await;
    let space = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/wiki/spaces"),
            &owner,
            Some(json!({"key": "DOCS", "name": "Docs"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    Fixture {
        c,
        owner,
        member,
        member_id,
        other,
        other_id,
        viewer,
        project,
        ws,
        space,
    }
}

fn doc(text: &str) -> Value {
    json!([{"type": "p", "children": [{"text": text}]}])
}

impl Fixture {
    async fn page(&self, title: &str, text: &str) -> String {
        self.c
            .ok(
                "POST",
                &format!("/wiki/spaces/{}/pages", self.space),
                &self.member,
                Some(json!({"title": title, "body": doc(text)})),
            )
            .await["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn comments(&self, who: &str, page: &str) -> Vec<Value> {
        self.c
            .ok("GET", &format!("/pages/{page}/comments"), who, None)
            .await
            .as_array()
            .unwrap()
            .clone()
    }

    async fn upload(&self, who: &str, name: &str) -> String {
        let boundary = "----work-test-boundary";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(&PNG);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let resp = self
            .c
            .raw(
                "POST",
                &format!("/projects/{}/files", self.project),
                who,
                &format!("multipart/form-data; boundary={boundary}"),
                body,
            )
            .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        v["id"].as_str().unwrap().to_owned()
    }

    async fn download(&self, who: &str, file: &str) -> StatusCode {
        self.c
            .raw(
                "GET",
                &format!("/files/{file}"),
                who,
                "application/json",
                vec![],
            )
            .await
            .status()
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn comments_are_answered_edited_by_their_author_and_kept_for_their_replies(db: PgPool) {
    let f = fixture(db).await;
    let page = f.page("Plan", "the plan").await;
    let path = format!("/pages/{page}/comments");
    let mut events =
        f.c.state
            .hub
            .subscribe(comments_room(page.parse().unwrap()));

    let first =
        f.c.ok(
            "POST",
            &path,
            &f.member,
            Some(json!({"body": doc("Looks good")})),
        )
        .await;
    let first_id = first["id"].as_str().unwrap().to_owned();
    assert_eq!(first["author_name"], "T U");
    let ev: Value = serde_json::from_str(&events.recv().await.unwrap()).unwrap();
    assert_eq!(ev["t"], "changed", "readers reload live");

    // A reply, posted twice with the same id (a retry), exists once.
    let reply_id = uuid::Uuid::new_v4();
    for _ in 0..2 {
        f.c.ok(
            "POST",
            &path,
            &f.other,
            Some(json!({"id": reply_id, "parent_id": first_id, "body": doc("Agreed")})),
        )
        .await;
    }
    assert_eq!(f.comments(&f.viewer, &page).await.len(), 2);
    // Replies go one level deep; viewers read but do not write.
    let (st, _) =
        f.c.api(
            "POST",
            &path,
            &f.member,
            Some(json!({"parent_id": reply_id, "body": doc("x")})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) =
        f.c.api("POST", &path, &f.viewer, Some(json!({"body": doc("x")})))
            .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) =
        f.c.api(
            "POST",
            &path,
            &f.member,
            Some(json!({"body": [{"type": "iframe", "children": [{"text": ""}]}]})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Only the author edits; the author or an admin deletes.
    let edit = format!("/page-comments/{first_id}");
    let (st, _) =
        f.c.api(
            "PATCH",
            &edit,
            &f.other,
            Some(json!({"body": doc("hijacked")})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let edited =
        f.c.ok(
            "PATCH",
            &edit,
            &f.member,
            Some(json!({"body": doc("Looks great")})),
        )
        .await;
    assert_eq!(edited["body"], doc("Looks great"));
    assert_eq!(
        f.c.api("DELETE", &edit, &f.other, None).await.0,
        StatusCode::FORBIDDEN
    );
    f.c.ok("DELETE", &edit, &f.member, None).await;

    // The deleted comment stays, without its text, while it has a reply; then it goes.
    let list = f.comments(&f.viewer, &page).await;
    let gone = list.iter().find(|c| c["id"] == first_id.as_str()).unwrap();
    assert_eq!(
        (gone["deleted"].clone(), gone["body"].clone()),
        (json!(true), Value::Null)
    );
    f.c.ok(
        "DELETE",
        &format!("/page-comments/{reply_id}"),
        &f.owner,
        None,
    )
    .await;
    assert!(f.comments(&f.viewer, &page).await.is_empty());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn mentions_notify_only_people_who_can_read_the_page(db: PgPool) {
    let f = fixture(db).await;
    let page = f.page("Launch", "date").await;
    // Only the member may read the page.
    f.c.ok(
        "PUT",
        &format!("/pages/{page}/restrictions"),
        &f.member,
        Some(json!({"view": [f.member_id], "edit": []})),
    )
    .await;
    let (_, owner) = f.c.api("GET", "/me", &f.owner, None).await;
    f.c.ok(
        "POST",
        &format!("/pages/{page}/comments"),
        &f.member,
        Some(json!({"body": doc("@all"), "mentions": [f.other_id, owner["id"], f.member_id]})),
    )
    .await;
    let unread = |who: &str| {
        let who = who.to_owned();
        let c = &f.c;
        async move {
            c.ok("GET", "/notifications", &who, None)
                .await
                .as_array()
                .unwrap()
                .iter()
                .filter(|n| n["related_resource_type"] == "page")
                .count()
        }
    };
    assert_eq!(
        unread(&f.owner).await,
        1,
        "an admin of the space can read it"
    );
    assert_eq!(
        unread(&f.other).await,
        0,
        "the restricted page is not revealed"
    );
    assert_eq!(
        unread(&f.member).await,
        0,
        "nobody is told about their own mention"
    );
    let _ = f.ws;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn attachments_belong_to_pages_and_follow_their_restrictions(db: PgPool) {
    let f = fixture(db).await;
    let page = f.page("Diagrams", "").await;
    let path = format!("/pages/{page}/attachments");
    let file = f.upload(&f.member, "flow.png").await;

    // Someone else's file cannot be attached; one's own can.
    let (st, _) =
        f.c.api("POST", &path, &f.other, Some(json!({"file_id": file})))
            .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let added =
        f.c.ok("POST", &path, &f.member, Some(json!({"file_id": file})))
            .await;
    assert_eq!(
        (added["name"].clone(), added["size"].clone()),
        (json!("flow.png"), json!(12))
    );
    let list = f.c.ok("GET", &path, &f.viewer, None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(f.download(&f.viewer, &file).await, StatusCode::OK);

    // A picture in the page's text is linked to the page, but not listed below it.
    let drawn = f.upload(&f.member, "diagram.png").await;
    f.c.ok(
        "POST",
        &path,
        &f.member,
        Some(json!({"file_id": drawn, "inline": true})),
    )
    .await;
    let list = f.c.ok("GET", &path, &f.viewer, None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(f.download(&f.viewer, &drawn).await, StatusCode::OK);

    // Restricting the page makes its files unreadable for everyone not listed.
    f.c.ok(
        "PUT",
        &format!("/pages/{page}/restrictions"),
        &f.member,
        Some(json!({"view": [f.member_id], "edit": []})),
    )
    .await;
    assert_eq!(f.download(&f.viewer, &file).await, StatusCode::NOT_FOUND);
    assert_eq!(f.download(&f.other, &file).await, StatusCode::NOT_FOUND);
    assert_eq!(f.download(&f.member, &file).await, StatusCode::OK);
    assert_eq!(f.download(&f.owner, &file).await, StatusCode::OK);
    assert_eq!(
        f.c.api("GET", &path, &f.viewer, None).await.0,
        StatusCode::NOT_FOUND
    );

    // Taking it off the page keeps the file.
    f.c.ok("DELETE", &format!("{path}/{file}"), &f.member, None)
        .await;
    assert!(f
        .c
        .ok("GET", &path, &f.member, None)
        .await
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(f.download(&f.member, &file).await, StatusCode::OK);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn labels_are_normalised_and_find_pages(db: PgPool) {
    let f = fixture(db).await;
    let a = f.page("Release 1.0", "notes").await;
    let b = f.page("Release 2.0", "notes").await;
    let set = |page: String, labels: Value| {
        let c = &f.c;
        let who = f.member.clone();
        async move {
            c.api(
                "PUT",
                &format!("/pages/{page}/labels"),
                &who,
                Some(json!({"labels": labels})),
            )
            .await
        }
    };
    let (st, out) = set(a.clone(), json!(["Release Notes", "release-notes", "v1"])).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(out["labels"], json!(["release-notes", "v1"]));
    set(b.clone(), json!(["release-notes"])).await;
    let (st, _) = set(a.clone(), json!(["no/slash"])).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(
        f.c.api(
            "PUT",
            &format!("/pages/{a}/labels"),
            &f.viewer,
            Some(json!({"labels": []}))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        f.c.ok("GET", &format!("/pages/{a}/labels"), &f.viewer, None)
            .await["labels"],
        json!(["release-notes", "v1"])
    );

    // The search filters by label, with or without words.
    let search = |q: &str| {
        let path = format!("/workspaces/{}/wiki/search?{q}", f.ws);
        let c = &f.c;
        let who = f.viewer.clone();
        async move {
            let hits = c.ok("GET", &path, &who, None).await;
            let mut titles: Vec<String> = hits
                .as_array()
                .unwrap()
                .iter()
                .map(|h| h["title"].as_str().unwrap().to_owned())
                .collect();
            titles.sort();
            titles
        }
    };
    assert_eq!(
        search("label=release-notes").await,
        ["Release 1.0", "Release 2.0"]
    );
    assert_eq!(search("label=v1").await, ["Release 1.0"]);
    assert_eq!(search("q=notes&label=v1").await, ["Release 1.0"]);
    assert_eq!(
        f.c.api(
            "GET",
            &format!("/workspaces/{}/wiki/search", f.ws),
            &f.viewer,
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn inline_comments_keep_their_passage_and_threads_are_resolved(db: PgPool) {
    let f = fixture(db).await;
    let page = f
        .page("Plan", "Ship it on Monday, not on Monday night")
        .await;
    let path = format!("/pages/{page}/comments");

    // A thread on the second "Monday"; the page itself is not touched.
    let thread =
        f.c.ok(
            "POST",
            &path,
            &f.member,
            Some(json!({"body": doc("Which one?"), "quote": "Monday", "occurrence": 1})),
        )
        .await;
    assert_eq!(thread["quote"], "Monday");
    assert_eq!(thread["occurrence"], 1);
    assert_eq!(thread["resolved"], false);
    let id = thread["id"].as_str().unwrap().to_owned();
    let versions =
        f.c.ok("GET", &format!("/pages/{page}/versions"), &f.member, None)
            .await;
    assert_eq!(versions.as_array().unwrap().len(), 1);

    // Replies have no passage of their own; blank or huge quotes are refused.
    for bad in [
        json!({"body": doc("x"), "parent_id": id, "quote": "Ship"}),
        json!({"body": doc("x"), "quote": "  "}),
        json!({"body": doc("x"), "quote": "a".repeat(2001)}),
        json!({"body": doc("x"), "quote": "Ship", "occurrence": -1}),
    ] {
        let (st, _) = f.c.api("POST", &path, &f.member, Some(bad)).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }
    let reply =
        f.c.ok(
            "POST",
            &path,
            &f.other,
            Some(json!({"body": doc("The day"), "parent_id": id})),
        )
        .await;

    // Anyone who can comment resolves and reopens; a viewer cannot, a reply is not a thread.
    let resolve = format!("/page-comments/{id}/resolve");
    let (st, _) =
        f.c.api("POST", &resolve, &f.viewer, Some(json!({"resolved": true})))
            .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) =
        f.c.api(
            "POST",
            &format!("/page-comments/{}/resolve", reply["id"].as_str().unwrap()),
            &f.member,
            Some(json!({"resolved": true})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let done =
        f.c.ok("POST", &resolve, &f.other, Some(json!({"resolved": true})))
            .await;
    assert_eq!(done["resolved"], true);
    assert!(done["resolved_at"].is_string());
    let list = f.comments(&f.viewer, &page).await;
    assert_eq!(list[0]["resolved"], true);
    let open =
        f.c.ok(
            "POST",
            &resolve,
            &f.member,
            Some(json!({"resolved": false})),
        )
        .await;
    assert_eq!(open["resolved"], false);
    assert!(open["resolved_at"].is_null());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn templates_belong_to_a_space(db: PgPool) {
    let f = fixture(db).await;
    let path = format!("/wiki/spaces/{}/templates", f.space);
    assert!(f
        .c
        .ok("GET", &path, &f.viewer, None)
        .await
        .as_array()
        .unwrap()
        .is_empty());

    // Writers add templates; viewers only use them.
    let (st, _) =
        f.c.api(
            "POST",
            &path,
            &f.viewer,
            Some(json!({"name": "Notes", "body": doc("x")})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    for bad in [
        json!({"name": " ", "body": doc("x")}),
        json!({"name": "Bad", "body": [{"type": "script", "children": [{"text": ""}]}]}),
    ] {
        let (st, _) = f.c.api("POST", &path, &f.member, Some(bad)).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }
    let t = f
        .c
        .ok(
            "POST",
            &path,
            &f.member,
            Some(json!({"name": " Weekly notes ", "description": "Every Monday", "body": doc("Agenda")})),
        )
        .await;
    assert_eq!(t["name"], "Weekly notes");
    let list = f.c.ok("GET", &path, &f.viewer, None).await;
    assert_eq!(list[0]["body"], doc("Agenda"));
    assert_eq!(
        list[0]["created_by_name"].as_str().map(|s| !s.is_empty()),
        Some(true)
    );

    // Only the author or an admin removes it.
    let one = format!("/page-templates/{}", t["id"].as_str().unwrap());
    let (st, _) = f.c.api("DELETE", &one, &f.other, None).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    f.c.ok("DELETE", &one, &f.owner, None).await;
    assert!(f
        .c
        .ok("GET", &path, &f.member, None)
        .await
        .as_array()
        .unwrap()
        .is_empty());
    let _ = (&f.ws, &f.member_id, &f.other_id);
}
