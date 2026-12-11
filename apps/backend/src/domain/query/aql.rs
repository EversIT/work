//! AQL: the query language over asset objects (`objectType = Server AND "Operating system" =
//! Linux AND Owner = currentUser() ORDER BY name`). Same syntax as issue queries; the fields are
//! an object's key, name, type, schema and dates, and the attributes of its type by name.
//!
//! It compiles to SQL over `assets.objects o`, the tables of the Postgres asset store. Value
//! conditions (numbers, dates, options, people, issues) are the issue compiler's, pointed at
//! `o.data`, so both languages read values the same way.

use uuid::Uuid;

use super::catalog::{AssetAttribute, Catalog};
use super::compile::{
    err, lit, membership, normalize, scope, sort_expr, time_cmp_frag, time_eq_frag, ts_query, Bind,
    Compiler, Cond, Frag, Group,
};
use super::syntax::{Clause, ClauseKind, Expr, Ident, Order, QueryError, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjSys {
    ObjectType,
    Key,
    Name,
    Schema,
    Created,
    Updated,
    Text,
}

/// The fields every object has, with their names (the first is the canonical one).
pub const OBJECT_FIELDS: &[(ObjSys, &[&str])] = &[
    (ObjSys::ObjectType, &["objectType", "type", "objekttyp"]),
    (ObjSys::Key, &["key", "objectKey", "schlüssel"]),
    (ObjSys::Name, &["name", "label"]),
    (ObjSys::Schema, &["objectSchema", "schema"]),
    (ObjSys::Created, &["created", "erstellt"]),
    (ObjSys::Updated, &["updated", "aktualisiert"]),
    (ObjSys::Text, &["text"]),
];

/// An attribute's type as the issue compiler knows the same kind of value.
fn value_type(attr: &AssetAttribute) -> &'static str {
    match attr.ty.as_str() {
        "textarea" => "text_area",
        "number" => "number",
        "boolean" => "checkbox",
        "date" => "date",
        "datetime" => "date_time",
        "url" => "url",
        "email" => "email",
        "select" | "status" => "dropdown",
        "user" => "user",
        "issue" => "card",
        "reference" => "reference",
        _ => "text",
    }
}

enum Field {
    Sys(ObjSys),
    /// Attributes of that name, each with the types it applies to.
    Attrs(String, Vec<(Group, bool)>),
}

pub struct Aql<'a> {
    cat: &'a Catalog,
    values: Compiler<'a>,
}

impl<'a> Aql<'a> {
    pub fn new(cat: &'a Catalog) -> Self {
        Aql {
            cat,
            values: Compiler::new(cat),
        }
    }

    /// Objects of the schemas the caller may read.
    pub fn visible(&self) -> Frag {
        Frag::sql("o.schema_id = ANY(")
            .b(Bind::Uuids(
                self.cat.assets.schemas.iter().map(|s| s.id).collect(),
            ))
            .s(")")
    }

    fn resolve(&self, f: &Ident) -> Result<Field, QueryError> {
        let name = f.name.trim();
        for (sys, names) in OBJECT_FIELDS {
            if names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                return Ok(Field::Sys(*sys));
            }
        }
        let a = &self.cat.assets;
        let groups: Vec<(Group, bool)> = a
            .attributes
            .iter()
            .filter(|x| x.name.eq_ignore_ascii_case(name))
            .map(|x| {
                (
                    Group {
                        slug: x.id.to_string(),
                        ty: value_type(x).to_owned(),
                        multiple: x.multiple,
                        items: x.options.clone(),
                        card_types: vec![],
                        workspaces: vec![],
                        object_types: a.with_subtypes(x.object_type_id),
                        data: "o.data",
                    },
                    x.ty == "reference",
                )
            })
            .collect();
        if groups.is_empty() {
            return Err(err(
                f.span,
                format!("there is no field or attribute `{name}`"),
            ));
        }
        Ok(Field::Attrs(name.to_owned(), groups))
    }

    pub fn expr(&self, e: &Expr) -> Result<Frag, QueryError> {
        Ok(match e {
            Expr::And(p) => Frag::and(p.iter().map(|x| self.expr(x)).collect::<Result<_, _>>()?),
            Expr::Or(p) => Frag::or(p.iter().map(|x| self.expr(x)).collect::<Result<_, _>>()?),
            Expr::Not(x) => self.expr(x)?.not(),
            Expr::Clause(c) => Frag::sql("COALESCE(").f(self.clause(c)?).s(", false)"),
        })
    }

    fn clause(&self, c: &Clause) -> Result<Frag, QueryError> {
        if matches!(c.kind, ClauseKind::Was { .. } | ClauseKind::Changed { .. }) {
            return Err(err(
                c.span,
                "WAS and CHANGED are for issues; an object's changes are in its history",
            ));
        }
        let cond = normalize(&c.kind);
        match self.resolve(&c.field)? {
            Field::Sys(sys) => self.system(sys, c, cond),
            Field::Attrs(name, groups) => {
                let mut parts = vec![];
                for (g, reference) in &groups {
                    let pred = if *reference {
                        self.reference(g, c, &cond)?
                    } else {
                        self.values.custom(&name, g, c, &cond)?
                    };
                    parts.push(Frag::and(vec![scope(g), pred]));
                }
                Ok(Frag::or(parts))
            }
        }
    }

    /// Object keys (`IT-12`) as a condition on `o2`, an alias of `assets.objects`; other words
    /// name objects by their name.
    pub(super) fn object_match(&self, alias: &str, values: &[&Value]) -> Result<Frag, QueryError> {
        let (mut prefixes, mut numbers, mut names) = (vec![], vec![], vec![]);
        for v in values {
            let (text, _) = lit(v)
                .ok_or_else(|| err(v.span(), "expected an object key such as IT-12, or a name"))?;
            let key = text.rsplit_once('-').and_then(|(p, n)| {
                let p = p.to_ascii_uppercase();
                let n = n.parse::<i32>().ok()?;
                self.cat
                    .assets
                    .schemas
                    .iter()
                    .any(|s| s.key == p)
                    .then_some((p, n))
            });
            match key {
                Some((p, n)) => {
                    prefixes.push(p);
                    numbers.push(n);
                }
                None => names.push(text.trim().to_lowercase()),
            }
        }
        let mut parts = vec![];
        if !prefixes.is_empty() {
            parts.push(
                Frag::sql("EXISTS (SELECT 1 FROM assets.schemas ks JOIN unnest(")
                .b(Bind::Texts(prefixes))
                .s("::text[], ")
                .b(Bind::I32s(numbers))
                .s(&format!(
                    "::int[]) u(p, n) ON ks.key = u.p WHERE ks.id = {alias}.schema_id AND {alias}.number = u.n AND ks.project_id = "
                ))
                .b(Bind::Uuid(self.cat.project_id))
                .s(")"),
            );
        }
        if !names.is_empty() {
            parts.push(
                Frag::sql(&format!("lower({alias}.name) = ANY("))
                    .b(Bind::Texts(names))
                    .s("::text[])"),
            );
        }
        Ok(Frag::or(parts))
    }

    fn reference(&self, g: &Group, c: &Clause, cond: &Cond) -> Result<Frag, QueryError> {
        let attr: Uuid = g.slug.parse().unwrap();
        let refs = |target: Frag| {
            Frag::sql("EXISTS (SELECT 1 FROM assets.object_references r JOIN assets.objects t ON t.id = r.to_object_id WHERE r.from_object_id = o.id AND r.attribute_id = ")
                .b(Bind::Uuid(attr))
                .s(" AND ")
                .f(target)
                .s(")")
        };
        let empty = refs(Frag::sql("TRUE")).not();
        match cond {
            Cond::Empty(negated) => Ok(if *negated { empty.not() } else { empty }),
            Cond::In {
                negated,
                values,
                empty: has_empty,
            } => {
                self.values.no_func(values)?;
                Ok(membership(
                    *negated,
                    refs(self.object_match("t", values)?),
                    *has_empty,
                    empty,
                ))
            }
            Cond::Like(negated, v) => {
                let (t, _) =
                    lit(v).ok_or_else(|| err(v.span(), "expected the text to search for"))?;
                let m = refs(
                    Frag::sql("t.name ILIKE ")
                        .b(Bind::Text(super::compile::like_pattern(t)))
                        .s(" ESCAPE '\\'"),
                );
                Ok(if *negated { m.not() } else { m })
            }
            Cond::Cmp(op, _) => Err(err(
                c.span,
                format!("`{}` cannot be used with a reference", op.symbol()),
            )),
        }
    }

    fn system(&self, sys: ObjSys, c: &Clause, cond: Cond) -> Result<Frag, QueryError> {
        let fname = &c.field.name;
        let unsupported = |what: &str| {
            err(
                c.span,
                format!("{what} cannot be used with the field `{fname}`"),
            )
        };
        let a = &self.cat.assets;
        match sys {
            ObjSys::ObjectType | ObjSys::Schema => {
                let Cond::In {
                    negated, values, ..
                } = cond
                else {
                    return Err(unsupported("this operator"));
                };
                let mut ids = vec![];
                for v in &values {
                    match v {
                        Value::Func { name, args, span }
                            if sys == ObjSys::ObjectType
                                && name.eq_ignore_ascii_case("objectTypeAndChildren") =>
                        {
                            let [arg] = args.as_slice() else {
                                return Err(err(
                                    *span,
                                    "objectTypeAndChildren() takes one object type",
                                ));
                            };
                            let (t, s) = lit(arg)
                                .ok_or_else(|| err(arg.span(), "expected an object type"))?;
                            let roots: Vec<Uuid> = a
                                .types
                                .iter()
                                .filter(|x| x.name.eq_ignore_ascii_case(t.trim()))
                                .map(|x| x.id)
                                .collect();
                            if roots.is_empty() {
                                return Err(err(s, format!("there is no object type `{t}`")));
                            }
                            for r in roots {
                                ids.extend(a.with_subtypes(r));
                            }
                        }
                        Value::Func { name, span, .. } => {
                            return Err(err(
                                *span,
                                format!("{name}() cannot be used with `{fname}`"),
                            ))
                        }
                        other => {
                            let (t, s) = lit(other).unwrap();
                            let t = t.trim();
                            let hits: Vec<Uuid> = if sys == ObjSys::ObjectType {
                                a.types
                                    .iter()
                                    .filter(|x| x.name.eq_ignore_ascii_case(t))
                                    .map(|x| x.id)
                                    .collect()
                            } else {
                                a.schemas
                                    .iter()
                                    .filter(|x| {
                                        x.key.eq_ignore_ascii_case(t)
                                            || x.name.eq_ignore_ascii_case(t)
                                    })
                                    .map(|x| x.id)
                                    .collect()
                            };
                            if hits.is_empty() {
                                let what = if sys == ObjSys::ObjectType {
                                    "object type"
                                } else {
                                    "object schema"
                                };
                                return Err(err(s, format!("there is no {what} `{t}`")));
                            }
                            ids.extend(hits);
                        }
                    }
                }
                let col = if sys == ObjSys::ObjectType {
                    "o.object_type_id"
                } else {
                    "o.schema_id"
                };
                let m = Frag::sql(&format!("{col} = ANY("))
                    .b(Bind::Uuids(ids))
                    .s(")");
                Ok(if negated { m.not() } else { m })
            }
            ObjSys::Key => match cond {
                Cond::In {
                    negated, values, ..
                } => {
                    self.values.no_func(&values)?;
                    for v in &values {
                        let (t, s) = lit(v).unwrap();
                        let ok = t.rsplit_once('-').is_some_and(|(p, n)| {
                            n.parse::<i32>().is_ok()
                                && a.schemas.iter().any(|x| x.key.eq_ignore_ascii_case(p))
                        });
                        if !ok {
                            return Err(err(
                                s,
                                format!("`{t}` is not the key of an object, such as IT-12"),
                            ));
                        }
                    }
                    let m = self.object_match("o", &values)?;
                    Ok(if negated { m.not() } else { m })
                }
                _ => Err(unsupported("this operator")),
            },
            ObjSys::Name => match cond {
                Cond::In {
                    negated, values, ..
                } => {
                    self.values.no_func(&values)?;
                    let names: Vec<String> = values
                        .iter()
                        .map(|v| lit(v).unwrap().0.trim().to_lowercase())
                        .collect();
                    let m = Frag::sql("lower(o.name) = ANY(")
                        .b(Bind::Texts(names))
                        .s("::text[])");
                    Ok(if negated { m.not() } else { m })
                }
                Cond::Like(negated, v) => {
                    let (t, _) =
                        lit(v).ok_or_else(|| err(v.span(), "expected the text to search for"))?;
                    let m = Frag::sql("o.name ILIKE ")
                        .b(Bind::Text(super::compile::like_pattern(t)))
                        .s(" ESCAPE '\\'");
                    Ok(if negated { m.not() } else { m })
                }
                _ => Err(unsupported("this operator")),
            },
            ObjSys::Created | ObjSys::Updated => {
                let col = || {
                    Frag::sql(if sys == ObjSys::Created {
                        "o.created_at"
                    } else {
                        "o.updated_at"
                    })
                };
                match cond {
                    Cond::In {
                        negated,
                        values,
                        empty: false,
                    } => {
                        let m = Frag::or(
                            values
                                .iter()
                                .map(|v| Ok(time_eq_frag(col(), self.values.when(v)?)))
                                .collect::<Result<_, QueryError>>()?,
                        );
                        Ok(if negated { m.not() } else { m })
                    }
                    Cond::Cmp(op, v) => Ok(time_cmp_frag(col(), op, self.values.when(v)?)),
                    _ => Err(unsupported("this operator")),
                }
            }
            ObjSys::Text => match cond {
                Cond::Like(negated, v) => {
                    let (t, s) =
                        lit(v).ok_or_else(|| err(v.span(), "expected the text to search for"))?;
                    let m = Frag::sql("o.search @@ to_tsquery('simple', ")
                        .b(Bind::Text(ts_query(t, s)?))
                        .s(")");
                    Ok(if negated { m.not() } else { m })
                }
                _ => Err(err(c.span, "`text` can only be searched with `~` or `!~`")),
            },
        }
    }

    pub fn order(&self, order: &[Order]) -> Result<Frag, QueryError> {
        let mut out = Frag::sql(" ORDER BY ");
        for o in order {
            let dir = if o.desc {
                " DESC NULLS LAST, "
            } else {
                " ASC NULLS LAST, "
            };
            let exprs = match self.resolve(&o.field)? {
                Field::Sys(ObjSys::Name) => vec![Frag::sql("lower(o.name)")],
                Field::Sys(ObjSys::Key) => vec![
                    Frag::sql("(SELECT os.key FROM assets.schemas os WHERE os.id = o.schema_id)"),
                    Frag::sql("o.number"),
                ],
                Field::Sys(ObjSys::Created) => vec![Frag::sql("o.created_at")],
                Field::Sys(ObjSys::Updated) => vec![Frag::sql("o.updated_at")],
                Field::Sys(ObjSys::ObjectType) => vec![Frag::sql(
                    "(SELECT lower(ot.name) FROM assets.object_types ot WHERE ot.id = o.object_type_id)",
                )],
                Field::Sys(ObjSys::Schema) => vec![Frag::sql(
                    "(SELECT os.key FROM assets.schemas os WHERE os.id = o.schema_id)",
                )],
                Field::Sys(ObjSys::Text) => {
                    return Err(err(o.field.span, "objects cannot be sorted by `text`"))
                }
                Field::Attrs(_, groups) => {
                    let plain: Vec<Group> = groups.into_iter().filter(|(_, r)| !r).map(|(g, _)| g).collect();
                    if plain.is_empty() {
                        return Err(err(o.field.span, "objects cannot be sorted by a reference"));
                    }
                    vec![sort_expr(&plain)]
                }
            };
            for e in exprs {
                out = out.f(e).s(dir);
            }
        }
        Ok(out.s("lower(o.name), o.id"))
    }
}

/// The values of an issue field of type `asset`: object keys or names, and `aql("...")` for the
/// objects a query finds. A condition on `c.data -> slug`.
pub(super) fn asset_values(
    cat: &Catalog,
    g: &Group,
    values: &[&Value],
) -> Result<Frag, QueryError> {
    let aql = Aql::new(cat);
    let member = super::compile::member_sub("o.id::text", g);
    let mut parts = vec![];
    let mut plain = vec![];
    for v in values {
        match v {
            Value::Func { name, args, span } if name.eq_ignore_ascii_case("aql") => {
                let [q] = args.as_slice() else {
                    return Err(err(*span, "aql() takes one query, in quotes"));
                };
                let (text, qspan) =
                    lit(q).ok_or_else(|| err(q.span(), "expected a query in quotes"))?;
                // Mistakes inside are reported at the query's place in the outer one.
                let inner = super::syntax::parse(text)
                    .map_err(|e| err(qspan, format!("in aql(): {}", e.message)))?;
                let cond = match &inner.expr {
                    Some(e) => aql
                        .expr(e)
                        .map_err(|e| err(qspan, format!("in aql(): {}", e.message)))?,
                    None => Frag::sql("TRUE"),
                };
                parts.push(
                    Frag::sql("EXISTS (SELECT 1 FROM assets.objects o WHERE ")
                        .f(aql.visible())
                        .s(" AND ")
                        .f(cond)
                        .s(" AND ")
                        .f(member.clone())
                        .s(")"),
                );
            }
            Value::Func { name, span, .. } => {
                return Err(err(
                    *span,
                    format!("{name}() does not give objects; use aql(\"...\")"),
                ))
            }
            other => plain.push(*other),
        }
    }
    if !plain.is_empty() {
        parts.push(
            Frag::sql("EXISTS (SELECT 1 FROM assets.objects o WHERE ")
                .f(aql.visible())
                .s(" AND ")
                .f(aql.object_match("o", &plain)?)
                .s(" AND ")
                .f(member)
                .s(")"),
        );
    }
    Ok(Frag::or(parts))
}
