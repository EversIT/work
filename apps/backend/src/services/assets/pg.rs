//! The asset store in Postgres: the tables of the `assets` schema.

use serde_json::Value;
use sqlx::{types::Json as SqlJson, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use super::validate::{self, is_empty};
use super::*;
use crate::error::ApiError;

#[derive(Clone)]
pub struct PgAssets {
    db: PgPool,
}

impl PgAssets {
    pub fn new(db: PgPool) -> Self {
        PgAssets { db }
    }
}

fn bad(msg: impl Into<String>) -> ApiError {
    ApiError::BadRequest(msg.into())
}

const SCHEMA_COLS: &str = "sc.id, sc.project_id, sc.key, sc.name, sc.description, sc.access_type,
  (SELECT count(*) FROM assets.object_types t WHERE t.schema_id = sc.id) AS type_count,
  (SELECT count(*) FROM assets.objects o WHERE o.schema_id = sc.id) AS object_count,
  sc.created_at";

pub(crate) const OBJECT_COLS: &str = "o.id, o.schema_id, o.object_type_id,
  (SELECT os.key FROM assets.schemas os WHERE os.id = o.schema_id) || '-' || o.number AS key,
  o.number, o.name, o.data, o.created_by, o.created_at, o.updated_at";

const ATTRIBUTE_COLS: &str =
    "a.id, a.object_type_id, a.name, a.type, a.description, a.required, a.multiple,
  a.options, a.reference_type_id, a.position";

/// The role rule, as SQL over `sc` (a schema) for user `$U` given as a placeholder: project
/// admins are schema admins; in a public schema project viewers read and members edit (unless
/// restricted); grants add to that. `NULL`: no access.
fn role_sql(user: &str) -> String {
    let rank = |c: &str| {
        format!("CASE {c} WHEN 'viewer' THEN 1 WHEN 'editor' THEN 2 WHEN 'member' THEN 2 WHEN 'admin' THEN 3 WHEN 'owner' THEN 3 END")
    };
    let (m, g) = (rank("m.role"), rank("g.role"));
    format!(
        "(SELECT CASE WHEN m.role IS NULL THEN NULL
                      WHEN m.role IN ('admin','owner') THEN 3
                      ELSE NULLIF(GREATEST(
                          CASE WHEN sc.access_type = 'public' AND NOT m.restricted THEN {m} ELSE 0 END,
                          COALESCE({g}, 0)), 0) END
            FROM (SELECT 1) one
            LEFT JOIN project_members m ON m.project_id = sc.project_id AND m.user_id = {user}
            LEFT JOIN assets.schema_grants g ON g.schema_id = sc.id AND g.user_id = {user})"
    )
}

fn rank_role(r: i32) -> Option<SchemaRole> {
    match r {
        1 => Some(SchemaRole::Viewer),
        2 => Some(SchemaRole::Editor),
        3 => Some(SchemaRole::Admin),
        _ => None,
    }
}

fn check_name(s: &str, max: usize, what: &str) -> ApiResult<()> {
    let n = s.trim().chars().count();
    if n == 0 || n > max {
        return Err(bad(format!("{what} must be 1-{max} characters")));
    }
    Ok(())
}

const ATTRIBUTE_TYPES: &[&str] = &[
    "text",
    "textarea",
    "number",
    "boolean",
    "date",
    "datetime",
    "url",
    "email",
    "ipaddress",
    "select",
    "status",
    "user",
    "reference",
    "issue",
];

fn check_options(ty: &str, options: &Option<Vec<String>>) -> ApiResult<()> {
    if let Some(o) = options {
        if !matches!(ty, "select" | "status") && !o.is_empty() {
            return Err(bad("only select and status attributes have options"));
        }
        if o.len() > 200
            || o.iter()
                .any(|x| x.trim().is_empty() || x.chars().count() > 100)
        {
            return Err(bad("options: at most 200, each 1-100 characters"));
        }
        let mut seen = std::collections::HashSet::new();
        if !o.iter().all(|x| seen.insert(x.to_lowercase())) {
            return Err(bad("options must differ"));
        }
    }
    Ok(())
}

impl AssetStore for PgAssets {
    async fn schemas(&self, project_id: Uuid, user_id: Uuid) -> ApiResult<Vec<SchemaOut>> {
        let sql = format!(
            "SELECT {SCHEMA_COLS}, {role} AS rank FROM assets.schemas sc WHERE sc.project_id = $1 ORDER BY sc.name",
            role = role_sql("$2")
        );
        let rows: Vec<(SchemaOut, Option<i32>)> =
            sqlx::query_as::<_, SchemaRank>(sqlx::AssertSqlSafe(sql))
                .bind(project_id)
                .bind(user_id)
                .fetch_all(&self.db)
                .await?
                .into_iter()
                .map(|r| (r.schema, r.rank))
                .collect();
        Ok(rows
            .into_iter()
            .filter_map(|(mut s, r)| {
                let role = rank_role(r?)?;
                s.role = role.as_str().into();
                Some(s)
            })
            .collect())
    }

    async fn schema_role(
        &self,
        user_id: Uuid,
        schema_id: Uuid,
    ) -> ApiResult<(SchemaOut, SchemaRole)> {
        let sql = format!(
            "SELECT {SCHEMA_COLS}, {role} AS rank FROM assets.schemas sc WHERE sc.id = $1",
            role = role_sql("$2")
        );
        let row: SchemaRank = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(schema_id)
            .bind(user_id)
            .fetch_optional(&self.db)
            .await?
            .ok_or(ApiError::NotFound)?;
        let role = row.rank.and_then(rank_role).ok_or(ApiError::NotFound)?;
        let mut s = row.schema;
        s.role = role.as_str().into();
        Ok((s, role))
    }

    async fn schema_by_key(&self, project_id: Uuid, key: &str) -> ApiResult<Uuid> {
        let row: Option<(Uuid,)> =
            sqlx::query_as("SELECT id FROM assets.schemas WHERE project_id = $1 AND key = $2")
                .bind(project_id)
                .bind(key.to_ascii_uppercase())
                .fetch_optional(&self.db)
                .await?;
        Ok(row.ok_or(ApiError::NotFound)?.0)
    }

    async fn create_schema(&self, project_id: Uuid, b: &SchemaBody, by: Uuid) -> ApiResult<Uuid> {
        check_name(&b.name, 100, "name")?;
        let key = b.key.trim().to_ascii_uppercase();
        let ok = (2..=10).contains(&key.len())
            && key.starts_with(|c: char| c.is_ascii_uppercase())
            && key
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if !ok {
            return Err(bad(
                "the key is 2-10 capitals and digits, starting with a letter",
            ));
        }
        let access = b.access_type.as_deref().unwrap_or("public");
        if !matches!(access, "public" | "private") {
            return Err(bad("access_type is public or private"));
        }
        if b.description
            .as_deref()
            .is_some_and(|d| d.chars().count() > 2000)
        {
            return Err(bad("description: at most 2000 characters"));
        }
        let id = Uuid::new_v4();
        let mut tx = self.db.begin().await?;
        sqlx::query(
            "INSERT INTO assets.schemas (id, project_id, key, name, description, access_type, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(project_id)
        .bind(&key)
        .bind(b.name.trim())
        .bind(b.description.as_deref().unwrap_or("").trim())
        .bind(access)
        .bind(by)
        .execute(&mut *tx)
        .await?; // key taken -> 409
                 // The creator keeps the schema, even private and without a project role that reaches it.
        sqlx::query(
            "INSERT INTO assets.schema_grants (schema_id, user_id, role) VALUES ($1, $2, 'admin')",
        )
        .bind(id)
        .bind(by)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    async fn update_schema(&self, id: Uuid, b: &SchemaPatch) -> ApiResult<()> {
        if let Some(n) = &b.name {
            check_name(n, 100, "name")?;
        }
        if b.access_type
            .as_deref()
            .is_some_and(|a| !matches!(a, "public" | "private"))
        {
            return Err(bad("access_type is public or private"));
        }
        if b.description
            .as_deref()
            .is_some_and(|d| d.chars().count() > 2000)
        {
            return Err(bad("description: at most 2000 characters"));
        }
        sqlx::query(
            "UPDATE assets.schemas SET name = COALESCE($2, name), description = COALESCE($3, description),
                    access_type = COALESCE($4, access_type) WHERE id = $1",
        )
        .bind(id)
        .bind(b.name.as_deref().map(str::trim))
        .bind(b.description.as_deref().map(str::trim))
        .bind(b.access_type.as_deref())
        .execute(&self.db)
        .await?;
        Ok(())
    }

    async fn delete_schema(&self, id: Uuid) -> ApiResult<()> {
        sqlx::query("DELETE FROM assets.schemas WHERE id = $1")
            .bind(id)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    async fn grants(&self, schema_id: Uuid) -> ApiResult<Vec<SchemaGrantOut>> {
        Ok(sqlx::query_as(
            "SELECT g.user_id, u.first_name || ' ' || u.last_name AS name, u.email::text AS email, g.role
               FROM assets.schema_grants g JOIN users u ON u.id = g.user_id
              WHERE g.schema_id = $1 ORDER BY u.first_name, u.last_name",
        )
        .bind(schema_id)
        .fetch_all(&self.db)
        .await?)
    }

    async fn set_grant(
        &self,
        schema_id: Uuid,
        user_id: Uuid,
        role: Option<SchemaRole>,
    ) -> ApiResult<()> {
        match role {
            Some(r) => {
                // Only members of the schema's project.
                let n = sqlx::query(
                    "INSERT INTO assets.schema_grants (schema_id, user_id, role)
                     SELECT sc.id, $2, $3 FROM assets.schemas sc
                      WHERE sc.id = $1 AND EXISTS (SELECT 1 FROM project_members m WHERE m.project_id = sc.project_id AND m.user_id = $2)
                     ON CONFLICT (schema_id, user_id) DO UPDATE SET role = EXCLUDED.role",
                )
                .bind(schema_id)
                .bind(user_id)
                .bind(r.as_str())
                .execute(&self.db)
                .await?
                .rows_affected();
                if n == 0 {
                    return Err(bad("this person is not a member of the project"));
                }
            }
            None => {
                sqlx::query(
                    "DELETE FROM assets.schema_grants WHERE schema_id = $1 AND user_id = $2",
                )
                .bind(schema_id)
                .bind(user_id)
                .execute(&self.db)
                .await?;
            }
        }
        Ok(())
    }

    async fn types(&self, schema_id: Uuid) -> ApiResult<Vec<ObjectTypeOut>> {
        Ok(sqlx::query_as(
            "SELECT t.id, t.schema_id, t.parent_id, t.name, t.description, t.icon, t.position,
                    (SELECT count(*) FROM assets.objects o WHERE o.object_type_id = t.id) AS object_count
               FROM assets.object_types t WHERE t.schema_id = $1 ORDER BY t.position, lower(t.name)",
        )
        .bind(schema_id)
        .fetch_all(&self.db)
        .await?)
    }

    async fn type_schema(&self, type_id: Uuid) -> ApiResult<Uuid> {
        let row: Option<(Uuid,)> =
            sqlx::query_as("SELECT schema_id FROM assets.object_types WHERE id = $1")
                .bind(type_id)
                .fetch_optional(&self.db)
                .await?;
        Ok(row.ok_or(ApiError::NotFound)?.0)
    }

    async fn create_type(&self, schema_id: Uuid, b: &ObjectTypeBody) -> ApiResult<Uuid> {
        check_name(&b.name, 100, "name")?;
        if let Some(p) = b.parent_id {
            if self.type_schema(p).await.ok() != Some(schema_id) {
                return Err(bad("the parent type is not in this schema"));
            }
        }
        let (n,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM assets.object_types WHERE schema_id = $1")
                .bind(schema_id)
                .fetch_one(&self.db)
                .await?;
        if n >= 500 {
            return Err(bad("a schema can have at most 500 object types"));
        }
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO assets.object_types (id, schema_id, parent_id, name, description, icon, position)
             VALUES ($1, $2, $3, $4, $5, COALESCE($6, 'box'),
                     COALESCE($7, (SELECT COALESCE(max(position) + 1, 0) FROM assets.object_types WHERE schema_id = $2)))",
        )
        .bind(id)
        .bind(schema_id)
        .bind(b.parent_id)
        .bind(b.name.trim())
        .bind(b.description.as_deref().unwrap_or("").trim())
        .bind(b.icon.as_deref())
        .bind(b.position)
        .execute(&self.db)
        .await?; // name taken -> 409
        Ok(id)
    }

    async fn update_type(&self, id: Uuid, b: &ObjectTypePatch) -> ApiResult<()> {
        if let Some(n) = &b.name {
            check_name(n, 100, "name")?;
        }
        if b.icon.as_deref().is_some_and(|i| i.len() > 64) {
            return Err(bad("icon: at most 64 characters"));
        }
        sqlx::query(
            "UPDATE assets.object_types SET name = COALESCE($2, name), description = COALESCE($3, description),
                    icon = COALESCE($4, icon), position = COALESCE($5, position) WHERE id = $1",
        )
        .bind(id)
        .bind(b.name.as_deref().map(str::trim))
        .bind(b.description.as_deref().map(str::trim))
        .bind(b.icon.as_deref())
        .bind(b.position)
        .execute(&self.db)
        .await?;
        Ok(())
    }

    async fn delete_type(&self, id: Uuid) -> ApiResult<()> {
        sqlx::query("DELETE FROM assets.object_types WHERE id = $1")
            .bind(id)
            .execute(&self.db)
            .await?;
        Ok(())
    }

    async fn attributes(&self, type_id: Uuid) -> ApiResult<Vec<AttributeOut>> {
        let sql = format!(
            "WITH RECURSIVE up AS (
                 SELECT id, parent_id, 0 AS depth FROM assets.object_types WHERE id = $1
                 UNION ALL SELECT t.id, t.parent_id, up.depth + 1 FROM assets.object_types t JOIN up ON t.id = up.parent_id
                   WHERE up.depth < 50)
             SELECT {ATTRIBUTE_COLS} FROM assets.attributes a JOIN up ON up.id = a.object_type_id
              ORDER BY up.depth DESC, a.position, lower(a.name)"
        );
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(type_id)
            .fetch_all(&self.db)
            .await?)
    }

    async fn attribute_type(&self, attribute_id: Uuid) -> ApiResult<Uuid> {
        let row: Option<(Uuid,)> =
            sqlx::query_as("SELECT object_type_id FROM assets.attributes WHERE id = $1")
                .bind(attribute_id)
                .fetch_optional(&self.db)
                .await?;
        Ok(row.ok_or(ApiError::NotFound)?.0)
    }

    async fn create_attribute(&self, type_id: Uuid, b: &AttributeBody) -> ApiResult<Uuid> {
        check_name(&b.name, 100, "name")?;
        if !ATTRIBUTE_TYPES.contains(&b.r#type.as_str()) {
            return Err(bad("unknown attribute type"));
        }
        check_options(&b.r#type, &b.options)?;
        if b.multiple == Some(true)
            && !matches!(b.r#type.as_str(), "select" | "user" | "reference" | "issue")
        {
            return Err(bad(
                "only select, user, reference and issue attributes take several values",
            ));
        }
        if b.description
            .as_deref()
            .is_some_and(|d| d.chars().count() > 1000)
        {
            return Err(bad("description: at most 1000 characters"));
        }
        match (b.r#type.as_str(), b.reference_type_id) {
            ("reference", Some(target)) => {
                // Within the organisation: a reference may cross schemas, not projects.
                let ok: Option<(Uuid,)> = sqlx::query_as(
                    "SELECT t2.id FROM assets.object_types t1 JOIN assets.schemas s1 ON s1.id = t1.schema_id,
                            assets.object_types t2 JOIN assets.schemas s2 ON s2.id = t2.schema_id
                      WHERE t1.id = $1 AND t2.id = $2 AND s1.project_id = s2.project_id",
                )
                .bind(type_id)
                .bind(target)
                .fetch_optional(&self.db)
                .await?;
                if ok.is_none() {
                    return Err(bad("the referenced object type does not exist"));
                }
            }
            ("reference", None) => {}
            (_, Some(_)) => return Err(bad("only reference attributes point at a type")),
            _ => {}
        }
        // A name must be unique along the inheritance line, or values could not be told apart.
        let clash = self
            .attributes(type_id)
            .await?
            .iter()
            .any(|a| a.name.eq_ignore_ascii_case(b.name.trim()));
        if clash {
            return Err(ApiError::Conflict);
        }
        let (n,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM assets.attributes WHERE object_type_id = $1")
                .bind(type_id)
                .fetch_one(&self.db)
                .await?;
        if n >= 100 {
            return Err(bad("an object type can have at most 100 attributes"));
        }
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO assets.attributes (id, object_type_id, name, type, description, required, multiple, options, reference_type_id, position)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9,
                     COALESCE($10, (SELECT COALESCE(max(position) + 1, 0) FROM assets.attributes WHERE object_type_id = $2)))",
        )
        .bind(id)
        .bind(type_id)
        .bind(b.name.trim())
        .bind(&b.r#type)
        .bind(b.description.as_deref().unwrap_or("").trim())
        .bind(b.required.unwrap_or(false))
        .bind(b.multiple.unwrap_or(false))
        .bind(SqlJson(b.options.clone().unwrap_or_default()))
        .bind(b.reference_type_id)
        .bind(b.position)
        .execute(&self.db)
        .await?;
        Ok(id)
    }

    async fn update_attribute(&self, id: Uuid, b: &AttributePatch) -> ApiResult<()> {
        let (ty,): (String,) = sqlx::query_as("SELECT type FROM assets.attributes WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.db)
            .await?
            .ok_or(ApiError::NotFound)?;
        if let Some(n) = &b.name {
            check_name(n, 100, "name")?;
        }
        check_options(&ty, &b.options)?;
        if b.multiple == Some(true)
            && !matches!(ty.as_str(), "select" | "user" | "reference" | "issue")
        {
            return Err(bad(
                "only select, user, reference and issue attributes take several values",
            ));
        }
        sqlx::query(
            "UPDATE assets.attributes SET name = COALESCE($2, name), description = COALESCE($3, description),
                    required = COALESCE($4, required), multiple = COALESCE($5, multiple),
                    options = COALESCE($6, options), position = COALESCE($7, position) WHERE id = $1",
        )
        .bind(id)
        .bind(b.name.as_deref().map(str::trim))
        .bind(b.description.as_deref().map(str::trim))
        .bind(b.required)
        .bind(b.multiple)
        .bind(b.options.clone().map(SqlJson))
        .bind(b.position)
        .execute(&self.db)
        .await?; // name taken -> 409
        Ok(())
    }

    async fn delete_attribute(&self, id: Uuid) -> ApiResult<()> {
        let mut tx = self.db.begin().await?;
        // The values go with it, in the type and its subtypes.
        sqlx::query(
            "UPDATE assets.objects SET data = data - $1::text
              WHERE data ? $1::text AND object_type_id IN (
                  WITH RECURSIVE sub AS (
                      SELECT object_type_id AS id FROM assets.attributes WHERE id = $1
                      UNION SELECT t.id FROM assets.object_types t JOIN sub ON t.parent_id = sub.id)
                  SELECT id FROM sub)",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM assets.attributes WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn query(
        &self,
        condition: Frag,
        order: Frag,
        start: i64,
        limit: i64,
    ) -> ApiResult<(Vec<ObjectOut>, i64)> {
        let mut qb = QueryBuilder::<Postgres>::new(format!(
            "SELECT {OBJECT_COLS}, count(*) OVER () AS total FROM assets.objects o WHERE "
        ));
        condition.render(&mut qb);
        order.render(&mut qb);
        qb.push(" LIMIT ")
            .push_bind(limit)
            .push(" OFFSET ")
            .push_bind(start);
        let mut tx = self.db.begin().await?;
        sqlx::query("SET LOCAL statement_timeout = '10s'")
            .execute(&mut *tx)
            .await?;
        let rows: Vec<ObjectRow> =
            qb.build_query_as()
                .fetch_all(&mut *tx)
                .await
                .map_err(|e| match &e {
                    sqlx::Error::Database(d) if d.code().as_deref() == Some("57014") => {
                        bad("the query took too long: narrow it down, for example with objectType")
                    }
                    _ => e.into(),
                })?;
        tx.commit().await?;
        let total = rows.first().map(|r| r.total).unwrap_or(0);
        Ok((rows.into_iter().map(|r| r.object).collect(), total))
    }

    async fn object(&self, id: Uuid) -> ApiResult<ObjectOut> {
        let sql = format!("SELECT {OBJECT_COLS} FROM assets.objects o WHERE o.id = $1");
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&self.db)
            .await?
            .ok_or(ApiError::NotFound)
    }

    async fn object_by_key(&self, project_id: Uuid, key: &str) -> ApiResult<Uuid> {
        let (prefix, n) = key
            .rsplit_once('-')
            .and_then(|(p, n)| Some((p.to_ascii_uppercase(), n.parse::<i32>().ok()?)))
            .ok_or(ApiError::NotFound)?;
        let row: Option<(Uuid,)> = sqlx::query_as(
            "SELECT o.id FROM assets.objects o JOIN assets.schemas sc ON sc.id = o.schema_id
              WHERE sc.project_id = $1 AND sc.key = $2 AND o.number = $3",
        )
        .bind(project_id)
        .bind(prefix)
        .bind(n)
        .fetch_optional(&self.db)
        .await?;
        Ok(row.ok_or(ApiError::NotFound)?.0)
    }

    async fn create_object(&self, type_id: Uuid, b: &ObjectBody, by: Uuid) -> ApiResult<Uuid> {
        check_name(&b.name, 255, "name")?;
        let attrs = self.attributes(type_id).await?;
        let (schema_id, project_id): (Uuid, Uuid) = sqlx::query_as(
            "SELECT sc.id, sc.project_id FROM assets.object_types t JOIN assets.schemas sc ON sc.id = t.schema_id WHERE t.id = $1",
        )
        .bind(type_id)
        .fetch_optional(&self.db)
        .await?
        .ok_or(ApiError::NotFound)?;
        let mut tx = self.db.begin().await?;
        let checked = validate::check(
            &mut tx,
            project_id,
            &attrs,
            b.data.clone().unwrap_or_default(),
            true,
        )
        .await?;
        let (number,): (i32,) = sqlx::query_as(
            "UPDATE assets.schemas SET next_number = next_number + 1 WHERE id = $1 RETURNING next_number - 1",
        )
        .bind(schema_id)
        .fetch_one(&mut *tx)
        .await?;
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO assets.objects (id, schema_id, object_type_id, number, name, data, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(schema_id)
        .bind(type_id)
        .bind(number)
        .bind(b.name.trim())
        .bind(SqlJson(Value::Object(checked.data)))
        .bind(by)
        .execute(&mut *tx)
        .await?;
        write_references(&mut tx, id, &checked.references, None).await?;
        history(
            &mut tx,
            id,
            None,
            "created",
            &Value::Null,
            &Value::String(b.name.trim().into()),
            by,
        )
        .await?;
        tx.commit().await?;
        Ok(id)
    }

    async fn update_object(&self, id: Uuid, b: &ObjectPatch, by: Uuid) -> ApiResult<()> {
        if let Some(n) = &b.name {
            check_name(n, 255, "name")?;
        }
        let mut tx = self.db.begin().await?;
        let row: Option<(Uuid, String, SqlJson<Value>, Uuid)> = sqlx::query_as(
            "SELECT o.object_type_id, o.name, o.data, sc.project_id FROM assets.objects o
               JOIN assets.schemas sc ON sc.id = o.schema_id WHERE o.id = $1 FOR UPDATE OF o",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let (type_id, old_name, SqlJson(old), project_id) = row.ok_or(ApiError::NotFound)?;
        let attrs = self.attributes(type_id).await?;
        let old = old.as_object().cloned().unwrap_or_default();
        let mut next = old.clone();
        for (k, v) in b.data.clone().unwrap_or_default() {
            if is_empty(&v) {
                next.remove(&k);
            } else {
                next.insert(k, v);
            }
        }
        let checked = validate::check(&mut tx, project_id, &attrs, next, true).await?;
        let name = b.name.as_deref().map(str::trim).unwrap_or(&old_name);
        sqlx::query(
            "UPDATE assets.objects SET name = $2, data = $3, updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .bind(name)
        .bind(SqlJson(Value::Object(checked.data.clone())))
        .execute(&mut *tx)
        .await?;
        // Only the reference attributes this change touched are rewritten.
        let touched: Vec<Uuid> = b
            .data
            .as_ref()
            .map(|d| d.keys().filter_map(|k| Uuid::parse_str(k).ok()).collect())
            .unwrap_or_default();
        let refs: Vec<(Uuid, Vec<Uuid>)> = checked
            .references
            .into_iter()
            .filter(|(a, _)| touched.contains(a))
            .collect();
        write_references(&mut tx, id, &refs, Some(&touched)).await?;
        if name != old_name {
            history(
                &mut tx,
                id,
                None,
                "name",
                &Value::String(old_name.clone()),
                &Value::String(name.into()),
                by,
            )
            .await?;
        }
        for a in &attrs {
            let k = a.id.to_string();
            let (before, after) = (old.get(&k), checked.data.get(&k));
            if before != after {
                let null = Value::Null;
                history(
                    &mut tx,
                    id,
                    Some(a.id),
                    &a.name,
                    before.unwrap_or(&null),
                    after.unwrap_or(&null),
                    by,
                )
                .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    async fn delete_object(&self, id: Uuid) -> ApiResult<()> {
        let mut tx = self.db.begin().await?;
        // References to it go too, out of the data of the objects that held them.
        let holders: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT from_object_id, attribute_id FROM assets.object_references WHERE to_object_id = $1",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        for (obj, attr) in holders {
            let k = attr.to_string();
            let (SqlJson(data),): (SqlJson<Value>,) =
                sqlx::query_as("SELECT data FROM assets.objects WHERE id = $1 FOR UPDATE")
                    .bind(obj)
                    .fetch_one(&mut *tx)
                    .await?;
            let mut data = data.as_object().cloned().unwrap_or_default();
            let me = Value::String(id.to_string());
            match data.get(&k).cloned() {
                Some(Value::Array(a)) => {
                    let rest: Vec<Value> = a.into_iter().filter(|x| *x != me).collect();
                    if rest.is_empty() {
                        data.remove(&k);
                    } else {
                        data.insert(k, Value::Array(rest));
                    }
                }
                Some(v) if v == me => {
                    data.remove(&k);
                }
                _ => {}
            }
            sqlx::query("UPDATE assets.objects SET data = $2, updated_at = now() WHERE id = $1")
                .bind(obj)
                .bind(SqlJson(Value::Object(data)))
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("DELETE FROM assets.objects WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn references(
        &self,
        id: Uuid,
        readable: &[Uuid],
    ) -> ApiResult<(Vec<ReferenceOut>, Vec<ReferenceOut>)> {
        let cols = "r.attribute_id, a.name AS attribute_name, o.id,
                    (SELECT os.key FROM assets.schemas os WHERE os.id = o.schema_id) || '-' || o.number AS key,
                    o.name, o.object_type_id";
        let out = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {cols} FROM assets.object_references r JOIN assets.attributes a ON a.id = r.attribute_id
               JOIN assets.objects o ON o.id = r.to_object_id
              WHERE r.from_object_id = $1 AND o.schema_id = ANY($2) ORDER BY a.position, lower(o.name)"
        )))
        .bind(id)
        .bind(readable)
        .fetch_all(&self.db)
        .await?;
        let inbound = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {cols} FROM assets.object_references r JOIN assets.attributes a ON a.id = r.attribute_id
               JOIN assets.objects o ON o.id = r.from_object_id
              WHERE r.to_object_id = $1 AND o.schema_id = ANY($2) ORDER BY lower(a.name), lower(o.name) LIMIT 500"
        )))
        .bind(id)
        .bind(readable)
        .fetch_all(&self.db)
        .await?;
        Ok((out, inbound))
    }

    async fn history(&self, id: Uuid) -> ApiResult<Vec<HistoryOut>> {
        Ok(sqlx::query_as(
            "SELECT h.id, h.attribute_id, h.field, h.from_value, h.to_value, h.changed_by,
                    (SELECT u.first_name || ' ' || u.last_name FROM users u WHERE u.id = h.changed_by) AS changed_by_name,
                    h.changed_at
               FROM assets.object_history h WHERE h.object_id = $1 ORDER BY h.changed_at DESC, h.id LIMIT 500",
        )
        .bind(id)
        .fetch_all(&self.db)
        .await?)
    }

    async fn linked_issues(
        &self,
        id: Uuid,
        user_id: Uuid,
        project_id: Uuid,
    ) -> ApiResult<Vec<LinkedIssueOut>> {
        let (role, _) = crate::security::authz::require_membership(
            &self.db,
            user_id,
            project_id,
            crate::security::authz::Role::Viewer,
        )
        .await?;
        let vis = crate::security::authz::visible_cards_sql("c", 3, 4);
        let sql = format!(
            "SELECT DISTINCT ON (c.id) c.id, w.key_prefix || '-' || c.number AS key,
                    (SELECT c.data ->> tf.slug FROM fields tf WHERE tf.workspace_id = c.workspace_id AND tf.is_title AND tf.deleted_at IS NULL
                        AND (tf.card_type_id IS NULL OR tf.card_type_id = c.card_type_id) LIMIT 1) AS title,
                    f.name AS field_name
               FROM fields f
               JOIN cards c ON c.workspace_id = f.workspace_id AND c.deleted_at IS NULL
                           AND (f.card_type_id IS NULL OR f.card_type_id = c.card_type_id)
               JOIN workspaces w ON w.id = c.workspace_id
              WHERE w.project_id = $1 AND f.type = 'asset' AND f.deleted_at IS NULL
                AND (CASE WHEN jsonb_typeof(c.data -> f.slug) = 'array' THEN (c.data -> f.slug) ? $2::text
                          ELSE (c.data ->> f.slug) = $2::text END)
                AND {vis}
              ORDER BY c.id LIMIT 200"
        );
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(project_id)
            .bind(id.to_string())
            .bind(role >= crate::security::authz::Role::Admin)
            .bind(user_id)
            .fetch_all(&self.db)
            .await?)
    }
}

#[derive(sqlx::FromRow)]
struct SchemaRank {
    #[sqlx(flatten)]
    schema: SchemaOut,
    rank: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct ObjectRow {
    #[sqlx(flatten)]
    object: ObjectOut,
    total: i64,
}

/// Writes the reference rows of `refs`. `only`: the attributes to replace (all when `None`).
async fn write_references(
    db: &mut sqlx::PgConnection,
    id: Uuid,
    refs: &[(Uuid, Vec<Uuid>)],
    only: Option<&[Uuid]>,
) -> ApiResult<()> {
    match only {
        Some(attrs) => {
            sqlx::query("DELETE FROM assets.object_references WHERE from_object_id = $1 AND attribute_id = ANY($2)")
                .bind(id)
                .bind(attrs)
                .execute(&mut *db)
                .await?;
        }
        None => {
            sqlx::query("DELETE FROM assets.object_references WHERE from_object_id = $1")
                .bind(id)
                .execute(&mut *db)
                .await?;
        }
    }
    for (attr, targets) in refs {
        sqlx::query(
            "INSERT INTO assets.object_references (from_object_id, attribute_id, to_object_id)
             SELECT $1, $2, unnest($3::uuid[]) ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(attr)
        .bind(targets)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

async fn history(
    db: &mut sqlx::PgConnection,
    object: Uuid,
    attribute: Option<Uuid>,
    field: &str,
    from: &Value,
    to: &Value,
    by: Uuid,
) -> ApiResult<()> {
    let opt = |v: &Value| (!v.is_null()).then(|| SqlJson(v.clone()));
    sqlx::query(
        "INSERT INTO assets.object_history (id, object_id, attribute_id, field, from_value, to_value, changed_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(Uuid::new_v4())
    .bind(object)
    .bind(attribute)
    .bind(field.chars().take(100).collect::<String>())
    .bind(opt(from))
    .bind(opt(to))
    .bind(by)
    .execute(db)
    .await?;
    Ok(())
}
