//! Checks attribute values against their attributes before an object is written.

use chrono::{DateTime, NaiveDate};
use serde_json::{Map, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use super::AttributeOut;
use crate::error::{ApiError, ApiResult};

fn bad(msg: impl Into<String>) -> ApiError {
    ApiError::BadRequest(msg.into())
}

/// Empty values (`null`, `""`, `[]`) mean "not set": they are left out, as for issues.
pub fn is_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    }
}

fn strings(v: &Value, name: &str) -> ApiResult<Vec<String>> {
    match v {
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(a) if a.len() <= 200 => a
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| bad(format!("{name}: expected text values")))
            })
            .collect(),
        _ => Err(bad(format!("{name}: expected a text or a list of them"))),
    }
}

fn ids(v: &Value, name: &str) -> ApiResult<Vec<Uuid>> {
    strings(v, name)?
        .iter()
        .map(|s| Uuid::parse_str(s).map_err(|_| bad(format!("{name}: expected ids"))))
        .collect()
}

/// The checked data, and the objects each `reference` attribute points at.
pub struct Checked {
    pub data: Map<String, Value>,
    pub references: Vec<(Uuid, Vec<Uuid>)>,
}

/// Checks `data` (by attribute id) against the attributes of the object's type. `require` also
/// checks that every required attribute has a value (on create, and on the final data of an
/// update).
pub async fn check(
    db: &mut PgConnection,
    project_id: Uuid,
    attrs: &[AttributeOut],
    data: Map<String, Value>,
    require: bool,
) -> ApiResult<Checked> {
    if data.len() > 200 || Value::Object(data.clone()).to_string().len() > 256 * 1024 {
        return Err(bad("object data too large"));
    }
    let mut out = Map::new();
    let mut references = vec![];
    let (mut users, mut issues) = (vec![], vec![]);
    for (key, v) in data {
        let a = Uuid::parse_str(&key)
            .ok()
            .and_then(|id| attrs.iter().find(|a| a.id == id))
            .ok_or_else(|| {
                bad(format!(
                    "unknown attribute `{}`",
                    key.chars().take(40).collect::<String>()
                ))
            })?;
        if is_empty(&v) {
            continue;
        }
        let name = a.name.as_str();
        let many = |n: usize| -> ApiResult<()> {
            if n > 1 && !a.multiple {
                return Err(bad(format!("{name}: only one value allowed")));
            }
            Ok(())
        };
        match a.r#type.as_str() {
            "text" | "textarea" | "url" | "email" | "ipaddress" => {
                let s = v
                    .as_str()
                    .ok_or_else(|| bad(format!("{name}: expected text")))?;
                let max = if a.r#type == "textarea" { 20_000 } else { 500 };
                if s.chars().count() > max {
                    return Err(bad(format!("{name}: at most {max} characters")));
                }
                let ok = match a.r#type.as_str() {
                    "url" => s.starts_with("https://") || s.starts_with("http://"),
                    "email" => s.contains('@') && !s.contains(char::is_whitespace),
                    // An address, or a network in CIDR notation.
                    "ipaddress" => {
                        let (ip, prefix) = s.split_once('/').unwrap_or((s, ""));
                        ip.parse::<std::net::IpAddr>().is_ok()
                            && (prefix.is_empty() || prefix.parse::<u8>().is_ok_and(|p| p <= 128))
                    }
                    _ => true,
                };
                if !ok {
                    return Err(bad(format!("{name}: not a valid {}", a.r#type)));
                }
            }
            "number" => {
                if !v.as_f64().is_some_and(f64::is_finite) {
                    return Err(bad(format!("{name}: expected a number")));
                }
            }
            "boolean" => {
                if !v.is_boolean() {
                    return Err(bad(format!("{name}: expected true or false")));
                }
            }
            "date" => {
                if !v
                    .as_str()
                    .is_some_and(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok())
                {
                    return Err(bad(format!("{name}: expected a date (YYYY-MM-DD)")));
                }
            }
            "datetime" => {
                if !v
                    .as_str()
                    .is_some_and(|s| DateTime::parse_from_rfc3339(s).is_ok())
                {
                    return Err(bad(format!("{name}: expected a time (RFC 3339)")));
                }
            }
            "select" | "status" => {
                let vals = strings(&v, name)?;
                many(vals.len())?;
                if let Some(x) = vals.iter().find(|x| !a.options.0.contains(x)) {
                    return Err(bad(format!("{name}: `{x}` is not one of the options")));
                }
            }
            "user" => {
                let vals = ids(&v, name)?;
                many(vals.len())?;
                users.extend(vals);
            }
            "issue" => {
                let vals = ids(&v, name)?;
                many(vals.len())?;
                issues.extend(vals);
            }
            "reference" => {
                let mut vals = ids(&v, name)?;
                many(vals.len())?;
                vals.sort();
                vals.dedup();
                let (n,): (i64,) = sqlx::query_as(
                    "WITH RECURSIVE sub AS (
                         SELECT id FROM assets.object_types WHERE id = $1
                         UNION SELECT t.id FROM assets.object_types t JOIN sub ON t.parent_id = sub.id)
                     SELECT count(*) FROM assets.objects o JOIN assets.schemas sc ON sc.id = o.schema_id
                      WHERE o.id = ANY($2) AND sc.project_id = $3
                        AND ($1::uuid IS NULL OR o.object_type_id IN (SELECT id FROM sub))",
                )
                .bind(a.reference_type_id)
                .bind(&vals)
                .bind(project_id)
                .fetch_one(&mut *db)
                .await?;
                if n as usize != vals.len() {
                    return Err(bad(format!(
                        "{name}: a referenced object does not exist or has the wrong type"
                    )));
                }
                references.push((a.id, vals));
            }
            other => return Err(bad(format!("{name}: unknown attribute type {other}"))),
        }
        out.insert(key, v);
    }
    if !users.is_empty() {
        users.sort();
        users.dedup();
        let (n,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM project_members WHERE project_id = $1 AND user_id = ANY($2)",
        )
        .bind(project_id)
        .bind(&users)
        .fetch_one(&mut *db)
        .await?;
        if n as usize != users.len() {
            return Err(bad("a person is not a member of this project"));
        }
    }
    if !issues.is_empty() {
        issues.sort();
        issues.dedup();
        let (n,): (i64,) = sqlx::query_as(
            "SELECT count(*) FROM cards c JOIN workspaces w ON w.id = c.workspace_id
              WHERE c.id = ANY($1) AND w.project_id = $2 AND c.deleted_at IS NULL",
        )
        .bind(&issues)
        .bind(project_id)
        .fetch_one(&mut *db)
        .await?;
        if n as usize != issues.len() {
            return Err(bad("an issue does not exist in this project"));
        }
    }
    if require {
        if let Some(a) = attrs
            .iter()
            .find(|a| a.required && !out.contains_key(&a.id.to_string()))
        {
            return Err(bad(format!("{} is required", a.name)));
        }
    }
    Ok(Checked {
        data: out,
        references,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_values_are_unset() {
        assert!(is_empty(&json!(null)) && is_empty(&json!("")) && is_empty(&json!([])));
        assert!(!is_empty(&json!(0)) && !is_empty(&json!(false)));
    }
}
