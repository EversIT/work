//! Lexer and parser of the query language. Pure functions over text: no database, no catalog.
//!
//! ```text
//! query   := [expr] [ORDER BY order {, order}]
//! expr    := and {OR and}
//! and     := unary {AND unary}
//! unary   := NOT unary | '(' expr ')' | clause
//! clause  := field op value
//!          | field [NOT] IN list
//!          | field IS [NOT] (EMPTY | NULL)
//!          | field WAS [NOT] [IN] (value | list) {pred}
//!          | field CHANGED {pred}
//! pred    := FROM v | TO v | BY v | AFTER v | BEFORE v | ON v | DURING '(' v ',' v ')'
//! value   := word | "string" | 'string' | EMPTY | NULL | name '(' [value {, value}] ')'
//! list    := '(' value {, value} ')' | function call
//! op      := = | != | < | <= | > | >= | ~ | !~
//! ```
//!
//! Keywords are case-insensitive. Positions are character offsets, so an editor can underline
//! the part of the text an error is about.

use serde::Serialize;
use utoipa::ToSchema;

pub const MAX_LEN: usize = 4000;
const MAX_DEPTH: usize = 12;
const MAX_CLAUSES: usize = 100;
const MAX_LIST: usize = 100;
const MAX_ORDER: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    fn to(self, other: Span) -> Span {
        Span {
            start: self.start,
            end: other.end,
        }
    }
}

/// A mistake in a query, with the part of the text it is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct QueryError {
    pub message: String,
    pub start: usize,
    pub end: usize,
}

impl QueryError {
    pub fn at(span: Span, message: impl Into<String>) -> Self {
        QueryError {
            message: message.into(),
            start: span.start,
            end: span.end,
        }
    }
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (at {}-{})", self.message, self.start, self.end)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    Like,
    NotLike,
}

impl CmpOp {
    pub fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "=",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Lte => "<=",
            CmpOp::Gt => ">",
            CmpOp::Gte => ">=",
            CmpOp::Like => "~",
            CmpOp::NotLike => "!~",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A word or a quoted string.
    Lit {
        text: String,
        quoted: bool,
        span: Span,
    },
    Func {
        name: String,
        args: Vec<Value>,
        span: Span,
    },
    Empty(Span),
}

impl Value {
    pub fn span(&self) -> Span {
        match self {
            Value::Lit { span, .. } | Value::Func { span, .. } | Value::Empty(span) => *span,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Operand {
    One(Value),
    List(Vec<Value>, Span),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pred {
    From(Operand),
    To(Operand),
    By(Operand),
    After(Value),
    Before(Value),
    On(Value),
    During(Value, Value),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ClauseKind {
    Cmp(CmpOp, Value),
    In {
        negated: bool,
        values: Operand,
    },
    Empty {
        negated: bool,
    },
    Was {
        negated: bool,
        values: Operand,
        preds: Vec<(Pred, Span)>,
    },
    Changed {
        preds: Vec<(Pred, Span)>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Clause {
    pub field: Ident,
    pub kind: ClauseKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    Clause(Clause),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub field: Ident,
    pub desc: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Query {
    pub expr: Option<Expr>,
    pub order: Vec<Order>,
}

// ---- lexer -------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Str(String),
    Op(CmpOp),
    LParen,
    RParen,
    Comma,
    End,
}

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    span: Span,
}

fn word_char(c: char) -> bool {
    !(c.is_whitespace()
        || matches!(
            c,
            '=' | '!' | '<' | '>' | '~' | '(' | ')' | ',' | '"' | '\''
        ))
}

fn lex(src: &str) -> Result<Vec<Token>, QueryError> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        let single = |tok: Tok, len: usize| Token {
            tok,
            span: Span {
                start,
                end: start + len,
            },
        };
        let next = chars.get(i + 1).copied();
        match c {
            '(' => {
                out.push(single(Tok::LParen, 1));
                i += 1;
            }
            ')' => {
                out.push(single(Tok::RParen, 1));
                i += 1;
            }
            ',' => {
                out.push(single(Tok::Comma, 1));
                i += 1;
            }
            '=' => {
                out.push(single(Tok::Op(CmpOp::Eq), 1));
                i += 1;
            }
            '~' => {
                out.push(single(Tok::Op(CmpOp::Like), 1));
                i += 1;
            }
            '!' if next == Some('=') => {
                out.push(single(Tok::Op(CmpOp::Ne), 2));
                i += 2;
            }
            '!' if next == Some('~') => {
                out.push(single(Tok::Op(CmpOp::NotLike), 2));
                i += 2;
            }
            '<' if next == Some('=') => {
                out.push(single(Tok::Op(CmpOp::Lte), 2));
                i += 2;
            }
            '>' if next == Some('=') => {
                out.push(single(Tok::Op(CmpOp::Gte), 2));
                i += 2;
            }
            '<' if next == Some('>') => {
                out.push(single(Tok::Op(CmpOp::Ne), 2));
                i += 2;
            }
            '<' => {
                out.push(single(Tok::Op(CmpOp::Lt), 1));
                i += 1;
            }
            '>' => {
                out.push(single(Tok::Op(CmpOp::Gt), 1));
                i += 1;
            }
            '!' => {
                return Err(QueryError::at(
                    Span {
                        start,
                        end: start + 1,
                    },
                    "`!` must be followed by `=` or `~`",
                ))
            }
            '"' | '\'' => {
                let quote = c;
                let mut s = String::new();
                i += 1;
                loop {
                    match chars.get(i) {
                        None => {
                            return Err(QueryError::at(
                                Span { start, end: i },
                                "the quoted text is not closed",
                            ))
                        }
                        Some('\\') => {
                            match chars.get(i + 1) {
                                Some(&e) => s.push(e),
                                None => {
                                    return Err(QueryError::at(
                                        Span { start, end: i + 1 },
                                        "the quoted text is not closed",
                                    ))
                                }
                            }
                            i += 2;
                        }
                        Some(&q) if q == quote => {
                            i += 1;
                            break;
                        }
                        Some(&x) => {
                            s.push(x);
                            i += 1;
                        }
                    }
                }
                out.push(Token {
                    tok: Tok::Str(s),
                    span: Span { start, end: i },
                });
            }
            _ => {
                while i < chars.len() && word_char(chars[i]) {
                    i += 1;
                }
                out.push(Token {
                    tok: Tok::Word(chars[start..i].iter().collect()),
                    span: Span { start, end: i },
                });
            }
        }
    }
    out.push(Token {
        tok: Tok::End,
        span: Span {
            start: chars.len(),
            end: chars.len(),
        },
    });
    Ok(out)
}

// ---- parser ------------------------------------------------------------------------------------

const KEYWORDS: &[&str] = &[
    "and", "or", "not", "in", "is", "empty", "null", "order", "by", "asc", "desc", "was",
    "changed", "from", "to", "after", "before", "on", "during",
];

pub fn is_keyword(w: &str) -> bool {
    KEYWORDS.iter().any(|k| k.eq_ignore_ascii_case(w))
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    clauses: usize,
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Word(w) => format!("`{w}`"),
        Tok::Str(s) => format!("\"{s}\""),
        Tok::Op(o) => format!("`{}`", o.symbol()),
        Tok::LParen => "`(`".into(),
        Tok::RParen => "`)`".into(),
        Tok::Comma => "`,`".into(),
        Tok::End => "the end of the query".into(),
    }
}

impl Parser {
    fn peek(&self) -> &Token {
        &self.toks[self.pos]
    }

    fn peek_at(&self, n: usize) -> &Token {
        &self.toks[(self.pos + n).min(self.toks.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn is_kw(&self, kw: &str) -> bool {
        matches!(&self.peek().tok, Tok::Word(w) if w.eq_ignore_ascii_case(kw))
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn unexpected(&self, wanted: &str) -> QueryError {
        let t = self.peek();
        QueryError::at(
            t.span,
            format!("expected {wanted}, found {}", describe(&t.tok)),
        )
    }

    fn expect(&mut self, tok: Tok, wanted: &str) -> Result<Span, QueryError> {
        if self.peek().tok == tok {
            Ok(self.bump().span)
        } else {
            Err(self.unexpected(wanted))
        }
    }

    fn query(&mut self) -> Result<Query, QueryError> {
        let mut q = Query::default();
        if !self.is_kw("order") && self.peek().tok != Tok::End {
            q.expr = Some(self.or(0)?);
        }
        if self.eat_kw("order") {
            if !self.eat_kw("by") {
                return Err(self.unexpected("BY after ORDER"));
            }
            loop {
                let field = self.field("a field to sort by")?;
                let desc = if self.eat_kw("desc") {
                    true
                } else {
                    self.eat_kw("asc");
                    false
                };
                q.order.push(Order { field, desc });
                if q.order.len() > MAX_ORDER {
                    return Err(QueryError::at(
                        q.order.last().unwrap().field.span,
                        format!("sort by at most {MAX_ORDER} fields"),
                    ));
                }
                if self.peek().tok != Tok::Comma {
                    break;
                }
                self.bump();
            }
        }
        if self.peek().tok != Tok::End {
            let wanted = if q.order.is_empty() {
                "AND, OR or ORDER BY"
            } else {
                "`,`, ASC or DESC"
            };
            return Err(self.unexpected(wanted));
        }
        Ok(q)
    }

    fn or(&mut self, depth: usize) -> Result<Expr, QueryError> {
        let mut parts = vec![self.and(depth)?];
        while self.eat_kw("or") {
            parts.push(self.and(depth)?);
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Expr::Or(parts)
        })
    }

    fn and(&mut self, depth: usize) -> Result<Expr, QueryError> {
        let mut parts = vec![self.unary(depth)?];
        while self.eat_kw("and") {
            parts.push(self.unary(depth)?);
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Expr::And(parts)
        })
    }

    fn unary(&mut self, depth: usize) -> Result<Expr, QueryError> {
        if depth > MAX_DEPTH {
            return Err(QueryError::at(
                self.peek().span,
                "the query is nested too deeply",
            ));
        }
        if self.eat_kw("not") {
            return Ok(Expr::Not(Box::new(self.unary(depth + 1)?)));
        }
        if self.peek().tok == Tok::LParen {
            self.bump();
            let e = self.or(depth + 1)?;
            self.expect(Tok::RParen, "`)`")?;
            return Ok(e);
        }
        self.clause()
    }

    fn field(&mut self, wanted: &str) -> Result<Ident, QueryError> {
        let t = self.peek().clone();
        match t.tok {
            Tok::Word(w) if !is_keyword(&w) => {
                self.bump();
                Ok(Ident {
                    name: w,
                    span: t.span,
                })
            }
            Tok::Str(s) => {
                self.bump();
                Ok(Ident {
                    name: s,
                    span: t.span,
                })
            }
            _ => Err(self.unexpected(wanted)),
        }
    }

    fn clause(&mut self) -> Result<Expr, QueryError> {
        let field = self.field("a field name")?;
        self.clauses += 1;
        if self.clauses > MAX_CLAUSES {
            return Err(QueryError::at(
                field.span,
                format!("a query can have at most {MAX_CLAUSES} conditions"),
            ));
        }
        let start = field.span;
        let kind = match self.peek().tok.clone() {
            Tok::Op(op) => {
                self.bump();
                ClauseKind::Cmp(op, self.value()?)
            }
            Tok::Word(w) if w.eq_ignore_ascii_case("in") => {
                self.bump();
                ClauseKind::In {
                    negated: false,
                    values: self.list()?,
                }
            }
            Tok::Word(w) if w.eq_ignore_ascii_case("not") => {
                self.bump();
                if !self.eat_kw("in") {
                    return Err(self.unexpected("IN after NOT"));
                }
                ClauseKind::In {
                    negated: true,
                    values: self.list()?,
                }
            }
            Tok::Word(w) if w.eq_ignore_ascii_case("is") => {
                self.bump();
                let negated = self.eat_kw("not");
                if !(self.eat_kw("empty") || self.eat_kw("null")) {
                    return Err(self.unexpected("EMPTY"));
                }
                ClauseKind::Empty { negated }
            }
            Tok::Word(w) if w.eq_ignore_ascii_case("was") => {
                self.bump();
                let negated = self.eat_kw("not");
                let values = if self.eat_kw("in") {
                    self.list()?
                } else {
                    Operand::One(self.value()?)
                };
                ClauseKind::Was {
                    negated,
                    values,
                    preds: self.preds()?,
                }
            }
            Tok::Word(w) if w.eq_ignore_ascii_case("changed") => {
                self.bump();
                ClauseKind::Changed {
                    preds: self.preds()?,
                }
            }
            _ => {
                return Err(self.unexpected(
                    "an operator (=, !=, <, <=, >, >=, ~, !~, IN, NOT IN, IS, WAS, CHANGED)",
                ))
            }
        };
        let end = self.toks[self.pos.saturating_sub(1)].span;
        Ok(Expr::Clause(Clause {
            field,
            kind,
            span: start.to(end),
        }))
    }

    fn preds(&mut self) -> Result<Vec<(Pred, Span)>, QueryError> {
        let mut out = vec![];
        loop {
            let start = self.peek().span;
            let p = if self.eat_kw("from") {
                Pred::From(self.one_or_list()?)
            } else if self.eat_kw("to") {
                Pred::To(self.one_or_list()?)
            } else if self.eat_kw("by") {
                Pred::By(self.one_or_list()?)
            } else if self.eat_kw("after") {
                Pred::After(self.value()?)
            } else if self.eat_kw("before") {
                Pred::Before(self.value()?)
            } else if self.eat_kw("on") {
                Pred::On(self.value()?)
            } else if self.eat_kw("during") {
                self.expect(Tok::LParen, "`(` after DURING")?;
                let a = self.value()?;
                self.expect(Tok::Comma, "`,`")?;
                let b = self.value()?;
                self.expect(Tok::RParen, "`)`")?;
                Pred::During(a, b)
            } else {
                return Ok(out);
            };
            let end = self.toks[self.pos.saturating_sub(1)].span;
            out.push((p, start.to(end)));
            if out.len() > 8 {
                return Err(QueryError::at(start, "too many history conditions"));
            }
        }
    }

    fn one_or_list(&mut self) -> Result<Operand, QueryError> {
        if self.peek().tok == Tok::LParen {
            self.list()
        } else {
            Ok(Operand::One(self.value()?))
        }
    }

    fn list(&mut self) -> Result<Operand, QueryError> {
        // A function that stands for a list: `sprint IN openSprints()`.
        if matches!(self.peek().tok, Tok::Word(_)) && self.peek_at(1).tok == Tok::LParen {
            return Ok(Operand::One(self.value()?));
        }
        let open = self.expect(Tok::LParen, "`(` and a list of values")?;
        let mut items = vec![self.value()?];
        while self.peek().tok == Tok::Comma {
            self.bump();
            items.push(self.value()?);
            if items.len() > MAX_LIST {
                return Err(QueryError::at(
                    items.last().unwrap().span(),
                    format!("a list can have at most {MAX_LIST} values"),
                ));
            }
        }
        let close = self.expect(Tok::RParen, "`,` or `)`")?;
        Ok(Operand::List(items, open.to(close)))
    }

    fn value(&mut self) -> Result<Value, QueryError> {
        let t = self.peek().clone();
        match t.tok {
            Tok::Str(s) => {
                self.bump();
                Ok(Value::Lit {
                    text: s,
                    quoted: true,
                    span: t.span,
                })
            }
            Tok::Word(w) if w.eq_ignore_ascii_case("empty") || w.eq_ignore_ascii_case("null") => {
                self.bump();
                Ok(Value::Empty(t.span))
            }
            Tok::Word(w) if self.peek_at(1).tok == Tok::LParen => {
                self.bump();
                self.bump();
                let mut args = vec![];
                if self.peek().tok != Tok::RParen {
                    args.push(self.value()?);
                    while self.peek().tok == Tok::Comma {
                        self.bump();
                        args.push(self.value()?);
                        if args.len() > 5 {
                            return Err(QueryError::at(t.span, "too many arguments"));
                        }
                    }
                }
                let close = self.expect(Tok::RParen, "`,` or `)`")?;
                Ok(Value::Func {
                    name: w,
                    args,
                    span: t.span.to(close),
                })
            }
            Tok::Word(w) if !is_keyword(&w) => {
                self.bump();
                Ok(Value::Lit {
                    text: w,
                    quoted: false,
                    span: t.span,
                })
            }
            _ => Err(self.unexpected("a value")),
        }
    }
}

pub fn parse(src: &str) -> Result<Query, QueryError> {
    let n = src.chars().count();
    if n > MAX_LEN {
        return Err(QueryError::at(
            Span {
                start: MAX_LEN,
                end: n,
            },
            format!("a query can be at most {MAX_LEN} characters long"),
        ));
    }
    let toks = lex(src)?;
    let mut p = Parser {
        toks,
        pos: 0,
        clauses: 0,
    };
    p.query()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clause(q: &str) -> Clause {
        match parse(q).unwrap().expr.unwrap() {
            Expr::Clause(c) => c,
            e => panic!("not a clause: {e:?}"),
        }
    }

    #[test]
    fn precedence_and_grouping() {
        let q = parse("a = 1 OR b = 2 AND NOT c = 3").unwrap();
        match q.expr.unwrap() {
            Expr::Or(parts) => {
                assert_eq!(parts.len(), 2);
                assert!(matches!(&parts[1], Expr::And(x) if matches!(x[1], Expr::Not(_))));
            }
            e => panic!("{e:?}"),
        }
        let q = parse("(a = 1 or b = 2) and c = 3").unwrap();
        assert!(matches!(q.expr.unwrap(), Expr::And(x) if matches!(x[0], Expr::Or(_))));
    }

    #[test]
    fn operators_values_and_functions() {
        let c = clause("\"Story points\" >= 5");
        assert_eq!(c.field.name, "Story points");
        assert!(
            matches!(c.kind, ClauseKind::Cmp(CmpOp::Gte, Value::Lit { ref text, .. }) if text == "5")
        );
        let c = clause("status not in (Done, 'In Review', EMPTY)");
        assert!(
            matches!(c.kind, ClauseKind::In { negated: true, values: Operand::List(ref v, _) } if v.len() == 3 && matches!(v[2], Value::Empty(_)))
        );
        let c = clause("sprint in openSprints()");
        assert!(
            matches!(c.kind, ClauseKind::In { values: Operand::One(Value::Func { ref name, .. }), .. } if name == "openSprints")
        );
        let c = clause("updated >= startOfDay(-7d)");
        assert!(
            matches!(c.kind, ClauseKind::Cmp(CmpOp::Gte, Value::Func { ref args, .. }) if args.len() == 1)
        );
        let c = clause("key = WEB-12");
        assert!(
            matches!(c.kind, ClauseKind::Cmp(CmpOp::Eq, Value::Lit { ref text, .. }) if text == "WEB-12")
        );
        let c = clause("assignee is not empty");
        assert_eq!(c.kind, ClauseKind::Empty { negated: true });
        let c = clause("summary !~ \"say \\\"hi\\\"\"");
        assert!(
            matches!(c.kind, ClauseKind::Cmp(CmpOp::NotLike, Value::Lit { ref text, quoted: true, .. }) if text == "say \"hi\"")
        );
    }

    #[test]
    fn history_clauses() {
        let c = clause("status was not in (Done, Closed) before -1w by currentUser()");
        match c.kind {
            ClauseKind::Was { negated, preds, .. } => {
                assert!(negated);
                assert_eq!(preds.len(), 2);
            }
            k => panic!("{k:?}"),
        }
        let c = clause("assignee changed from EMPTY to currentUser() during (2026-01-01, now())");
        assert!(matches!(c.kind, ClauseKind::Changed { ref preds } if preds.len() == 3));
    }

    #[test]
    fn order_by() {
        let q = parse("project = WEB ORDER BY priority DESC, created").unwrap();
        assert_eq!(q.order.len(), 2);
        assert!(q.order[0].desc && !q.order[1].desc);
        let q = parse("order by updated desc").unwrap();
        assert!(q.expr.is_none() && q.order.len() == 1);
        assert!(parse("").unwrap().expr.is_none());
    }

    #[test]
    fn errors_point_at_the_problem() {
        let e = parse("status = ").unwrap_err();
        assert!(e.message.contains("expected a value"), "{e:?}");
        assert_eq!(e.start, 9);
        let e = parse("status = Done AND").unwrap_err();
        assert!(e.message.contains("field name"), "{e:?}");
        let e = parse("status = 'Done").unwrap_err();
        assert!(e.message.contains("not closed"));
        let e = parse("status = Done priority = High").unwrap_err();
        assert_eq!((e.start, e.end), (14, 22));
        let e = parse("status ! Done").unwrap_err();
        assert_eq!(e.start, 7);
        let e = parse("(a = 1").unwrap_err();
        assert!(e.message.contains("`)`"));
        let e = parse("a in 1").unwrap_err();
        assert!(e.message.contains("list"));
        let e = parse("summary ~ äöü und").unwrap_err();
        // Character offsets, not bytes.
        assert_eq!(e.start, 14);
    }

    #[test]
    fn limits() {
        let deep = format!("{}a = 1{}", "(".repeat(20), ")".repeat(20));
        assert!(parse(&deep).is_err());
        let many = vec!["a = 1"; 120].join(" AND ");
        assert!(parse(&many).is_err());
        assert!(parse(&"a".repeat(MAX_LEN + 1)).is_err());
        let list = format!("a in ({})", vec!["x"; 120].join(","));
        assert!(parse(&list).is_err());
    }
}
