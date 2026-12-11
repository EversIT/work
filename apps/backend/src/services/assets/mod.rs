//! Assets, like Jira Assets: object schemas of an organisation, object types (with inheritance)
//! and their attributes, objects, references between objects, and the objects' history.
//!
//! Everything the routes need goes through [`AssetStore`]. [`pg::PgAssets`] keeps assets in the
//! database schema `assets` of the instance's Postgres: it scales with the backend instances and
//! is part of every backup. Another store (an embedded one for small installations, say) would
//! implement the same trait; its queries would then need their own AQL compiler, as the one in
//! `domain::query::aql` writes SQL for these tables.

pub mod pg;
mod validate;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::types::Json as SqlJson;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::query::Frag;
use crate::error::ApiResult;

pub use pg::PgAssets;

/// What someone may do in a schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SchemaRole {
    /// Read objects.
    Viewer,
    /// Create, change and delete objects.
    Editor,
    /// Change the schema itself: types, attributes, access.
    Admin,
}

impl SchemaRole {
    pub fn as_str(self) -> &'static str {
        match self {
            SchemaRole::Viewer => "viewer",
            SchemaRole::Editor => "editor",
            SchemaRole::Admin => "admin",
        }
    }

    pub fn parse(s: &str) -> Option<SchemaRole> {
        match s {
            "viewer" => Some(SchemaRole::Viewer),
            "editor" => Some(SchemaRole::Editor),
            "admin" => Some(SchemaRole::Admin),
            _ => None,
        }
    }
}

#[derive(Serialize, ToSchema, sqlx::FromRow, Clone)]
pub struct SchemaOut {
    pub id: Uuid,
    pub project_id: Uuid,
    pub key: String,
    pub name: String,
    pub description: String,
    /// `public` (every member of the project reads) or `private` (grants only).
    pub access_type: String,
    pub type_count: i64,
    pub object_count: i64,
    pub created_at: DateTime<Utc>,
    /// The caller's role: `viewer`, `editor` or `admin`.
    #[sqlx(default)]
    pub role: String,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct SchemaGrantOut {
    pub user_id: Uuid,
    pub name: String,
    pub email: String,
    pub role: String,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ObjectTypeOut {
    pub id: Uuid,
    pub schema_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub position: i32,
    /// Objects of exactly this type.
    pub object_count: i64,
}

#[derive(Serialize, ToSchema, sqlx::FromRow, Clone)]
pub struct AttributeOut {
    pub id: Uuid,
    pub object_type_id: Uuid,
    pub name: String,
    /// `text`, `textarea`, `number`, `boolean`, `date`, `datetime`, `url`, `email`, `ipaddress`,
    /// `select`, `status`, `user`, `reference` or `issue`.
    pub r#type: String,
    pub description: String,
    pub required: bool,
    pub multiple: bool,
    /// The options of `select` and `status`.
    #[schema(value_type = Vec<String>)]
    pub options: SqlJson<Vec<String>>,
    /// For `reference`: the type of the objects it points at (or one of its subtypes).
    pub reference_type_id: Option<Uuid>,
    pub position: i32,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ObjectOut {
    pub id: Uuid,
    pub schema_id: Uuid,
    pub object_type_id: Uuid,
    /// `IT-12`: the schema's key and the object's number.
    pub key: String,
    pub number: i32,
    pub name: String,
    /// Attribute values by attribute id.
    #[schema(value_type = Object)]
    pub data: SqlJson<Value>,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct ReferenceOut {
    pub attribute_id: Uuid,
    pub attribute_name: String,
    pub id: Uuid,
    pub key: String,
    pub name: String,
    pub object_type_id: Uuid,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct HistoryOut {
    pub id: Uuid,
    pub attribute_id: Option<Uuid>,
    /// `created`, `name`, or the attribute's name when it changed.
    pub field: String,
    #[schema(value_type = Option<Object>)]
    pub from_value: Option<SqlJson<Value>>,
    #[schema(value_type = Option<Object>)]
    pub to_value: Option<SqlJson<Value>>,
    pub changed_by: Option<Uuid>,
    pub changed_by_name: Option<String>,
    pub changed_at: DateTime<Utc>,
}

/// An issue that holds the object in one of its asset fields.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct LinkedIssueOut {
    pub id: Uuid,
    pub key: String,
    pub title: Option<String>,
    pub field_name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct SchemaBody {
    /// Two to ten capitals and digits, starting with a letter: the prefix of object keys.
    pub key: String,
    pub name: String,
    pub description: Option<String>,
    pub access_type: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct SchemaPatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub access_type: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct ObjectTypeBody {
    pub name: String,
    pub parent_id: Option<Uuid>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub position: Option<i32>,
}

#[derive(Deserialize, ToSchema)]
pub struct ObjectTypePatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub position: Option<i32>,
}

#[derive(Deserialize, ToSchema)]
pub struct AttributeBody {
    pub name: String,
    pub r#type: String,
    pub description: Option<String>,
    pub required: Option<bool>,
    pub multiple: Option<bool>,
    pub options: Option<Vec<String>>,
    pub reference_type_id: Option<Uuid>,
    pub position: Option<i32>,
}

/// Type and target are fixed: values are stored and checked by them.
#[derive(Deserialize, ToSchema)]
pub struct AttributePatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub required: Option<bool>,
    pub multiple: Option<bool>,
    pub options: Option<Vec<String>>,
    pub position: Option<i32>,
}

#[derive(Deserialize, ToSchema)]
pub struct ObjectBody {
    pub name: String,
    /// Attribute values by attribute id.
    #[schema(value_type = Option<Object>)]
    pub data: Option<Map<String, Value>>,
}

#[derive(Deserialize, ToSchema)]
pub struct ObjectPatch {
    pub name: Option<String>,
    /// Values to change, by attribute id; `null` clears one.
    #[schema(value_type = Option<Object>)]
    pub data: Option<Map<String, Value>>,
}

/// The persistence of assets. Access is checked by the caller with [`AssetStore::schema_role`].
#[allow(async_fn_in_trait)]
pub trait AssetStore {
    /// The schemas of a project the caller may read, each with their role.
    async fn schemas(&self, project_id: Uuid, user_id: Uuid) -> ApiResult<Vec<SchemaOut>>;
    /// A schema and the caller's role in it; not found when they may not read it.
    async fn schema_role(
        &self,
        user_id: Uuid,
        schema_id: Uuid,
    ) -> ApiResult<(SchemaOut, SchemaRole)>;
    async fn schema_by_key(&self, project_id: Uuid, key: &str) -> ApiResult<Uuid>;
    async fn create_schema(&self, project_id: Uuid, b: &SchemaBody, by: Uuid) -> ApiResult<Uuid>;
    async fn update_schema(&self, id: Uuid, b: &SchemaPatch) -> ApiResult<()>;
    async fn delete_schema(&self, id: Uuid) -> ApiResult<()>;
    async fn grants(&self, schema_id: Uuid) -> ApiResult<Vec<SchemaGrantOut>>;
    async fn set_grant(
        &self,
        schema_id: Uuid,
        user_id: Uuid,
        role: Option<SchemaRole>,
    ) -> ApiResult<()>;

    async fn types(&self, schema_id: Uuid) -> ApiResult<Vec<ObjectTypeOut>>;
    /// The schema a type belongs to.
    async fn type_schema(&self, type_id: Uuid) -> ApiResult<Uuid>;
    async fn create_type(&self, schema_id: Uuid, b: &ObjectTypeBody) -> ApiResult<Uuid>;
    async fn update_type(&self, id: Uuid, b: &ObjectTypePatch) -> ApiResult<()>;
    async fn delete_type(&self, id: Uuid) -> ApiResult<()>;

    /// The attributes of a type: its parents' first (inherited), then its own.
    async fn attributes(&self, type_id: Uuid) -> ApiResult<Vec<AttributeOut>>;
    /// The type an attribute belongs to.
    async fn attribute_type(&self, attribute_id: Uuid) -> ApiResult<Uuid>;
    async fn create_attribute(&self, type_id: Uuid, b: &AttributeBody) -> ApiResult<Uuid>;
    async fn update_attribute(&self, id: Uuid, b: &AttributePatch) -> ApiResult<()>;
    async fn delete_attribute(&self, id: Uuid) -> ApiResult<()>;

    /// Objects matching a compiled AQL condition (over `assets.objects o`), in its order, with
    /// the number of matches.
    async fn query(
        &self,
        condition: Frag,
        order: Frag,
        start: i64,
        limit: i64,
    ) -> ApiResult<(Vec<ObjectOut>, i64)>;
    async fn object(&self, id: Uuid) -> ApiResult<ObjectOut>;
    async fn object_by_key(&self, project_id: Uuid, key: &str) -> ApiResult<Uuid>;
    async fn create_object(&self, type_id: Uuid, b: &ObjectBody, by: Uuid) -> ApiResult<Uuid>;
    async fn update_object(&self, id: Uuid, b: &ObjectPatch, by: Uuid) -> ApiResult<()>;
    async fn delete_object(&self, id: Uuid) -> ApiResult<()>;
    /// What the object points at, and what points at it (only in schemas in `readable`).
    async fn references(
        &self,
        id: Uuid,
        readable: &[Uuid],
    ) -> ApiResult<(Vec<ReferenceOut>, Vec<ReferenceOut>)>;
    async fn history(&self, id: Uuid) -> ApiResult<Vec<HistoryOut>>;
    /// Issues the caller can see that hold the object in an asset field.
    async fn linked_issues(
        &self,
        id: Uuid,
        user_id: Uuid,
        project_id: Uuid,
    ) -> ApiResult<Vec<LinkedIssueOut>>;
}

/// The store of this instance.
pub fn store(s: &crate::state::AppState) -> PgAssets {
    PgAssets::new(s.db.clone())
}
