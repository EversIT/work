//! Turns a parsed query into SQL over `cards c`, using the catalog of one project.
//!
//! As in the JSON filter engine, nothing from the query text is concatenated into SQL: names are
//! resolved against the catalog, values are bound, and SQL text only comes from this file.
//! Every condition is wrapped in `COALESCE(.., false)`, so `NOT` never meets SQL's NULL and
//! means plain "not".

use chrono::{DateTime, Duration, Utc};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use super::catalog::{Catalog, Field};
use super::dates::{self, When};
use super::syntax::{
    Clause, ClauseKind, CmpOp, Expr, Ident, Operand, Order, Pred, QueryError, Span, Value,
};

// ---- SQL fragments with their bound values ------------------------------------------------------

#[derive(Debug, Clone)]
pub(super) enum Bind {
    Text(String),
    Texts(Vec<String>),
    Uuids(Vec<Uuid>),
    Uuid(Uuid),
    F64(f64),
    F64s(Vec<f64>),
    Ts(DateTime<Utc>),
    I32(i32),
    I32s(Vec<i32>),
}

#[derive(Debug, Clone)]
enum Piece {
    Sql(String),
    Bind(Bind),
}

/// A piece of SQL and its parameters, in order. Rendered into a `QueryBuilder` at the end, so
/// pieces can be built, combined and negated before their placeholders are numbered.
#[derive(Debug, Clone, Default)]
pub struct Frag(Vec<Piece>);

impl Frag {
    pub(super) fn sql(s: &str) -> Self {
        Frag(vec![Piece::Sql(s.to_owned())])
    }

    pub(super) fn s(mut self, s: &str) -> Self {
        self.0.push(Piece::Sql(s.to_owned()));
        self
    }

    pub(super) fn b(mut self, b: Bind) -> Self {
        self.0.push(Piece::Bind(b));
        self
    }

    pub(super) fn f(mut self, other: Frag) -> Self {
        self.0.extend(other.0);
        self
    }

    pub(super) fn not(self) -> Frag {
        Frag::sql("NOT (").f(self).s(")")
    }

    fn join(parts: Vec<Frag>, op: &str) -> Frag {
        match parts.len() {
            0 => Frag::sql(if op == " OR " { "FALSE" } else { "TRUE" }),
            1 => parts.into_iter().next().unwrap(),
            _ => {
                let mut out = Frag::sql("(");
                for (i, p) in parts.into_iter().enumerate() {
                    if i > 0 {
                        out = out.s(op);
                    }
                    out = out.f(p);
                }
                out.s(")")
            }
        }
    }

    pub(super) fn or(parts: Vec<Frag>) -> Frag {
        Frag::join(parts, " OR ")
    }

    pub(super) fn and(parts: Vec<Frag>) -> Frag {
        Frag::join(parts, " AND ")
    }

    /// A condition that holds for every row.
    pub fn sql_true() -> Frag {
        Frag::sql("TRUE")
    }

    /// All of the conditions.
    pub fn and_all(parts: Vec<Frag>) -> Frag {
        Frag::and(parts)
    }

    /// `col = ANY(ids)`, for a column named by the caller's own code.
    pub fn in_uuids(col: &'static str, ids: Vec<Uuid>) -> Frag {
        Frag::sql(&format!("{col} = ANY("))
            .b(Bind::Uuids(ids))
            .s(")")
    }

    /// `col = id`, for a column named by the caller's own code.
    pub fn eq_uuid(col: &'static str, id: Uuid) -> Frag {
        Frag::sql(&format!("{col} = ")).b(Bind::Uuid(id))
    }

    pub fn render(self, qb: &mut QueryBuilder<Postgres>) {
        for p in self.0 {
            match p {
                Piece::Sql(s) => {
                    qb.push(s);
                }
                Piece::Bind(b) => {
                    match b {
                        Bind::Text(v) => qb.push_bind(v),
                        Bind::Texts(v) => qb.push_bind(v),
                        Bind::Uuids(v) => qb.push_bind(v),
                        Bind::Uuid(v) => qb.push_bind(v),
                        Bind::F64(v) => qb.push_bind(v),
                        Bind::F64s(v) => qb.push_bind(v),
                        Bind::Ts(v) => qb.push_bind(v),
                        Bind::I32(v) => qb.push_bind(v),
                        Bind::I32s(v) => qb.push_bind(v),
                    };
                }
            }
        }
    }

    #[cfg(test)]
    pub fn debug_sql(&self) -> String {
        let mut n = 0;
        self.0
            .iter()
            .map(|p| match p {
                Piece::Sql(s) => s.clone(),
                Piece::Bind(_) => {
                    n += 1;
                    format!("${n}")
                }
            })
            .collect()
    }
}

// ---- fields --------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sys {
    Project,
    Key,
    Type,
    Status,
    StatusCategory,
    List,
    Space,
    Sprint,
    Component,
    Release,
    Parent,
    Created,
    Updated,
    Creator,
    Text,
    Comment,
    LinkType,
}

/// The system fields with their names (the first is the canonical one) and a short description.
pub const SYSTEM_FIELDS: &[(Sys, &[&str])] = &[
    (Sys::Project, &["project", "projekt"]),
    (Sys::Key, &["key", "issuekey", "issue", "id"]),
    (Sys::Type, &["type", "issuetype", "typ"]),
    (Sys::Status, &["status"]),
    (Sys::StatusCategory, &["statusCategory", "kategorie"]),
    (Sys::List, &["list", "board", "liste"]),
    (Sys::Space, &["space", "bereich"]),
    (Sys::Sprint, &["sprint"]),
    (Sys::Component, &["component", "komponente"]),
    (Sys::Release, &["release", "fixVersion", "version"]),
    (Sys::Parent, &["parent", "eltern"]),
    (Sys::Created, &["created", "createdDate", "erstellt"]),
    (Sys::Updated, &["updated", "updatedDate", "aktualisiert"]),
    (Sys::Creator, &["creator", "createdBy", "ersteller"]),
    (Sys::Text, &["text"]),
    (Sys::Comment, &["comment", "kommentar"]),
    (Sys::LinkType, &["issueLinkType", "linkType"]),
];

/// Fields found through the flag their card type gives them, whatever their slug.
const ROLE_FIELDS: &[(&str, &[&str])] = &[
    ("title", &["summary", "title", "zusammenfassung"]),
    ("description", &["description", "beschreibung"]),
    ("assignee", &["assignee", "bearbeiter"]),
];

/// All fields of the catalog that share a slug and a type, and where they apply.
#[derive(Debug, Clone)]
pub struct Group {
    pub slug: String,
    pub ty: String,
    pub multiple: bool,
    pub items: Vec<String>,
    /// Card types the field belongs to ...
    pub card_types: Vec<Uuid>,
    /// ... and workspaces where it is a field of every card type.
    pub workspaces: Vec<Uuid>,
    /// Asset attributes: the object types the attribute applies to (its own and the subtypes).
    pub object_types: Vec<Uuid>,
    /// Where the values are: `c.data` for issues, `o.data` for asset objects.
    pub data: &'static str,
}

#[derive(Debug, Clone)]
pub enum Resolved {
    Sys(Sys),
    Custom(String, Vec<Group>),
}

fn groups_of<'a>(fields: impl Iterator<Item = &'a Field>) -> Vec<Group> {
    let mut out: Vec<Group> = vec![];
    for f in fields {
        let g = match out.iter_mut().find(|g| g.slug == f.slug && g.ty == f.ty) {
            Some(g) => g,
            None => {
                out.push(Group {
                    slug: f.slug.clone(),
                    ty: f.ty.clone(),
                    multiple: false,
                    items: vec![],
                    card_types: vec![],
                    workspaces: vec![],
                    object_types: vec![],
                    data: "c.data",
                });
                out.last_mut().unwrap()
            }
        };
        g.multiple |= f.multiple;
        for i in &f.items {
            if !g.items.contains(i) {
                g.items.push(i.clone());
            }
        }
        match f.card_type_id {
            Some(t) => g.card_types.push(t),
            None => g.workspaces.push(f.workspace_id),
        }
    }
    out
}

pub fn resolve(cat: &Catalog, field: &Ident) -> Result<Resolved, QueryError> {
    let name = field.name.trim();
    for (sys, names) in SYSTEM_FIELDS {
        if names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return Ok(Resolved::Sys(*sys));
        }
    }
    for (role, names) in ROLE_FIELDS {
        if names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            let groups = groups_of(cat.fields.iter().filter(|f| match *role {
                "title" => f.is_title,
                "description" => f.is_description,
                _ => f.is_assignee,
            }));
            if !groups.is_empty() {
                return Ok(Resolved::Custom(name.to_owned(), groups));
            }
        }
    }
    let by_slug = groups_of(
        cat.fields
            .iter()
            .filter(|f| f.slug.eq_ignore_ascii_case(name)),
    );
    if !by_slug.is_empty() {
        return Ok(Resolved::Custom(name.to_owned(), by_slug));
    }
    let by_name = groups_of(
        cat.fields
            .iter()
            .filter(|f| f.name.eq_ignore_ascii_case(name)),
    );
    if !by_name.is_empty() {
        return Ok(Resolved::Custom(name.to_owned(), by_name));
    }
    Err(QueryError::at(
        field.span,
        format!("there is no field `{name}`"),
    ))
}

// ---- conditions ----------------------------------------------------------------------------------

/// A clause in a normal form: membership (=, !=, IN, NOT IN, with EMPTY folded in), an ordering
/// comparison, a text match or an emptiness test.
pub(super) enum Cond<'q> {
    In {
        negated: bool,
        values: Vec<&'q Value>,
        empty: bool,
    },
    Cmp(CmpOp, &'q Value),
    Like(bool, &'q Value),
    Empty(bool),
}

pub(super) fn values_of(op: &Operand) -> Vec<&Value> {
    match op {
        Operand::One(v) => vec![v],
        Operand::List(v, _) => v.iter().collect(),
    }
}

pub(super) fn fold_membership(negated: bool, all: Vec<&Value>) -> Cond<'_> {
    let empty = all.iter().any(|v| matches!(v, Value::Empty(_)));
    let values: Vec<&Value> = all
        .into_iter()
        .filter(|v| !matches!(v, Value::Empty(_)))
        .collect();
    if values.is_empty() {
        Cond::Empty(negated)
    } else {
        Cond::In {
            negated,
            values,
            empty,
        }
    }
}

pub(super) fn normalize(kind: &ClauseKind) -> Cond<'_> {
    let membership = fold_membership;
    match kind {
        ClauseKind::Cmp(CmpOp::Eq, v) => membership(false, vec![v]),
        ClauseKind::Cmp(CmpOp::Ne, v) => membership(true, vec![v]),
        ClauseKind::Cmp(CmpOp::Like, v) => Cond::Like(false, v),
        ClauseKind::Cmp(CmpOp::NotLike, v) => Cond::Like(true, v),
        ClauseKind::Cmp(op, v) => Cond::Cmp(*op, v),
        ClauseKind::In { negated, values } => membership(*negated, values_of(values)),
        ClauseKind::Empty { negated } => Cond::Empty(*negated),
        // History clauses are compiled separately.
        ClauseKind::Was { .. } | ClauseKind::Changed { .. } => Cond::Empty(false),
    }
}

/// The semantics: `a = x` / `a IN (x, EMPTY)` match the values (or no value); `a != x` /
/// `a NOT IN (..)` match issues that have a value and it is none of them.
pub(super) fn membership(negated: bool, matches: Frag, has_empty: bool, empty: Frag) -> Frag {
    if negated {
        Frag::and(vec![matches.not(), empty.not()])
    } else if has_empty {
        Frag::or(vec![matches, empty])
    } else {
        matches
    }
}

pub(super) fn lit(v: &Value) -> Option<(&str, Span)> {
    match v {
        Value::Lit { text, span, .. } => Some((text.as_str(), *span)),
        _ => None,
    }
}

pub(super) fn err(span: Span, msg: impl Into<String>) -> QueryError {
    QueryError::at(span, msg)
}

/// `*` and `?` are wildcards; everything else in a `~` pattern is literal.
pub(super) fn like_pattern(s: &str) -> String {
    let escaped = s
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
        .replace('*', "%")
        .replace('?', "_");
    format!("%{escaped}%")
}

/// Words for a full-text search, each matched as a prefix (`deplo` finds "deployment").
pub(super) fn ts_query(s: &str, span: Span) -> Result<String, QueryError> {
    let words: Vec<String> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(20)
        .map(|w| format!("{}:*", w.to_lowercase()))
        .collect();
    if words.is_empty() {
        return Err(err(span, "search for at least one word"));
    }
    Ok(words.join(" & "))
}

const LINK_TYPES: &[(&str, &str, bool)] = &[
    ("blocks", "blocks", false),
    ("is blocked by", "blocks", true),
    ("duplicates", "duplicates", false),
    ("is duplicated by", "duplicates", true),
    ("relates", "relates", false),
    ("relates to", "relates", false),
    ("clones", "clones", false),
    ("is cloned by", "clones", true),
];

pub struct Compiler<'a> {
    pub cat: &'a Catalog,
    workspace_ids: Vec<Uuid>,
}

impl<'a> Compiler<'a> {
    pub fn new(cat: &'a Catalog) -> Self {
        Compiler {
            cat,
            workspace_ids: cat.workspaces.iter().map(|w| w.id).collect(),
        }
    }

    pub fn expr(&self, e: &Expr) -> Result<Frag, QueryError> {
        Ok(match e {
            Expr::And(parts) => Frag::and(
                parts
                    .iter()
                    .map(|p| self.expr(p))
                    .collect::<Result<_, _>>()?,
            ),
            Expr::Or(parts) => Frag::or(
                parts
                    .iter()
                    .map(|p| self.expr(p))
                    .collect::<Result<_, _>>()?,
            ),
            Expr::Not(inner) => self.expr(inner)?.not(),
            Expr::Clause(c) => Frag::sql("COALESCE(").f(self.clause(c)?).s(", false)"),
        })
    }

    fn clause(&self, c: &Clause) -> Result<Frag, QueryError> {
        let field = resolve(self.cat, &c.field)?;
        match &c.kind {
            ClauseKind::Was {
                negated,
                values,
                preds,
            } => {
                let f = self.was(&field, c, values, preds)?;
                return Ok(if *negated { f.not() } else { f });
            }
            ClauseKind::Changed { preds } => return self.changed(&field, c, preds),
            _ => {}
        }
        let cond = normalize(&c.kind);
        match field {
            Resolved::Sys(sys) => self.system(sys, c, cond),
            Resolved::Custom(name, groups) => {
                let mut parts = vec![];
                for g in &groups {
                    let scope = scope(g);
                    parts.push(Frag::and(vec![scope, self.custom(&name, g, c, &cond)?]));
                }
                Ok(Frag::or(parts))
            }
        }
    }

    // ---- value resolution ----------------------------------------------------------------------

    pub(super) fn when(&self, v: &Value) -> Result<When, QueryError> {
        match v {
            Value::Lit { text, span, .. } => dates::literal(text, self.cat.now).ok_or_else(|| {
                err(
                    *span,
                    format!("`{text}` is not a date: use 2026-12-31, \"2026-12-31 14:00\", -7d or a function such as startOfWeek()"),
                )
            }),
            Value::Func { name, args, span } => {
                let arg = match args.as_slice() {
                    [] => None,
                    [a] => Some(lit(a).ok_or_else(|| err(a.span(), "expected an offset such as -1"))?.0),
                    _ => return Err(err(*span, format!("{name}() takes at most one argument"))),
                };
                match dates::function(name, arg, self.cat.now) {
                    Ok(Some(t)) => Ok(When::At(t)),
                    Ok(None) => Err(err(*span, format!("{name}() is not a date function"))),
                    Err(m) => Err(err(*span, m)),
                }
            }
            Value::Empty(span) => Err(err(*span, "EMPTY is not a date")),
        }
    }

    pub(super) fn users(&self, values: &[&Value]) -> Result<Vec<Uuid>, QueryError> {
        let mut out = vec![];
        for v in values {
            match v {
                Value::Func { name, args, span } if name.eq_ignore_ascii_case("currentUser") => {
                    if !args.is_empty() {
                        return Err(err(*span, "currentUser() takes no argument"));
                    }
                    out.push(self.cat.me);
                }
                Value::Lit { text, span, .. } => out.push(self.user(text, *span)?),
                other => {
                    return Err(err(
                        other.span(),
                        "expected a user, such as currentUser() or an email address",
                    ))
                }
            }
        }
        Ok(out)
    }

    fn user(&self, text: &str, span: Span) -> Result<Uuid, QueryError> {
        let t = text.trim();
        if let Ok(id) = Uuid::parse_str(t) {
            if self.cat.users.iter().any(|u| u.id == id) {
                return Ok(id);
            }
        }
        let pick = |hits: Vec<Uuid>| -> Option<Result<Uuid, QueryError>> {
            match hits.len() {
                0 => None,
                1 => Some(Ok(hits[0])),
                _ => Some(Err(err(
                    span,
                    format!("`{t}` matches more than one person: use the email address"),
                ))),
            }
        };
        let u = &self.cat.users;
        let found = pick(
            u.iter()
                .filter(|u| u.email.eq_ignore_ascii_case(t))
                .map(|u| u.id)
                .collect(),
        )
        .or_else(|| {
            pick(
                u.iter()
                    .filter(|u| u.full_name().eq_ignore_ascii_case(t))
                    .map(|u| u.id)
                    .collect(),
            )
        })
        .or_else(|| {
            pick(
                u.iter()
                    .filter(|u| {
                        u.first_name.eq_ignore_ascii_case(t) || u.last_name.eq_ignore_ascii_case(t)
                    })
                    .map(|u| u.id)
                    .collect(),
            )
        });
        found.unwrap_or_else(|| {
            Err(err(
                span,
                format!("there is no member `{t}` in this project"),
            ))
        })
    }

    /// Issue keys (`WEB-12`) as (prefix, number) pairs, checked against the project's workspaces.
    pub(super) fn keys(&self, values: &[&Value]) -> Result<(Vec<String>, Vec<i32>), QueryError> {
        let (mut prefixes, mut numbers) = (vec![], vec![]);
        for v in values {
            let (text, span) =
                lit(v).ok_or_else(|| err(v.span(), "expected an issue key such as WEB-12"))?;
            let (p, n) = text
                .rsplit_once('-')
                .and_then(|(p, n)| Some((p.to_ascii_uppercase(), n.parse::<i32>().ok()?)))
                .ok_or_else(|| err(span, format!("`{text}` is not an issue key such as WEB-12")))?;
            if !self.cat.workspaces.iter().any(|w| w.key == p) {
                return Err(err(span, format!("there is no project with the key `{p}`")));
            }
            prefixes.push(p);
            numbers.push(n);
        }
        Ok((prefixes, numbers))
    }

    /// The ids of the issues with these keys, as a sub-select.
    fn key_ids(&self, prefixes: Vec<String>, numbers: Vec<i32>) -> Frag {
        Frag::sql("(SELECT k.id FROM cards k JOIN workspaces kw ON kw.id = k.workspace_id JOIN unnest(")
            .b(Bind::Texts(prefixes))
            .s("::text[], ")
            .b(Bind::I32s(numbers))
            .s("::int[]) u(p, n) ON kw.key_prefix = u.p AND k.number = u.n WHERE k.workspace_id = ANY(")
            .b(Bind::Uuids(self.workspace_ids.clone()))
            .s(") AND k.deleted_at IS NULL)")
    }

    /// `linkedIssues(WEB-1)` or `linkedIssues(WEB-1, "is blocked by")`, as a sub-select of ids.
    fn linked_issues(&self, args: &[Value], span: Span) -> Result<Frag, QueryError> {
        let (key, kind) = match args {
            [k] => (k, None),
            [k, t] => (k, Some(t)),
            _ => {
                return Err(err(
                    span,
                    "linkedIssues() takes an issue key and optionally a link type",
                ))
            }
        };
        let (p, n) = self.keys(&[key])?;
        let src = self.key_ids(p, n);
        let (types, inward) = match kind {
            None => (
                LINK_TYPES
                    .iter()
                    .map(|l| l.1.to_owned())
                    .collect::<Vec<_>>(),
                None,
            ),
            Some(t) => {
                let (text, tspan) = lit(t).ok_or_else(|| err(t.span(), "expected a link type"))?;
                let l = LINK_TYPES
                    .iter()
                    .find(|l| l.0.eq_ignore_ascii_case(text))
                    .ok_or_else(|| {
                        err(
                            tspan,
                            format!("`{text}` is not a link type ({})", link_type_names()),
                        )
                    })?;
                (vec![l.1.to_owned()], Some(l.2))
            }
        };
        // Outward: the key's issue is the source ("WEB-1 blocks X" gives X).
        let outward =
            Frag::sql("SELECT l.target_card_id FROM card_links l WHERE l.source_card_id IN ")
                .f(src.clone())
                .s(" AND l.link_type = ANY(")
                .b(Bind::Texts(types.clone()))
                .s(")");
        let inward_q =
            Frag::sql("SELECT l.source_card_id FROM card_links l WHERE l.target_card_id IN ")
                .f(src)
                .s(" AND l.link_type = ANY(")
                .b(Bind::Texts(types))
                .s(")");
        Ok(match inward {
            Some(false) => Frag::sql("(").f(outward).s(")"),
            Some(true) => Frag::sql("(").f(inward_q).s(")"),
            None => Frag::sql("(").f(outward).s(" UNION ").f(inward_q).s(")"),
        })
    }

    /// Issues named by keys and `linkedIssues()` calls, as a condition on `id_expr`.
    pub(super) fn issue_match(&self, id_expr: &str, values: &[&Value]) -> Result<Frag, QueryError> {
        let mut parts = vec![];
        let mut plain = vec![];
        for v in values {
            match v {
                Value::Func { name, args, span } if name.eq_ignore_ascii_case("linkedIssues") => {
                    parts.push(
                        Frag::sql(&format!("{id_expr} IN ")).f(self.linked_issues(args, *span)?),
                    );
                }
                Value::Func { name, span, .. } => {
                    return Err(err(*span, format!("{name}() does not give issues")));
                }
                other => plain.push(*other),
            }
        }
        if !plain.is_empty() {
            let (p, n) = self.keys(&plain)?;
            parts.push(Frag::sql(&format!("{id_expr} IN ")).f(self.key_ids(p, n)));
        }
        Ok(Frag::or(parts))
    }

    fn named<T>(
        &self,
        values: &[&Value],
        what: &str,
        all: &[T],
        matches: impl Fn(&T, &str) -> bool,
        id: impl Fn(&T) -> Uuid,
    ) -> Result<Vec<Uuid>, QueryError> {
        let mut out = vec![];
        for v in values {
            let (text, span) =
                lit(v).ok_or_else(|| err(v.span(), format!("expected the name of a {what}")))?;
            let hits: Vec<Uuid> = all.iter().filter(|x| matches(x, text)).map(&id).collect();
            if hits.is_empty() {
                return Err(err(span, format!("there is no {what} `{text}`")));
            }
            out.extend(hits);
        }
        Ok(out)
    }

    fn stages(&self, values: &[&Value]) -> Result<Vec<Uuid>, QueryError> {
        self.named(
            values,
            "status",
            &self.cat.stages,
            |s, t| s.name.eq_ignore_ascii_case(t.trim()),
            |s| s.id,
        )
    }

    fn sprints(&self, values: &[&Value]) -> Result<Vec<Uuid>, QueryError> {
        let mut out = vec![];
        for v in values {
            match v {
                Value::Func { name, args, span } => {
                    let state = match name.to_ascii_lowercase().as_str() {
                        "opensprints" => "active",
                        "closedsprints" => "completed",
                        "futuresprints" => "planned",
                        _ => return Err(err(*span, format!("{name}() does not give sprints"))),
                    };
                    if !args.is_empty() {
                        return Err(err(*span, format!("{name}() takes no argument")));
                    }
                    out.extend(
                        self.cat
                            .sprints
                            .iter()
                            .filter(|s| s.state == state)
                            .map(|s| s.id),
                    );
                    // No such sprint: the condition matches nothing, it is not a mistake.
                    out.push(Uuid::nil());
                }
                other => out.extend(self.named(
                    &[*other],
                    "sprint",
                    &self.cat.sprints,
                    |s, t| s.name.eq_ignore_ascii_case(t.trim()) || s.id.to_string() == t.trim(),
                    |s| s.id,
                )?),
            }
        }
        Ok(out)
    }

    fn releases(&self, values: &[&Value]) -> Result<Vec<Uuid>, QueryError> {
        let mut out = vec![];
        for v in values {
            match v {
                Value::Func { name, args, span } => {
                    let released = match name.to_ascii_lowercase().as_str() {
                        "releasedreleases" => true,
                        "unreleasedreleases" => false,
                        _ => return Err(err(*span, format!("{name}() does not give releases"))),
                    };
                    if !args.is_empty() {
                        return Err(err(*span, format!("{name}() takes no argument")));
                    }
                    out.extend(
                        self.cat
                            .releases
                            .iter()
                            .filter(|r| r.released == released)
                            .map(|r| r.id),
                    );
                    // No such release: the condition matches nothing, it is not a mistake.
                    out.push(Uuid::nil());
                }
                other => out.extend(self.named(
                    &[*other],
                    "release",
                    &self.cat.releases,
                    |r, t| r.name.eq_ignore_ascii_case(t.trim()),
                    |r| r.id,
                )?),
            }
        }
        Ok(out)
    }

    fn status_categories(&self, values: &[&Value]) -> Result<Vec<Uuid>, QueryError> {
        let mut out = vec![];
        for v in values {
            let (text, span) = lit(v).ok_or_else(|| err(v.span(), "expected a status category"))?;
            let cat = match text.trim().to_lowercase().as_str() {
                "to do" | "todo" | "new" | "zu erledigen" | "offen" => 0,
                "in progress" | "indeterminate" | "in arbeit" => 1,
                "done" | "complete" | "completed" | "erledigt" | "fertig" => 2,
                _ => {
                    return Err(err(
                        span,
                        format!(
                        "`{text}` is not a status category: use \"To Do\", \"In Progress\" or Done"
                    ),
                    ))
                }
            };
            out.extend(
                self.cat
                    .stages
                    .iter()
                    .filter(|s| match cat {
                        0 => s.first && !s.is_completed,
                        1 => !s.first && !s.is_completed,
                        _ => s.is_completed,
                    })
                    .map(|s| s.id),
            );
            out.push(Uuid::nil());
        }
        Ok(out)
    }

    pub(super) fn no_func(&self, values: &[&Value]) -> Result<(), QueryError> {
        match values.iter().find(|v| matches!(v, Value::Func { .. })) {
            Some(Value::Func { name, span, .. }) => Err(err(
                *span,
                format!("{name}() cannot be used with this field"),
            )),
            _ => Ok(()),
        }
    }

    // ---- system fields -------------------------------------------------------------------------

    fn system(&self, sys: Sys, c: &Clause, cond: Cond) -> Result<Frag, QueryError> {
        let fname = &c.field.name;
        let unsupported = |what: &str| {
            err(
                c.span,
                format!("{what} cannot be used with the field `{fname}`"),
            )
        };
        let in_lists = |cond_sql: Frag| {
            Frag::sql("EXISTS (SELECT 1 FROM card_lists x WHERE x.card_id = c.id AND ")
                .f(cond_sql)
                .s(")")
        };
        let not_in_lists =
            Frag::sql("NOT EXISTS (SELECT 1 FROM card_lists x WHERE x.card_id = c.id)");
        match sys {
            Sys::Project | Sys::Type => {
                let (col, ids) = match &cond {
                    Cond::In { values, .. } => {
                        self.no_func(values)?;
                        if sys == Sys::Project {
                            (
                                "c.workspace_id",
                                self.named(
                                    values,
                                    "project",
                                    &self.cat.workspaces,
                                    |w, t| {
                                        w.key.eq_ignore_ascii_case(t.trim())
                                            || w.name.eq_ignore_ascii_case(t.trim())
                                    },
                                    |w| w.id,
                                )?,
                            )
                        } else {
                            (
                                "c.card_type_id",
                                self.named(
                                    values,
                                    "issue type",
                                    &self.cat.card_types,
                                    |t, n| t.name.eq_ignore_ascii_case(n.trim()),
                                    |t| t.id,
                                )?,
                            )
                        }
                    }
                    Cond::Empty(_) => return Err(unsupported("EMPTY")),
                    Cond::Cmp(op, _) => return Err(unsupported(&format!("`{}`", op.symbol()))),
                    Cond::Like(..) => return Err(unsupported("`~`")),
                };
                let Cond::In { negated, .. } = cond else {
                    unreachable!()
                };
                let m = Frag::sql(&format!("{col} = ANY("))
                    .b(Bind::Uuids(ids))
                    .s(")");
                Ok(if negated { m.not() } else { m })
            }
            Sys::Key => match cond {
                Cond::In {
                    negated, values, ..
                } => {
                    let m = self.issue_match("c.id", &values)?;
                    Ok(if negated { m.not() } else { m })
                }
                Cond::Cmp(op, v) => {
                    let (p, n) = self.keys(&[v])?;
                    let ws = self
                        .cat
                        .workspaces
                        .iter()
                        .find(|w| w.key == p[0])
                        .unwrap()
                        .id;
                    Ok(Frag::sql("(c.workspace_id = ")
                        .b(Bind::Uuid(ws))
                        .s(&format!(" AND c.number {} ", op.symbol()))
                        .b(Bind::I32(n[0]))
                        .s(")"))
                }
                Cond::Empty(_) => Err(unsupported("EMPTY")),
                Cond::Like(..) => Err(unsupported("`~`")),
            },
            Sys::Status | Sys::StatusCategory | Sys::List | Sys::Space | Sys::Sprint => {
                let empty = match sys {
                    Sys::Sprint => Frag::sql(
                        "NOT EXISTS (SELECT 1 FROM card_lists x WHERE x.card_id = c.id AND x.sprint_id IS NOT NULL)",
                    ),
                    _ => not_in_lists.clone(),
                };
                match cond {
                    Cond::Empty(negated) => Ok(if negated { empty.not() } else { empty }),
                    Cond::In {
                        negated,
                        values,
                        empty: has_empty,
                    } => {
                        let m = match sys {
                            Sys::Status => {
                                self.no_func(&values)?;
                                in_lists(
                                    Frag::sql("x.list_stage_id = ANY(")
                                        .b(Bind::Uuids(self.stages(&values)?))
                                        .s(")"),
                                )
                            }
                            Sys::StatusCategory => in_lists(
                                Frag::sql("x.list_stage_id = ANY(")
                                    .b(Bind::Uuids(self.status_categories(&values)?))
                                    .s(")"),
                            ),
                            Sys::List => {
                                self.no_func(&values)?;
                                let ids = self.named(
                                    &values,
                                    "list",
                                    &self.cat.lists,
                                    |l, t| {
                                        l.name.eq_ignore_ascii_case(t.trim())
                                            || l.slug.eq_ignore_ascii_case(t.trim())
                                    },
                                    |l| l.id,
                                )?;
                                in_lists(Frag::sql("x.list_id = ANY(").b(Bind::Uuids(ids)).s(")"))
                            }
                            Sys::Space => {
                                self.no_func(&values)?;
                                let ids = self.named(
                                    &values,
                                    "space",
                                    &self.cat.spaces,
                                    |s, t| s.name.eq_ignore_ascii_case(t.trim()),
                                    |s| s.id,
                                )?;
                                in_lists(
                                    Frag::sql("x.list_id IN (SELECT l.id FROM lists l WHERE l.space_id = ANY(")
                                        .b(Bind::Uuids(ids))
                                        .s("))"),
                                )
                            }
                            _ => in_lists(
                                Frag::sql("x.sprint_id = ANY(")
                                    .b(Bind::Uuids(self.sprints(&values)?))
                                    .s(")"),
                            ),
                        };
                        Ok(membership(negated, m, has_empty, empty))
                    }
                    Cond::Cmp(op, _) => Err(unsupported(&format!("`{}`", op.symbol()))),
                    Cond::Like(..) => Err(unsupported("`~`")),
                }
            }
            Sys::Component | Sys::Release => {
                let (table, col) = if sys == Sys::Component {
                    ("card_components", "component_id")
                } else {
                    ("card_releases", "release_id")
                };
                let empty = Frag::sql(&format!(
                    "NOT EXISTS (SELECT 1 FROM {table} x WHERE x.card_id = c.id)"
                ));
                match cond {
                    Cond::Empty(negated) => Ok(if negated { empty.not() } else { empty }),
                    Cond::In {
                        negated,
                        values,
                        empty: has_empty,
                    } => {
                        let ids = if sys == Sys::Component {
                            self.no_func(&values)?;
                            self.named(
                                &values,
                                "component",
                                &self.cat.components,
                                |k, t| k.name.eq_ignore_ascii_case(t.trim()),
                                |k| k.id,
                            )?
                        } else {
                            self.releases(&values)?
                        };
                        let m = Frag::sql(&format!(
                            "EXISTS (SELECT 1 FROM {table} x WHERE x.card_id = c.id AND x.{col} = ANY("
                        ))
                        .b(Bind::Uuids(ids))
                        .s("))");
                        Ok(membership(negated, m, has_empty, empty))
                    }
                    Cond::Cmp(op, _) => Err(unsupported(&format!("`{}`", op.symbol()))),
                    Cond::Like(..) => Err(unsupported("`~`")),
                }
            }
            Sys::Parent => {
                let empty = Frag::sql("c.parent_id IS NULL");
                match cond {
                    Cond::Empty(negated) => Ok(if negated { empty.not() } else { empty }),
                    Cond::In {
                        negated,
                        values,
                        empty: has_empty,
                    } => Ok(membership(
                        negated,
                        self.issue_match("c.parent_id", &values)?,
                        has_empty,
                        empty,
                    )),
                    Cond::Cmp(op, _) => Err(unsupported(&format!("`{}`", op.symbol()))),
                    Cond::Like(..) => Err(unsupported("`~`")),
                }
            }
            Sys::Created | Sys::Updated => {
                let col = if sys == Sys::Created {
                    "c.created_at"
                } else {
                    "c.updated_at"
                };
                match cond {
                    Cond::In {
                        negated,
                        values,
                        empty,
                    } => {
                        if empty {
                            return Err(unsupported("EMPTY"));
                        }
                        let m = Frag::or(
                            values
                                .iter()
                                .map(|v| Ok(time_eq(col, self.when(v)?)))
                                .collect::<Result<_, QueryError>>()?,
                        );
                        Ok(if negated { m.not() } else { m })
                    }
                    Cond::Cmp(op, v) => Ok(time_cmp(col, op, self.when(v)?)),
                    Cond::Empty(_) => Err(unsupported("EMPTY")),
                    Cond::Like(..) => Err(unsupported("`~`")),
                }
            }
            Sys::Creator => {
                let empty = Frag::sql("c.created_by IS NULL");
                match cond {
                    Cond::Empty(negated) => Ok(if negated { empty.not() } else { empty }),
                    Cond::In {
                        negated,
                        values,
                        empty: has_empty,
                    } => {
                        let m = Frag::sql("c.created_by = ANY(")
                            .b(Bind::Uuids(self.users(&values)?))
                            .s(")");
                        Ok(membership(negated, m, has_empty, empty))
                    }
                    Cond::Cmp(op, _) => Err(unsupported(&format!("`{}`", op.symbol()))),
                    Cond::Like(..) => Err(unsupported("`~`")),
                }
            }
            Sys::Text | Sys::Comment => match cond {
                Cond::Like(negated, v) => {
                    let (text, span) =
                        lit(v).ok_or_else(|| err(v.span(), "expected the text to search for"))?;
                    let q = ts_query(text, span)?;
                    let m = if sys == Sys::Text {
                        Frag::sql("c.search @@ to_tsquery('simple', ")
                            .b(Bind::Text(q))
                            .s(")")
                    } else {
                        Frag::sql("EXISTS (SELECT 1 FROM card_activities a WHERE a.card_id = c.id AND a.type = 'comment' AND jsonb_to_tsvector('simple', a.content, '[\"string\"]') @@ to_tsquery('simple', ")
                            .b(Bind::Text(q))
                            .s("))")
                    };
                    Ok(if negated { m.not() } else { m })
                }
                _ => Err(err(
                    c.span,
                    format!("`{fname}` can only be searched with `~` or `!~`"),
                )),
            },
            Sys::LinkType => {
                let empty = Frag::sql("NOT EXISTS (SELECT 1 FROM card_links l WHERE l.source_card_id = c.id OR l.target_card_id = c.id)");
                match cond {
                    Cond::Empty(negated) => Ok(if negated { empty.not() } else { empty }),
                    Cond::In {
                        negated,
                        values,
                        empty: has_empty,
                    } => {
                        let (mut out, mut inn) = (vec![], vec![]);
                        for v in &values {
                            let (text, span) =
                                lit(v).ok_or_else(|| err(v.span(), "expected a link type"))?;
                            let l = LINK_TYPES
                                .iter()
                                .find(|l| l.0.eq_ignore_ascii_case(text.trim()))
                                .ok_or_else(|| {
                                    err(
                                        span,
                                        format!(
                                            "`{text}` is not a link type ({})",
                                            link_type_names()
                                        ),
                                    )
                                })?;
                            // "relates" has no direction: either end counts.
                            if l.2 || l.1 == "relates" {
                                inn.push(l.1.to_owned());
                            }
                            if !l.2 {
                                out.push(l.1.to_owned());
                            }
                        }
                        let m = Frag::sql("EXISTS (SELECT 1 FROM card_links l WHERE (l.source_card_id = c.id AND l.link_type = ANY(")
                            .b(Bind::Texts(out))
                            .s(")) OR (l.target_card_id = c.id AND l.link_type = ANY(")
                            .b(Bind::Texts(inn))
                            .s(")))");
                        Ok(membership(negated, m, has_empty, empty))
                    }
                    Cond::Cmp(op, _) => Err(unsupported(&format!("`{}`", op.symbol()))),
                    Cond::Like(..) => Err(unsupported("`~`")),
                }
            }
        }
    }

    // ---- custom fields -------------------------------------------------------------------------

    pub(super) fn custom(
        &self,
        name: &str,
        g: &Group,
        c: &Clause,
        cond: &Cond,
    ) -> Result<Frag, QueryError> {
        let slug = || Bind::Text(g.slug.clone());
        let text = || {
            Frag::sql(&format!("({d} ->> ", d = g.data))
                .b(slug())
                .s(")")
        };
        let json = || Frag::sql(&format!("({d} -> ", d = g.data)).b(slug()).s(")");
        let empty = json().s(" IS NULL");
        let unsupported = |what: &str| {
            err(
                c.span,
                format!("{what} cannot be used with the field `{name}` ({})", g.ty),
            )
        };
        // Exact membership in a scalar or an array value.
        let member = |vals: Vec<String>| {
            Frag::sql(&format!("(CASE WHEN jsonb_typeof({d} -> ", d = g.data))
                .b(slug())
                .s(&format!(") = 'array' THEN ({d} -> ", d = g.data))
                .b(slug())
                .s(") ?| ")
                .b(Bind::Texts(vals.clone()))
                .s(&format!("::text[] ELSE ({d} ->> ", d = g.data))
                .b(slug())
                .s(") = ANY(")
                .b(Bind::Texts(vals))
                .s("::text[]) END)")
        };
        let like_any = |pattern: String| {
            Frag::sql(&format!("(CASE WHEN jsonb_typeof({d} -> ", d = g.data))
                .b(slug())
                .s(&format!(
                    ") = 'array' THEN EXISTS (SELECT 1 FROM jsonb_array_elements_text({d} -> ",
                    d = g.data
                ))
                .b(slug())
                .s(") e(v) WHERE e.v ILIKE ")
                .b(Bind::Text(pattern.clone()))
                .s(&format!(" ESCAPE '\\') ELSE ({d} ->> ", d = g.data))
                .b(slug())
                .s(") ILIKE ")
                .b(Bind::Text(pattern))
                .s(" ESCAPE '\\' END)")
        };
        let like = |negated: bool, v: &Value| -> Result<Frag, QueryError> {
            let (t, _) = lit(v).ok_or_else(|| err(v.span(), "expected the text to search for"))?;
            let m = like_any(like_pattern(t));
            Ok(if negated {
                Frag::and(vec![empty.clone().not(), m.not()])
            } else {
                m
            })
        };
        let texts = |values: &[&Value]| -> Result<Vec<String>, QueryError> {
            self.no_func(values)?;
            Ok(values
                .iter()
                .filter_map(|v| lit(v).map(|(t, _)| t.to_owned()))
                .collect())
        };
        if let Cond::Empty(negated) = cond {
            return Ok(if *negated { empty.not() } else { empty });
        }
        match g.ty.as_str() {
            "text" | "text_area" | "email" | "url" | "stage" => match cond {
                Cond::In {
                    negated,
                    values,
                    empty: e,
                } => {
                    let vals: Vec<String> =
                        texts(values)?.iter().map(|t| t.to_lowercase()).collect();
                    let m = Frag::sql("lower")
                        .f(text())
                        .s(" = ANY(")
                        .b(Bind::Texts(vals))
                        .s("::text[])");
                    Ok(membership(*negated, m, *e, empty))
                }
                Cond::Like(n, v) => like(*n, v),
                Cond::Cmp(op, _) => Err(unsupported(&format!(
                    "`{}` (use `~` to search)",
                    op.symbol()
                ))),
                Cond::Empty(_) => unreachable!(),
            },
            "rich" => match cond {
                Cond::Like(negated, v) => {
                    let (t, span) =
                        lit(v).ok_or_else(|| err(v.span(), "expected the text to search for"))?;
                    let m = Frag::sql("jsonb_to_tsvector('simple', ")
                        .f(json())
                        .s(", '[\"string\"]') @@ to_tsquery('simple', ")
                        .b(Bind::Text(ts_query(t, span)?))
                        .s(")");
                    Ok(if *negated { m.not() } else { m })
                }
                _ => Err(unsupported("only `~`, `!~` and EMPTY")),
            },
            "number" | "percentage" | "currency" => {
                let num = |v: &Value| -> Result<f64, QueryError> {
                    let (t, span) = lit(v).ok_or_else(|| err(v.span(), "expected a number"))?;
                    t.trim()
                        .replace(',', ".")
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| err(span, format!("`{t}` is not a number")))
                };
                let n = || Frag::sql("work_try_numeric").f(text());
                match cond {
                    Cond::In {
                        negated,
                        values,
                        empty: e,
                    } => {
                        let vals = values
                            .iter()
                            .map(|v| num(v))
                            .collect::<Result<Vec<_>, _>>()?;
                        let m = n()
                            .s(" = ANY(")
                            .b(Bind::F64s(vals))
                            .s("::float8[]::numeric[])");
                        Ok(membership(*negated, m, *e, empty))
                    }
                    Cond::Cmp(op, v) => Ok(n()
                        .s(&format!(" {} ", op.symbol()))
                        .b(Bind::F64(num(v)?))
                        .s("::float8::numeric")),
                    Cond::Like(..) => Err(unsupported("`~`")),
                    Cond::Empty(_) => unreachable!(),
                }
            }
            "checkbox" => match cond {
                Cond::In {
                    negated, values, ..
                } => {
                    let mut vals = vec![];
                    for v in values {
                        let (t, span) =
                            lit(v).ok_or_else(|| err(v.span(), "expected true or false"))?;
                        vals.push(match t.trim().to_lowercase().as_str() {
                            "true" | "yes" | "ja" | "1" => true,
                            "false" | "no" | "nein" | "0" => false,
                            _ => return Err(err(span, format!("`{t}` is not true or false"))),
                        });
                    }
                    // An unticked box and no value at all are the same.
                    let m = Frag::sql("COALESCE(work_try_boolean")
                        .f(text())
                        .s(", false) = ANY(")
                        .b(Bind::Texts(vals.iter().map(bool::to_string).collect()))
                        .s("::boolean[])");
                    Ok(if *negated { m.not() } else { m })
                }
                _ => Err(unsupported("only `=`, `!=`, IN and EMPTY")),
            },
            "date" | "date_time" => {
                let t = || Frag::sql("work_try_due").f(text());
                match cond {
                    Cond::In {
                        negated,
                        values,
                        empty: e,
                    } => {
                        let parts = values
                            .iter()
                            .map(|v| Ok(time_eq_frag(t(), self.when(v)?)))
                            .collect::<Result<Vec<_>, QueryError>>()?;
                        Ok(membership(*negated, Frag::or(parts), *e, empty))
                    }
                    Cond::Cmp(op, v) => Ok(time_cmp_frag(t(), *op, self.when(v)?)),
                    Cond::Like(..) => Err(unsupported("`~`")),
                    Cond::Empty(_) => unreachable!(),
                }
            }
            "dropdown" | "label" => {
                let canonical = |values: &[&Value]| -> Result<Vec<String>, QueryError> {
                    self.no_func(values)?;
                    values
                        .iter()
                        .map(|v| {
                            let (t, span) = lit(v).unwrap();
                            if g.ty == "label" || g.items.is_empty() {
                                return Ok(t.to_owned());
                            }
                            g.items
                                .iter()
                                .find(|i| i.eq_ignore_ascii_case(t.trim()))
                                .cloned()
                                .ok_or_else(|| {
                                    err(
                                        span,
                                        format!(
                                            "`{t}` is not an option of `{name}` ({})",
                                            g.items.join(", ")
                                        ),
                                    )
                                })
                        })
                        .collect()
                };
                match cond {
                    Cond::In {
                        negated,
                        values,
                        empty: e,
                    } => Ok(membership(*negated, member(canonical(values)?), *e, empty)),
                    Cond::Like(n, v) => like(*n, v),
                    Cond::Cmp(op, v) => {
                        if g.ty != "dropdown" || g.multiple || g.items.is_empty() {
                            return Err(unsupported(&format!("`{}`", op.symbol())));
                        }
                        let item = canonical(&[*v])?.remove(0);
                        let idx = g.items.iter().position(|i| *i == item).unwrap() as i32 + 1;
                        // The first option ranks highest: `priority > Medium` is High and Highest.
                        let sql_op = match op {
                            CmpOp::Gt => "<",
                            CmpOp::Gte => "<=",
                            CmpOp::Lt => ">",
                            _ => ">=",
                        };
                        Ok(Frag::sql("array_position(")
                            .b(Bind::Texts(g.items.clone()))
                            .s("::text[], ")
                            .f(text())
                            .s(&format!(") {sql_op} "))
                            .b(Bind::I32(idx)))
                    }
                    Cond::Empty(_) => unreachable!(),
                }
            }
            "user" => match cond {
                Cond::In {
                    negated,
                    values,
                    empty: e,
                } => {
                    let ids = self.users(values)?.iter().map(Uuid::to_string).collect();
                    Ok(membership(*negated, member(ids), *e, empty))
                }
                _ => Err(unsupported("only `=`, `!=`, IN and EMPTY")),
            },
            "card" => match cond {
                Cond::In {
                    negated,
                    values,
                    empty: e,
                } => {
                    let ids = self.issue_match("i.id", values)?;
                    let m = Frag::sql("EXISTS (SELECT 1 FROM cards i WHERE ")
                        .f(ids)
                        .s(" AND ")
                        .f(member_sub("i.id::text", g));
                    Ok(membership(*negated, m.s(")"), *e, empty))
                }
                _ => Err(unsupported("only `=`, `!=`, IN and EMPTY")),
            },
            "asset" => match cond {
                Cond::In {
                    negated,
                    values,
                    empty: e,
                } => Ok(membership(
                    *negated,
                    super::aql::asset_values(self.cat, g, values)?,
                    *e,
                    empty,
                )),
                Cond::Like(negated, v) => {
                    let (t, _) =
                        lit(v).ok_or_else(|| err(v.span(), "expected the text to search for"))?;
                    let m = Frag::sql("EXISTS (SELECT 1 FROM assets.objects o WHERE o.name ILIKE ")
                        .b(Bind::Text(like_pattern(t)))
                        .s(" ESCAPE '\\' AND ")
                        .f(member_sub("o.id::text", g))
                        .s(")");
                    Ok(if *negated { m.not() } else { m })
                }
                _ => Err(unsupported("only `=`, `!=`, `~`, IN and EMPTY")),
            },
            other => Err(unsupported(&format!("fields of type {other}"))),
        }
    }

    // ---- history -------------------------------------------------------------------------------

    /// The history key of a field and how to read its current value, or why it has none.
    fn history_target(
        &self,
        field: &Resolved,
        c: &Clause,
    ) -> Result<Vec<(History, Option<Frag>)>, QueryError> {
        match field {
            Resolved::Sys(Sys::Status) => Ok(vec![(History::Status, None)]),
            Resolved::Sys(Sys::Sprint) => Ok(vec![(History::Sprint, None)]),
            Resolved::Sys(_) => Err(err(
                c.field.span,
                format!("the history of `{}` is not kept: WAS and CHANGED work with status, sprint and issue fields", c.field.name),
            )),
            Resolved::Custom(_, groups) => groups
                .iter()
                .map(|g| {
                    if matches!(g.ty.as_str(), "rich" | "card" | "asset") {
                        return Err(err(c.field.span, format!("WAS and CHANGED do not work with fields of type {}", g.ty)));
                    }
                    Ok((History::Data(g.clone()), Some(scope(g))))
                })
                .collect(),
        }
    }

    /// Values as they are kept in the history (stage and sprint ids, user ids, options as written).
    fn history_values(
        &self,
        h: &History,
        values: &[&Value],
    ) -> Result<(Vec<String>, bool), QueryError> {
        let empty = values.iter().any(|v| matches!(v, Value::Empty(_)));
        let vals: Vec<&Value> = values
            .iter()
            .copied()
            .filter(|v| !matches!(v, Value::Empty(_)))
            .collect();
        if vals.is_empty() {
            return Ok((vec![], empty));
        }
        let out = match h {
            History::Status => self.stages(&vals)?.iter().map(Uuid::to_string).collect(),
            History::Sprint => self.sprints(&vals)?.iter().map(Uuid::to_string).collect(),
            History::Data(g) => match g.ty.as_str() {
                "user" => self.users(&vals)?.iter().map(Uuid::to_string).collect(),
                "dropdown" if !g.items.is_empty() => {
                    self.no_func(&vals)?;
                    vals.iter()
                        .map(|v| {
                            let (t, span) = lit(v).unwrap();
                            g.items
                                .iter()
                                .find(|i| i.eq_ignore_ascii_case(t.trim()))
                                .cloned()
                                .ok_or_else(|| {
                                    err(
                                        span,
                                        format!("`{t}` is not an option ({})", g.items.join(", ")),
                                    )
                                })
                        })
                        .collect::<Result<_, _>>()?
                }
                _ => {
                    self.no_func(&vals)?;
                    vals.iter()
                        .filter_map(|v| lit(v).map(|(t, _)| t.to_owned()))
                        .collect()
                }
            },
        };
        Ok((out, empty))
    }

    fn was(
        &self,
        field: &Resolved,
        c: &Clause,
        values: &Operand,
        preds: &[(Pred, Span)],
    ) -> Result<Frag, QueryError> {
        let mut parts = vec![];
        for (h, scope) in self.history_target(field, c)? {
            let (vals, empty) = self.history_values(&h, &values_of(values))?;
            let mut conds = vec![json_match("iv.v", vals, empty)];
            for (p, span) in preds {
                conds.push(match p {
                    Pred::By(u) => Frag::sql("iv.who = ANY(")
                        .b(Bind::Uuids(self.users(&values_of(u))?))
                        .s(")"),
                    Pred::After(v) => Frag::sql("(iv.until IS NULL OR iv.until > ")
                        .b(Bind::Ts(self.when(v)?.end()))
                        .s(")"),
                    Pred::Before(v) => Frag::sql("iv.since < ").b(Bind::Ts(self.when(v)?.start())),
                    Pred::On(v) => {
                        let (a, b) = day_of(self.when(v)?);
                        Frag::sql("(iv.since < ")
                            .b(Bind::Ts(b))
                            .s(" AND (iv.until IS NULL OR iv.until > ")
                            .b(Bind::Ts(a))
                            .s("))")
                    }
                    Pred::During(a, b) => Frag::sql("(iv.since <= ")
                        .b(Bind::Ts(self.when(b)?.end()))
                        .s(" AND (iv.until IS NULL OR iv.until >= ")
                        .b(Bind::Ts(self.when(a)?.start()))
                        .s("))"),
                    Pred::From(_) | Pred::To(_) => {
                        return Err(err(*span, "FROM and TO belong to CHANGED, not WAS"))
                    }
                });
            }
            let f = Frag::sql("EXISTS (SELECT 1 FROM (")
                .f(intervals(&h))
                .s(") iv WHERE ")
                .f(Frag::and(conds))
                .s(")");
            parts.push(match scope {
                Some(s) => Frag::and(vec![s, f]),
                None => f,
            });
        }
        Ok(Frag::or(parts))
    }

    fn changed(
        &self,
        field: &Resolved,
        c: &Clause,
        preds: &[(Pred, Span)],
    ) -> Result<Frag, QueryError> {
        let mut parts = vec![];
        for (h, scope) in self.history_target(field, c)? {
            let mut conds =
                vec![Frag::sql("h.card_id = c.id AND h.field = ").b(Bind::Text(h.key()))];
            for (p, _) in preds {
                conds.push(match p {
                    Pred::From(v) => {
                        let (vals, empty) = self.history_values(&h, &values_of(v))?;
                        json_match("h.from_value", vals, empty)
                    }
                    Pred::To(v) => {
                        let (vals, empty) = self.history_values(&h, &values_of(v))?;
                        json_match("h.to_value", vals, empty)
                    }
                    Pred::By(u) => Frag::sql("h.changed_by = ANY(")
                        .b(Bind::Uuids(self.users(&values_of(u))?))
                        .s(")"),
                    Pred::After(v) => {
                        Frag::sql("h.changed_at >= ").b(Bind::Ts(self.when(v)?.end()))
                    }
                    Pred::Before(v) => {
                        Frag::sql("h.changed_at < ").b(Bind::Ts(self.when(v)?.start()))
                    }
                    Pred::On(v) => {
                        let (a, b) = day_of(self.when(v)?);
                        Frag::sql("(h.changed_at >= ")
                            .b(Bind::Ts(a))
                            .s(" AND h.changed_at < ")
                            .b(Bind::Ts(b))
                            .s(")")
                    }
                    Pred::During(a, b) => Frag::sql("(h.changed_at >= ")
                        .b(Bind::Ts(self.when(a)?.start()))
                        .s(" AND h.changed_at <= ")
                        .b(Bind::Ts(self.when(b)?.end()))
                        .s(")"),
                });
            }
            let f = Frag::sql("EXISTS (SELECT 1 FROM card_history h WHERE ")
                .f(Frag::and(conds))
                .s(")");
            parts.push(match scope {
                Some(s) => Frag::and(vec![s, f]),
                None => f,
            });
        }
        Ok(Frag::or(parts))
    }

    // ---- ORDER BY ------------------------------------------------------------------------------

    pub fn order(&self, order: &[Order]) -> Result<Frag, QueryError> {
        let mut out = Frag::sql(" ORDER BY ");
        for o in order {
            let dir = if o.desc {
                " DESC NULLS LAST, "
            } else {
                " ASC NULLS LAST, "
            };
            let field = resolve(self.cat, &o.field)?;
            let exprs: Vec<Frag> = match field {
                Resolved::Sys(sys) => match sys {
                    Sys::Created => vec![Frag::sql("c.created_at")],
                    Sys::Updated => vec![Frag::sql("c.updated_at")],
                    Sys::Key => vec![
                        Frag::sql("(SELECT ow.key_prefix FROM workspaces ow WHERE ow.id = c.workspace_id)"),
                        Frag::sql("c.number"),
                    ],
                    Sys::Project => vec![Frag::sql("(SELECT ow.key_prefix FROM workspaces ow WHERE ow.id = c.workspace_id)")],
                    Sys::Type => vec![Frag::sql("(SELECT lower(ot.name) FROM card_types ot WHERE ot.id = c.card_type_id)")],
                    Sys::Status | Sys::StatusCategory => vec![Frag::sql(
                        "(SELECT min(st.sort_order) FROM card_lists ox JOIN list_stages st ON st.id = ox.list_stage_id WHERE ox.card_id = c.id)",
                    )],
                    Sys::Creator => vec![Frag::sql(
                        "(SELECT lower(ou.first_name || ' ' || ou.last_name) FROM users ou WHERE ou.id = c.created_by)",
                    )],
                    Sys::Parent => vec![Frag::sql("(SELECT op.number FROM cards op WHERE op.id = c.parent_id)")],
                    _ => return Err(err(o.field.span, format!("issues cannot be sorted by `{}`", o.field.name))),
                },
                Resolved::Custom(_, groups) => vec![sort_expr(&groups)],
            };
            for e in exprs {
                out = out.f(e).s(dir);
            }
        }
        Ok(out.s("c.created_at DESC, c.id"))
    }
}

fn link_type_names() -> String {
    LINK_TYPES
        .iter()
        .map(|l| format!("\"{}\"", l.0))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Where a field applies: its card types, or every card of the workspaces where it is shared.
pub(super) fn scope(g: &Group) -> Frag {
    if g.data == "o.data" {
        return Frag::sql("o.object_type_id = ANY(")
            .b(Bind::Uuids(g.object_types.clone()))
            .s(")");
    }
    Frag::sql("(c.card_type_id = ANY(")
        .b(Bind::Uuids(g.card_types.clone()))
        .s(") OR c.workspace_id = ANY(")
        .b(Bind::Uuids(g.workspaces.clone()))
        .s("))")
}

/// `value` (a text expression) is in the group's value, a scalar or an array.
pub(super) fn member_sub(value: &str, g: &Group) -> Frag {
    let (d, slug) = (g.data, &g.slug);
    Frag::sql(&format!("(CASE WHEN jsonb_typeof({d} -> "))
        .b(Bind::Text(slug.to_owned()))
        .s(&format!(") = 'array' THEN ({d} -> "))
        .b(Bind::Text(slug.to_owned()))
        .s(&format!(") ? {value} ELSE ({d} ->> "))
        .b(Bind::Text(slug.to_owned()))
        .s(&format!(") = {value} END)"))
}

fn json_match(col: &str, vals: Vec<String>, empty: bool) -> Frag {
    let mut parts = vec![];
    if !vals.is_empty() {
        parts.push(
            Frag::sql(&format!(
                "(CASE WHEN jsonb_typeof({col}) = 'array' THEN {col} ?| "
            ))
            .b(Bind::Texts(vals.clone()))
            .s(&format!("::text[] ELSE ({col} #>> '{{}}') = ANY("))
            .b(Bind::Texts(vals))
            .s("::text[]) END)"),
        );
    }
    if empty {
        parts.push(Frag::sql(&format!(
            "({col} IS NULL OR {col} IN ('null'::jsonb, '[]'::jsonb, '\"\"'::jsonb))"
        )));
    }
    Frag::or(parts)
}

#[derive(Debug, Clone)]
enum History {
    Status,
    Sprint,
    Data(Group),
}

impl History {
    fn key(&self) -> String {
        match self {
            History::Status => "status".into(),
            History::Sprint => "sprint".into(),
            History::Data(g) => g.slug.clone(),
        }
    }
}

/// The periods in which the issue held each value of a field: `v` from `since` until `until`
/// (open while it still holds it), set by `who`. Built from the recorded changes; before the first
/// one the field held that change's old value since the issue was created, and a field that never
/// changed has held its current value all along. Statuses and sprints are kept per list.
fn intervals(h: &History) -> Frag {
    let key = || Bind::Text(h.key());
    let changes = Frag::sql(
        "SELECT h.to_value AS v, h.changed_at AS since,
                lead(h.changed_at) OVER (PARTITION BY h.list_id ORDER BY h.changed_at, h.id) AS until,
                h.changed_by AS who
           FROM card_history h WHERE h.card_id = c.id AND h.field = ",
    )
    .b(key());
    let first = Frag::sql(
        " UNION ALL (SELECT DISTINCT ON (h.list_id) h.from_value, c.created_at, h.changed_at, c.created_by
            FROM card_history h WHERE h.card_id = c.id AND h.field = ",
    )
    .b(key())
    .s(" ORDER BY h.list_id, h.changed_at, h.id)");
    let current = match h {
        History::Data(g) => Frag::sql(" UNION ALL SELECT c.data -> ")
            .b(Bind::Text(g.slug.clone()))
            .s(", c.created_at, NULL::timestamptz, c.created_by WHERE NOT EXISTS (SELECT 1 FROM card_history h WHERE h.card_id = c.id AND h.field = ")
            .b(key())
            .s(")"),
        History::Status | History::Sprint => {
            let col = if matches!(h, History::Status) { "x.list_stage_id" } else { "x.sprint_id" };
            Frag::sql(&format!(
                " UNION ALL SELECT to_jsonb({col}::text), x.created_at, NULL::timestamptz, c.created_by FROM card_lists x
                   WHERE x.card_id = c.id AND NOT EXISTS (SELECT 1 FROM card_history h WHERE h.card_id = c.id AND h.list_id = x.list_id AND h.field = "
            ))
            .b(key())
            .s(")")
        }
    };
    changes.f(first).f(current)
}

fn day_of(w: When) -> (DateTime<Utc>, DateTime<Utc>) {
    let start = w.start();
    let day = start.date_naive().and_hms_opt(0, 0, 0).unwrap().and_utc();
    match w {
        When::Day(d) => (d, d + Duration::days(1)),
        When::At(_) => (day, day + Duration::days(1)),
    }
}

pub(super) fn time_eq_frag(col: Frag, w: When) -> Frag {
    match w {
        When::Day(d) => Frag::sql("(")
            .f(col.clone())
            .s(" >= ")
            .b(Bind::Ts(d))
            .s(" AND ")
            .f(col)
            .s(" < ")
            .b(Bind::Ts(d + Duration::days(1)))
            .s(")"),
        When::At(t) => Frag::sql("(").f(col).s(" = ").b(Bind::Ts(t)).s(")"),
    }
}

fn time_eq(col: &str, w: When) -> Frag {
    time_eq_frag(Frag::sql(col), w)
}

/// A whole day compares as a span: `due < 2026-12-01` is before that day, `due <= 2026-12-01`
/// includes it.
pub(super) fn time_cmp_frag(col: Frag, op: CmpOp, w: When) -> Frag {
    let (sql, at) = match op {
        CmpOp::Lt => ("<", w.start()),
        CmpOp::Lte => ("<", w.end()),
        CmpOp::Gt => (">=", w.end()),
        _ => (">=", w.start()),
    };
    // A point in time keeps its own operator.
    let (sql, at) = match w {
        When::At(t) => (op.symbol(), t),
        When::Day(_) => (sql, at),
    };
    Frag::sql("(")
        .f(col)
        .s(&format!(" {sql} "))
        .b(Bind::Ts(at))
        .s(")")
}

fn time_cmp(col: &str, op: CmpOp, w: When) -> Frag {
    time_cmp_frag(Frag::sql(col), op, w)
}

#[derive(PartialEq, Clone, Copy)]
enum SortKind {
    Num,
    Time,
    Rank,
    Bool,
    Text,
}

fn sort_kind(ty: &str, multiple: bool, has_items: bool) -> SortKind {
    match ty {
        "number" | "percentage" | "currency" => SortKind::Num,
        "date" | "date_time" => SortKind::Time,
        "dropdown" if !multiple && has_items => SortKind::Rank,
        "checkbox" => SortKind::Bool,
        _ => SortKind::Text,
    }
}

/// One expression for a field that may sit under different slugs and types in different card
/// types. Mixed types sort as text.
pub(super) fn sort_expr(groups: &[Group]) -> Frag {
    let kinds: Vec<SortKind> = groups
        .iter()
        .map(|g| sort_kind(&g.ty, g.multiple, !g.items.is_empty()))
        .collect();
    let common = if kinds.windows(2).all(|w| w[0] == w[1]) {
        kinds[0]
    } else {
        SortKind::Text
    };
    let mut out = Frag::sql("(CASE");
    for g in groups {
        let text = Frag::sql(&format!("({} ->> ", g.data))
            .b(Bind::Text(g.slug.clone()))
            .s(")");
        let e = match common {
            SortKind::Num => Frag::sql("work_try_numeric").f(text),
            SortKind::Time => Frag::sql("work_try_due").f(text),
            // Negated, so that DESC puts the first option (Highest) first.
            SortKind::Rank => Frag::sql("-array_position(").b(Bind::Texts(g.items.clone())).s("::text[], ").f(text).s(")"),
            SortKind::Bool => Frag::sql("work_try_boolean").f(text),
            SortKind::Text if g.ty == "user" && !g.multiple => {
                Frag::sql("(SELECT lower(su.first_name || ' ' || su.last_name) FROM users su WHERE su.id::text = ").f(text).s(")")
            }
            SortKind::Text => Frag::sql("lower").f(text),
        };
        out = out.s(" WHEN ").f(scope(g)).s(" THEN ").f(e);
    }
    out.s(" END)")
}

#[cfg(test)]
mod tests {
    use super::super::catalog::*;
    use super::super::syntax::parse;
    use super::*;
    use chrono::TimeZone;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn field(slug: &str, name: &str, ty: &str) -> Field {
        Field {
            workspace_id: id(1),
            card_type_id: Some(id(10)),
            slug: slug.into(),
            name: name.into(),
            ty: ty.into(),
            multiple: ty == "label",
            items: if slug == "priority" {
                ["Highest", "High", "Medium", "Low", "Lowest"]
                    .iter()
                    .map(|s| s.to_string())
                    .collect()
            } else {
                vec![]
            },
            is_title: slug == "title",
            is_description: slug == "description",
            is_assignee: slug == "assignee",
        }
    }

    fn cat() -> Catalog {
        Catalog {
            project_id: id(0),
            assets: AssetCatalog::default(),
            workspaces: vec![Workspace {
                id: id(1),
                key: "WEB".into(),
                name: "Website".into(),
            }],
            card_types: vec![CardType {
                id: id(10),
                workspace_id: id(1),
                name: "Bug".into(),
                icon: "bug".into(),
                color: "red".into(),
            }],
            fields: vec![
                field("title", "Summary", "text"),
                field("description", "Description", "rich"),
                field("assignee", "Assignee", "user"),
                field("priority", "Priority", "dropdown"),
                field("story_points", "Story points", "number"),
                field("labels", "Labels", "label"),
                field("due_at", "Due date", "date"),
                field("done", "Done?", "checkbox"),
            ],
            lists: vec![List {
                id: id(20),
                name: "Board".into(),
                slug: "board".into(),
            }],
            spaces: vec![Space {
                id: id(30),
                name: "Dev".into(),
            }],
            stages: vec![
                Stage {
                    id: id(40),
                    name: "To Do".into(),
                    color: "default".into(),
                    is_completed: false,
                    first: true,
                },
                Stage {
                    id: id(41),
                    name: "In Progress".into(),
                    color: "default".into(),
                    is_completed: false,
                    first: false,
                },
                Stage {
                    id: id(42),
                    name: "Done".into(),
                    color: "default".into(),
                    is_completed: true,
                    first: false,
                },
            ],
            sprints: vec![Sprint {
                id: id(50),
                name: "Sprint 1".into(),
                state: "active".into(),
            }],
            components: vec![Component {
                id: id(70),
                name: "API".into(),
            }],
            releases: vec![
                Release {
                    id: id(71),
                    name: "1.0".into(),
                    released: true,
                },
                Release {
                    id: id(72),
                    name: "2.0".into(),
                    released: false,
                },
            ],
            users: vec![
                User {
                    id: id(60),
                    email: "ada@example.org".into(),
                    first_name: "Ada".into(),
                    last_name: "Lovelace".into(),
                },
                User {
                    id: id(61),
                    email: "alan@example.org".into(),
                    first_name: "Alan".into(),
                    last_name: "Turing".into(),
                },
            ],
            me: id(60),
            now: Utc.with_ymd_and_hms(2026, 12, 9, 12, 0, 0).unwrap(),
        }
    }

    fn compile(q: &str) -> Result<String, QueryError> {
        let c = cat();
        let parsed = parse(q)?;
        let comp = Compiler::new(&c);
        let mut out = match &parsed.expr {
            Some(e) => comp.expr(e)?.debug_sql(),
            None => String::new(),
        };
        out.push_str(&comp.order(&parsed.order)?.debug_sql());
        Ok(out)
    }

    fn fails(q: &str, needle: &str) {
        let e = compile(q).expect_err(q);
        assert!(e.message.contains(needle), "{q}: {}", e.message);
    }

    #[test]
    fn compiles_every_field_kind() {
        for q in [
            "project = WEB AND type = Bug",
            "key = web-1 OR key in linkedIssues(WEB-2, \"is blocked by\") OR key > WEB-10",
            "status in (\"to do\", Done) AND statusCategory != Done",
            "list = board AND space = Dev AND sprint in openSprints() AND sprint is not empty",
            "parent = WEB-1 OR parent is empty",
            "created >= -7d AND updated < startOfWeek() AND created = 2026-12-01",
            "creator = currentUser() AND assignee in (ada@example.org, \"Alan Turing\", EMPTY)",
            "text ~ \"deploy fail\" AND comment !~ release",
            "issueLinkType = \"is blocked by\" OR issueLinkType is empty",
            "summary ~ \"login*\" AND description ~ crash AND title != x",
            "priority >= High AND priority in (low, LOWEST)",
            "\"Story points\" > 3 AND story_points in (1, 2.5)",
            "labels = frontend AND labels ~ front AND labels not in (a, b)",
            "\"due date\" <= endOfMonth() AND due_at = 2026-12-24",
            "\"Done?\" = yes",
            "NOT (status = Done OR assignee = currentUser())",
            "status was Done before -1w by currentUser() during (2026-01-01, now())",
            "status was not in (\"In Progress\") on 2026-12-01",
            "assignee changed from EMPTY to ada@example.org after startOfMonth()",
            "priority changed to Highest",
            "sprint changed",
            "component = API AND component is not empty",
            "release in (\"1.0\", releasedReleases()) OR fixVersion in unreleasedReleases() OR release is empty",
            "component not in (API) AND release != \"2.0\"",
            "ORDER BY priority DESC, key, status, \"Story points\", assignee",
        ] {
            compile(q).unwrap_or_else(|e| panic!("{q}: {e}"));
        }
    }

    #[test]
    fn values_are_bound() {
        let sql = compile("summary ~ \"x'); DROP TABLE cards; --\"").unwrap();
        assert!(!sql.contains("DROP"), "{sql}");
        let sql = compile("labels = \"a' OR 1=1\"").unwrap();
        assert!(!sql.contains("1=1"), "{sql}");
    }

    #[test]
    fn clauses_never_yield_null() {
        let sql = compile("NOT assignee = currentUser()").unwrap();
        assert!(sql.starts_with("NOT (COALESCE("), "{sql}");
    }

    #[test]
    fn explains_mistakes() {
        fails("nope = 1", "no field `nope`");
        fails("status = Shipped", "no status `Shipped`");
        fails("project = XYZ", "no project `XYZ`");
        fails("key = ABC-1", "no project with the key `ABC`");
        fails("key = 12", "not an issue key");
        fails("priority = Urgent", "not an option of `priority`");
        fails("story_points > lots", "not a number");
        fails("due_at > tomorrowish", "not a date");
        fails("assignee = nobody@example.org", "no member");
        fails("status > Done", "cannot be used with the field `status`");
        fails("summary > a", "use `~` to search");
        fails("text = x", "can only be searched with `~`");
        fails("created was 2026-01-01", "history of `created` is not kept");
        fails("status was Done from x", "FROM and TO belong to CHANGED");
        fails("sprint in fooSprints()", "does not give sprints");
        fails("component = Nope", "there is no component");
        fails("release = 9.9", "there is no release");
        fails("release in fooReleases()", "does not give releases");
        fails("component in openSprints()", "cannot be used");
        fails("release > 1", "cannot be used");
        fails("updated > startOfDay(x)", "expects an offset");
        fails("ORDER BY text", "cannot be sorted by `text`");
        fails("labels > a", "cannot be used with the field `labels`");
        fails("text ~ \"!!\"", "at least one word");
    }

    #[test]
    fn ambiguous_users_need_an_email() {
        let mut c = cat();
        c.users.push(User {
            id: id(62),
            email: "ada2@example.org".into(),
            first_name: "Ada".into(),
            last_name: "Byron".into(),
        });
        let q = parse("assignee = Ada").unwrap();
        let e = Compiler::new(&c)
            .expr(q.expr.as_ref().unwrap())
            .unwrap_err();
        assert!(e.message.contains("more than one person"));
        let q = parse("assignee = \"ada lovelace\"").unwrap();
        assert!(Compiler::new(&c).expr(q.expr.as_ref().unwrap()).is_ok());
    }

    #[test]
    fn day_comparisons_span_the_day() {
        let w = When::Day(Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap());
        assert!(time_cmp("t", CmpOp::Lte, w).debug_sql().contains("t < $1"));
        assert!(time_cmp("t", CmpOp::Gt, w).debug_sql().contains("t >= $1"));
        assert!(time_eq("t", w).debug_sql().contains("t >= $1 AND t < $2"));
    }

    #[test]
    fn like_patterns() {
        assert_eq!(like_pattern("50%_a*b?"), "%50\\%\\_a%b_%");
        assert_eq!(
            ts_query("Deploy-Fehler 42", Span { start: 0, end: 0 }).unwrap(),
            "deploy:* & fehler:* & 42:*"
        );
    }
}
