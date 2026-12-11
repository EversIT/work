//! The query language: Jira-style queries over issues (`project = WEB AND status != Done
//! ORDER BY priority DESC`). `syntax` parses text into a tree, `catalog` loads what a project's
//! queries can name, and `compile` turns the tree into SQL with bound values.

pub mod aql;
pub mod catalog;
pub mod compile;
pub mod dates;
pub mod syntax;

pub use catalog::{Caller, Catalog};
pub use compile::{Compiler, Frag};
pub use syntax::QueryError;

/// A query compiled against a catalog: the condition (if any) and the ORDER BY clause.
pub struct Compiled {
    pub condition: Option<Frag>,
    /// ` ORDER BY ...`, ending in a stable tie-break.
    pub order: Frag,
    /// Whether the query asked for an order (otherwise `order` is the default one).
    pub has_order: bool,
}

pub fn compile(cat: &Catalog, src: &str) -> Result<Compiled, QueryError> {
    let q = syntax::parse(src)?;
    let c = Compiler::new(cat);
    Ok(Compiled {
        condition: q.expr.as_ref().map(|e| c.expr(e)).transpose()?,
        order: c.order(&q.order)?,
        has_order: !q.order.is_empty(),
    })
}

impl From<QueryError> for crate::error::ApiError {
    fn from(e: QueryError) -> Self {
        crate::error::ApiError::BadRequest(format!("invalid query: {e}"))
    }
}

/// The catalog of a project as the caller sees it (they must be a member).
pub async fn catalog_for(
    db: &sqlx::PgPool,
    user_id: uuid::Uuid,
    project_id: uuid::Uuid,
) -> crate::error::ApiResult<Catalog> {
    use crate::security::authz::{require_membership, Role};
    let (role, restricted) = require_membership(db, user_id, project_id, Role::Viewer).await?;
    Catalog::load(
        db,
        project_id,
        Caller {
            user_id,
            admin: role >= Role::Admin,
            restricted,
        },
    )
    .await
}
