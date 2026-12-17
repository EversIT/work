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
    /// The first status of its list (by order): the "to do" category.
    pub first: bool,
}

#[derive(Debug, Clone)]
pub struct Sprint {
    pub id: Uuid,
    pub name: String,
    pub state: String,
}

#[derive(Debug, Clone)]
pub struct Component {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Release {
    pub id: Uuid,
    pub name: String,
    pub released: bool,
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

#[derive(Debug, Clone)]
pub struct AssetSchema {
    pub id: Uuid,
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct AssetType {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct AssetAttribute {
    pub id: Uuid,
    pub object_type_id: Uuid,
    pub name: String,
    pub ty: String,
    pub multiple: bool,
    pub options: Vec<String>,
}

/// The asset schemas the caller can read, with their types and attributes.
#[derive(Debug, Clone, Default)]
pub struct AssetCatalog {
    pub schemas: Vec<AssetSchema>,
    pub types: Vec<AssetType>,
    pub attributes: Vec<AssetAttribute>,
}

impl AssetCatalog {
    /// A type and every type below it.
    pub fn with_subtypes(&self, id: Uuid) -> Vec<Uuid> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            let parent = out[i];
            out.extend(
                self.types
                    .iter()
                    .filter(|t| t.parent_id == Some(parent) && !out.contains(&t.id))
                    .map(|t| t.id)
                    .collect::<Vec<_>>(),
            );
            i += 1;
        }
        out
    }
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub project_id: Uuid,
    pub workspaces: Vec<Workspace>,
    pub card_types: Vec<CardType>,
    pub fields: Vec<Field>,
    pub lists: Vec<List>,
    pub spaces: Vec<Space>,
    pub stages: Vec<Stage>,
    pub sprints: Vec<Sprint>,
    pub components: Vec<Component>,
    pub releases: Vec<Release>,
    pub users: Vec<User>,
    pub assets: AssetCatalog,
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
        // Components and releases belong to a whole project, not to a list: every reader of the
        // project may name them.
        let components: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT k.id, k.name FROM components k JOIN workspaces w ON w.id = k.workspace_id
              WHERE w.project_id = $1 ORDER BY lower(k.name)",
        )
        .bind(project_id)
        .fetch_all(db)
        .await?;
        let releases: Vec<(Uuid, String, bool)> = sqlx::query_as(
            "SELECT r.id, r.name, r.released_at IS NOT NULL FROM releases r JOIN workspaces w ON w.id = r.workspace_id
              WHERE w.project_id = $1 ORDER BY r.created_at DESC",
        )
        .bind(project_id)
        .fetch_all(db)
        .await?;
        let users: Vec<(Uuid, String, String, String)> = sqlx::query_as(
            "SELECT u.id, u.email::text, u.first_name, u.last_name FROM project_members m JOIN users u ON u.id = m.user_id
              WHERE m.project_id = $1 ORDER BY u.first_name, u.last_name",
        )
        .bind(project_id)
        .fetch_all(db)
        .await?;

        let assets = AssetCatalog::load(db, project_id, caller).await?;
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
            project_id,
            assets,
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
            components: components
                .into_iter()
                .map(|(id, name)| Component { id, name })
                .collect(),
            releases: releases
                .into_iter()
                .map(|(id, name, released)| Release { id, name, released })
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

impl AssetCatalog {
    /// The same rule as `services::assets::schema_role`: project admins read every schema, others
    /// public ones (unless restricted) and those they hold a grant on.
    pub async fn load(db: &PgPool, project_id: Uuid, caller: Caller) -> ApiResult<AssetCatalog> {
        let schemas: Vec<(Uuid, String, String)> = sqlx::query_as(
            "SELECT sc.id, sc.key, sc.name FROM assets.schemas sc
              WHERE sc.project_id = $1
                AND ($2 OR (sc.access_type = 'public' AND NOT $3)
                     OR EXISTS (SELECT 1 FROM assets.schema_grants g WHERE g.schema_id = sc.id AND g.user_id = $4))
              ORDER BY sc.key",
        )
        .bind(project_id)
        .bind(caller.admin)
        .bind(caller.restricted)
        .bind(caller.user_id)
        .fetch_all(db)
        .await?;
        let ids: Vec<Uuid> = schemas.iter().map(|s| s.0).collect();
        let types: Vec<(Uuid, Uuid, Option<Uuid>, String)> = sqlx::query_as(
            "SELECT id, schema_id, parent_id, name FROM assets.object_types WHERE schema_id = ANY($1) ORDER BY position, name",
        )
        .bind(&ids)
        .fetch_all(db)
        .await?;
        let attributes: Vec<(Uuid, Uuid, String, String, bool, SqlJson<Value>)> = sqlx::query_as(
            "SELECT a.id, a.object_type_id, a.name, a.type, a.multiple, a.options FROM assets.attributes a
               JOIN assets.object_types t ON t.id = a.object_type_id
              WHERE t.schema_id = ANY($1) ORDER BY a.position, a.name",
        )
        .bind(&ids)
        .fetch_all(db)
        .await?;
        Ok(AssetCatalog {
            schemas: schemas
                .into_iter()
                .map(|(id, key, name)| AssetSchema { id, key, name })
                .collect(),
            types: types
                .into_iter()
                .map(|(id, _, parent_id, name)| AssetType {
                    id,
                    parent_id,
                    name,
                })
                .collect(),
            attributes: attributes
                .into_iter()
                .map(
                    |(id, object_type_id, name, ty, multiple, SqlJson(options))| AssetAttribute {
                        id,
                        object_type_id,
                        name,
                        ty,
                        multiple,
                        options: options
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|v| v.as_str().map(str::to_owned))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    },
                )
                .collect(),
        })
    }
}
