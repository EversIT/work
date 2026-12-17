//! Assets: object schemas, object types and attributes, objects, AQL searches.

use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

use super::query::{QueryCatalogOut, QueryFieldOut, QueryFunctionOut, QueryUserOut};
use super::OkOut;
use crate::{
    domain::query::{
        self,
        aql::{Aql, OBJECT_FIELDS},
        syntax::QueryError,
        Frag,
    },
    error::{ApiError, ApiResult},
    security::auth::AuthUser,
    security::authz::{require_membership, Role},
    services::assets::{
        store, AssetStore, AttributeBody, AttributeOut, AttributePatch, HistoryOut, LinkedIssueOut,
        ObjectBody, ObjectOut, ObjectPatch, ObjectTypeBody, ObjectTypeOut, ObjectTypePatch,
        ReferenceOut, SchemaBody, SchemaGrantOut, SchemaOut, SchemaPatch, SchemaRole,
    },
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_schemas, create_schema))
        .routes(routes!(schema_by_key))
        .routes(routes!(get_schema, update_schema, delete_schema))
        .routes(routes!(list_grants))
        .routes(routes!(set_grant, remove_grant))
        .routes(routes!(list_types, create_type))
        .routes(routes!(update_type, delete_type))
        .routes(routes!(list_attributes, create_attribute))
        .routes(routes!(update_attribute, delete_attribute))
        .routes(routes!(create_object))
        .routes(routes!(get_object, update_object, delete_object))
        .routes(routes!(object_by_key))
        .routes(routes!(object_history))
        .routes(routes!(query_objects))
        .routes(routes!(validate_aql))
        .routes(routes!(aql_catalog))
}

/// The caller's role in a schema, at least `min`. Not found for those who may not read it.
async fn role_in(
    s: &AppState,
    user: Uuid,
    schema_id: Uuid,
    min: SchemaRole,
) -> ApiResult<(SchemaOut, SchemaRole)> {
    let (sc, role) = store(s).schema_role(user, schema_id).await?;
    if role < min {
        return Err(ApiError::Forbidden);
    }
    Ok((sc, role))
}

async fn type_role(
    s: &AppState,
    user: Uuid,
    type_id: Uuid,
    min: SchemaRole,
) -> ApiResult<SchemaOut> {
    let schema = store(s).type_schema(type_id).await?;
    Ok(role_in(s, user, schema, min).await?.0)
}

async fn object_role(
    s: &AppState,
    user: Uuid,
    id: Uuid,
    min: SchemaRole,
) -> ApiResult<(ObjectOut, SchemaOut)> {
    let o = store(s).object(id).await?;
    let (sc, _) = role_in(s, user, o.schema_id, min).await?;
    Ok((o, sc))
}

// ---- schemas -------------------------------------------------------------------------------------

#[utoipa::path(get, operation_id = "listAssetSchemas", path = "/projects/{id}/assets/schemas", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<SchemaOut>), (status = 404)), security(("bearer" = [])))]
pub(super) async fn list_schemas(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project): Path<Uuid>,
) -> ApiResult<Json<Vec<SchemaOut>>> {
    require_membership(&s.db, user.id, project, Role::Viewer).await?;
    Ok(Json(store(&s).schemas(project, user.id).await?))
}

#[utoipa::path(post, operation_id = "createAssetSchema", path = "/projects/{id}/assets/schemas", tag = "assets",
    params(("id" = Uuid, Path)), request_body = SchemaBody,
    responses((status = 200, body = SchemaOut), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn create_schema(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project): Path<Uuid>,
    Json(b): Json<SchemaBody>,
) -> ApiResult<Json<SchemaOut>> {
    // Members set up schemas; the creator administers theirs.
    require_membership(&s.db, user.id, project, Role::Member).await?;
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM assets.schemas WHERE project_id = $1")
        .bind(project)
        .fetch_one(&s.db)
        .await?;
    if n >= 100 {
        return Err(ApiError::BadRequest(
            "a project can have at most 100 object schemas".into(),
        ));
    }
    let id = store(&s).create_schema(project, &b, user.id).await?;
    Ok(Json(role_in(&s, user.id, id, SchemaRole::Viewer).await?.0))
}

#[utoipa::path(get, operation_id = "getAssetSchemaByKey", path = "/projects/{id}/assets/schemas/by-key/{key}", tag = "assets",
    params(("id" = Uuid, Path), ("key" = String, Path)), responses((status = 200, body = SchemaOut), (status = 404)), security(("bearer" = [])))]
async fn schema_by_key(
    State(s): State<AppState>,
    user: AuthUser,
    Path((project, key)): Path<(Uuid, String)>,
) -> ApiResult<Json<SchemaOut>> {
    require_membership(&s.db, user.id, project, Role::Viewer).await?;
    let id = store(&s).schema_by_key(project, &key).await?;
    Ok(Json(role_in(&s, user.id, id, SchemaRole::Viewer).await?.0))
}

#[utoipa::path(get, operation_id = "getAssetSchema", path = "/assets/schemas/{id}", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = SchemaOut), (status = 404)), security(("bearer" = [])))]
async fn get_schema(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<SchemaOut>> {
    Ok(Json(role_in(&s, user.id, id, SchemaRole::Viewer).await?.0))
}

#[utoipa::path(patch, operation_id = "updateAssetSchema", path = "/assets/schemas/{id}", tag = "assets",
    params(("id" = Uuid, Path)), request_body = SchemaPatch,
    responses((status = 200, body = SchemaOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn update_schema(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<SchemaPatch>,
) -> ApiResult<Json<SchemaOut>> {
    role_in(&s, user.id, id, SchemaRole::Admin).await?;
    store(&s).update_schema(id, &b).await?;
    Ok(Json(role_in(&s, user.id, id, SchemaRole::Viewer).await?.0))
}

#[utoipa::path(delete, operation_id = "deleteAssetSchema", path = "/assets/schemas/{id}", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_schema(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    role_in(&s, user.id, id, SchemaRole::Admin).await?;
    store(&s).delete_schema(id).await?;
    Ok(Json(OkOut { ok: true }))
}

#[utoipa::path(get, operation_id = "listAssetSchemaGrants", path = "/assets/schemas/{id}/grants", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<SchemaGrantOut>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn list_grants(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<SchemaGrantOut>>> {
    role_in(&s, user.id, id, SchemaRole::Admin).await?;
    Ok(Json(store(&s).grants(id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct SchemaGrantBody {
    /// `viewer`, `editor` or `admin`.
    pub role: String,
}

#[utoipa::path(put, operation_id = "setAssetSchemaGrant", path = "/assets/schemas/{id}/grants/{user_id}", tag = "assets",
    params(("id" = Uuid, Path), ("user_id" = Uuid, Path)), request_body = SchemaGrantBody,
    responses((status = 200, body = Vec<SchemaGrantOut>), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn set_grant(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, who)): Path<(Uuid, Uuid)>,
    Json(b): Json<SchemaGrantBody>,
) -> ApiResult<Json<Vec<SchemaGrantOut>>> {
    role_in(&s, user.id, id, SchemaRole::Admin).await?;
    let role = SchemaRole::parse(&b.role)
        .ok_or_else(|| ApiError::BadRequest("role is viewer, editor or admin".into()))?;
    store(&s).set_grant(id, who, Some(role)).await?;
    Ok(Json(store(&s).grants(id).await?))
}

#[utoipa::path(delete, operation_id = "removeAssetSchemaGrant", path = "/assets/schemas/{id}/grants/{user_id}", tag = "assets",
    params(("id" = Uuid, Path), ("user_id" = Uuid, Path)),
    responses((status = 200, body = Vec<SchemaGrantOut>), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn remove_grant(
    State(s): State<AppState>,
    user: AuthUser,
    Path((id, who)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Vec<SchemaGrantOut>>> {
    role_in(&s, user.id, id, SchemaRole::Admin).await?;
    store(&s).set_grant(id, who, None).await?;
    Ok(Json(store(&s).grants(id).await?))
}

// ---- object types and attributes -----------------------------------------------------------------

#[utoipa::path(get, operation_id = "listAssetTypes", path = "/assets/schemas/{id}/types", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<ObjectTypeOut>), (status = 404)), security(("bearer" = [])))]
pub(super) async fn list_types(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<ObjectTypeOut>>> {
    role_in(&s, user.id, id, SchemaRole::Viewer).await?;
    Ok(Json(store(&s).types(id).await?))
}

#[utoipa::path(post, operation_id = "createAssetType", path = "/assets/schemas/{id}/types", tag = "assets",
    params(("id" = Uuid, Path)), request_body = ObjectTypeBody,
    responses((status = 200, body = Vec<ObjectTypeOut>), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn create_type(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ObjectTypeBody>,
) -> ApiResult<Json<Vec<ObjectTypeOut>>> {
    role_in(&s, user.id, id, SchemaRole::Admin).await?;
    store(&s).create_type(id, &b).await?;
    Ok(Json(store(&s).types(id).await?))
}

#[utoipa::path(patch, operation_id = "updateAssetType", path = "/assets/types/{id}", tag = "assets",
    params(("id" = Uuid, Path)), request_body = ObjectTypePatch,
    responses((status = 200, body = Vec<ObjectTypeOut>), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn update_type(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ObjectTypePatch>,
) -> ApiResult<Json<Vec<ObjectTypeOut>>> {
    let sc = type_role(&s, user.id, id, SchemaRole::Admin).await?;
    store(&s).update_type(id, &b).await?;
    Ok(Json(store(&s).types(sc.id).await?))
}

#[utoipa::path(delete, operation_id = "deleteAssetType", path = "/assets/types/{id}", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_type(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    type_role(&s, user.id, id, SchemaRole::Admin).await?;
    store(&s).delete_type(id).await?;
    Ok(Json(OkOut { ok: true }))
}

#[utoipa::path(get, operation_id = "listAssetAttributes", path = "/assets/types/{id}/attributes", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<AttributeOut>), (status = 404)), security(("bearer" = [])))]
async fn list_attributes(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<AttributeOut>>> {
    type_role(&s, user.id, id, SchemaRole::Viewer).await?;
    Ok(Json(store(&s).attributes(id).await?))
}

#[utoipa::path(post, operation_id = "createAssetAttribute", path = "/assets/types/{id}/attributes", tag = "assets",
    params(("id" = Uuid, Path)), request_body = AttributeBody,
    responses((status = 200, body = Vec<AttributeOut>), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn create_attribute(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<AttributeBody>,
) -> ApiResult<Json<Vec<AttributeOut>>> {
    type_role(&s, user.id, id, SchemaRole::Admin).await?;
    store(&s).create_attribute(id, &b).await?;
    Ok(Json(store(&s).attributes(id).await?))
}

#[utoipa::path(patch, operation_id = "updateAssetAttribute", path = "/assets/attributes/{id}", tag = "assets",
    params(("id" = Uuid, Path)), request_body = AttributePatch,
    responses((status = 200, body = Vec<AttributeOut>), (status = 400), (status = 403), (status = 404), (status = 409)), security(("bearer" = [])))]
async fn update_attribute(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<AttributePatch>,
) -> ApiResult<Json<Vec<AttributeOut>>> {
    let ty = store(&s).attribute_type(id).await?;
    type_role(&s, user.id, ty, SchemaRole::Admin).await?;
    store(&s).update_attribute(id, &b).await?;
    Ok(Json(store(&s).attributes(ty).await?))
}

#[utoipa::path(delete, operation_id = "deleteAssetAttribute", path = "/assets/attributes/{id}", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_attribute(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    let ty = store(&s).attribute_type(id).await?;
    type_role(&s, user.id, ty, SchemaRole::Admin).await?;
    store(&s).delete_attribute(id).await?;
    Ok(Json(OkOut { ok: true }))
}

// ---- objects -------------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct ObjectDetailOut {
    pub object: ObjectOut,
    pub schema: SchemaOut,
    pub object_type: String,
    /// The attributes of its type, inherited ones first.
    pub attributes: Vec<AttributeOut>,
    /// The objects it points at (in schemas the caller can read) ...
    pub outbound: Vec<ReferenceOut>,
    /// ... and those that point at it.
    pub inbound: Vec<ReferenceOut>,
    /// Issues the caller can see that hold it in an asset field.
    pub issues: Vec<LinkedIssueOut>,
}

async fn detail(
    s: &AppState,
    user: Uuid,
    object: ObjectOut,
    schema: SchemaOut,
) -> ApiResult<ObjectDetailOut> {
    let st = store(s);
    let readable: Vec<Uuid> = st
        .schemas(schema.project_id, user)
        .await?
        .iter()
        .map(|x| x.id)
        .collect();
    let (outbound, inbound) = st.references(object.id, &readable).await?;
    let attributes = st.attributes(object.object_type_id).await?;
    let issues = st.linked_issues(object.id, user, schema.project_id).await?;
    let (object_type,): (String,) =
        sqlx::query_as("SELECT name FROM assets.object_types WHERE id = $1")
            .bind(object.object_type_id)
            .fetch_one(&s.db)
            .await?;
    Ok(ObjectDetailOut {
        object,
        schema,
        object_type,
        attributes,
        outbound,
        inbound,
        issues,
    })
}

#[utoipa::path(post, operation_id = "createAssetObject", path = "/assets/types/{id}/objects", tag = "assets",
    params(("id" = Uuid, Path)), request_body = ObjectBody,
    responses((status = 200, body = ObjectOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn create_object(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ObjectBody>,
) -> ApiResult<Json<ObjectOut>> {
    type_role(&s, user.id, id, SchemaRole::Editor).await?;
    let oid = store(&s).create_object(id, &b, user.id).await?;
    Ok(Json(store(&s).object(oid).await?))
}

#[utoipa::path(get, operation_id = "getAssetObject", path = "/assets/objects/{id}", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = ObjectDetailOut), (status = 404)), security(("bearer" = [])))]
async fn get_object(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<ObjectDetailOut>> {
    let (o, sc) = object_role(&s, user.id, id, SchemaRole::Viewer).await?;
    Ok(Json(detail(&s, user.id, o, sc).await?))
}

#[utoipa::path(get, operation_id = "getAssetObjectByKey", path = "/projects/{id}/assets/objects/by-key/{key}", tag = "assets",
    params(("id" = Uuid, Path), ("key" = String, Path)), responses((status = 200, body = ObjectDetailOut), (status = 404)), security(("bearer" = [])))]
pub(crate) async fn object_by_key(
    State(s): State<AppState>,
    user: AuthUser,
    Path((project, key)): Path<(Uuid, String)>,
) -> ApiResult<Json<ObjectDetailOut>> {
    require_membership(&s.db, user.id, project, Role::Viewer).await?;
    let id = store(&s).object_by_key(project, &key).await?;
    let (o, sc) = object_role(&s, user.id, id, SchemaRole::Viewer).await?;
    Ok(Json(detail(&s, user.id, o, sc).await?))
}

#[utoipa::path(patch, operation_id = "updateAssetObject", path = "/assets/objects/{id}", tag = "assets",
    params(("id" = Uuid, Path)), request_body = ObjectPatch,
    responses((status = 200, body = ObjectOut), (status = 400), (status = 403), (status = 404)), security(("bearer" = [])))]
pub(super) async fn update_object(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ObjectPatch>,
) -> ApiResult<Json<ObjectOut>> {
    object_role(&s, user.id, id, SchemaRole::Editor).await?;
    store(&s).update_object(id, &b, user.id).await?;
    Ok(Json(store(&s).object(id).await?))
}

#[utoipa::path(delete, operation_id = "deleteAssetObject", path = "/assets/objects/{id}", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = OkOut), (status = 403), (status = 404)), security(("bearer" = [])))]
async fn delete_object(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<OkOut>> {
    object_role(&s, user.id, id, SchemaRole::Editor).await?;
    store(&s).delete_object(id).await?;
    Ok(Json(OkOut { ok: true }))
}

#[utoipa::path(get, operation_id = "getAssetObjectHistory", path = "/assets/objects/{id}/history", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = Vec<HistoryOut>), (status = 404)), security(("bearer" = [])))]
async fn object_history(
    State(s): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<HistoryOut>>> {
    object_role(&s, user.id, id, SchemaRole::Viewer).await?;
    Ok(Json(store(&s).history(id).await?))
}

// ---- AQL -----------------------------------------------------------------------------------------

#[derive(Deserialize, ToSchema)]
pub struct AqlBody {
    /// An AQL query, such as `objectType = Server AND Status = Active ORDER BY name`. Empty:
    /// every object the caller can read.
    pub query: String,
    /// Only objects of this schema.
    pub schema_id: Option<Uuid>,
    /// Only objects of this type or one below it.
    pub object_type_id: Option<Uuid>,
    /// Only these objects (at most 200), to show the values of a field.
    pub ids: Option<Vec<Uuid>>,
    pub start_at: Option<i64>,
    /// At most 200 (default 50).
    pub limit: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct AqlOut {
    pub objects: Vec<ObjectOut>,
    pub total: i64,
    pub start_at: i64,
    pub limit: i64,
}

fn compile_aql(cat: &query::Catalog, src: &str) -> Result<(Frag, Frag), QueryError> {
    let q = query::syntax::parse(src)?;
    let aql = Aql::new(cat);
    let cond = match &q.expr {
        Some(e) => aql.expr(e)?,
        None => Frag::sql_true(),
    };
    Ok((cond, aql.order(&q.order)?))
}

#[utoipa::path(post, operation_id = "queryAssetObjects", path = "/projects/{id}/assets/objects/query", tag = "assets",
    params(("id" = Uuid, Path)), request_body = AqlBody,
    responses((status = 200, body = AqlOut), (status = 400), (status = 404)), security(("bearer" = [])))]
pub(crate) async fn query_objects(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project): Path<Uuid>,
    Json(b): Json<AqlBody>,
) -> ApiResult<Json<AqlOut>> {
    let start = b.start_at.unwrap_or(0);
    let limit = b.limit.unwrap_or(50);
    if !(0..=10_000).contains(&start) || !(1..=200).contains(&limit) {
        return Err(ApiError::BadRequest(
            "start_at must be 0-10000 and limit 1-200".into(),
        ));
    }
    let cat = query::catalog_for(&s.db, user.id, project).await?;
    let (cond, order) = compile_aql(&cat, &b.query)?;
    let mut scope = Aql::new(&cat).visible();
    if let Some(sid) = b.schema_id {
        if !cat.assets.schemas.iter().any(|x| x.id == sid) {
            return Err(ApiError::NotFound);
        }
        scope = Frag::and_all(vec![scope, Frag::eq_uuid("o.schema_id", sid)]);
    }
    if let Some(t) = b.object_type_id {
        scope = Frag::and_all(vec![
            scope,
            Frag::in_uuids("o.object_type_id", cat.assets.with_subtypes(t)),
        ]);
    }
    if let Some(ids) = b.ids {
        if ids.len() > 200 {
            return Err(ApiError::BadRequest("at most 200 ids".into()));
        }
        scope = Frag::and_all(vec![scope, Frag::in_uuids("o.id", ids)]);
    }
    let (objects, total) = store(&s)
        .query(Frag::and_all(vec![scope, cond]), order, start, limit)
        .await?;
    Ok(Json(AqlOut {
        objects,
        total,
        start_at: start,
        limit,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct AqlCheckBody {
    pub query: String,
}

#[derive(Serialize, ToSchema)]
pub struct AqlCheckOut {
    pub valid: bool,
    pub errors: Vec<QueryError>,
}

#[utoipa::path(post, operation_id = "validateAql", path = "/projects/{id}/assets/query/validate", tag = "assets",
    params(("id" = Uuid, Path)), request_body = AqlCheckBody,
    responses((status = 200, body = AqlCheckOut), (status = 404)), security(("bearer" = [])))]
async fn validate_aql(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project): Path<Uuid>,
    Json(b): Json<AqlCheckBody>,
) -> ApiResult<Json<AqlCheckOut>> {
    let cat = query::catalog_for(&s.db, user.id, project).await?;
    let errors = match compile_aql(&cat, &b.query) {
        Ok(_) => vec![],
        Err(e) => vec![e],
    };
    Ok(Json(AqlCheckOut {
        valid: errors.is_empty(),
        errors,
    }))
}

fn ops(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| s.to_string()).collect()
}

#[utoipa::path(get, operation_id = "getAqlCatalog", path = "/projects/{id}/assets/query/catalog", tag = "assets",
    params(("id" = Uuid, Path)), responses((status = 200, body = QueryCatalogOut), (status = 404)), security(("bearer" = [])))]
async fn aql_catalog(
    State(s): State<AppState>,
    user: AuthUser,
    Path(project): Path<Uuid>,
) -> ApiResult<Json<QueryCatalogOut>> {
    let cat = query::catalog_for(&s.db, user.id, project).await?;
    let a = &cat.assets;
    let set = ["=", "!=", "in", "not in"];
    let mut fields = vec![];
    for (sys, names) in OBJECT_FIELDS {
        use crate::domain::query::aql::ObjSys::*;
        let (ty, operators, values): (&str, Vec<&str>, Vec<String>) = match sys {
            ObjectType => (
                "object_type",
                set.to_vec(),
                unique(a.types.iter().map(|t| t.name.clone()).collect()),
            ),
            Key => ("object_key", set.to_vec(), vec![]),
            Name => ("text", vec!["=", "!=", "~", "!~", "in", "not in"], vec![]),
            Schema => (
                "object_schema",
                set.to_vec(),
                a.schemas.iter().map(|x| x.key.clone()).collect(),
            ),
            Created | Updated => (
                "datetime",
                vec!["=", "!=", "<", "<=", ">", ">=", "in", "not in"],
                vec![],
            ),
            Text => ("text", vec!["~", "!~"], vec![]),
        };
        fields.push(QueryFieldOut {
            name: names[0].into(),
            aliases: names[1..].iter().map(|n| n.to_string()).collect(),
            source: "system".into(),
            r#type: ty.into(),
            operators: ops(&operators),
            history: false,
            sortable: *sys != Text,
            values,
        });
    }
    let mut seen = std::collections::HashSet::new();
    for x in &a.attributes {
        if !seen.insert(x.name.to_lowercase()) {
            continue;
        }
        let (operators, sortable): (Vec<&str>, bool) = match x.ty.as_str() {
            "number" | "date" | "datetime" => (
                vec![
                    "=", "!=", "<", "<=", ">", ">=", "in", "not in", "is", "is not",
                ],
                true,
            ),
            "boolean" => (vec!["=", "!=", "is", "is not"], true),
            "select" | "status" => (
                vec![
                    "=", "!=", "<", "<=", ">", ">=", "~", "!~", "in", "not in", "is", "is not",
                ],
                true,
            ),
            "user" | "issue" => (
                vec!["=", "!=", "in", "not in", "is", "is not"],
                x.ty == "user",
            ),
            "reference" => (
                vec!["=", "!=", "~", "!~", "in", "not in", "is", "is not"],
                false,
            ),
            _ => (
                vec!["=", "!=", "~", "!~", "in", "not in", "is", "is not"],
                true,
            ),
        };
        let ty = match x.ty.as_str() {
            "date" | "datetime" => "datetime",
            "issue" => "issue",
            other => other,
        };
        fields.push(QueryFieldOut {
            name: x.name.clone(),
            aliases: vec![],
            source: "attribute".into(),
            r#type: ty.into(),
            operators: ops(&operators),
            history: false,
            sortable,
            values: x.options.clone(),
        });
    }
    let functions = [
        ("currentUser", "user", "currentUser()"),
        ("now", "date", "now()"),
        ("startOfDay", "date", "startOfDay([offset])"),
        ("startOfWeek", "date", "startOfWeek([offset])"),
        ("startOfMonth", "date", "startOfMonth([offset])"),
        ("startOfYear", "date", "startOfYear([offset])"),
        ("endOfDay", "date", "endOfDay([offset])"),
        ("endOfMonth", "date", "endOfMonth([offset])"),
        (
            "objectTypeAndChildren",
            "object_type",
            "objectTypeAndChildren(type)",
        ),
    ]
    .into_iter()
    .map(|(name, kind, signature)| QueryFunctionOut {
        name: name.into(),
        kind: kind.into(),
        signature: signature.into(),
    })
    .collect();
    Ok(Json(QueryCatalogOut {
        fields,
        statuses: vec![],
        issue_types: vec![],
        users: cat
            .users
            .iter()
            .map(|u| QueryUserOut {
                id: u.id,
                name: u.full_name(),
                email: u.email.clone(),
            })
            .collect(),
        functions,
        keywords: ops(&[
            "AND", "OR", "NOT", "IN", "IS", "EMPTY", "ORDER BY", "ASC", "DESC",
        ]),
    }))
}

fn unique(mut v: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| seen.insert(x.to_lowercase()));
    v
}
