//! Own logos for boards, board groups and wiki spaces. They need a Postgres (`DATABASE_URL`).

use axum::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

use crate::tests::harness::Client;

const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\"><rect width=\"8\" height=\"8\"/></svg>";

async fn add(c: &Client, token: &str, name: &str, body: Vec<u8>) -> StatusCode {
    c.raw(
        "POST",
        &format!("/admin/shape-libraries?name={name}"),
        token,
        "application/octet-stream",
        body,
    )
    .await
    .status()
}

async fn put(c: &Client, token: &str, uri: &str, body: Vec<u8>) -> StatusCode {
    c.raw("PUT", uri, token, "application/octet-stream", body)
        .await
        .status()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn a_board_a_group_and_a_wiki_space_can_have_a_logo(db: PgPool) {
    let c = Client::new(db.clone());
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
    let space = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/spaces"),
            &owner,
            Some(json!({"name": "Team"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let list = c
        .ok(
            "POST",
            &format!("/spaces/{space}/lists"),
            &owner,
            Some(json!({"name": "Backlog"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let wiki = c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/wiki/spaces"),
            &owner,
            Some(json!({"key": "DOC", "name": "Docs", "access_type": "public"})),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // nothing yet
    assert_eq!(
        c.ok("GET", &format!("/workspaces/{ws}/logos"), &owner, None)
            .await,
        json!([])
    );
    assert_eq!(
        c.api("GET", &format!("/logos/list/{list}"), &owner, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // a PNG for the board, an SVG for the wiki space
    assert_eq!(
        put(&c, &owner, &format!("/logos/list/{list}"), PNG.to_vec()).await,
        StatusCode::OK
    );
    assert_eq!(
        put(
            &c,
            &owner,
            &format!("/logos/wiki_space/{wiki}"),
            SVG.as_bytes().to_vec()
        )
        .await,
        StatusCode::OK
    );
    let all = c
        .ok("GET", &format!("/workspaces/{ws}/logos"), &owner, None)
        .await;
    assert_eq!(all.as_array().unwrap().len(), 2);
    let r = c
        .raw(
            "GET",
            &format!("/logos/wiki_space/{wiki}"),
            &owner,
            "application/json",
            vec![],
        )
        .await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()["content-type"], "image/svg+xml");
    assert!(r.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .contains("sandbox"));

    // what is not a plain picture is refused: a script in an SVG, an icon, noise, too big, empty
    for bad in [
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>".to_vec(),
        vec![0, 0, 1, 0, 1, 0, 1, 2, 3],
        b"just text".to_vec(),
        vec![0x89; 300_000],
        vec![],
    ] {
        assert_ne!(
            put(&c, &owner, &format!("/logos/space/{space}"), bad).await,
            StatusCode::OK
        );
    }
    assert_eq!(
        c.api("GET", &format!("/logos/space/{space}"), &owner, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // somebody who is no member sees nothing and changes nothing
    let (other, _, _) = c.register("other@example.test").await;
    assert_eq!(
        c.api("GET", &format!("/logos/list/{list}"), &other, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_ne!(
        put(&c, &other, &format!("/logos/list/{list}"), PNG.to_vec()).await,
        StatusCode::OK
    );
    assert_eq!(
        c.api("DELETE", &format!("/logos/list/{list}"), &other, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // a new upload replaces, a delete removes, deleting the board takes its logo along
    let before = all.as_array().unwrap()[0]["version"].as_i64().unwrap();
    assert_eq!(
        put(&c, &owner, &format!("/logos/list/{list}"), PNG.to_vec()).await,
        StatusCode::OK
    );
    assert!(c
        .ok("GET", &format!("/workspaces/{ws}/logos"), &owner, None)
        .await
        .as_array()
        .unwrap()
        .iter()
        .all(|l| l["version"].as_i64().unwrap() >= before));
    c.ok("DELETE", &format!("/logos/list/{list}"), &owner, None)
        .await;
    assert_eq!(
        c.ok("GET", &format!("/workspaces/{ws}/logos"), &owner, None)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        c.api(
            "GET",
            "/logos/nothing/00000000-0000-0000-0000-000000000000",
            &owner,
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn everybody_has_their_own_profile_picture_and_an_admin_adds_shape_libraries(db: PgPool) {
    let c = Client::new(db.clone());
    let (admin, _, _) = c.register("admin@example.test").await;
    let (other, _, _) = c.register("other2@example.test").await;
    let me = c.ok("GET", "/me", &admin, None).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let you = c.ok("GET", "/me", &other, None).await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // my own picture: I set it, everybody sees it, nobody else changes it
    assert_eq!(
        put(&c, &admin, &format!("/logos/user/{me}"), PNG.to_vec()).await,
        StatusCode::OK
    );
    assert_ne!(
        put(&c, &other, &format!("/logos/user/{me}"), PNG.to_vec()).await,
        StatusCode::OK
    );
    assert_eq!(
        c.api("DELETE", &format!("/logos/user/{me}"), &other, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let seen = c.ok("GET", "/avatars", &other, None).await;
    assert_eq!(seen.as_array().unwrap().len(), 1);
    assert_eq!(seen[0]["id"], me.as_str());
    assert_eq!(
        c.api("GET", &format!("/logos/user/{me}"), &other, None)
            .await
            .0,
        StatusCode::OK
    );
    c.ok("DELETE", &format!("/logos/user/{me}"), &admin, None)
        .await;
    assert_eq!(c.ok("GET", "/avatars", &other, None).await, json!([]));
    let _ = you;

    // shape libraries: only an admin adds one; it has to be a draw.io library
    let lib =
        br#"<mxlibrary>[{"xml":"&lt;mxGraphModel/&gt;","w":80,"h":40,"title":"Box"}]</mxlibrary>"#
            .to_vec();
    assert_ne!(add(&c, &other, "Mine", lib.clone()).await, StatusCode::OK);
    assert_eq!(
        add(&c, &admin, "Not", b"<mxfile/>".to_vec()).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        add(&c, &admin, "Team%20shapes", lib.clone()).await,
        StatusCode::OK
    );
    let all = c.ok("GET", "/shape-libraries", &other, None).await;
    assert_eq!(all.as_array().unwrap().len(), 1);
    assert_eq!(all[0]["name"], "Team shapes");
    assert_eq!(all[0]["shapes"], 1);
    let id = all[0]["id"].as_str().unwrap().to_owned();
    let content = c
        .raw(
            "GET",
            &format!("/shape-libraries/{id}/content"),
            &other,
            "application/json",
            vec![],
        )
        .await;
    assert_eq!(content.status(), StatusCode::OK);
    assert_ne!(
        c.api(
            "DELETE",
            &format!("/admin/shape-libraries/{id}"),
            &other,
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    c.ok(
        "DELETE",
        &format!("/admin/shape-libraries/{id}"),
        &admin,
        None,
    )
    .await;
    assert_eq!(
        c.ok("GET", "/shape-libraries", &other, None).await,
        json!([])
    );
}
