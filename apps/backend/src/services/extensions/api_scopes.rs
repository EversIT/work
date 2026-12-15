//! Which of work's own API operations an app may call through the bridge's `api.request`, and with
//! which scopes. This table is the one source: it decides every call on the server, and it is written
//! into the API description as `x-work-scope` on each listed operation, so the two cannot differ.
//!
//! **Deny by default.** An operation that is not in this table cannot be reached by an app, whatever
//! its scopes. Never list: administration, sign-in and sessions, tokens, apps and repositories (an app
//! must not reach its own controls), backups, the AI endpoints, integrations, MCP, anything that
//! streams, and anything that manages who may see what (grants, invites, members). A call acts as the
//! signed-in person, so what they may not do stays refused inside the operation as well.

/// One operation: its method, its path as in the API description, and the scopes the app needs, all of
/// them. A change of data needs a `write:*` scope next to the `read:*` scope for what it returns.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub method: &'static str,
    pub path: &'static str,
    pub scopes: &'static [&'static str],
}

const fn e(method: &'static str, path: &'static str, scopes: &'static [&'static str]) -> Entry {
    Entry {
        method,
        path,
        scopes,
    }
}

pub const TABLE: &[Entry] = &[
    // projects and workspaces
    e("GET", "/projects", &["read:project"]),
    e("GET", "/projects/{id}", &["read:project"]),
    e(
        "GET",
        "/projects/{id}/members",
        &["read:project", "read:user"],
    ),
    e("GET", "/projects/{id}/workspaces", &["read:workspace"]),
    e("GET", "/workspaces/by-key/{key}", &["read:workspace"]),
    e("GET", "/workspaces/{id}", &["read:workspace"]),
    e("GET", "/workspaces/{id}/tree", &["read:workspace"]),
    e("GET", "/workspaces/{id}/card-types", &["read:workspace"]),
    e("GET", "/workspaces/{id}/fields", &["read:workspace"]),
    e("GET", "/lists/{id}", &["read:workspace"]),
    e(
        "GET",
        "/workspaces/{id}/lists/by-slug/{slug}",
        &["read:workspace"],
    ),
    // issues
    e("GET", "/issues/{key}", &["read:issue"]),
    e("GET", "/cards/{id}", &["read:issue"]),
    e("GET", "/cards/{id}/children", &["read:issue"]),
    e("GET", "/cards/{id}/links", &["read:issue"]),
    e("GET", "/cards/{id}/checklists", &["read:issue"]),
    e("GET", "/cards/{id}/attachments", &["read:issue"]),
    e(
        "GET",
        "/workspaces/{id}/cards/by-key/{key}",
        &["read:issue"],
    ),
    e("GET", "/workspaces/{id}/cards/search", &["read:issue"]),
    e("GET", "/workspaces/{id}/issues/mine", &["read:issue"]),
    e("POST", "/projects/{id}/issues/query", &["read:issue"]),
    e(
        "GET",
        "/projects/{id}/issues/query/catalog",
        &["read:issue"],
    ),
    e(
        "POST",
        "/projects/{id}/issues/query/validate",
        &["read:issue"],
    ),
    e("PATCH", "/cards/{id}", &["read:issue", "write:issue"]),
    e("POST", "/lists/{id}/cards", &["read:issue", "write:issue"]),
    e(
        "PUT",
        "/cards/{id}/lists/{list_id}",
        &["read:issue", "write:issue"],
    ),
    e("POST", "/cards/{id}/links", &["read:issue", "write:issue"]),
    // comments and activity of an issue
    e(
        "GET",
        "/cards/{id}/activities",
        &["read:issue", "read:comment"],
    ),
    e(
        "POST",
        "/cards/{id}/activities",
        &["read:issue", "read:comment", "write:comment"],
    ),
    e(
        "PATCH",
        "/activities/{id}",
        &["read:comment", "write:comment"],
    ),
    // wiki
    e("GET", "/workspaces/{id}/wiki/spaces", &["read:wiki"]),
    e("GET", "/workspaces/{id}/wiki/search", &["read:wiki"]),
    e("GET", "/wiki/spaces/{id}", &["read:wiki"]),
    e("GET", "/wiki/spaces/{id}/pages", &["read:wiki"]),
    e(
        "GET",
        "/wiki/spaces/{id}/pages/by-number/{number}",
        &["read:wiki"],
    ),
    e("GET", "/pages/{id}", &["read:wiki"]),
    e("GET", "/pages/{id}/comments", &["read:wiki"]),
    e(
        "POST",
        "/wiki/spaces/{id}/pages",
        &["read:wiki", "write:wiki"],
    ),
    e("PATCH", "/pages/{id}", &["read:wiki", "write:wiki"]),
    e("POST", "/pages/{id}/comments", &["read:wiki", "write:wiki"]),
    // assets
    e("GET", "/projects/{id}/assets/schemas", &["read:asset"]),
    e(
        "GET",
        "/projects/{id}/assets/schemas/by-key/{key}",
        &["read:asset"],
    ),
    e(
        "GET",
        "/projects/{id}/assets/objects/by-key/{key}",
        &["read:asset"],
    ),
    e(
        "POST",
        "/projects/{id}/assets/objects/query",
        &["read:asset"],
    ),
    e(
        "GET",
        "/projects/{id}/assets/query/catalog",
        &["read:asset"],
    ),
    e(
        "POST",
        "/projects/{id}/assets/query/validate",
        &["read:asset"],
    ),
    e("GET", "/assets/schemas/{id}", &["read:asset"]),
    e("GET", "/assets/schemas/{id}/types", &["read:asset"]),
    e("GET", "/assets/types/{id}/attributes", &["read:asset"]),
    e("GET", "/assets/objects/{id}", &["read:asset"]),
    e(
        "POST",
        "/assets/types/{id}/objects",
        &["read:asset", "write:asset"],
    ),
    e(
        "PATCH",
        "/assets/objects/{id}",
        &["read:asset", "write:asset"],
    ),
];

/// A segment a `{parameter}` may stand for: an id, a key or a slug, never a way out of the path.
fn plain_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 100
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn matches(template: &str, path: &str) -> bool {
    let mut t = template.split('/');
    let mut p = path.split('/');
    loop {
        match (t.next(), p.next()) {
            (None, None) => return true,
            (Some(t), Some(p)) if t.starts_with('{') => {
                if !plain_segment(p) {
                    return false;
                }
            }
            (Some(t), Some(p)) if t == p => {}
            _ => return false,
        }
    }
}

/// Why a call is refused before anything runs.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not a path an app may even name.
    BadPath,
    /// A well-formed call to something that is not on the list.
    NotOffered,
}

/// The entry for a call, if the app may make it at all. The path is checked as text first: no query,
/// no escapes, no empty or dotted segments, no scheme or host.
pub fn find(method: &str, path: &str) -> Result<&'static Entry, Refused> {
    let clean = path.starts_with('/')
        && !path.starts_with("//")
        && path.len() <= 2000
        && path.is_ascii()
        && !path
            .chars()
            .any(|c| c.is_ascii_control() || matches!(c, '?' | '#' | '%' | '\\' | ':' | ' '))
        && path[1..]
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != "..");
    if !clean {
        return Err(Refused::BadPath);
    }
    TABLE
        .iter()
        .find(|x| x.method == method && matches(x.path, path))
        .ok_or(Refused::NotOffered)
}

/// A read, although it is a POST: it only asks.
pub fn only_asks(e: &Entry) -> bool {
    e.method == "GET"
        || e.path.ends_with("/query")
        || e.path.ends_with("/validate")
        || e.path.ends_with("/search")
}

/// `x-work-scope` on every listed operation of the API description.
pub fn annotate(spec: &mut utoipa::openapi::OpenApi) {
    for entry in TABLE {
        let Some(item) = spec.paths.paths.get_mut(entry.path) else {
            continue;
        };
        let op = match entry.method {
            "GET" => item.get.as_mut(),
            "POST" => item.post.as_mut(),
            "PUT" => item.put.as_mut(),
            "PATCH" => item.patch.as_mut(),
            "DELETE" => item.delete.as_mut(),
            _ => None,
        };
        if let Some(op) = op {
            op.extensions
                .get_or_insert_default()
                .insert("x-work-scope".to_owned(), serde_json::json!(entry.scopes));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_finds_its_entry() {
        let e = find("GET", "/cards/6b9c4f1e-0000-4000-8000-000000000001").unwrap();
        assert_eq!(e.path, "/cards/{id}");
        assert_eq!(
            find("GET", "/issues/WORK-12").unwrap().scopes,
            ["read:issue"]
        );
        assert_eq!(
            find("PATCH", "/cards/abc").unwrap().scopes,
            ["read:issue", "write:issue"]
        );
        // a parameter is one segment
        assert_eq!(find("GET", "/cards/a/b"), Err(Refused::NotOffered));
        assert_eq!(find("GET", "/cards"), Err(Refused::NotOffered));
    }

    #[test]
    fn what_is_not_listed_is_not_offered() {
        for (m, p) in [
            ("DELETE", "/cards/abc"),
            ("GET", "/admin/users"),
            ("GET", "/auth/sessions"),
            ("GET", "/me"),
            ("POST", "/api-tokens"),
            ("GET", "/admin/extensions/apps"),
            ("POST", "/apps/abc/storage/get"),
            ("POST", "/apps/abc/api"),
            ("GET", "/cards/abc/activities/events"),
            ("GET", "/projects/abc/invites"),
            ("PUT", "/lists/abc/grants/def"),
            ("GET", "/mcp"),
            ("TRACE", "/cards/abc"),
        ] {
            assert_eq!(find(m, p), Err(Refused::NotOffered), "{m} {p}");
        }
    }

    #[test]
    fn paths_that_try_to_get_out_are_refused_as_text() {
        for p in [
            "",
            "cards/abc",
            "//evil.example/x",
            "/cards/../admin/users",
            "/cards/./abc",
            "/cards/%2e%2e/admin",
            "/cards/abc?x=1",
            "/cards/abc#x",
            "/cards/a\\b",
            "/cards/http://x",
            "/cards/ab c",
            "/cards//abc",
            "/cards/abc/",
            "/cards/\u{e9}",
            "/cards/a\0b",
        ] {
            assert_eq!(find("GET", p), Err(Refused::BadPath), "{p:?}");
        }
        // dots in a name are fine, a dot segment is not
        assert!(find("GET", "/workspaces/by-key/a.b").is_ok());
        assert!(find("GET", "/cards/..").is_err());
    }

    #[test]
    fn the_table_is_consistent() {
        for x in TABLE {
            assert!(x.path.starts_with('/') && !x.path.contains('?'));
            assert!(!x.scopes.is_empty(), "{} {}", x.method, x.path);
            // a change needs a write scope; only questions asked by POST may do without
            if !only_asks(x) {
                assert!(
                    x.scopes.iter().any(|s| s.starts_with("write:")),
                    "{} {} changes data without a write scope",
                    x.method,
                    x.path
                );
            }
            if only_asks(x) {
                assert!(
                    !x.scopes.iter().any(|s| s.starts_with("write:")),
                    "{} {}",
                    x.method,
                    x.path
                );
            }
            assert!(
                matches!(x.method, "GET" | "POST" | "PUT" | "PATCH"),
                "{} {}: no deletes are offered",
                x.method,
                x.path
            );
            for forbidden in [
                "/admin",
                "/auth",
                "/api-tokens",
                "/apps",
                "/backup",
                "/mcp",
                "/ai",
                "/oauth",
                "/integrations",
                "/grants",
                "/invites",
                "/members",
                "/events",
                "/collab",
            ] {
                assert!(
                    !x.path.contains(forbidden) || x.path == "/projects/{id}/members",
                    "{} must not be offered",
                    x.path
                );
            }
            // no two entries for the same call
            assert_eq!(
                TABLE
                    .iter()
                    .filter(|y| y.method == x.method && y.path == x.path)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn every_entry_is_an_operation_of_the_api() {
        let (_, spec) = crate::app::api(1024);
        for x in TABLE {
            let item = spec
                .paths
                .paths
                .get(x.path)
                .unwrap_or_else(|| panic!("{} is not in the API", x.path));
            let has = match x.method {
                "GET" => item.get.is_some(),
                "POST" => item.post.is_some(),
                "PUT" => item.put.is_some(),
                "PATCH" => item.patch.is_some(),
                _ => false,
            };
            assert!(has, "{} {} is not in the API", x.method, x.path);
        }
    }

    #[test]
    fn the_description_carries_exactly_the_table() {
        let (_, spec) = crate::app::api(1024);
        let mut listed = 0;
        for (path, item) in &spec.paths.paths {
            for (method, op) in [
                ("GET", &item.get),
                ("POST", &item.post),
                ("PUT", &item.put),
                ("PATCH", &item.patch),
                ("DELETE", &item.delete),
            ] {
                let Some(op) = op else { continue };
                let scope = op.extensions.as_ref().and_then(|x| x.get("x-work-scope"));
                let entry = TABLE.iter().find(|x| x.method == method && x.path == path);
                match (scope, entry) {
                    (Some(s), Some(en)) => {
                        assert_eq!(s, &serde_json::json!(en.scopes), "{method} {path}");
                        listed += 1;
                    }
                    (None, None) => {}
                    other => panic!("{method} {path}: {other:?}"),
                }
            }
        }
        assert_eq!(listed, TABLE.len());
    }
}
