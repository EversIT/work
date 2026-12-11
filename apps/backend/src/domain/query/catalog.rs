//! What a query can name in one project (organisation): its workspaces, issue types, fields,
//! lists, statuses, sprints and members. Lists the caller cannot see are left out, so neither
//! their statuses nor their sprints can be named, suggested or probed through error messages.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{types::Json as SqlJson, PgPool};
use uuid::Uuid;

use crate::error::ApiResult;

#[derive(Debug, Clone)]
pub struct Workspace {
    pub id: Uuid,
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct CardType {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub icon: String,
    pub color: String,
}

#[derive(Debug, Clone)]
pub struct Field {
    pub workspace_id: Uuid,
    pub card_type_id: Option<Uuid>,
    pub slug: String,
    pub name: String,
    pub ty: String,
    pub multiple: bool,
    pub items: Vec<String>,
    pub is_title: bool,
    pub is_description: bool,
    pub is_assignee: bool,
}

#[derive(Debug, Clone)]
pub struct List {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
}

#[derive(Debug, Clone)]
pub struct Space {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Stage {
    pub id: Uuid,
    pub name: String,
    pub color: String,
    pub is_completed: bool,
    /// The first status of its list (by order): Jira's "To Do" category.
    pub first: bool,
}

#[derive(Debug, Clone)]
pub struct Sprint {
    pub id: Uuid,
    pub name: String,
    pub state: String,
}

#[derive(Debug, Clone)]
pub struct User {
    pub id: Uuid,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
}

impl User {
    pub fn full_name(&self) -> String {
        format!("{} {}", self.first_name, self.last_name)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub workspaces: Vec<Workspace>,
    pub card_types: Vec<CardType>,
    pub fields: Vec<Field>,
    pub lists: Vec<List>,
    pub spaces: Vec<Space>,
    pub stages: Vec<Stage>,
    pub sprints: Vec<Sprint>,
    pub users: Vec<User>,
    /// The caller, for `currentUser()`.
    pub me: Uuid,
    pub now: DateTime<Utc>,
}

/// Who is asking, as `require_membership` found it.
#[derive(Debug, Clone, Copy)]
pub struct Caller {
    pub user_id: Uuid,
    pub admin: bool,
    pub restricted: bool,
}

type FieldRow = (
    Uuid,
    Option<Uuid>,
    String,
    String,
    String,
    bool,
    Option<SqlJson<Value>>,
    bool,
    bool,
    bool,
);

impl Catalog {
    pub async fn load(db: &PgPool, project_id: Uuid, caller: Caller) -> ApiResult<Catalog> {
        let workspaces: Vec<(Uuid, String, String)> = sqlx::query_as(
            "SELECT id, key_prefix, name FROM workspaces WHERE project_id = $1 ORDER BY key_prefix",
        )
        .bind(project_id)
        .fetch_all(db)
        .await?;
        let card_types: Vec<(Uuid, Uuid, String, String, String)> = sqlx::query_as(
            "SELECT t.id, t.workspace_id, t.name, t.icon, t.color FROM card_types t JOIN workspaces w ON w.id = t.workspace_id
              WHERE w.project_id = $1 AND t.deleted_at IS NULL ORDER BY t.name",
        )
        .bind(project_id)
        .fetch_all(db)
        .await?;
        let fields: Vec<FieldRow> = sqlx::query_as(
            "SELECT f.workspace_id, f.card_type_id, f.slug, f.name, f.type, f.multiple, f.items, f.is_title, f.is_description, f.is_assignee
               FROM fields f JOIN workspaces w ON w.id = f.workspace_id
              WHERE w.project_id = $1 AND f.deleted_at IS NULL ORDER BY f.name",
        )
        .bind(project_id)
        .fetch_all(db)
        .await?;
        // The same rule as `list_role`: admins see every list; others public lists in public
        // spaces (unless restricted) and lists or spaces they hold a grant on.
        let lists: Vec<(Uuid, Uuid, Uuid, String, String, String)> = sqlx::query_as(
            "SELECT l.id, l.workspace_id, l.space_id, l.name, l.slug, s.name
               FROM lists l JOIN spaces s ON s.id = l.space_id AND s.deleted_at IS NULL
               JOIN workspaces w ON w.id = l.workspace_id
              WHERE w.project_id = $1 AND l.deleted_at IS NULL
                AND ($2 OR (l.access_type = 'public' AND s.access_type = 'public' AND NOT $3)
                     OR EXISTS (SELECT 1 FROM resource_grants g WHERE g.user_id = $4
                                 AND ((g.resource_type = 'list' AND g.resource_id = l.id) OR (g.resource_type = 'space' AND g.resource_id = s.id))))
              ORDER BY l.name",
        )
        .bind(project_id)
        .bind(caller.admin)
        .bind(caller.restricted)
        .bind(caller.user_id)
        .fetch_all(db)
        .await?;
        let list_ids: Vec<Uuid> = lists.iter().map(|l| l.0).collect();
        let stages: Vec<(Uuid, Uuid, String, String, bool, bool)> = sqlx::query_as(
            "SELECT st.id, st.list_id, st.name, st.color, st.is_completed,
                    st.sort_order = min(st.sort_order) OVER (PARTITION BY st.list_id)
               FROM list_stages st WHERE st.list_id = ANY($1) ORDER BY st.sort_order, st.name",
        )
        .bind(&list_ids)
        .fetch_all(db)
        .await?;
        let sprints: Vec<(Uuid, Uuid, String, String)> = sqlx::query_as(
            "SELECT id, list_id, name, state FROM sprints WHERE list_id = ANY($1) ORDER BY created_at DESC",
        )
        .bind(&list_ids)
        .fetch_all(db)
        .await?;
        let users: Vec<(Uuid, String, String, String)> = sqlx::query_as(
            "SELECT u.id, u.email::text, u.first_name, u.last_name FROM project_members m JOIN users u ON u.id = m.user_id
              WHERE m.project_id = $1 ORDER BY u.first_name, u.last_name",
        )
        .bind(project_id)
        .fetch_all(db)
        .await?;

        let mut spaces: Vec<Space> = vec![];
        for l in &lists {
            if !spaces.iter().any(|s| s.id == l.2) {
                spaces.push(Space {
                    id: l.2,
                    name: l.5.clone(),
                });
            }
        }
        Ok(Catalog {
            workspaces: workspaces
                .into_iter()
                .map(|(id, key, name)| Workspace { id, key, name })
                .collect(),
            card_types: card_types
                .into_iter()
                .map(|(id, workspace_id, name, icon, color)| CardType {
                    id,
                    workspace_id,
                    name,
                    icon,
                    color,
                })
                .collect(),
            fields: fields
                .into_iter()
                .map(
                    |(workspace_id, card_type_id, slug, name, ty, multiple, items, t, d, a)| {
                        Field {
                            workspace_id,
                            card_type_id,
                            slug,
                            name,
                            ty,
                            multiple,
                            items: items
                                .and_then(|SqlJson(v)| v.as_array().cloned())
                                .unwrap_or_default()
                                .iter()
                                .filter_map(|i| {
                                    i.get("item").and_then(Value::as_str).map(str::to_owned)
                                })
                                .collect(),
                            is_title: t,
                            is_description: d,
                            is_assignee: a,
                        }
                    },
                )
                .collect(),
            lists: lists
                .into_iter()
                .map(|(id, _, _, name, slug, _)| List { id, name, slug })
                .collect(),
            spaces,
            stages: stages
                .into_iter()
                .map(|(id, _, name, color, is_completed, first)| Stage {
                    id,
                    color,
                    name,
                    is_completed,
                    first,
                })
                .collect(),
            sprints: sprints
                .into_iter()
                .map(|(id, _, name, state)| Sprint { id, name, state })
                .collect(),
            users: users
                .into_iter()
                .map(|(id, email, first_name, last_name)| User {
                    id,
                    email,
                    first_name,
                    last_name,
                })
                .collect(),
            me: caller.user_id,
            now: Utc::now(),
        })
    }
}
