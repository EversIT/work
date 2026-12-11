//! Assets end to end: schemas, types and attributes, objects and references, AQL, access, and
//! issues that hold objects. They need a Postgres (`DATABASE_URL`).

use axum::http::StatusCode;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::tests::harness::Client;

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_owned()
}

struct World {
    owner: String,
    owner_id: String,
    project: String,
    schema: String,
    hardware: String,
    server: String,
    service: String,
    /// Attribute ids.
    os: String,
    status: String,
    cpus: String,
    owner_attr: String,
    runs_on: String,
}

fn attr(list: &Value, name: &str) -> String {
    id(list
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("no attribute {name}: {list}")))
}

async fn world(c: &Client) -> World {
    let (owner, _, owner_id) = c.register("owner@example.test").await;
    let project = c.first_project(&owner).await;
    let schema = id(&c
        .ok(
            "POST",
            &format!("/projects/{project}/assets/schemas"),
            &owner,
            Some(json!({"key": "IT", "name": "IT assets"})),
        )
        .await);
    let ty = async |name: &str, parent: Option<&str>| -> String {
        let types = c
            .ok(
                "POST",
                &format!("/assets/schemas/{schema}/types"),
                &owner,
                Some(json!({"name": name, "parent_id": parent})),
            )
            .await;
        id(types
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap())
    };
    let hardware = ty("Hardware", None).await;
    let server = ty("Server", Some(&hardware)).await;
    let service = ty("Service", None).await;
    let add = async |ty: &str, body: Value| -> Value {
        c.ok(
            "POST",
            &format!("/assets/types/{ty}/attributes"),
            &owner,
            Some(body),
        )
        .await
    };
    add(
        &hardware,
        json!({"name": "Status", "type": "status", "options": ["Active", "Retired"]}),
    )
    .await;
    add(&hardware, json!({"name": "Owner", "type": "user"})).await;
    add(&server, json!({"name": "Operating system", "type": "select", "options": ["Linux", "Windows"], "required": true})).await;
    let server_attrs = add(&server, json!({"name": "CPUs", "type": "number"})).await;
    let service_attrs = add(&service, json!({"name": "Runs on", "type": "reference", "reference_type_id": hardware, "multiple": true})).await;
    // Inherited first, then the type's own.
    let names: Vec<&str> = server_attrs
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Status", "Owner", "Operating system", "CPUs"]);
    World {
        os: attr(&server_attrs, "Operating system"),
        status: attr(&server_attrs, "Status"),
        cpus: attr(&server_attrs, "CPUs"),
        owner_attr: attr(&server_attrs, "Owner"),
        runs_on: attr(&service_attrs, "Runs on"),
        owner,
        owner_id,
        project,
        schema,
        hardware,
        server,
        service,
    }
}

async fn object(c: &Client, w: &World, ty: &str, name: &str, data: Value) -> Value {
    c.ok(
        "POST",
        &format!("/assets/types/{ty}/objects"),
        &w.owner,
        Some(json!({"name": name, "data": data})),
    )
    .await
}

async fn names(c: &Client, w: &World, token: &str, q: &str) -> Vec<String> {
    let r = c
        .ok(
            "POST",
            &format!("/projects/{}/assets/objects/query", w.project),
            token,
            Some(json!({"query": q, "limit": 200})),
        )
        .await;
    r["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn objects_references_history_and_aql(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    // A required attribute, a wrong option, an unknown attribute.
    for (data, needle) in [
        (json!({}), "Operating system is required"),
        (json!({w.os.clone(): "BeOS"}), "not one of the options"),
        (json!({"nope": 1}), "unknown attribute"),
        (
            json!({w.os.clone(): "Linux", w.cpus.clone(): "many"}),
            "expected a number",
        ),
    ] {
        let (st, body) = c
            .api(
                "POST",
                &format!("/assets/types/{}/objects", w.server),
                &w.owner,
                Some(json!({"name": "x", "data": data})),
            )
            .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
        assert!(body.to_string().contains(needle), "{body}");
    }
    let web = object(&c, &w, &w.server, "web-01", json!({w.os.clone(): "Linux", w.cpus.clone(): 8, w.status.clone(): "Active", w.owner_attr.clone(): w.owner_id})).await;
    let db1 = object(
        &c,
        &w,
        &w.server,
        "db-01",
        json!({w.os.clone(): "Linux", w.cpus.clone(): 32, w.status.clone(): "Retired"}),
    )
    .await;
    let win = object(
        &c,
        &w,
        &w.server,
        "build-win",
        json!({w.os.clone(): "Windows", w.cpus.clone(): 4, w.status.clone(): "Active"}),
    )
    .await;
    let laptop = object(
        &c,
        &w,
        &w.hardware,
        "Laptop Ada",
        json!({w.status.clone(): "Active"}),
    )
    .await;
    assert_eq!(web["key"], "IT-1");
    assert_eq!(laptop["key"], "IT-4");
    // A reference must point at hardware.
    let (st, _) = c
        .api(
            "POST",
            &format!("/assets/types/{}/objects", w.service),
            &w.owner,
            Some(json!({"name": "bad", "data": {w.runs_on.clone(): [id(&web)]}})),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "servers are hardware");
    let shop = object(
        &c,
        &w,
        &w.service,
        "Shop",
        json!({w.runs_on.clone(): [id(&web), id(&db1)]}),
    )
    .await;

    let detail = c
        .ok(
            "GET",
            &format!("/assets/objects/{}", id(&web)),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(detail["object_type"], "Server");
    let inbound: Vec<&str> = detail["inbound"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(inbound, ["bad", "Shop"]);
    let by_key = c
        .ok(
            "GET",
            &format!("/projects/{}/assets/objects/by-key/it-5", w.project),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(by_key["object"]["name"], "bad");
    let shop_detail = c
        .ok(
            "GET",
            &format!("/assets/objects/{}", id(&shop)),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(shop_detail["outbound"].as_array().unwrap().len(), 2);

    let cases: Vec<(&str, Vec<&str>)> = vec![
        (
            "objectType = Server ORDER BY name",
            vec!["build-win", "db-01", "web-01"],
        ),
        (
            "objectType in objectTypeAndChildren(Hardware) ORDER BY name",
            vec!["build-win", "db-01", "Laptop Ada", "web-01"],
        ),
        (
            "\"Operating system\" = linux ORDER BY CPUs DESC",
            vec!["db-01", "web-01"],
        ),
        ("CPUs >= 8 AND Status = Active", vec!["web-01"]),
        (
            "Status != Retired ORDER BY key",
            vec!["web-01", "build-win", "Laptop Ada"],
        ),
        ("Owner = currentUser()", vec!["web-01"]),
        (
            "Owner is empty AND objectType = Server ORDER BY name",
            vec!["build-win", "db-01"],
        ),
        ("\"Runs on\" = IT-2", vec!["Shop"]),
        (
            "\"Runs on\" = \"web-01\" ORDER BY name",
            vec!["bad", "Shop"],
        ),
        ("\"Runs on\" ~ db", vec!["Shop"]),
        ("name ~ \"web*\"", vec!["web-01"]),
        ("text ~ windows", vec!["build-win"]),
        (
            "key in (IT-1, IT-3) ORDER BY name",
            vec!["build-win", "web-01"],
        ),
        (
            "objectSchema = IT AND created >= -1h AND objectType = Service ORDER BY name",
            vec!["bad", "Shop"],
        ),
        (
            "NOT objectType in objectTypeAndChildren(Hardware) ORDER BY name",
            vec!["bad", "Shop"],
        ),
    ];
    for (q, want) in cases {
        assert_eq!(names(&c, &w, &w.owner, q).await, want, "{q}");
    }
    for (q, needle) in [
        ("color = red", "no field or attribute `color`"),
        ("objectType = Router", "no object type `Router`"),
        ("Status = Broken", "not an option"),
        ("status was Active", "WAS and CHANGED are for issues"),
        ("\"Runs on\" > 1", "cannot be used with a reference"),
    ] {
        let r = c
            .ok(
                "POST",
                &format!("/projects/{}/assets/query/validate", w.project),
                &w.owner,
                Some(json!({"query": q})),
            )
            .await;
        assert_eq!(r["valid"], false, "{q}");
        assert!(
            r["errors"][0]["message"].as_str().unwrap().contains(needle),
            "{q}: {r}"
        );
    }

    // History: the creation and each changed attribute.
    c.ok(
        "PATCH",
        &format!("/assets/objects/{}", id(&web)),
        &w.owner,
        Some(json!({"name": "web-01a", "data": {w.cpus.clone(): 16, w.owner_attr.clone(): null}})),
    )
    .await;
    let hist = c
        .ok(
            "GET",
            &format!("/assets/objects/{}/history", id(&web)),
            &w.owner,
            None,
        )
        .await;
    let fields: Vec<&str> = hist
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["field"].as_str().unwrap())
        .collect();
    assert!(
        fields.contains(&"created")
            && fields.contains(&"name")
            && fields.contains(&"CPUs")
            && fields.contains(&"Owner"),
        "{hist}"
    );
    assert_eq!(
        names(&c, &w, &w.owner, "Owner = currentUser()").await,
        Vec::<String>::new()
    );

    // Deleting a referenced object takes it out of the references.
    c.ok(
        "DELETE",
        &format!("/assets/objects/{}", id(&db1)),
        &w.owner,
        None,
    )
    .await;
    let shop_detail = c
        .ok(
            "GET",
            &format!("/assets/objects/{}", id(&shop)),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(shop_detail["object"]["data"][&w.runs_on], json!([id(&web)]));
    // Deleting an attribute takes its values.
    c.ok(
        "DELETE",
        &format!("/assets/attributes/{}", w.cpus),
        &w.owner,
        None,
    )
    .await;
    let after = c
        .ok(
            "GET",
            &format!("/assets/objects/{}", id(&win)),
            &w.owner,
            None,
        )
        .await;
    assert!(after["object"]["data"].get(&w.cpus).is_none());
    let _ = (laptop, w.schema);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn schema_access(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    object(&c, &w, &w.server, "web-01", json!({w.os.clone(): "Linux"})).await;
    let (member, member_id) = c
        .join(&w.owner, &w.project, "m@example.test", "member")
        .await;
    let (viewer, _) = c
        .join(&w.owner, &w.project, "v@example.test", "viewer")
        .await;
    let (stranger, _, _) = c.register("s@example.test").await;
    // Public: members edit, viewers read.
    assert_eq!(names(&c, &w, &viewer, "").await, ["web-01"]);
    let (st, _) = c
        .api(
            "POST",
            &format!("/assets/types/{}/objects", w.server),
            &viewer,
            Some(json!({"name": "x", "data": {w.os.clone(): "Linux"}})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    c.ok(
        "POST",
        &format!("/assets/types/{}/objects", w.server),
        &member,
        Some(json!({"name": "by member", "data": {w.os.clone(): "Linux"}})),
    )
    .await;
    let (st, _) = c
        .api(
            "POST",
            &format!("/assets/schemas/{}/types", w.schema),
            &member,
            Some(json!({"name": "Printer"})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "only schema admins change types");
    let (st, _) = c
        .api(
            "GET",
            &format!("/assets/schemas/{}", w.schema),
            &stranger,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // Private: gone for everyone without a grant, including from AQL and its errors.
    c.ok(
        "PATCH",
        &format!("/assets/schemas/{}", w.schema),
        &w.owner,
        Some(json!({"access_type": "private"})),
    )
    .await;
    assert_eq!(names(&c, &w, &member, "").await, Vec::<String>::new());
    let list = c
        .ok(
            "GET",
            &format!("/projects/{}/assets/schemas", w.project),
            &member,
            None,
        )
        .await;
    assert_eq!(list.as_array().unwrap().len(), 0);
    let r = c
        .ok(
            "POST",
            &format!("/projects/{}/assets/query/validate", w.project),
            &member,
            Some(json!({"query": "objectType = Server"})),
        )
        .await;
    assert_eq!(r["valid"], false);
    // A grant brings it back, with its role.
    c.ok(
        "PUT",
        &format!("/assets/schemas/{}/grants/{member_id}", w.schema),
        &w.owner,
        Some(json!({"role": "viewer"})),
    )
    .await;
    let sc = c
        .ok(
            "GET",
            &format!("/assets/schemas/{}", w.schema),
            &member,
            None,
        )
        .await;
    assert_eq!(sc["role"], "viewer");
    assert_eq!(
        names(&c, &w, &member, "ORDER BY name").await,
        ["by member", "web-01"]
    );
    let (st, _) = c
        .api(
            "POST",
            &format!("/assets/types/{}/objects", w.server),
            &member,
            Some(json!({"name": "y", "data": {w.os.clone(): "Linux"}})),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    // Keys are unique per project.
    let (st, _) = c
        .api(
            "POST",
            &format!("/projects/{}/assets/schemas", w.project),
            &w.owner,
            Some(json!({"key": "IT", "name": "Again"})),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn issues_hold_objects(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    let web = object(
        &c,
        &w,
        &w.server,
        "web-01",
        json!({w.os.clone(): "Linux", w.status.clone(): "Active"}),
    )
    .await;
    let db1 = object(
        &c,
        &w,
        &w.server,
        "db-01",
        json!({w.os.clone(): "Linux", w.status.clone(): "Retired"}),
    )
    .await;
    let shop = object(&c, &w, &w.service, "Shop", json!({})).await;
    let ws = id(&c
        .ok(
            "POST",
            &format!("/projects/{}/workspaces", w.project),
            &w.owner,
            Some(json!({"name": "Ops"})),
        )
        .await);
    let space = id(&c
        .ok(
            "POST",
            &format!("/workspaces/{ws}/spaces"),
            &w.owner,
            Some(json!({"name": "Team"})),
        )
        .await);
    let list = id(&c
        .ok(
            "POST",
            &format!("/spaces/{space}/lists"),
            &w.owner,
            Some(json!({"name": "Board"})),
        )
        .await);
    let (st, _) = c
        .api(
            "POST",
            &format!("/workspaces/{ws}/fields"),
            &w.owner,
            Some(json!({"name": "Affected server", "type": "asset"})),
        )
        .await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "an asset field names its object type"
    );
    c.ok(
        "POST",
        &format!("/workspaces/{ws}/fields"),
        &w.owner,
        Some(json!({"name": "Affected server", "slug": "affected_server", "type": "asset", "data_asset_type_id": w.hardware, "multiple": true})),
    )
    .await;
    let issue = |title: &str, value: Value| {
        let c = c.clone_client();
        let (list, owner, title) = (list.clone(), w.owner.clone(), title.to_owned());
        async move {
            c.api(
                "POST",
                &format!("/lists/{list}/cards"),
                &owner,
                Some(json!({"data": {"title": title, "affected_server": value}})),
            )
            .await
        }
    };
    let (st, body) = issue("Wrong type", json!([id(&shop)])).await;
    assert_eq!(
        st,
        StatusCode::BAD_REQUEST,
        "a service is no hardware: {body}"
    );
    let (st, _) = issue("Web down", json!([id(&web)])).await;
    assert_eq!(st, StatusCode::OK);
    issue("DB slow", json!([id(&db1)])).await;
    issue("Nothing", json!(null)).await;

    let titles = async |q: &str| -> Vec<String> {
        let r = c
            .ok(
                "POST",
                &format!("/projects/{}/issues/query", w.project),
                &w.owner,
                Some(json!({"query": q, "limit": 100})),
            )
            .await;
        let mut t: Vec<String> = r["issues"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["data"]["title"].as_str().unwrap().to_owned())
            .collect();
        t.sort();
        t
    };
    assert_eq!(titles("\"Affected server\" = IT-1").await, ["Web down"]);
    assert_eq!(titles("affected_server = \"db-01\"").await, ["DB slow"]);
    assert_eq!(
        titles("\"Affected server\" in aql(\"Status = Active\")").await,
        ["Web down"]
    );
    assert_eq!(
        titles("\"Affected server\" in aql(\"objectType = Server\")").await,
        ["DB slow", "Web down"]
    );
    assert_eq!(titles("\"Affected server\" ~ web").await, ["Web down"]);
    assert_eq!(titles("\"Affected server\" is empty").await, ["Nothing"]);
    let (st, body) = c
        .api(
            "POST",
            &format!("/projects/{}/issues/query", w.project),
            &w.owner,
            Some(json!({"query": "affected_server in aql(\"Colour = red\")"})),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("in aql()"), "{body}");

    // The object knows the issue that holds it.
    let detail = c
        .ok(
            "GET",
            &format!("/assets/objects/{}", id(&web)),
            &w.owner,
            None,
        )
        .await;
    assert_eq!(detail["issues"][0]["title"], "Web down");
    assert_eq!(detail["issues"][0]["field_name"], "Affected server");
}

#[sqlx::test(migrations = "./migrations")]
#[ignore = "needs DATABASE_URL"]
async fn agents_search_and_read_assets(db: PgPool) {
    let c = Client::new(db);
    let w = world(&c).await;
    object(
        &c,
        &w,
        &w.server,
        "web-01",
        json!({w.os.clone(): "Linux", w.status.clone(): "Active"}),
    )
    .await;
    object(&c, &w, &w.server, "db-01", json!({w.os.clone(): "Windows"})).await;
    let ws = c
        .ok(
            "POST",
            &format!("/projects/{}/workspaces", w.project),
            &w.owner,
            Some(json!({"name": "Ops"})),
        )
        .await;
    let prefix = ws["key_prefix"].as_str().unwrap().to_owned();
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
    let call = async |name: &str, args: Value| -> (bool, String) {
        let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}});
        let r = c.ok("POST", "/mcp", &token, Some(msg)).await;
        (
            r["result"]["isError"].as_bool().unwrap(),
            r["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .to_owned(),
        )
    };
    let (err, text) = call(
        "search_assets",
        json!({"workspace": prefix, "query": "\"Operating system\" = Linux"}),
    )
    .await;
    assert!(!err, "{text}");
    let out: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(out["total"], 1);
    assert_eq!(out["objects"][0]["attributes"]["Status"], "Active");
    let (err, text) = call("get_asset", json!({"workspace": prefix, "key": "IT-2"})).await;
    assert!(!err, "{text}");
    let out: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(out["name"], "db-01");
    assert_eq!(out["type"], "Server");
    let (err, _) = call(
        "search_assets",
        json!({"workspace": prefix, "query": "objectType = Router"}),
    )
    .await;
    assert!(err);
}
