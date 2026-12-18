//! The wiki: spaces, the page tree, versions, restrictions, search, the trash and live editing.

use axum::http::StatusCode;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;
use yrs::{Doc, ReadTxn, StateVector, Text, Transact};

use crate::{services::collab::page_room, tests::harness::Client};

struct Fixture {
    c: Client,
    owner: String,
    member: String,
    member_id: String,
    viewer: String,
    stranger: String,
    project: String,
    ws: String,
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
    let (viewer, _) = c
        .join(&owner, &project, "viewer@example.test", "viewer")
        .await;
    let (stranger, _, _) = c.register("stranger@example.test").await;
    Fixture {
        c,
        owner,
        member,
        member_id,
        viewer,
        stranger,
        project,
        ws,
    }
}

fn doc(text: &str) -> Value {
    json!([{"type": "p", "children": [{"text": text}]}])
}

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}

impl Fixture {
    async fn space(&self, who: &str, key: &str, access: &str) -> Value {
        self.c
            .ok(
                "POST",
                &format!("/workspaces/{}/wiki/spaces", self.ws),
                who,
                Some(json!({"key": key, "name": format!("{key} space"), "access_type": access})),
            )
            .await
    }

    async fn page(
        &self,
        who: &str,
        space: &str,
        title: &str,
        parent: Option<&str>,
        text: &str,
    ) -> String {
        id(&self
            .c
            .ok(
                "POST",
                &format!("/wiki/spaces/{space}/pages"),
                who,
                Some(json!({"title": title, "parent_id": parent, "body": doc(text)})),
            )
            .await)
    }

    async fn children(&self, who: &str, space: &str, parent: Option<&str>) -> Vec<String> {
        let q = parent
            .map(|p| format!("?parent_id={p}"))
            .unwrap_or_default();
        self.c
            .ok("GET", &format!("/wiki/spaces/{space}/pages{q}"), who, None)
            .await
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["title"].as_str().unwrap().to_owned())
            .collect()
    }
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn spaces_have_keys_home_pages_and_the_access_rules_of_spaces(db: PgPool) {
    let f = fixture(db).await;
    let eng = f.space(&f.member, "eng", "public").await;
    assert_eq!(eng["key"], "ENG", "keys are upper case");
    let home = eng["homepage_id"].as_str().unwrap();
    let page =
        f.c.ok("GET", &format!("/pages/{home}"), &f.viewer, None)
            .await;
    assert_eq!(
        page["title"], "eng space",
        "the home page is named after the space"
    );
    assert_eq!(
        (page["can_edit"].clone(), page["version"].clone()),
        (json!(false), json!(1))
    );

    // A key names one space; bad keys are refused; viewers cannot create spaces.
    let path = format!("/workspaces/{}/wiki/spaces", f.ws);
    let (st, _) =
        f.c.api(
            "POST",
            &path,
            &f.owner,
            Some(json!({"key": "ENG", "name": "Again"})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) =
        f.c.api(
            "POST",
            &path,
            &f.owner,
            Some(json!({"key": "E-1", "name": "Bad"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) =
        f.c.api(
            "POST",
            &path,
            &f.viewer,
            Some(json!({"key": "VIEW", "name": "No"})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // A private space: its creator and admins see it, others only with a grant; strangers nothing.
    let hr = f.space(&f.owner, "HR", "private").await;
    let hr_id = id(&hr);
    let names = |v: Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|s| s["key"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        names(f.c.ok("GET", &path, &f.owner, None).await),
        ["ENG", "HR"]
    );
    assert_eq!(names(f.c.ok("GET", &path, &f.member, None).await), ["ENG"]);
    assert_eq!(
        f.c.api("GET", &format!("/wiki/spaces/{hr_id}"), &f.member, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        f.c.api("GET", &path, &f.stranger, None).await.0,
        StatusCode::NOT_FOUND
    );
    f.c.ok(
        "PUT",
        &format!("/wiki/spaces/{hr_id}/grants/{}", f.member_id),
        &f.owner,
        Some(json!({"role": "viewer"})),
    )
    .await;
    assert_eq!(
        names(f.c.ok("GET", &path, &f.member, None).await),
        ["ENG", "HR"]
    );
    let (st, _) =
        f.c.api(
            "POST",
            &format!("/wiki/spaces/{hr_id}/pages"),
            &f.member,
            Some(json!({"title": "Salaries"})),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::FORBIDDEN,
        "a viewer grant reads, it does not write"
    );

    // Only admins change visibility.
    let (st, _) =
        f.c.api(
            "PATCH",
            &format!("/wiki/spaces/{}", id(&eng)),
            &f.member,
            Some(json!({"access_type": "private"})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let _ = f.project;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn the_tree_is_ordered_can_be_rearranged_and_never_loops(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "DOCS", "public").await);
    let guide = f.page(&f.member, &s, "Guide", None, "").await;
    let a = f.page(&f.member, &s, "A", Some(&guide), "").await;
    let b = f.page(&f.member, &s, "B", Some(&guide), "").await;
    let c = f.page(&f.member, &s, "C", Some(&guide), "").await;
    assert_eq!(
        f.children(&f.viewer, &s, Some(&guide)).await,
        ["A", "B", "C"]
    );
    let top =
        f.c.ok("GET", &format!("/wiki/spaces/{s}/pages"), &f.viewer, None)
            .await;
    let guide_row = top
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["title"] == "Guide")
        .unwrap();
    assert_eq!(guide_row["has_children"], true);

    // C before A, then B to the end; many moves into the same gap still keep the order.
    f.c.ok(
        "POST",
        &format!("/pages/{c}/move"),
        &f.member,
        Some(json!({"parent_id": guide, "before_id": a})),
    )
    .await;
    assert_eq!(
        f.children(&f.viewer, &s, Some(&guide)).await,
        ["C", "A", "B"]
    );
    for _ in 0..60 {
        f.c.ok(
            "POST",
            &format!("/pages/{b}/move"),
            &f.member,
            Some(json!({"parent_id": guide, "before_id": a})),
        )
        .await;
        f.c.ok(
            "POST",
            &format!("/pages/{c}/move"),
            &f.member,
            Some(json!({"parent_id": guide, "before_id": b})),
        )
        .await;
    }
    assert_eq!(
        f.children(&f.viewer, &s, Some(&guide)).await,
        ["C", "B", "A"]
    );

    // Moving to the top level, and back below a page; never below itself.
    f.c.ok(
        "POST",
        &format!("/pages/{a}/move"),
        &f.member,
        Some(json!({"parent_id": null})),
    )
    .await;
    assert!(f
        .children(&f.viewer, &s, None)
        .await
        .contains(&"A".to_owned()));
    let (st, _) =
        f.c.api(
            "POST",
            &format!("/pages/{guide}/move"),
            &f.member,
            Some(json!({"parent_id": b})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) =
        f.c.api(
            "POST",
            &format!("/pages/{guide}/move"),
            &f.member,
            Some(json!({"parent_id": guide})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Breadcrumbs run from the top down.
    let deep = f.page(&f.member, &s, "Deep", Some(&b), "").await;
    let page =
        f.c.ok("GET", &format!("/pages/{deep}"), &f.viewer, None)
            .await;
    let crumbs: Vec<&str> = page["ancestors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["title"].as_str().unwrap())
        .collect();
    assert_eq!(crumbs, ["Guide", "B"]);

    // Viewers read but do not change the tree.
    let (st, _) =
        f.c.api(
            "POST",
            &format!("/pages/{deep}/move"),
            &f.viewer,
            Some(json!({"parent_id": null})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn saves_become_versions_that_can_be_compared_and_restored(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "DOCS", "public").await);
    let p = f.page(&f.member, &s, "Plan", None, "one").await;
    let path = format!("/pages/{p}");

    // The editor saves after every pause: one author's quick saves are one version, and right
    // after creating the page that is still its first version.
    for text in ["one two", "one two three"] {
        f.c.ok(
            "PATCH",
            &path,
            &f.member,
            Some(json!({"body": doc(text), "keep_collab": true})),
        )
        .await;
    }
    let page = f.c.ok("GET", &path, &f.member, None).await;
    assert_eq!(page["version"], 1);
    // A message starts a new version; so does another author; an unchanged save does not.
    f.c.ok(
        "PATCH",
        &path,
        &f.member,
        Some(json!({"title": "Plan 2026", "message": "Renamed"})),
    )
    .await;
    f.c.ok(
        "PATCH",
        &path,
        &f.owner,
        Some(json!({"body": doc("owner was here")})),
    )
    .await;
    f.c.ok(
        "PATCH",
        &path,
        &f.owner,
        Some(json!({"body": doc("owner was here")})),
    )
    .await;
    let versions =
        f.c.ok("GET", &format!("{path}/versions"), &f.viewer, None)
            .await;
    let list: Vec<(i64, String)> = versions
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["version"].as_i64().unwrap(),
                v["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        list,
        [
            (3, String::new()),
            (2, "Renamed".into()),
            (1, String::new())
        ]
    );
    assert_eq!(versions[0]["author_name"], "T U");

    let v1 =
        f.c.ok("GET", &format!("{path}/versions/1"), &f.viewer, None)
            .await;
    assert_eq!(v1["body"], doc("one two three"));
    assert_eq!(v1["title"], "Plan");

    // Restoring adds a version; the history stays as it was.
    let restored =
        f.c.ok(
            "POST",
            &format!("{path}/versions/1/restore"),
            &f.member,
            None,
        )
        .await;
    assert_eq!(
        (restored["version"].clone(), restored["title"].clone()),
        (json!(4), json!("Plan"))
    );
    assert_eq!(restored["body"], doc("one two three"));
    let latest =
        f.c.ok("GET", &format!("{path}/versions"), &f.viewer, None)
            .await;
    assert_eq!(latest[0]["message"], "Restored version 1");
    assert_eq!(latest.as_array().unwrap().len(), 4);
    let (st, _) =
        f.c.api(
            "POST",
            &format!("{path}/versions/1/restore"),
            &f.viewer,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Bodies are validated with the page bounds: long pages are fine, unknown nodes are not.
    let long: Vec<Value> = (0..8000)
        .map(|i| json!({"type": "p", "children": [{"text": format!("Paragraph number {i} of a long imported page.")}]}))
        .collect();
    let (st, out) =
        f.c.api("PATCH", &path, &f.member, Some(json!({"body": long})))
            .await;
    assert_eq!(st, StatusCode::OK, "{out}");
    let (st, _) =
        f.c.api(
            "PATCH",
            &path,
            &f.member,
            Some(json!({"body": [{"type": "iframe", "children": [{"text": ""}]}]})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn restrictions_hide_subtrees_and_protect_pages_but_never_lock_out_admins(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "DOCS", "public").await);
    let open = f.page(&f.member, &s, "Open", None, "").await;
    let secret = f
        .page(&f.member, &s, "Secret", None, "the launch date")
        .await;
    let below = f
        .page(&f.member, &s, "Below secret", Some(&secret), "")
        .await;
    let (_, me) = f.c.api("GET", "/me", &f.owner, None).await;
    let owner_id = me["id"].as_str().unwrap().to_owned();

    // The member restricts viewing to the owner; the member stays on the list automatically.
    let r =
        f.c.ok(
            "PUT",
            &format!("/pages/{secret}/restrictions"),
            &f.member,
            Some(json!({"view": [owner_id], "edit": []})),
        )
        .await;
    assert_eq!(r["view"].as_array().unwrap().len(), 2, "{r}");
    // The viewer sees neither the page nor anything below it, nor finds it in the tree.
    for p in [&secret, &below] {
        assert_eq!(
            f.c.api("GET", &format!("/pages/{p}"), &f.viewer, None)
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        f.children(&f.viewer, &s, None).await,
        ["DOCS space", "Open",]
    );
    assert_eq!(
        f.c.api(
            "GET",
            &format!("/wiki/spaces/{s}/pages?parent_id={secret}"),
            &f.viewer,
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // Those listed (and admins) do.
    f.c.ok("GET", &format!("/pages/{below}"), &f.member, None)
        .await;
    let tree =
        f.c.ok("GET", &format!("/wiki/spaces/{s}/pages"), &f.owner, None)
            .await;
    let row = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["title"] == "Secret")
        .unwrap()
        .clone();
    assert_eq!(row["restricted"], true);

    // An edit restriction makes a page read-only for everyone else.
    f.c.ok(
        "PUT",
        &format!("/pages/{open}/restrictions"),
        &f.owner,
        Some(json!({"view": [], "edit": [owner_id]})),
    )
    .await;
    let page =
        f.c.ok("GET", &format!("/pages/{open}"), &f.member, None)
            .await;
    assert_eq!(page["can_edit"], false);
    let (st, _) =
        f.c.api(
            "PATCH",
            &format!("/pages/{open}"),
            &f.member,
            Some(json!({"title": "Mine"})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    f.c.ok(
        "PATCH",
        &format!("/pages/{open}"),
        &f.owner,
        Some(json!({"title": "Still open"})),
    )
    .await;

    // Only members of the project can be listed.
    let (_, stranger) = f.c.api("GET", "/me", &f.stranger, None).await;
    let (st, _) =
        f.c.api(
            "PUT",
            &format!("/pages/{open}/restrictions"),
            &f.owner,
            Some(json!({"view": [stranger["id"]], "edit": []})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn people_react_to_pages_and_star_them(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "DOCS", "public").await);
    let page = f.page(&f.member, &s, "Handbook", None, "read me").await;
    let react = |who: &str, emoji: &str, on: bool| {
        let c = &f.c;
        let path = format!("/pages/{page}/reactions");
        let who = who.to_owned();
        let body = json!({"emoji": emoji, "on": on});
        async move { c.api("PUT", &path, &who, Some(body)).await }
    };
    // A reader may react; a stranger may not; only the offered emojis.
    let (st, list) = react(&f.viewer, "👍", true).await;
    assert_eq!(st, StatusCode::OK, "{list}");
    assert_eq!(react(&f.member, "👍", true).await.0, StatusCode::OK);
    let (_, list) = react(&f.member, "🎉", true).await;
    let thumbs = list
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["emoji"] == "👍")
        .unwrap();
    assert_eq!(thumbs["count"], 2);
    assert_eq!(thumbs["mine"], true);
    assert_eq!(thumbs["names"].as_array().unwrap().len(), 2);
    assert_eq!(
        react(&f.stranger, "👍", true).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        react(&f.member, "💩", true).await.0,
        StatusCode::BAD_REQUEST
    );
    // Reacting twice counts once; taking it back removes it.
    let (_, list) = react(&f.member, "👍", true).await;
    assert_eq!(list[0]["count"], 2);
    let (_, list) = react(&f.viewer, "👍", false).await;
    let mine = list
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["emoji"] == "👍")
        .unwrap();
    assert_eq!(
        (mine["count"].clone(), mine["mine"].clone()),
        (json!(1), json!(false))
    );

    // Stars are one's own, and only pages one may still open are listed.
    let star = |who: &str, on: bool| {
        let c = &f.c;
        let path = format!("/pages/{page}/star");
        let who = who.to_owned();
        async move {
            c.api("PUT", &path, &who, Some(json!({"starred": on})))
                .await
        }
    };
    assert_eq!(star(&f.viewer, true).await.0, StatusCode::OK);
    let starred = |who: &str| {
        let c = &f.c;
        let path = format!("/workspaces/{}/wiki/starred", f.ws);
        let who = who.to_owned();
        async move { c.ok("GET", &path, &who, None).await }
    };
    assert_eq!(starred(&f.viewer).await[0]["title"], "Handbook");
    assert_eq!(starred(&f.viewer).await[0]["space_key"], "DOCS");
    assert!(starred(&f.member).await.as_array().unwrap().is_empty());
    assert_eq!(star(&f.viewer, false).await.0, StatusCode::OK);
    assert!(starred(&f.viewer).await.as_array().unwrap().is_empty());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn people_on_a_page_see_each_other_reading_or_editing(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "DOCS", "public").await);
    let page = f.page(&f.member, &s, "Handbook", None, "read me").await;
    let path = format!("/pages/{page}/viewing");
    // Alone, nobody else is listed.
    let (st, list) =
        f.c.api("PUT", &path, &f.member, Some(json!({"editing": true})))
            .await;
    assert_eq!(st, StatusCode::OK, "{list}");
    assert!(list.as_array().unwrap().is_empty());
    // A reader sees the editor, and the editor sees the reader.
    let (_, list) =
        f.c.api("PUT", &path, &f.viewer, Some(json!({"editing": true})))
            .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["editing"], true);
    let (_, list) =
        f.c.api("PUT", &path, &f.member, Some(json!({"editing": true})))
            .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    // The viewer has no edit access, so they only count as reading.
    assert_eq!(list[0]["editing"], false);
    // A stranger cannot see a page they may not open; leaving removes the caller.
    assert_eq!(
        f.c.api("PUT", &path, &f.stranger, Some(json!({"editing": false})))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    f.c.api("DELETE", &path, &f.viewer, None).await;
    let (_, list) =
        f.c.api("PUT", &path, &f.member, Some(json!({"editing": false})))
            .await;
    assert!(list.as_array().unwrap().is_empty());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn search_finds_words_in_pages_the_caller_may_see(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "DOCS", "public").await);
    f.page(
        &f.member,
        &s,
        "Onboarding",
        None,
        "Request a laptop from the service desk",
    )
    .await;
    let secret = f
        .page(
            &f.member,
            &s,
            "Budget",
            None,
            "The laptop budget is confidential",
        )
        .await;
    let hr = id(&f.space(&f.owner, "HR", "private").await);
    f.page(&f.owner, &hr, "Laptops for HR", None, "laptop policy")
        .await;
    let (_, me) = f.c.api("GET", "/me", &f.member, None).await;
    f.c.ok(
        "PUT",
        &format!("/pages/{secret}/restrictions"),
        &f.member,
        Some(json!({"view": [me["id"]], "edit": []})),
    )
    .await;

    let search = |who: &str, q: &str| {
        let path = format!("/workspaces/{}/wiki/search?q={q}", f.ws);
        let who = who.to_owned();
        let c = &f.c;
        async move {
            let hits = c.ok("GET", &path, &who, None).await;
            let mut titles: Vec<String> = hits
                .as_array()
                .unwrap()
                .iter()
                .map(|h| h["title"].as_str().unwrap().to_owned())
                .collect();
            titles.sort();
            (titles, hits)
        }
    };
    let (titles, hits) = search(&f.viewer, "laptop").await;
    assert_eq!(titles, ["Onboarding"]);
    assert!(
        hits[0]["excerpt"].as_str().unwrap().contains("laptop"),
        "{hits}"
    );
    assert_eq!(
        search(&f.member, "laptop").await.0,
        ["Budget", "Onboarding"]
    );
    assert_eq!(
        search(&f.owner, "laptop").await.0,
        ["Budget", "Laptops for HR", "Onboarding"]
    );
    assert_eq!(search(&f.owner, "service%20desk").await.0, ["Onboarding"]);
    assert!(search(&f.owner, "nothing-like-this").await.0.is_empty());
    let (st, _) =
        f.c.api(
            "GET",
            &format!("/workspaces/{}/wiki/search?q=", f.ws),
            &f.owner,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
/// A folder holds pages in the tree, is found by its title only, and pages can have columns.
async fn folders_hold_pages_and_are_found_by_title_and_columns_are_saved(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "DOCS", "public").await);
    let folder = id(&f
        .c
        .ok(
            "POST",
            &format!("/wiki/spaces/{s}/pages"),
            &f.member,
            Some(json!({"title": "Runbooks", "kind": "folder"})),
        )
        .await);
    f.page(&f.member, &s, "Restore", Some(&folder), "run the restore")
        .await;
    assert_eq!(f.children(&f.member, &s, Some(&folder)).await, ["Restore"]);
    let tree =
        f.c.ok("GET", &format!("/wiki/spaces/{s}/pages"), &f.member, None)
            .await;
    let entry = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["title"] == "Runbooks")
        .unwrap();
    assert_eq!(entry["kind"], "folder");
    assert_eq!(entry["has_children"], true);

    let get = |q: &str| {
        let path = format!("/workspaces/{}/wiki/search?{q}", f.ws);
        let c = &f.c;
        let who = f.member.clone();
        async move {
            let hits = c.ok("GET", &path, &who, None).await;
            hits.as_array()
                .unwrap()
                .iter()
                .map(|h| h["title"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        }
    };
    // Words never find a folder; its title does.
    assert_eq!(get("q=runbooks").await, Vec::<String>::new());
    assert_eq!(get("title=runb").await, ["Runbooks"]);
    assert_eq!(get(&format!("title=rest&space_id={s}")).await.len(), 1);
    let (_, me) = f.c.api("GET", "/me", &f.member, None).await;
    assert_eq!(
        get(&format!(
            "title=restore&contributor={}",
            me["id"].as_str().unwrap()
        ))
        .await,
        ["Restore"]
    );
    assert!(
        get(&format!("title=restore&contributor={}", Uuid::new_v4()))
            .await
            .is_empty()
    );
    let (st, _) =
        f.c.api(
            "POST",
            &format!("/wiki/spaces/{s}/pages"),
            &f.member,
            Some(json!({"title": "x", "kind": "drawer"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Columns are saved and the page's properties are found in them.
    let cell = |ty: &str, t: &str| json!({"type": ty, "children": [{"type": "p", "children": [{"text": t}]}]});
    let body = json!([{"type": "column_group", "id": "g", "children": [
        {"type": "column", "id": "a", "width": "50%", "children": [{"type": "toc", "children": [{"text": ""}]}]},
        {"type": "column", "id": "b", "width": "50%", "children": [{"type": "table", "children": [
            {"type": "tr", "children": [cell("th", "Owner"), cell("td", "Ada")]}]}]},
    ]}]);
    let (st, out) =
        f.c.api(
            "POST",
            &format!("/wiki/spaces/{s}/pages"),
            &f.member,
            Some(json!({"title": "Columns", "body": body})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{out}");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn deleted_pages_go_to_the_trash_with_their_subtree_and_come_back(db: PgPool) {
    let f = fixture(db).await;
    let space = f.space(&f.member, "DOCS", "public").await;
    let s = id(&space);
    let a = f.page(&f.member, &s, "A", None, "").await;
    let a1 = f.page(&f.member, &s, "A1", Some(&a), "").await;
    let home = space["homepage_id"].as_str().unwrap();
    let (st, _) =
        f.c.api("DELETE", &format!("/pages/{home}"), &f.owner, None)
            .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "the home page stays");

    f.c.ok("DELETE", &format!("/pages/{a}"), &f.member, None)
        .await;
    assert_eq!(
        f.c.api("GET", &format!("/pages/{a1}"), &f.owner, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let trash =
        f.c.ok("GET", &format!("/wiki/spaces/{s}/trash"), &f.owner, None)
            .await;
    let titles: Vec<&str> = trash
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["A"], "only the top of a deleted subtree is listed");
    assert_eq!(
        f.c.api("GET", &format!("/wiki/spaces/{s}/trash"), &f.member, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );

    f.c.ok("POST", &format!("/pages/{a}/restore"), &f.owner, None)
        .await;
    f.c.ok("GET", &format!("/pages/{a1}"), &f.viewer, None)
        .await;
    assert_eq!(f.children(&f.viewer, &s, Some(&a)).await, ["A1"]);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn pages_are_edited_live_and_outside_saves_restart_the_session(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "DOCS", "public").await);
    let p = f.page(&f.member, &s, "Live", None, "").await;
    let page: Uuid = p.parse().unwrap();
    let sync = format!("/pages/{p}/collab/sync");

    let seed = {
        let d = Doc::new();
        d.get_or_insert_text("t")
            .insert(&mut d.transact_mut(), 0, "hello");
        let txn = d.transact();
        txn.encode_state_as_update_v1(&StateVector::default())
    };
    let seed = STANDARD.encode(seed);
    assert_eq!(
        f.c.api("POST", &sync, &f.viewer, Some(json!({"seed": seed})))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let out =
        f.c.ok("POST", &sync, &f.member, Some(json!({"seed": seed})))
            .await;
    assert_eq!(out["empty"], false);
    assert_eq!(
        f.c.ok("POST", &sync, &f.viewer, Some(json!({}))).await["empty"],
        false
    );
    assert_eq!(
        f.c.api("POST", &sync, &f.stranger, Some(json!({}))).await.0,
        StatusCode::NOT_FOUND
    );

    // Presence goes to the page's room with the server's name for the caller.
    let mut events = f.c.state.hub.subscribe(page_room(page));
    f.c.ok(
        "POST",
        &format!("/pages/{p}/collab/presence"),
        &f.member,
        Some(json!({"client": 3, "hello": true})),
    )
    .await;
    let ev: Value = serde_json::from_str(&events.recv().await.unwrap()).unwrap();
    assert_eq!(
        (ev["t"].clone(), ev["user"]["name"].clone()),
        (json!("presence"), json!("T U"))
    );

    // The editor's own save keeps the session; any other write ends it for everyone.
    f.c.ok(
        "PATCH",
        &format!("/pages/{p}"),
        &f.member,
        Some(json!({"body": doc("hello"), "keep_collab": true})),
    )
    .await;
    assert!(events.try_recv().is_err());
    f.c.ok(
        "PATCH",
        &format!("/pages/{p}"),
        &f.owner,
        Some(json!({"body": doc("rewritten")})),
    )
    .await;
    let ev: Value = serde_json::from_str(&events.recv().await.unwrap()).unwrap();
    assert_eq!(ev["t"], "reset");
    assert_eq!(
        f.c.ok("POST", &sync, &f.member, Some(json!({}))).await["empty"],
        true
    );

    // A view restriction cuts off a reader at once.
    let (_, me) = f.c.api("GET", "/me", &f.member, None).await;
    f.c.ok(
        "PUT",
        &format!("/pages/{p}/restrictions"),
        &f.member,
        Some(json!({"view": [me["id"]], "edit": []})),
    )
    .await;
    assert_eq!(
        f.c.api("POST", &sync, &f.viewer, Some(json!({}))).await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn pages_are_numbered_per_space_and_found_by_number(db: PgPool) {
    let f = fixture(db).await;
    let eng = f.space(&f.owner, "ENG", "public").await;
    let ops = f.space(&f.owner, "OPS", "private").await;
    let (eng, ops) = (id(&eng), id(&ops));
    // The home page of a new space is its page 1; the next pages count on, per space.
    let home =
        f.c.ok("GET", &format!("/wiki/spaces/{eng}"), &f.owner, None)
            .await;
    assert_eq!(home["homepage_number"], 1);
    let a = f.page(&f.owner, &eng, "A", None, "a").await;
    let b = f.page(&f.owner, &eng, "B", Some(&a), "b").await;
    let o = f.page(&f.owner, &ops, "O", None, "o").await;
    let num = |v: &Value| v["number"].as_i64().unwrap();
    assert_eq!(
        num(&f.c.ok("GET", &format!("/pages/{a}"), &f.owner, None).await),
        2
    );
    let pb = f.c.ok("GET", &format!("/pages/{b}"), &f.owner, None).await;
    assert_eq!(num(&pb), 3);
    assert_eq!(pb["ancestors"][0]["number"], 2);
    assert_eq!(
        num(&f.c.ok("GET", &format!("/pages/{o}"), &f.owner, None).await),
        2
    );

    // By number, with the rights of the page itself.
    let got =
        f.c.ok(
            "GET",
            &format!("/wiki/spaces/{eng}/pages/by-number/3"),
            &f.member,
            None,
        )
        .await;
    assert_eq!(id(&got), b);
    let (st, _) =
        f.c.api(
            "GET",
            &format!("/wiki/spaces/{eng}/pages/by-number/99"),
            &f.member,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) =
        f.c.api(
            "GET",
            &format!("/wiki/spaces/{ops}/pages/by-number/2"),
            &f.stranger,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // A deleted page keeps its number; the next one does not reuse it.
    f.c.ok("DELETE", &format!("/pages/{b}"), &f.owner, None)
        .await;
    let c = f.page(&f.owner, &eng, "C", None, "c").await;
    assert_eq!(
        num(&f.c.ok("GET", &format!("/pages/{c}"), &f.owner, None).await),
        4
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_guest_of_one_space_sees_that_space_and_nothing_else(db: PgPool) {
    let f = fixture(db).await;
    let docs = id(&f.space(&f.owner, "DOCS", "private").await);
    let other = id(&f.space(&f.owner, "ENG", "public").await);
    let inv =
        f.c.ok(
            "POST",
            &format!("/wiki/spaces/{docs}/invites"),
            &f.owner,
            Some(json!({"role": "member", "expires_in_hours": 24, "max_uses": 1})),
        )
        .await;
    // A member of the organisation without admin rights on the space cannot invite to it.
    let (st, _) =
        f.c.api(
            "POST",
            &format!("/wiki/spaces/{docs}/invites"),
            &f.viewer,
            Some(json!({"role": "viewer", "expires_in_hours": 24, "max_uses": 1})),
        )
        .await;
    assert!(
        st == StatusCode::FORBIDDEN || st == StatusCode::NOT_FOUND,
        "{st}"
    );

    let (guest, _, _) = f.c.register("guest@example.test").await;
    let accepted =
        f.c.ok(
            "POST",
            "/invites/accept",
            &guest,
            Some(json!({"token": inv["token"]})),
        )
        .await;
    assert_eq!(accepted["space_key"], "DOCS");
    assert_eq!(accepted["workspace_id"], f.ws.as_str());

    // The guest sees the space they were invited to and may write in it, but no other space and
    // no projects of the organisation.
    let spaces =
        f.c.ok(
            "GET",
            &format!("/workspaces/{}/wiki/spaces", f.ws),
            &guest,
            None,
        )
        .await;
    let keys: Vec<_> = spaces
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["DOCS"]);
    f.page(&guest, &docs, "Guest notes", None, "hello").await;
    let (st, _) =
        f.c.api("GET", &format!("/wiki/spaces/{other}"), &guest, None)
            .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let projects = f.c.ok("GET", "/projects", &guest, None).await;
    let org = projects
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == f.project.as_str())
        .unwrap();
    assert_eq!(org["restricted"], true);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_properties_report_lists_the_facts_of_labelled_pages(db: PgPool) {
    let f = fixture(db).await;
    let space = id(&f.space(&f.owner, "OPS", "public").await);
    let row = |k: &str, v: &str| {
        json!({"type": "tr", "children": [
            {"type": "th", "children": [{"type": "p", "children": [{"text": k}]}]},
            {"type": "td", "children": [{"type": "p", "children": [{"text": v}]}]}]})
    };
    let mut pages = Vec::new();
    for (title, owner, status) in [("Billing", "Ada", "Live"), ("Search", "Linus", "Planned")] {
        let body =
            json!([{"type": "table", "children": [row("Owner", owner), row("Status", status)]}]);
        let p = id(&f
            .c
            .ok(
                "POST",
                &format!("/wiki/spaces/{space}/pages"),
                &f.owner,
                Some(json!({"title": title, "body": body})),
            )
            .await);
        f.c.ok(
            "PUT",
            &format!("/pages/{p}/labels"),
            &f.owner,
            Some(json!({"labels": ["service"]})),
        )
        .await;
        pages.push(p);
    }
    // Not labelled: not in the report.
    f.page(&f.owner, &space, "Notes", None, "no facts").await;

    let r =
        f.c.ok(
            "GET",
            &format!("/wiki/spaces/{space}/properties?label=service"),
            &f.viewer,
            None,
        )
        .await;
    assert_eq!(r["columns"], json!(["Owner", "Status"]));
    let titles: Vec<_> = r["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Billing", "Search"]);
    assert_eq!(
        r["rows"][1]["properties"][1],
        json!({"key": "Status", "value": "Planned"})
    );

    // A page restricted to its author drops out of everyone else's report.
    let me = f.c.ok("GET", "/me", &f.owner, None).await;
    f.c.ok(
        "PUT",
        &format!("/pages/{}/restrictions", pages[1]),
        &f.owner,
        Some(json!({"view": [me["id"]], "edit": []})),
    )
    .await;
    let r =
        f.c.ok(
            "GET",
            &format!("/wiki/spaces/{space}/properties?label=service"),
            &f.viewer,
            None,
        )
        .await;
    assert_eq!(r["rows"].as_array().unwrap().len(), 1);

    // A report element is a valid part of a page.
    let report =
        json!([{"type": "properties_report", "label": "service", "children": [{"text": ""}]}]);
    f.c.ok(
        "POST",
        &format!("/wiki/spaces/{space}/pages"),
        &f.owner,
        Some(json!({"title": "Service overview", "body": report})),
    )
    .await;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_project_links_wiki_spaces_and_pages_as_its_docs(db: PgPool) {
    let f = fixture(db).await;
    let public = f.space(&f.owner, "PUB", "public").await;
    let private = f.space(&f.owner, "SEC", "private").await;
    let (public_id, private_id) = (id(&public), id(&private));
    let page = f
        .page(&f.owner, &public_id, "Runbook", None, "How to deploy")
        .await;
    let path = format!("/workspaces/{}/docs", f.ws);
    // Viewers only read; strangers cannot even see the project.
    assert_eq!(
        f.c.api(
            "POST",
            &path,
            &f.viewer,
            Some(json!({"space_id": public_id}))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    // A space of another project (or an unknown id) cannot be linked; a page must be in its space.
    assert_eq!(
        f.c.api(
            "POST",
            &path,
            &f.member,
            Some(json!({"space_id": Uuid::new_v4()}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        f.c.api(
            "POST",
            &path,
            &f.owner,
            Some(json!({"space_id": private_id, "page_id": page}))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // A member cannot link what they cannot read.
    assert_eq!(
        f.c.api(
            "POST",
            &path,
            &f.member,
            Some(json!({"space_id": private_id}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let space_link =
        f.c.ok(
            "POST",
            &path,
            &f.member,
            Some(json!({"space_id": public_id})),
        )
        .await;
    assert_eq!(space_link["space_key"], "PUB");
    assert!(space_link["page_id"].is_null());
    assert!(space_link["page_number"].is_i64(), "the home page's number");
    let page_link =
        f.c.ok(
            "POST",
            &path,
            &f.member,
            Some(json!({"space_id": public_id, "page_id": page})),
        )
        .await;
    assert_eq!(page_link["page_title"], "Runbook");
    // The same link twice is a conflict.
    assert_eq!(
        f.c.api(
            "POST",
            &path,
            &f.member,
            Some(json!({"space_id": public_id}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    // The owner links the private space too; viewers and members see only what they may open.
    f.c.ok(
        "POST",
        &path,
        &f.owner,
        Some(json!({"space_id": private_id})),
    )
    .await;
    assert_eq!(
        f.c.ok("GET", &path, &f.owner, None)
            .await
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        f.c.ok("GET", &path, &f.viewer, None)
            .await
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // Removing a link leaves the wiki alone.
    f.c.ok(
        "DELETE",
        &format!("/docs/{}", id(&page_link)),
        &f.member,
        None,
    )
    .await;
    assert_eq!(
        f.c.ok("GET", &path, &f.viewer, None)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    f.c.ok(
        "GET",
        &format!("/wiki/spaces/{public_id}/pages"),
        &f.viewer,
        None,
    )
    .await;
    let _ = &f.stranger;
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_folder_shows_who_is_on_its_pages_and_below(db: PgPool) {
    let f = fixture(db).await;
    let space = id(&f.space(&f.owner, "FLD", "public").await);
    let folder = id(&f
        .c
        .ok(
            "POST",
            &format!("/wiki/spaces/{space}/pages"),
            &f.owner,
            Some(json!({"title": "Team", "kind": "folder"})),
        )
        .await);
    let sub = id(&f
        .c
        .ok(
            "POST",
            &format!("/wiki/spaces/{space}/pages"),
            &f.owner,
            Some(json!({"title": "Deep", "kind": "folder", "parent_id": folder})),
        )
        .await);
    let a = f.page(&f.owner, &space, "A", Some(&folder), "a").await;
    let b = f.page(&f.owner, &space, "B", Some(&sub), "b").await;
    // The member edits B (below the subfolder), the viewer reads A, the owner reads A too.
    f.c.ok(
        "PUT",
        &format!("/pages/{b}/viewing"),
        &f.member,
        Some(json!({"editing": true})),
    )
    .await;
    f.c.ok(
        "PUT",
        &format!("/pages/{a}/viewing"),
        &f.viewer,
        Some(json!({"editing": false})),
    )
    .await;
    f.c.ok(
        "PUT",
        &format!("/pages/{a}/viewing"),
        &f.owner,
        Some(json!({"editing": false})),
    )
    .await;
    let path = format!("/wiki/spaces/{space}/viewing?parent_id={folder}");
    let seen = f.c.ok("GET", &path, &f.owner, None).await;
    let seen = seen.as_array().unwrap();
    // The owner is not listed for themself; the member counts for the subfolder, as an editor.
    assert_eq!(seen.len(), 2, "{seen:?}");
    let on = |item: &str| seen.iter().find(|v| v["item_id"] == item).unwrap().clone();
    assert_eq!(on(&sub)["editing"], true);
    assert_eq!(on(&sub)["name"], "T U");
    assert_eq!(on(&a)["editing"], false);
    // From the top of the space, everybody below the folder counts for the folder.
    let top =
        f.c.ok(
            "GET",
            &format!("/wiki/spaces/{space}/viewing"),
            &f.viewer,
            None,
        )
        .await;
    assert!(top
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v["item_id"] == folder.as_str()));
    assert_eq!(
        top.as_array().unwrap().len(),
        2,
        "the owner and the member, not the viewer"
    );
    // Somebody who cannot see the space cannot ask.
    assert_eq!(
        f.c.api("GET", &path, &f.stranger, None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn drafts_stay_private_until_published_and_can_be_thrown_away(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "DRAFT", "public").await);
    let p = f.page(&f.member, &s, "Plan", None, "published").await;
    let path = format!("/pages/{p}");

    // Saving a draft changes nothing readers see, and starts no version.
    let saved =
        f.c.ok(
            "PUT",
            &format!("{path}/draft"),
            &f.member,
            Some(json!({"body": doc("work in progress")})),
        )
        .await;
    assert_eq!(saved["draft"]["body"], doc("work in progress"));
    let read = f.c.ok("GET", &path, &f.viewer, None).await;
    assert_eq!(read["body"], doc("published"));
    assert!(read["draft"].is_null());
    assert_eq!(read["version"], 1);
    // Editors get the draft back, with the published body beside it.
    let mine = f.c.ok("GET", &path, &f.owner, None).await;
    assert_eq!(mine["body"], doc("published"));
    assert_eq!(mine["draft"]["body"], doc("work in progress"));

    // A viewer may not write one; a draft equal to the page is none.
    let (status, _) =
        f.c.api(
            "PUT",
            &format!("{path}/draft"),
            &f.viewer,
            Some(json!({"body": doc("nope")})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let same =
        f.c.ok(
            "PUT",
            &format!("{path}/draft"),
            &f.member,
            Some(json!({"body": doc("published")})),
        )
        .await;
    assert!(same["draft"].is_null());

    // Publishing makes the draft the page: a new version.
    f.c.ok(
        "PUT",
        &format!("{path}/draft"),
        &f.member,
        Some(json!({"body": doc("second")})),
    )
    .await;
    let out =
        f.c.ok(
            "POST",
            &format!("{path}/publish"),
            &f.member,
            Some(json!({"message": "Second draft"})),
        )
        .await;
    assert_eq!(out["body"], doc("second"));
    assert_eq!(out["version"], 2);
    assert!(out["draft"].is_null());

    // Throwing a draft away leaves the page as it was.
    f.c.ok(
        "PUT",
        &format!("{path}/draft"),
        &f.member,
        Some(json!({"body": doc("regret")})),
    )
    .await;
    let out =
        f.c.ok("DELETE", &format!("{path}/draft"), &f.member, None)
            .await;
    assert_eq!(out["body"], doc("second"));
    assert!(out["draft"].is_null());
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_shared_page_is_read_with_its_link_until_sharing_ends(db: PgPool) {
    let f = fixture(db).await;
    let s = id(&f.space(&f.member, "SHARE", "public").await);
    let p = f
        .page(&f.member, &s, "Handbook", None, "for everybody")
        .await;
    let share = format!("/pages/{p}/share");

    // Not shared yet; only editors may ask or change it.
    assert!(f.c.ok("GET", &share, &f.member, None).await["token"].is_null());
    assert_eq!(
        f.c.api("PUT", &share, &f.viewer, None).await.0,
        StatusCode::FORBIDDEN
    );

    // The link works without a login, and a second call keeps it.
    let on = f.c.ok("PUT", &share, &f.member, None).await;
    let token = on["token"].as_str().unwrap().to_string();
    assert_eq!(
        f.c.ok("PUT", &share, &f.member, None).await["token"],
        token.as_str()
    );
    let (status, page, _) =
        f.c.call("GET", &format!("/shared/{token}"), None, None, None)
            .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["title"], "Handbook");
    assert_eq!(page["body"], doc("for everybody"));

    // A wrong token finds nothing.
    let (status, _, _) =
        f.c.call("GET", "/shared/not-a-token", None, None, None)
            .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Ending sharing ends the link for good.
    f.c.ok("DELETE", &share, &f.member, None).await;
    let (status, _, _) =
        f.c.call("GET", &format!("/shared/{token}"), None, None, None)
            .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
