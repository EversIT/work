//! The wiki tools of the MCP server. Each one runs the same function as the REST route behind it,
//! with the same permission checks (spaces, page restrictions), so an agent sees and changes
//! exactly what its token's owner could. Page text goes in and out as Markdown.
//!
//! Changes an agent makes get their own version, with a message saying they came through MCP, so
//! people can tell them apart in the page history and restore an earlier version.

use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    mcp::{arg, limited, opt, tool, workspace_id, Args},
    wiki::{
        create_page_for, get_page_for, list_pages_for, list_spaces_for, search_for,
        update_page_for, ChildrenQuery, PageBody, PagePatch, SearchQuery,
    },
    wiki_extras::{create_comment_for, CommentBody},
};
use crate::{
    domain::rich,
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    state::AppState,
};

/// What an agent's change is called in the page history.
const AGENT_MESSAGE: &str = "Changed through MCP";
const MAX_MARKDOWN: usize = 200_000;
/// How much of a page one call returns.
const PAGE_CHARS: usize = 20_000;

pub(super) fn tools() -> Vec<Value> {
    let ws = json!({"type": "string", "description": "Workspace key prefix, e.g. WORK"});
    let page =
        json!({"type": "string", "description": "Page id, from search_wiki or list_wiki_pages"});
    vec![
        tool(
            "list_wiki_spaces",
            "List wiki spaces",
            "The wiki spaces of a workspace that you can see, with their keys and home pages.",
            true,
            json!({"workspace": ws}),
            &["workspace"],
        ),
        tool(
            "list_wiki_pages",
            "List wiki pages",
            "One level of a wiki space's page tree: the top pages, or the children of a page. Each entry says whether it has children.",
            true,
            json!({"workspace": ws, "space": {"type": "string", "description": "Space key, e.g. ENG"},
                   "parent_id": {"type": "string", "description": "List the children of this page"}}),
            &["workspace", "space"],
        ),
        tool(
            "search_wiki",
            "Search the wiki",
            "Full-text search over the wiki pages you can read, best matches first, at most 20, with an excerpt. Give words, a label, or both.",
            true,
            json!({"workspace": ws, "query": {"type": "string", "description": "Words to find"},
                   "label": {"type": "string", "description": "Only pages with this label"}}),
            &["workspace"],
        ),
        tool(
            "get_wiki_page",
            "Read a wiki page",
            "A wiki page as Markdown, with its breadcrumbs, labels, child pages and version.",
            true,
            json!({"page_id": page, "offset": {"type": "integer", "description": "To read on in a long page"}}),
            &["page_id"],
        ),
        tool(
            "create_wiki_page",
            "Create a wiki page",
            "Create a page in a wiki space, at the top or below another page.",
            false,
            json!({"workspace": ws, "space": {"type": "string", "description": "Space key, e.g. ENG"},
                   "title": {"type": "string"}, "markdown": {"type": "string", "description": "The page text"},
                   "parent_id": {"type": "string", "description": "Create it below this page"}}),
            &["workspace", "space", "title"],
        ),
        tool(
            "update_wiki_page",
            "Update a wiki page",
            "Change the title or the text of a page. The text replaces the whole page. The change becomes a new version that people can undo.",
            false,
            json!({"page_id": page, "title": {"type": "string"},
                   "markdown": {"type": "string", "description": "The new page text; replaces it all"},
                   "message": {"type": "string", "description": "What changed, for the page history"}}),
            &["page_id"],
        ),
        tool(
            "add_wiki_comment",
            "Comment on a wiki page",
            "Add a comment (Markdown) below a wiki page.",
            false,
            json!({"page_id": page, "text": {"type": "string"}}),
            &["page_id", "text"],
        ),
    ]
}

fn uuid_arg(a: &Args, name: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(arg(a, name)?)
        .map_err(|_| ApiError::BadRequest(format!("`{name}` must be a page id")))
}

fn opt_uuid(a: &Args, name: &str) -> ApiResult<Option<Uuid>> {
    opt(a, name)?
        .map(|v| {
            Uuid::parse_str(v)
                .map_err(|_| ApiError::BadRequest(format!("`{name}` must be a page id")))
        })
        .transpose()
}

fn markdown(text: &str) -> ApiResult<Value> {
    rich::from_markdown(limited(text, "markdown", MAX_MARKDOWN)?).map_err(ApiError::BadRequest)
}

/// The id of a space the caller can see, by its key.
async fn space_id(s: &AppState, user: &AuthUser, wid: Uuid, key: &str) -> ApiResult<Uuid> {
    list_spaces_for(s, user.id, wid)
        .await?
        .into_iter()
        .find(|sp| sp.key.eq_ignore_ascii_case(key.trim()))
        .map(|sp| sp.id)
        .ok_or(ApiError::NotFound)
}

/// Runs a wiki tool, or `None` when `name` is not one.
pub(super) async fn call(
    s: &AppState,
    user: &AuthUser,
    name: &str,
    a: &Args,
) -> Option<ApiResult<Value>> {
    Some(match name {
        "list_wiki_spaces" => list_spaces(s, user, a).await,
        "list_wiki_pages" => list_pages(s, user, a).await,
        "search_wiki" => search(s, user, a).await,
        "get_wiki_page" => get_page(s, user, a).await,
        "create_wiki_page" => create_page(s, user, a).await,
        "update_wiki_page" => update_page(s, user, a).await,
        "add_wiki_comment" => add_comment(s, user, a).await,
        _ => return None,
    })
}

async fn list_spaces(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let wid = workspace_id(s, arg(a, "workspace")?).await?;
    let spaces = list_spaces_for(s, user.id, wid).await?;
    Ok(json!(spaces
        .iter()
        .map(
            |sp| json!({"key": sp.key, "name": sp.name, "description": sp.description,
                         "access": sp.access_type, "home_page_id": sp.homepage_id})
        )
        .collect::<Vec<_>>()))
}

async fn list_pages(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let wid = workspace_id(s, arg(a, "workspace")?).await?;
    let space = space_id(s, user, wid, arg(a, "space")?).await?;
    let pages = list_pages_for(
        s,
        user.id,
        space,
        ChildrenQuery {
            parent_id: opt_uuid(a, "parent_id")?,
        },
    )
    .await?;
    Ok(json!(pages
        .iter()
        .map(|p| json!({"id": p.id, "title": p.title, "kind": p.kind,
                        "has_children": p.has_children, "updated_at": p.updated_at}))
        .collect::<Vec<_>>()))
}

async fn search(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let wid = workspace_id(s, arg(a, "workspace")?).await?;
    let hits = search_for(
        s,
        user.id,
        wid,
        SearchQuery {
            q: opt(a, "query")?.unwrap_or("").to_owned(),
            space_id: None,
            label: opt(a, "label")?.map(str::to_owned),
            title: None,
            contributor: None,
        },
    )
    .await?;
    Ok(json!(hits
        .iter()
        .map(|h| json!({"id": h.id, "title": h.title, "excerpt": h.excerpt, "updated_at": h.updated_at}))
        .collect::<Vec<_>>()))
}

async fn get_page(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let id = uuid_arg(a, "page_id")?;
    let page = get_page_for(s, user.id, id).await?;
    let children = list_pages_for(
        s,
        user.id,
        page.space_id,
        ChildrenQuery {
            parent_id: Some(id),
        },
    )
    .await?;
    let labels: Vec<String> =
        sqlx::query_scalar("SELECT label FROM page_labels WHERE page_id = $1 ORDER BY label")
            .bind(id)
            .fetch_all(&s.db)
            .await?;
    let text = rich::to_markdown(&page.body);
    let from = a.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let piece: String = text.chars().skip(from).take(PAGE_CHARS).collect();
    let more = (text.chars().count() > from.saturating_add(PAGE_CHARS)).then(|| from + PAGE_CHARS);
    Ok(json!({
        "id": page.id,
        "next_offset": more,
        "title": page.title,
        "version": page.version,
        "updated_at": page.updated_at,
        "breadcrumbs": page.ancestors.iter().map(|p| &p.title).collect::<Vec<_>>(),
        "labels": labels,
        "children": children.iter().map(|c| json!({"id": c.id, "title": c.title})).collect::<Vec<_>>(),
        "can_edit": page.can_edit,
        "markdown": piece,
    }))
}

async fn create_page(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let wid = workspace_id(s, arg(a, "workspace")?).await?;
    let space = space_id(s, user, wid, arg(a, "space")?).await?;
    let body = opt(a, "markdown")?.map(markdown).transpose()?;
    let page = create_page_for(
        s,
        user.id,
        space,
        PageBody {
            title: arg(a, "title")?.to_owned(),
            parent_id: opt_uuid(a, "parent_id")?,
            body,
            kind: None,
        },
    )
    .await?;
    Ok(json!({"id": page.id, "title": page.title, "version": page.version}))
}

async fn update_page(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let id = uuid_arg(a, "page_id")?;
    let title = opt(a, "title")?.map(str::to_owned);
    let body = opt(a, "markdown")?.map(markdown).transpose()?;
    if title.is_none() && body.is_none() {
        return Err(ApiError::BadRequest(
            "give `title`, `markdown` or both".into(),
        ));
    }
    let message = match opt(a, "message")? {
        Some(m) if !m.trim().is_empty() => {
            format!("{} ({AGENT_MESSAGE})", limited(m.trim(), "message", 400)?)
        }
        _ => AGENT_MESSAGE.to_owned(),
    };
    let page = update_page_for(
        s,
        user.id,
        id,
        PagePatch {
            title,
            body,
            message: Some(message),
            keep_collab: false,
        },
    )
    .await?;
    Ok(json!({"id": page.id, "title": page.title, "version": page.version}))
}

async fn add_comment(s: &AppState, user: &AuthUser, a: &Args) -> ApiResult<Value> {
    let id = uuid_arg(a, "page_id")?;
    let body = rich::from_markdown(limited(arg(a, "text")?, "text", 20_000)?)
        .map_err(ApiError::BadRequest)?;
    let c = create_comment_for(
        s,
        user.id,
        id,
        CommentBody {
            id: None,
            parent_id: None,
            body,
            mentions: None,
            quote: None,
            occurrence: None,
        },
    )
    .await?;
    Ok(json!({"id": c.id, "created_at": c.created_at}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiki_tools_are_described_and_writes_are_marked() {
        let all = tools();
        assert_eq!(all.len(), 7);
        let writes: Vec<&str> = all
            .iter()
            .filter(|t| t["annotations"]["readOnlyHint"] == false)
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            writes,
            ["create_wiki_page", "update_wiki_page", "add_wiki_comment"]
        );
    }

    #[test]
    fn markdown_becomes_a_page() {
        let d = markdown("# Plan\n\n- [ ] decide").unwrap();
        assert_eq!(d[1]["listStyleType"], "todo");
        assert!(markdown(&"x".repeat(MAX_MARKDOWN + 1)).is_err());
    }
}
