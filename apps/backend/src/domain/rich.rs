//! Rich text is stored as a Plate (Slate) value: a JSON array of blocks, each an element with
//! `type` and `children`, down to text leaves (`{"text": "…", "bold": true}`). The server never
//! trusts its shape: only the elements, properties and marks the editor offers are accepted, links
//! may only point at `http(s)` or `mailto`, colours are `#rrggbb`, and size and depth are bounded.
//! Clients render the value themselves from this structure (no HTML is stored or injected
//! anywhere), so an accepted value cannot carry script. Plain strings stay valid for content
//! written before the editor existed.
//!
//! Documents written by the earlier editor (ProseMirror, `{"type": "doc"}`) are converted once by
//! the data migration (`from_prosemirror`); they are no longer accepted from clients.

use serde_json::{json, Map, Value};

/// How large a document may be. Issue fields and comments keep the small bounds they always had;
/// wiki pages are long documents (an imported Confluence page with big tables easily has tens of
/// thousands of nodes), so they get their own.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub bytes: usize,
    pub depth: usize,
    pub nodes: usize,
    pub text: usize,
}

impl Limits {
    pub const FIELD: Limits = Limits {
        bytes: 200_000,
        depth: 12,
        nodes: 5_000,
        text: 100_000,
    };
    pub const PAGE: Limits = Limits {
        bytes: 5_000_000,
        depth: 32,
        nodes: 200_000,
        text: 2_000_000,
    };
}

const MAX_BYTES: usize = Limits::FIELD.bytes;

/// The kinds of callout, also used for GitHub's alert syntax in Markdown.
pub const CALLOUT_VARIANTS: [&str; 6] = ["info", "note", "tip", "success", "warning", "error"];
const STATUS_COLORS: [&str; 6] = ["neutral", "purple", "blue", "red", "yellow", "green"];
const LIST_STYLES: [&str; 9] = [
    "disc",
    "circle",
    "square",
    "decimal",
    "lower-alpha",
    "upper-alpha",
    "lower-roman",
    "upper-roman",
    "todo",
];

/// What an element holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// A block of text: its children are text leaves and inline elements.
    TextBlock,
    /// A block of blocks (or, for a callout, of text).
    Container,
    /// A block without content (rule, image, kept macro).
    VoidBlock,
    /// An inline element with text inside (a link).
    Inline,
    /// An inline element without content (mention, date, status).
    VoidInline,
}

fn kind(ty: &str) -> Option<Kind> {
    Some(match ty {
        "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "code_line" | "toggle" => Kind::TextBlock,
        "blockquote" | "callout" | "table" | "tr" | "td" | "th" | "code_block" | "column_group"
        | "column" => Kind::Container,
        "hr" | "img" | "file" | "legacy_macro" | "properties_report" | "issue_embed" | "toc"
        | "child_pages" => Kind::VoidBlock,
        "a" => Kind::Inline,
        "mention" | "date" | "status" => Kind::VoidInline,
        _ => return None,
    })
}

/// Properties every block may carry: its id (drag and drop, toggles), indentation, list and
/// alignment. Table internals and code lines are laid out by their container instead.
const BLOCK_PROPS: [&str; 9] = [
    "id",
    "indent",
    "listStyleType",
    "listStart",
    "listRestart",
    "listRestartPolite",
    "checked",
    "align",
    "lineHeight",
];

/// element type -> its own properties (besides `type`, `children` and, for blocks, `BLOCK_PROPS`)
fn own_props(ty: &str) -> &'static [&'static str] {
    match ty {
        "code_block" => &["lang"],
        "table" => &["colSizes", "marginLeft"],
        "tr" => &["size"],
        // The share of the row a column takes, in percent.
        "column" => &["width"],
        "td" | "th" => &["colSpan", "rowSpan", "background", "size", "borders"],
        // `diagram`: the image is a draw.io drawing (a PNG carrying its source), editable again.
        "img" => &["fileId", "alt", "width", "align", "diagram"],
        // An attached file shown as a card in the text.
        "file" => &["fileId", "name", "contentType", "size"],
        "legacy_macro" => &["name", "format", "params", "body"],
        "callout" => &["variant", "icon"],
        "a" => &["url", "target"],
        "mention" => &["userId", "value"],
        "date" => &["date"],
        "status" => &["label", "color"],
        // A table of the page properties of every page with this label, kept up to date.
        "properties_report" => &["label", "columns"],
        // An issue shown as a card, by its key.
        "issue_embed" => &["issueKey"],
        _ => &[],
    }
}

/// Properties an element is useless without.
fn required_props(ty: &str) -> &'static [&'static str] {
    match ty {
        "img" | "file" => &["fileId"],
        "legacy_macro" => &["name"],
        "a" => &["url"],
        "mention" => &["userId", "value"],
        "date" => &["date"],
        "status" => &["label"],
        "properties_report" => &["label"],
        "issue_embed" => &["issueKey"],
        _ => &[],
    }
}

/// Text formatting: on/off marks and the two colours.
const BOOL_MARKS: [&str; 9] = [
    "bold",
    "italic",
    "underline",
    "strikethrough",
    "code",
    "subscript",
    "superscript",
    "highlight",
    "kbd",
];
const COLOR_MARKS: [&str; 2] = ["color", "backgroundColor"];

fn safe_href(href: &str) -> bool {
    let h = href.trim();
    h.len() <= 2048
        && !h.chars().any(|c| c.is_control())
        && (h.starts_with("https://") || h.starts_with("http://") || h.starts_with("mailto:"))
}

/// `#rrggbb`: the only colour form accepted, so a colour can never smuggle other CSS.
fn hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn short_str(v: &Value, max: usize) -> bool {
    v.as_str().is_some_and(|s| s.chars().count() <= max)
}

fn opt_str(v: &Value, max: usize) -> bool {
    v.is_null() || short_str(v, max)
}

fn iso_date(s: &str) -> bool {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok() && s.len() == 10
}

fn is_uuid(v: &Value) -> bool {
    v.as_str().is_some_and(|s| uuid::Uuid::parse_str(s).is_ok())
}

fn int_in(v: &Value, lo: i64, hi: i64) -> bool {
    v.as_i64().is_some_and(|n| (lo..=hi).contains(&n))
}

fn code_lang(v: &Value) -> bool {
    v.is_null()
        || v.as_str().is_some_and(|s| {
            s.len() <= 32
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-_#.".contains(c))
        })
}

/// The borders of a table cell: per side a colour, a width and a line style.
fn cell_borders(v: &Value) -> bool {
    v.as_object().is_some_and(|sides| {
        sides.iter().all(|(side, b)| {
            matches!(side.as_str(), "top" | "bottom" | "left" | "right")
                && b.as_object().is_some_and(|b| {
                    b.iter().all(|(k, x)| match k.as_str() {
                        "color" => x.as_str().is_some_and(hex_color),
                        "size" => int_in(x, 0, 20),
                        "style" => matches!(
                            x.as_str(),
                            Some("solid" | "dashed" | "dotted" | "double" | "none")
                        ),
                        _ => false,
                    })
                })
        })
    })
}

fn check_prop(ty: &str, k: &str, v: &Value) -> bool {
    match (ty, k) {
        (_, "id") => short_str(v, 64),
        (_, "indent") => int_in(v, 1, 20),
        (_, "listStyleType") => v.as_str().is_some_and(|s| LIST_STYLES.contains(&s)),
        (_, "listStart" | "listRestart" | "listRestartPolite") => int_in(v, 0, 100_000),
        (_, "checked") => v.is_null() || v.is_boolean(),
        ("img", "align") => v.is_null() || matches!(v.as_str(), Some("left" | "center" | "right")),
        (_, "align") => {
            v.is_null()
                || matches!(
                    v.as_str(),
                    Some("start" | "left" | "center" | "right" | "end" | "justify")
                )
        }
        (_, "lineHeight") => v.is_null() || v.as_f64().is_some_and(|n| (0.5..=4.0).contains(&n)),
        ("code_block", "lang") => code_lang(v),
        ("table", "colSizes") => v.as_array().is_some_and(|a| {
            a.len() <= 1_000 && a.iter().all(|w| w.is_null() || int_in(w, 0, 10_000))
        }),
        ("table", "marginLeft") => int_in(v, 0, 10_000),
        ("td" | "th", "colSpan" | "rowSpan") => v.is_null() || int_in(v, 1, 1_000),
        ("td" | "th", "background") => v.is_null() || v.as_str().is_some_and(hex_color),
        // As Plate stores it: a percentage such as "33.3%".
        ("column", "width") => v.as_str().is_some_and(|w| {
            w.strip_suffix('%')
                .and_then(|n| n.parse::<f64>().ok())
                .is_some_and(|n| (1.0..=100.0).contains(&n))
        }),
        ("tr" | "td" | "th", "size") => v.is_null() || int_in(v, 0, 10_000),
        ("td" | "th", "borders") => v.is_null() || cell_borders(v),
        ("img" | "file", "fileId") | ("mention", "userId") => is_uuid(v),
        ("file", "name") => opt_str(v, 1_000),
        ("file", "contentType") => opt_str(v, 200),
        ("file", "size") => v.is_null() || v.as_u64().is_some(),
        ("img", "alt") => opt_str(v, 1_000),
        ("img", "width") => v.is_null() || int_in(v, 1, 10_000),
        ("img", "diagram") => v.is_null() || v.is_boolean(),
        ("legacy_macro", "name") => short_str(v, 200),
        ("legacy_macro", "format") => {
            v.is_null() || matches!(v.as_str(), Some("adf" | "storage" | "wiki"))
        }
        // The original source, kept as text and only ever shown as text.
        ("legacy_macro", "params" | "body") => v.is_null() || v.is_string(),
        ("callout", "variant") => {
            v.is_null() || v.as_str().is_some_and(|s| CALLOUT_VARIANTS.contains(&s))
        }
        ("callout", "icon") => opt_str(v, 16),
        ("a", "url") => v.as_str().is_some_and(safe_href),
        ("a", "target") => v.is_null() || matches!(v.as_str(), Some("_blank" | "_self")),
        ("mention", "value") => short_str(v, 200),
        ("date", "date") => v.as_str().is_some_and(iso_date),
        ("status", "label") => short_str(v, 100),
        // A page label as `page_labels` stores it, or nothing yet (the report asks for one).
        ("properties_report", "label") => v.as_str().is_some_and(|l| {
            l.is_empty()
                || (l.len() <= 50
                    && l.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                    && l.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-'
                    }))
        }),
        // An issue key such as `ACME-12`, or nothing yet (the editor asks for one).
        ("issue_embed", "issueKey") => v.as_str().is_some_and(|k| {
            k.is_empty()
                || (k.len() <= 20
                    && k.split_once('-').is_some_and(|(p, n)| {
                        p.starts_with(|c: char| c.is_ascii_alphabetic())
                            && p.chars().all(|c| c.is_ascii_alphanumeric())
                            && !n.is_empty()
                            && n.chars().all(|c| c.is_ascii_digit())
                    }))
        }),
        ("properties_report", "columns") => {
            v.is_null()
                || v.as_array()
                    .is_some_and(|a| a.len() <= 30 && a.iter().all(|c| short_str(c, 100)))
        }
        ("status", "color") => {
            v.is_null() || v.as_str().is_some_and(|s| STATUS_COLORS.contains(&s))
        }
        _ => false,
    }
}

struct Walk {
    limits: Limits,
    nodes: usize,
    text: usize,
}

impl Walk {
    fn count(&mut self, depth: usize) -> Result<(), String> {
        if depth > self.limits.depth {
            return Err("document is nested too deeply".into());
        }
        self.nodes += 1;
        if self.nodes > self.limits.nodes {
            return Err("document has too many nodes".into());
        }
        Ok(())
    }
}

/// Where a node sits, which decides what it may be.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Block,
    Inline,
    /// Inside a link: text only.
    LinkText,
    /// The single empty text of a void element.
    VoidText,
}

fn is_text(v: &Value) -> bool {
    v.get("text").is_some() && v.get("type").is_none()
}

fn check_text(
    obj: &Map<String, Value>,
    depth: usize,
    w: &mut Walk,
    slot: Slot,
) -> Result<(), String> {
    w.count(depth)?;
    let text = obj
        .get("text")
        .and_then(Value::as_str)
        .ok_or("a text needs text")?;
    for (k, v) in obj {
        let ok = match k.as_str() {
            "text" => true,
            m if BOOL_MARKS.contains(&m) => v.is_boolean(),
            m if COLOR_MARKS.contains(&m) => v.as_str().is_some_and(hex_color),
            _ => false,
        };
        if !ok {
            return Err(format!("text: mark `{k}` is not allowed"));
        }
    }
    if slot == Slot::VoidText && (!text.is_empty() || obj.len() > 1) {
        return Err("an element without content has one empty text".into());
    }
    w.text += text.chars().count();
    if w.text > w.limits.text {
        return Err("document has too much text".into());
    }
    Ok(())
}

fn check_node(
    v: &Value,
    depth: usize,
    w: &mut Walk,
    slot: Slot,
    parent: &str,
) -> Result<(), String> {
    let obj = v.as_object().ok_or("a node must be an object")?;
    if is_text(v) {
        return match slot {
            Slot::Block => Err(format!("`{parent}` holds blocks, not text")),
            _ => check_text(obj, depth, w, slot),
        };
    }
    w.count(depth)?;
    let ty = obj
        .get("type")
        .and_then(Value::as_str)
        .ok_or("an element needs a type")?;
    let k = kind(ty).ok_or_else(|| format!("element `{ty}` is not allowed"))?;
    let inline = matches!(k, Kind::Inline | Kind::VoidInline);
    match slot {
        Slot::Block if inline => return Err(format!("`{ty}` is inline, not a block")),
        Slot::Inline if !inline => return Err(format!("`{ty}` is a block inside text")),
        Slot::LinkText | Slot::VoidText => {
            return Err(format!("`{ty}` cannot be inside `{parent}`"))
        }
        _ => {}
    }
    // Table rows, cells and code lines only exist in their container, and only there.
    let wanted_parent: Option<&[&str]> = match ty {
        "tr" => Some(&["table"]),
        "td" | "th" => Some(&["tr"]),
        "code_line" => Some(&["code_block"]),
        "column" => Some(&["column_group"]),
        _ => None,
    };
    if wanted_parent.is_some_and(|p| !p.contains(&parent)) {
        return Err(format!("`{ty}` cannot be inside `{parent}`"));
    }
    let child_rule: Option<&[&str]> = match ty {
        "table" => Some(&["tr"]),
        "tr" => Some(&["td", "th"]),
        "code_block" => Some(&["code_line"]),
        "column_group" => Some(&["column"]),
        _ => None,
    };
    for (key, val) in obj {
        let key = key.as_str();
        if key == "type" || key == "children" {
            continue;
        }
        let allowed = own_props(ty).contains(&key)
            || (!inline
                && BLOCK_PROPS.contains(&key)
                && !matches!(ty, "tr" | "td" | "th" | "code_line"))
            || (inline && key == "id");
        if !allowed {
            return Err(format!("{ty}: unknown property `{key}`"));
        }
        if !check_prop(ty, key, val) {
            return Err(format!("{ty}: invalid value for {key}"));
        }
    }
    if let Some(missing) = required_props(ty)
        .iter()
        .find(|p| obj.get(**p).is_none_or(Value::is_null))
    {
        return Err(format!("{ty}: needs {missing}"));
    }
    let children = obj
        .get("children")
        .and_then(Value::as_array)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| format!("`{ty}` needs children"))?;
    match k {
        Kind::VoidBlock | Kind::VoidInline => {
            if children.len() != 1 {
                return Err("an element without content has one empty text".into());
            }
            check_node(&children[0], depth + 1, w, Slot::VoidText, ty)
        }
        Kind::Inline => {
            for c in children {
                if !is_text(c) {
                    return Err("a link holds text only".into());
                }
                check_node(c, depth + 1, w, Slot::LinkText, ty)?;
            }
            Ok(())
        }
        Kind::TextBlock => {
            for c in children {
                check_node(c, depth + 1, w, Slot::Inline, ty)?;
            }
            Ok(())
        }
        Kind::Container => {
            if let Some(only) = child_rule {
                for c in children {
                    let cty = c.get("type").and_then(Value::as_str).unwrap_or("text");
                    if !only.contains(&cty) {
                        return Err(format!("`{ty}` cannot hold `{cty}`"));
                    }
                }
            }
            // A callout or quote is either one block of text or holds blocks; Slate never mixes the
            // two.
            let texty = matches!(ty, "callout" | "blockquote")
                && children.iter().all(|c| {
                    is_text(c)
                        || c.get("type")
                            .and_then(Value::as_str)
                            .and_then(kind)
                            .is_some_and(|k| matches!(k, Kind::Inline | Kind::VoidInline))
                });
            let slot = if texty { Slot::Inline } else { Slot::Block };
            for c in children {
                check_node(c, depth + 1, w, slot, ty)?;
            }
            Ok(())
        }
    }
}

/// A document of the earlier editor, which clients no longer send.
fn is_prosemirror(v: &Value) -> bool {
    v.get("type").and_then(Value::as_str) == Some("doc")
}

/// `Ok` for a document the editor could have produced, within the bounds of an issue field.
pub fn validate_doc(v: &Value) -> Result<(), String> {
    validate_doc_with(v, Limits::FIELD)
}

/// `Ok` for a document the editor could have produced, within the given bounds.
pub fn validate_doc_with(v: &Value, limits: Limits) -> Result<(), String> {
    if is_prosemirror(v) {
        return Err(
            "this document comes from an older version of the editor: reload the page".into(),
        );
    }
    if v.to_string().len() > limits.bytes {
        return Err("document is too large".into());
    }
    let blocks = v.as_array().ok_or("a document is a list of blocks")?;
    let mut w = Walk {
        limits,
        nodes: 0,
        text: 0,
    };
    for b in blocks {
        check_node(b, 1, &mut w, Slot::Block, "document")?;
    }
    Ok(())
}

/// A rich-text field value: legacy plain text or a valid document.
pub fn validate_value(v: &Value) -> Result<(), String> {
    match v {
        Value::String(s) if s.len() <= MAX_BYTES => Ok(()),
        Value::String(_) => Err("text is too large".into()),
        Value::Array(_) | Value::Object(_) => validate_doc(v),
        _ => Err("expected text or a document".into()),
    }
}

// ---- building values --------------------------------------------------------------------------

fn text(t: impl Into<String>) -> Value {
    json!({"text": t.into()})
}

fn void_children() -> Value {
    json!([{"text": ""}])
}

fn block(ty: &str, children: Vec<Value>) -> Value {
    json!({"type": ty, "children": children})
}

fn paragraph_of(children: Vec<Value>) -> Value {
    block("p", normalize_inlines(children))
}

fn empty_paragraph() -> Value {
    block("p", vec![text("")])
}

/// The marks of a text leaf, i.e. everything but its text.
fn marks_of(leaf: &Value) -> Map<String, Value> {
    let mut m = leaf.as_object().cloned().unwrap_or_default();
    m.remove("text");
    m
}

/// What Slate expects of the children of a text block: adjacent texts with the same marks merged,
/// a text before and after every inline element, and never nothing.
fn normalize_inlines(children: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for c in children {
        if is_text(&c) {
            if let Some(last) = out
                .last_mut()
                .filter(|l| is_text(l) && marks_of(l) == marks_of(&c))
            {
                let joined = format!(
                    "{}{}",
                    last["text"].as_str().unwrap_or_default(),
                    c["text"].as_str().unwrap_or_default()
                );
                last["text"] = Value::String(joined);
                continue;
            }
            out.push(c);
        } else {
            if !out.last().is_some_and(is_text) {
                out.push(text(""));
            }
            out.push(c);
        }
    }
    if !out.last().is_some_and(is_text) {
        out.push(text(""));
    }
    // Empty texts are only needed next to inline elements.
    let n = out.len();
    let keep: Vec<bool> = (0..n)
        .map(|i| {
            let t = &out[i];
            !is_text(t)
                || t["text"].as_str().is_some_and(|s| !s.is_empty())
                || n == 1
                || (i > 0 && !is_text(&out[i - 1]))
                || (i + 1 < n && !is_text(&out[i + 1]))
        })
        .collect();
    out.into_iter()
        .zip(keep)
        .filter_map(|(v, k)| k.then_some(v))
        .collect()
}

// ---- Markdown <-> document --------------------------------------------------------------------
//
// Machines (the MCP server, the AI assistant) talk Markdown, the editor stores a document. These
// two functions translate between them for the part of Markdown the editor can show. Everything
// `from_markdown` returns has passed `validate_doc`.

/// The text of a rich-text value as Markdown. Legacy plain text comes back unchanged.
pub fn to_markdown(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks_to_md(blocks).trim_end().to_owned(),
        Value::Object(_) if is_prosemirror(v) => to_markdown(&from_prosemirror(v)),
        _ => String::new(),
    }
}

fn children(v: &Value) -> &[Value] {
    v.get("children")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn prop_str<'a>(n: &'a Value, key: &str) -> Option<&'a str> {
    n.get(key)?.as_str()
}

fn prop_u64(n: &Value, key: &str) -> Option<u64> {
    n.get(key)?.as_u64()
}

fn leaf_to_md(leaf: &Value) -> String {
    let mut t = leaf["text"].as_str().unwrap_or_default().to_owned();
    if t.is_empty() {
        return t;
    }
    let on = |m: &str| leaf.get(m).and_then(Value::as_bool) == Some(true);
    if on("code") {
        t = format!("`{t}`");
    }
    if on("strikethrough") {
        t = format!("~~{t}~~");
    }
    if on("italic") {
        t = format!("_{t}_");
    }
    if on("bold") {
        t = format!("**{t}**");
    }
    t
}

fn inline_to_md(nodes: &[Value]) -> String {
    let mut out = String::new();
    for n in nodes {
        if is_text(n) {
            out.push_str(&leaf_to_md(n));
            continue;
        }
        match n.get("type").and_then(Value::as_str) {
            Some("a") => out.push_str(&format!(
                "[{}]({})",
                inline_to_md(children(n)),
                prop_str(n, "url").unwrap_or_default()
            )),
            Some("mention") => {
                out.push('@');
                out.push_str(prop_str(n, "value").unwrap_or("?"));
            }
            Some("status") => {
                out.push_str(&format!("[{}]", prop_str(n, "label").unwrap_or_default()))
            }
            Some("date") => out.push_str(prop_str(n, "date").unwrap_or_default()),
            _ => {}
        }
    }
    out
}

fn quote(md: &str) -> String {
    md.trim_end()
        .lines()
        .map(|l| {
            if l.is_empty() {
                ">".to_owned()
            } else {
                format!("> {l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A GitHub-flavoured table. The first row is the header, as Markdown requires one.
fn table_to_md(table: &Value) -> String {
    let rows: Vec<Vec<String>> = children(table)
        .iter()
        .map(|row| {
            children(row)
                .iter()
                .map(|cell| {
                    blocks_to_md(children(cell))
                        .lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>()
                        .join("<br>")
                        .replace('|', "\\|")
                })
                .collect()
        })
        .collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let line = |cells: &[String]| {
        let mut cells = cells.to_vec();
        cells.resize(width, String::new());
        format!("| {} |", cells.join(" | "))
    };
    let mut out = vec![];
    let mut it = rows.iter();
    out.push(line(it.next().map_or(&[][..], Vec::as_slice)));
    out.push(format!("|{}", " --- |".repeat(width)));
    out.extend(it.map(|r| line(r)));
    out.join("\n")
}

fn indent_of(b: &Value) -> usize {
    prop_u64(b, "indent").unwrap_or(0) as usize
}

/// Blocks as Markdown. Lists are flat in Plate (items carry `listStyleType` and `indent`), so the
/// numbering of ordered items is counted here, per level, across consecutive items.
fn blocks_to_md(blocks: &[Value]) -> String {
    // Each part: the list it belongs to (the style of its top-level items), and its text.
    let mut parts: Vec<(Option<String>, String)> = vec![];
    let mut counters: Vec<(String, u64)> = vec![]; // per level: the style counted, the last number
    let mut i = 0;
    while i < blocks.len() {
        let b = &blocks[i];
        i += 1;
        let ty = b.get("type").and_then(Value::as_str).unwrap_or_default();
        let indent = indent_of(b);
        let style = prop_str(b, "listStyleType");
        if let Some(style) = style {
            let level = indent.max(1);
            counters.truncate(level);
            counters.resize(level, (String::new(), 0));
            if counters[level - 1].0 != style {
                counters[level - 1] = (style.to_owned(), 0);
            }
            let n = match prop_u64(b, "listStart") {
                Some(start) if start > 0 => start,
                _ => counters[level - 1].1 + 1,
            };
            counters[level - 1].1 = n;
            let marker = match style {
                "todo" => format!(
                    "- [{}]",
                    if b.get("checked").and_then(Value::as_bool) == Some(true) {
                        'x'
                    } else {
                        ' '
                    }
                ),
                "decimal" | "lower-alpha" | "upper-alpha" | "lower-roman" | "upper-roman" => {
                    format!("{n}.")
                }
                _ => "-".to_owned(),
            };
            let pad = "  ".repeat(level - 1);
            let group = if level == 1 {
                Some(style.to_owned())
            } else {
                parts
                    .last()
                    .and_then(|(g, _)| g.clone())
                    .or(Some(style.to_owned()))
            };
            parts.push((
                group,
                format!("{pad}{marker} {}", inline_to_md(children(b))),
            ));
            continue;
        }
        if indent == 0 {
            counters.clear();
        }
        let list = parts
            .last()
            .and_then(|(g, _)| g.clone())
            .filter(|_| indent > 0);
        let text = match ty {
            "p" => inline_to_md(children(b)),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = ty[1..].parse::<usize>().unwrap_or(1);
                format!("{} {}", "#".repeat(level), inline_to_md(children(b)))
            }
            "blockquote" => quote(&inner_to_md(b)),
            "callout" => {
                let kind = prop_str(b, "variant").unwrap_or("info").to_uppercase();
                quote(&format!("[!{kind}]\n{}", inner_to_md(b)))
            }
            "toggle" => {
                // The toggle's content are the following blocks indented deeper than it.
                let start = i;
                while i < blocks.len() && indent_of(&blocks[i]) > indent {
                    i += 1;
                }
                let inner: Vec<Value> = blocks[start..i]
                    .iter()
                    .map(|c| {
                        let mut c = c.clone();
                        let d = indent_of(&c) - indent - 1;
                        if d == 0 {
                            c.as_object_mut().map(|o| o.remove("indent"));
                        } else {
                            c["indent"] = json!(d);
                        }
                        c
                    })
                    .collect();
                format!(
                    "<details>\n<summary>{}</summary>\n\n{}\n\n</details>",
                    inline_to_md(children(b)),
                    blocks_to_md(&inner)
                )
            }
            "table" => table_to_md(b),
            // Columns read one after the other, so their words are found and nothing is lost.
            "column_group" | "column" => inner_to_md(b),
            "img" => format!(
                "![{}](/api/v1/files/{})",
                prop_str(b, "alt").unwrap_or_default(),
                prop_str(b, "fileId").unwrap_or_default()
            ),
            "file" => format!(
                "[{}](/api/v1/files/{})",
                prop_str(b, "name").unwrap_or("file"),
                prop_str(b, "fileId").unwrap_or_default()
            ),
            "issue_embed" => {
                let key = prop_str(b, "issueKey").unwrap_or_default();
                format!("[{key}](/browse/{key})")
            }
            "legacy_macro" => format!("{{{{macro:{}}}}}", prop_str(b, "name").unwrap_or("?")),
            "code_block" => {
                let lang = prop_str(b, "lang").unwrap_or("");
                let code: Vec<String> = children(b)
                    .iter()
                    .map(|l| inline_to_md_plain(children(l)))
                    .collect();
                format!("```{lang}\n{}\n```", code.join("\n"))
            }
            "hr" => "---".to_owned(),
            _ => continue,
        };
        if list.is_some() {
            // A further paragraph of a list item: on the next line, under the item's text.
            let pad = "  ".repeat(indent);
            let text = text
                .lines()
                .map(|l| format!("{pad}{l}"))
                .collect::<Vec<_>>()
                .join("\n");
            parts.push((list, text));
        } else {
            parts.push((None, text));
        }
    }
    // Items of one list sit on consecutive lines; everything else is a paragraph apart.
    let mut out = String::new();
    for (n, (list, t)) in parts.iter().enumerate() {
        if n > 0 {
            let same = list.is_some() && *list == parts[n - 1].0;
            out.push_str(if same { "\n" } else { "\n\n" });
        }
        out.push_str(t);
    }
    out
}

/// The content of a quote or callout, which holds either text or blocks.
fn inner_to_md(b: &Value) -> String {
    if children(b)
        .iter()
        .all(|c| !c.get("type").is_some_and(kind_is_block))
    {
        inline_to_md(children(b))
    } else {
        blocks_to_md(children(b))
    }
}

fn kind_is_block(t: &Value) -> bool {
    t.as_str()
        .and_then(kind)
        .is_some_and(|k| !matches!(k, Kind::Inline | Kind::VoidInline))
}

/// The page properties of a document: the first table at the top level
/// with at least two columns, each row a key (first cell) and a value (second cell), as plain text.
/// Rows with an empty key are skipped; a key seen twice keeps its first value.
pub fn page_properties(doc: &Value) -> Vec<(String, String)> {
    fn cell_text(cell: &Value) -> String {
        children(cell)
            .iter()
            .map(|b| inline_to_md_plain(children(b)))
            .filter(|t| !t.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .trim()
            .to_owned()
    }
    /// The first such table, also when it sits in a column next to other content.
    fn find_table(blocks: &[Value]) -> Option<&Value> {
        blocks.iter().find_map(|b| match b["type"].as_str() {
            Some("table") if children(b).iter().any(|r| children(r).len() >= 2) => Some(b),
            Some("column_group" | "column") => find_table(children(b)),
            _ => None,
        })
    }
    let blocks = doc.as_array().map(Vec::as_slice).unwrap_or_default();
    let Some(table) = find_table(blocks) else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = Vec::new();
    for row in children(table) {
        let cells = children(row);
        if cells.len() < 2 {
            continue;
        }
        let key: String = cell_text(&cells[0]).chars().take(100).collect();
        if key.is_empty() || out.iter().any(|(k, _)| *k == key) {
            continue;
        }
        let value: String = cell_text(&cells[1]).chars().take(500).collect();
        out.push((key, value));
        if out.len() == 30 {
            break;
        }
    }
    out
}

/// The bare text of inline content (code keeps its characters, no Markdown marks).
fn inline_to_md_plain(nodes: &[Value]) -> String {
    nodes
        .iter()
        .map(|n| {
            if is_text(n) {
                n["text"].as_str().unwrap_or_default().to_owned()
            } else {
                inline_to_md_plain(children(n))
            }
        })
        .collect()
}

/// Lines longer than this stay plain text: the inline scan below looks ahead for closing marks,
/// and bounding the line keeps that cheap whatever a client sends.
const MAX_INLINE_LINE: usize = 1_000;

/// Marks of the inline Markdown we read: `**bold**`, `` `code` `` and `[text](https://...)`.
fn inline_from_md(line: &str) -> Vec<Value> {
    if line.len() > MAX_INLINE_LINE {
        return vec![text(line)];
    }
    let mut out: Vec<Value> = vec![];
    let mut plain = String::new();
    let flush = |plain: &mut String, out: &mut Vec<Value>| {
        if !plain.is_empty() {
            out.push(text(std::mem::take(plain)));
        }
    };
    let mut i = 0; // byte offset, always on a char boundary
    while i < line.len() {
        let rest = &line[i..];
        let marked = if let Some((inner, _)) =
            rest.strip_prefix("**").and_then(|r| r.split_once("**"))
        {
            Some((inner, "bold", inner.len() + 4))
        } else if let Some((inner, _)) = rest.strip_prefix('`').and_then(|r| r.split_once('`')) {
            Some((inner, "code", inner.len() + 2))
        } else {
            None
        };
        if let Some((inner, mark, len)) = marked.filter(|(inner, ..)| !inner.is_empty()) {
            flush(&mut plain, &mut out);
            let mut leaf = text(inner);
            leaf[mark] = json!(true);
            out.push(leaf);
            i += len;
            continue;
        }
        let link = rest
            .strip_prefix('[')
            .and_then(|r| r.split_once("]("))
            .and_then(|(label, after)| after.split_once(')').map(|(href, _)| (label, href)))
            .filter(|(label, href)| !label.is_empty() && !label.contains('[') && safe_href(href));
        if let Some((label, href)) = link {
            flush(&mut plain, &mut out);
            out.push(json!({"type": "a", "url": href.trim(), "children": [text(label)]}));
            i += label.len() + href.len() + 4;
            continue;
        }
        let ch = rest.chars().next().expect("i < len");
        plain.push(ch);
        i += ch.len_utf8();
    }
    flush(&mut plain, &mut out);
    out
}

/// The inline content of lines, joined by line breaks (a newline inside the text).
fn lines_inline(lines: &[&str]) -> Vec<Value> {
    let mut content = vec![];
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            content.push(text("\n"));
        }
        content.extend(inline_from_md(l));
    }
    normalize_inlines(content)
}

fn paragraph(lines: &[&str]) -> Value {
    block("p", lines_inline(lines))
}

/// `- [ ] text` / `- [x] text`: the checked state and the text.
fn task_marker(line: &str) -> Option<(bool, &str)> {
    let t = line.trim_start();
    let r = t.strip_prefix("- [").or_else(|| t.strip_prefix("* ["))?;
    let (state, rest) = r.split_at_checked(1)?;
    let rest = rest.strip_prefix("] ")?;
    match state {
        " " => Some((false, rest)),
        "x" | "X" => Some((true, rest)),
        _ => None,
    }
}

fn table_cells(line: &str) -> Option<Vec<&str>> {
    let t = line.trim();
    let inner = t.strip_prefix('|')?.strip_suffix('|')?;
    // `\|` is a pipe inside a cell, not a separator.
    let mut cells = vec![];
    let mut start = 0;
    let bytes = inner.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'|' && (i == 0 || bytes[i - 1] != b'\\') {
            cells.push(inner[start..i].trim());
            start = i + 1;
        }
    }
    cells.push(inner[start..].trim());
    Some(cells)
}

fn is_table_rule(line: &str) -> bool {
    table_cells(line).is_some_and(|cells| {
        cells.iter().all(|c| {
            let c = c.trim_matches(':');
            !c.is_empty() && c.chars().all(|ch| ch == '-')
        })
    })
}

fn table_cell(kind: &str, cell: &str) -> Value {
    let lines: Vec<String> = cell
        .replace("\\|", "|")
        .split("<br>")
        .map(str::to_owned)
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    block(kind, vec![paragraph(&refs)])
}

/// A list marker, its nesting level (two spaces per level) and whether it is numbered.
fn list_marker(line: &str) -> Option<(usize, bool, &str)> {
    let t = line.trim_start();
    let level = (line.len() - t.len()) / 2 + 1;
    if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return Some((level, false, r));
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && digits <= 4 {
        if let Some(r) = t[digits..].strip_prefix(". ") {
            return Some((level, true, r));
        }
    }
    None
}

fn list_item(style: &str, level: usize, content: Vec<Value>) -> Value {
    let mut item = block("p", content);
    item["listStyleType"] = json!(style);
    item["indent"] = json!(level.min(20));
    item
}

/// Plain text as people type it in a mail or a form: paragraphs at blank lines, line breaks kept,
/// nothing read as Markdown (a `#` or `*` in a mail is just a character). Text beyond `max_chars`
/// is cut off.
pub fn from_plain_text(raw: &str, max_chars: usize) -> Value {
    let cut: String = raw.chars().take(max_chars).collect();
    let mut blocks = vec![];
    for para in cut.replace("\r\n", "\n").split("\n\n") {
        let lines: Vec<&str> = para.lines().map(str::trim_end).collect();
        if lines.iter().all(|l| l.trim().is_empty()) {
            continue;
        }
        let mut content = vec![];
        for (i, l) in lines.iter().enumerate() {
            if i > 0 {
                content.push(text("\n"));
            }
            content.push(text(*l));
        }
        blocks.push(paragraph_of(content));
    }
    if blocks.is_empty() {
        blocks.push(empty_paragraph());
    }
    Value::Array(blocks)
}

/// Turns Markdown (headings, lists, quotes, code fences, bold, code, links) into a document the
/// editor shows. Anything else stays text. The result is validated; `Err` means it was too large.
pub fn from_markdown(md: &str) -> Result<Value, String> {
    if md.len() > MAX_BYTES {
        return Err("text is too large".into());
    }
    let lines: Vec<&str> = md.lines().collect();
    let mut blocks: Vec<Value> = vec![];
    let mut para: Vec<&str> = vec![];
    let mut i = 0;
    macro_rules! flush_para {
        () => {
            if !para.is_empty() {
                blocks.push(paragraph(&para));
                para.clear();
            }
        };
    }
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.is_empty() {
            flush_para!();
            i += 1;
        } else if let Some(lang) = t.strip_prefix("```") {
            flush_para!();
            let lang = lang.trim();
            let mut code = vec![];
            i += 1;
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            i += 1; // the closing fence
            if code.is_empty() {
                code.push("");
            }
            let mut node = block(
                "code_block",
                code.iter()
                    .map(|l| block("code_line", vec![text(*l)]))
                    .collect(),
            );
            if !lang.is_empty() && code_lang(&json!(lang)) {
                node["lang"] = json!(lang);
            }
            blocks.push(node);
        } else if t.starts_with('#') && t.trim_start_matches('#').starts_with(' ') {
            flush_para!();
            let level = t.chars().take_while(|c| *c == '#').count().min(6);
            blocks.push(block(
                &format!("h{level}"),
                normalize_inlines(inline_from_md(t.trim_start_matches('#').trim())),
            ));
            i += 1;
        } else if task_marker(line).is_some() {
            flush_para!();
            while let Some((checked, item)) = lines.get(i).and_then(|l| task_marker(l)) {
                let mut b = list_item("todo", 1, lines_inline(&[item]));
                b["checked"] = json!(checked);
                blocks.push(b);
                i += 1;
            }
        } else if table_cells(line).is_some() && lines.get(i + 1).is_some_and(|l| is_table_rule(l))
        {
            flush_para!();
            let header = table_cells(line).unwrap_or_default();
            let mut rows = vec![block(
                "tr",
                header.iter().map(|c| table_cell("th", c)).collect(),
            )];
            i += 2;
            while let Some(cells) = lines.get(i).and_then(|l| table_cells(l)) {
                let mut cells: Vec<Value> = cells.iter().map(|c| table_cell("td", c)).collect();
                cells.resize_with(header.len(), || table_cell("td", ""));
                rows.push(block("tr", cells));
                i += 1;
            }
            blocks.push(block("table", rows));
        } else if list_marker(line).is_some() {
            flush_para!();
            let mut numbers: Vec<u64> = vec![];
            while let Some((level, ordered, item)) = lines.get(i).and_then(|l| list_marker(l)) {
                let mut b = list_item(
                    if ordered { "decimal" } else { "disc" },
                    level,
                    lines_inline(&[item]),
                );
                if ordered {
                    numbers.truncate(level);
                    numbers.resize(level, 0);
                    numbers[level - 1] += 1;
                    if numbers[level - 1] > 1 {
                        b["listStart"] = json!(numbers[level - 1]);
                    }
                }
                blocks.push(b);
                i += 1;
            }
        } else if let Some(q) = t.strip_prefix("> ").or_else(|| t.strip_prefix('>')) {
            flush_para!();
            let mut quoted = vec![q.trim()];
            i += 1;
            while i < lines.len() {
                match lines[i].trim().strip_prefix('>') {
                    Some(r) => {
                        quoted.push(r.trim());
                        i += 1;
                    }
                    None => break,
                }
            }
            // `> [!WARNING]` on the first line makes it a callout (GitHub's alert syntax).
            let variant = quoted
                .first()
                .and_then(|f| f.strip_prefix("[!"))
                .and_then(|f| f.strip_suffix(']'))
                .map(str::to_lowercase)
                .filter(|k| CALLOUT_VARIANTS.contains(&k.as_str()));
            blocks.push(match variant {
                Some(variant) => {
                    let body = from_markdown(&quoted[1..].join("\n"))?;
                    let inner = body.as_array().cloned().unwrap_or_default();
                    // One paragraph is the callout's own text; more become blocks inside it.
                    let mut c = match inner.as_slice() {
                        [only] if only["type"] == "p" && only.get("indent").is_none() => {
                            block("callout", children(only).to_vec())
                        }
                        _ => block("callout", inner),
                    };
                    c["variant"] = json!(variant);
                    c
                }
                None => block("blockquote", vec![paragraph(&quoted)]),
            });
        } else if matches!(t, "---" | "***" | "___") {
            flush_para!();
            blocks.push(json!({"type": "hr", "children": void_children()}));
            i += 1;
        } else {
            para.push(t);
            i += 1;
        }
    }
    flush_para!();
    if blocks.is_empty() {
        blocks.push(empty_paragraph());
    }
    let doc = Value::Array(blocks);
    validate_doc(&doc)?;
    Ok(doc)
}

// ---- the earlier editor's documents -----------------------------------------------------------
//
// Until December 2026 documents were ProseMirror JSON (`{"type": "doc", "content": [...]}`). The
// data migration converts every stored one with `from_prosemirror`. Whatever it is given, the
// result only holds what `validate_doc` accepts: unknown nodes are dropped, unsafe links and
// colours are left out, and a mention or date that cannot be kept becomes its text.

/// Converts a ProseMirror document into a Plate value. Anything else is returned unchanged.
pub fn from_prosemirror(v: &Value) -> Value {
    if !is_prosemirror(v) {
        return v.clone();
    }
    let mut blocks = pm_blocks(pm_children(v), 0);
    if blocks.is_empty() {
        blocks.push(empty_paragraph());
    }
    Value::Array(blocks)
}

fn pm_children(v: &Value) -> &[Value] {
    v.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn pm_attr<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get("attrs")?.get(key).filter(|a| !a.is_null())
}

fn pm_attr_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    pm_attr(v, key)?.as_str()
}

fn with_indent(mut b: Value, indent: usize) -> Value {
    if indent > 0 {
        b["indent"] = json!(indent.min(20));
    }
    b
}

fn with_align(mut b: Value, node: &Value, key: &str) -> Value {
    if let Some(a) = pm_attr_str(node, key).filter(|a| matches!(*a, "center" | "right" | "justify"))
    {
        b["align"] = json!(a);
    }
    b
}

/// Blocks of a ProseMirror node, at the given indentation (lists and expands indent their content).
fn pm_blocks(nodes: &[Value], indent: usize) -> Vec<Value> {
    let mut out = vec![];
    for n in nodes {
        let ty = n.get("type").and_then(Value::as_str).unwrap_or_default();
        match ty {
            "paragraph" => out.push(with_indent(
                with_align(paragraph_of(pm_inlines(pm_children(n))), n, "textAlign"),
                indent,
            )),
            "heading" => {
                let level = pm_attr(n, "level")
                    .and_then(Value::as_i64)
                    .unwrap_or(1)
                    .clamp(1, 6);
                let h = block(
                    &format!("h{level}"),
                    normalize_inlines(pm_inlines(pm_children(n))),
                );
                out.push(with_indent(with_align(h, n, "textAlign"), indent));
            }
            "bulletList" | "orderedList" | "taskList" => out.extend(pm_list(n, indent + 1)),
            "blockquote" => {
                let mut inner = pm_blocks(pm_children(n), 0);
                if inner.is_empty() {
                    inner.push(empty_paragraph());
                }
                out.push(with_indent(block("blockquote", inner), indent));
            }
            "codeBlock" => {
                let code: String = pm_children(n)
                    .iter()
                    .filter_map(|t| t.get("text").and_then(Value::as_str))
                    .collect();
                let mut c = block(
                    "code_block",
                    code.split('\n')
                        .map(|l| block("code_line", vec![text(l)]))
                        .collect(),
                );
                if let Some(lang) = pm_attr(n, "language").filter(|l| code_lang(l)) {
                    c["lang"] = lang.clone();
                }
                out.push(with_indent(c, indent));
            }
            "horizontalRule" => out.push(with_indent(
                json!({"type": "hr", "children": void_children()}),
                indent,
            )),
            "image" => {
                let Some(file) = pm_attr(n, "fileId").filter(|f| is_uuid(f)) else {
                    continue;
                };
                let mut img = json!({"type": "img", "fileId": file, "children": void_children()});
                if let Some(alt) = pm_attr(n, "alt").filter(|a| short_str(a, 1_000)) {
                    img["alt"] = alt.clone();
                }
                if let Some(w) = pm_attr(n, "width").filter(|w| int_in(w, 1, 10_000)) {
                    img["width"] = w.clone();
                }
                if let Some(a) =
                    pm_attr_str(n, "align").filter(|a| matches!(*a, "left" | "center" | "right"))
                {
                    img["align"] = json!(a);
                }
                out.push(with_indent(img, indent));
            }
            "panel" => {
                let variant = pm_attr_str(n, "kind")
                    .filter(|k| CALLOUT_VARIANTS.contains(k))
                    .unwrap_or("info");
                let inner = pm_blocks(pm_children(n), 0);
                let mut c = match inner.as_slice() {
                    [only] if only["type"] == "p" && only.get("indent").is_none() => {
                        block("callout", children(only).to_vec())
                    }
                    [] => block("callout", vec![text("")]),
                    _ => block("callout", inner),
                };
                c["variant"] = json!(variant);
                out.push(with_indent(c, indent));
            }
            "expand" => {
                let title = pm_attr_str(n, "title").unwrap_or_default();
                let title: String = title.chars().take(500).collect();
                out.push(with_indent(block("toggle", vec![text(title)]), indent));
                out.extend(pm_blocks(pm_children(n), indent + 1));
            }
            "table" => {
                let rows: Vec<Value> = pm_children(n)
                    .iter()
                    .filter(|r| r["type"] == "tableRow")
                    .map(|r| {
                        let cells: Vec<Value> = pm_children(r)
                            .iter()
                            .filter_map(|c| {
                                let ct = match c["type"].as_str() {
                                    Some("tableHeader") => "th",
                                    Some("tableCell") => "td",
                                    _ => return None,
                                };
                                let mut inner = pm_blocks(pm_children(c), 0);
                                if inner.is_empty() {
                                    inner.push(empty_paragraph());
                                }
                                // A cell's alignment moves to its paragraphs.
                                if let Some(a) = pm_attr_str(c, "align")
                                    .filter(|a| matches!(*a, "center" | "right"))
                                {
                                    for b in &mut inner {
                                        if b["type"] == "p" {
                                            b["align"] = json!(a);
                                        }
                                    }
                                }
                                let mut cell = block(ct, inner);
                                for (from, to) in [("colspan", "colSpan"), ("rowspan", "rowSpan")] {
                                    if let Some(s) =
                                        pm_attr(c, from).filter(|s| int_in(s, 2, 1_000))
                                    {
                                        cell[to] = s.clone();
                                    }
                                }
                                Some(cell)
                            })
                            .collect();
                        block("tr", cells)
                    })
                    .filter(|r| !children(r).is_empty())
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                let mut t = block("table", rows);
                // Column widths come from the first row's cells (each knows the widths it spans).
                let widths: Vec<Value> = pm_children(n)
                    .first()
                    .map(pm_children)
                    .unwrap_or_default()
                    .iter()
                    .flat_map(|c| {
                        let span =
                            pm_attr(c, "colspan").and_then(Value::as_u64).unwrap_or(1) as usize;
                        let w = pm_attr(c, "colwidth")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        (0..span.min(1_000)).map(move |k| {
                            w.get(k)
                                .filter(|x| int_in(x, 0, 10_000))
                                .cloned()
                                .unwrap_or(json!(0))
                        })
                    })
                    .take(1_000)
                    .collect();
                if widths.iter().any(|w| w.as_i64().unwrap_or(0) > 0) {
                    t["colSizes"] = Value::Array(widths);
                }
                out.push(with_indent(t, indent));
            }
            "legacyMacro" => {
                let Some(name) = pm_attr(n, "name").filter(|s| short_str(s, 200)) else {
                    continue;
                };
                let mut m =
                    json!({"type": "legacy_macro", "name": name, "children": void_children()});
                if let Some(f) =
                    pm_attr_str(n, "format").filter(|f| matches!(*f, "adf" | "storage" | "wiki"))
                {
                    m["format"] = json!(f);
                }
                for k in ["params", "body"] {
                    if let Some(s) = pm_attr(n, k).filter(|s| s.is_string()) {
                        m[k] = s.clone();
                    }
                }
                out.push(with_indent(m, indent));
            }
            _ => {}
        }
    }
    out
}

/// A ProseMirror list as flat Plate list items: the first paragraph of an item carries the list
/// style, its further blocks stay at the item's level, nested lists go one level deeper.
fn pm_list(list: &Value, level: usize) -> Vec<Value> {
    let ty = list["type"].as_str().unwrap_or_default();
    let style = match ty {
        "orderedList" => "decimal",
        "taskList" => "todo",
        _ => "disc",
    };
    let start = pm_attr(list, "start").and_then(Value::as_u64).unwrap_or(1);
    let mut out = vec![];
    for (i, item) in pm_children(list).iter().enumerate() {
        let kids = pm_children(item);
        let (first, rest) = match kids.split_first() {
            Some((f, r)) if f["type"] == "paragraph" || f["type"] == "heading" => (Some(f), r),
            _ => (None, kids),
        };
        let mut head = match first {
            Some(f) => pm_blocks(std::slice::from_ref(f), 0)
                .into_iter()
                .next()
                .unwrap_or_else(empty_paragraph),
            None => empty_paragraph(),
        };
        head["listStyleType"] = json!(style);
        head["indent"] = json!(level.min(20));
        if style == "todo" {
            head["checked"] = json!(pm_attr(item, "checked")
                .and_then(Value::as_bool)
                .unwrap_or(false));
        }
        if style == "decimal" {
            let n = start + i as u64;
            if n != 1 {
                head["listStart"] = json!(n.min(100_000));
            }
        }
        out.push(head);
        for r in rest {
            match r["type"].as_str() {
                Some("bulletList" | "orderedList" | "taskList") => {
                    out.extend(pm_list(r, level + 1))
                }
                _ => out.extend(pm_blocks(std::slice::from_ref(r), level)),
            }
        }
    }
    out
}

/// Inline content of a ProseMirror node: texts with their marks, links as elements, the atoms as
/// inline elements (or their text when they cannot be kept).
fn pm_inlines(nodes: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for n in nodes {
        match n["type"].as_str() {
            Some("text") => {
                let t = n["text"].as_str().unwrap_or_default();
                if t.is_empty() {
                    continue;
                }
                let mut leaf = json!({"text": t});
                let mut href: Option<String> = None;
                for m in n
                    .get("marks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    match m["type"].as_str() {
                        Some("bold") => leaf["bold"] = json!(true),
                        Some("italic") => leaf["italic"] = json!(true),
                        Some("strike") => leaf["strikethrough"] = json!(true),
                        Some("code") => leaf["code"] = json!(true),
                        Some("underline") => leaf["underline"] = json!(true),
                        Some("subscript") => leaf["subscript"] = json!(true),
                        Some("superscript") => leaf["superscript"] = json!(true),
                        Some("highlight") => match pm_attr_str(m, "color").filter(|c| hex_color(c))
                        {
                            Some(c) => leaf["backgroundColor"] = json!(c),
                            None => leaf["highlight"] = json!(true),
                        },
                        Some("textStyle") => {
                            if let Some(c) = pm_attr_str(m, "color").filter(|c| hex_color(c)) {
                                leaf["color"] = json!(c);
                            }
                        }
                        Some("link") => {
                            href = pm_attr_str(m, "href")
                                .filter(|h| safe_href(h))
                                .map(|h| h.trim().to_owned());
                        }
                        _ => {}
                    }
                }
                match href {
                    // Consecutive texts of one link become one link element.
                    Some(url) => match out.last_mut() {
                        Some(last) if last["type"] == "a" && last["url"] == url.as_str() => {
                            last["children"]
                                .as_array_mut()
                                .expect("a link has children")
                                .push(leaf);
                        }
                        _ => out.push(json!({"type": "a", "url": url, "children": [leaf]})),
                    },
                    None => out.push(leaf),
                }
            }
            Some("hardBreak") => out.push(text("\n")),
            Some("mention") => {
                let label: String = pm_attr_str(n, "label")
                    .unwrap_or("?")
                    .chars()
                    .take(200)
                    .collect();
                match pm_attr(n, "id").filter(|id| is_uuid(id)) {
                    Some(id) => out.push(json!({"type": "mention", "userId": id,
                        "value": if label.is_empty() { "?".to_owned() } else { label },
                        "children": void_children()})),
                    None => out.push(text(format!("@{label}"))),
                }
            }
            Some("status") => {
                let Some(t) = pm_attr(n, "text").filter(|t| short_str(t, 100)) else {
                    continue;
                };
                let mut s = json!({"type": "status", "label": t, "children": void_children()});
                if let Some(c) = pm_attr_str(n, "color").filter(|c| STATUS_COLORS.contains(c)) {
                    s["color"] = json!(c);
                }
                out.push(s);
            }
            Some("date") => match pm_attr_str(n, "value") {
                Some(d) if iso_date(d) => {
                    out.push(json!({"type": "date", "date": d, "children": void_children()}))
                }
                Some(d) => out.push(text(d.chars().take(100).collect::<String>())),
                None => {}
            },
            _ => {}
        }
    }
    // Links keep merged texts too.
    for l in out.iter_mut().filter(|l| l["type"] == "a") {
        let kids = l["children"].as_array().cloned().unwrap_or_default();
        let merged: Vec<Value> = normalize_inlines(kids)
            .into_iter()
            .filter(is_text)
            .collect();
        l["children"] = Value::Array(merged);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

    fn p(t: &str) -> Value {
        json!({"type": "p", "children": [{"text": t}]})
    }

    fn void(ty: &str, props: Value) -> Value {
        let mut v = props;
        v["type"] = json!(ty);
        v["children"] = json!([{"text": ""}]);
        v
    }

    #[test]
    fn accepts_what_the_editor_produces() {
        let d = json!([
            {"type": "h2", "id": "a1", "children": [{"text": "Title"}]},
            {"type": "p", "align": "center", "children": [
                {"text": "bold ", "bold": true},
                {"type": "a", "url": "https://example.test/a?b=1", "children": [{"text": "link"}]},
                {"text": "\nnext line "},
                {"type": "a", "url": "mailto:a@example.test", "target": "_blank", "children": [{"text": "mail"}]},
                {"text": ""}
            ]},
            {"type": "p", "listStyleType": "disc", "indent": 1, "children": [{"text": "one"}]},
            {"type": "p", "listStyleType": "decimal", "indent": 2, "listStart": 2, "children": [{"text": "two"}]},
            {"type": "p", "listStyleType": "todo", "indent": 1, "checked": true, "children": [{"text": "done"}]},
            {"type": "code_block", "lang": "rust", "children": [{"type": "code_line", "children": [{"text": "fn main() {}"}]}]},
            {"type": "blockquote", "children": [{"type": "p", "children": [{"text": "quoted", "italic": true}]}]},
            void("hr", json!({})),
            void("toc", json!({})),
            void("issue_embed", json!({"issueKey": "ACME-12"})),
            void("child_pages", json!({})),
            void("img", json!({"fileId": "00000000-0000-4000-8000-000000000001", "alt": "Flow", "diagram": true}))
        ]);
        assert_eq!(validate_doc(&d), Ok(()));
        assert_eq!(validate_value(&json!("legacy plain text")), Ok(()));
    }

    #[test]
    fn rejects_active_and_unknown_content() {
        let link = |url: &str| json!([{"type": "p", "children": [{"text": ""}, {"type": "a", "url": url, "children": [{"text": "x"}]}, {"text": ""}]}]);
        let bad = [
            link("javascript:alert(1)"),
            link(" JaVaScRiPt:alert(1)"),
            link("data:text/html,<script>"),
            json!([{"type": "script", "children": [{"text": ""}]}]),
            json!([void("img", json!({"url": "https://example.test/x.png"}))]),
            json!([void(
                "img",
                json!({"fileId": "00000000-0000-4000-8000-000000000001", "diagram": "<xml/>"})
            )]),
            json!([{"type": "p", "onclick": "alert(1)", "children": [{"text": ""}]}]),
            json!([{"type": "p", "children": [{"text": "x", "style": "x"}]}]),
            json!([{"type": "p", "children": [{"text": "x", "color": "red;background:url(x)"}]}]),
            json!([{"type": "h9", "children": [{"text": ""}]}]),
            json!([{"type": "p", "html": "<b>x</b>", "children": [{"text": ""}]}]),
            json!([{"type": "p"}]),
            json!([{"type": "p", "children": []}]),
            json!([{"text": "text at the top"}]),
            json!([{"type": "p", "children": [{"type": "p", "children": [{"text": ""}]}]}]),
            json!([{"type": "a", "url": "https://x.test", "children": [{"text": "x"}]}]),
            json!([{"type": "tr", "children": [{"type": "td", "children": [p("x")]}]}]),
            json!([{"type": "table", "children": [p("x")]}]),
            json!([{"type": "hr", "children": [{"text": "x"}]}]),
            json!({"type": "doc", "content": []}),
            json!({"type": "p"}),
            json!([1, 2]),
        ];
        for d in bad {
            assert!(validate_doc(&d).is_err(), "{d}");
        }
        assert!(validate_value(&json!(5)).is_err());
        assert!(validate_value(&json!(null)).is_err());
        assert!(validate_doc(&json!({"type": "doc", "content": []}))
            .unwrap_err()
            .contains("reload"));
    }

    #[test]
    fn bounds_depth_size_and_node_count() {
        let mut deep = p("x");
        for _ in 0..20 {
            deep = json!({"type": "callout", "children": [deep]});
        }
        assert!(validate_doc(&json!([deep])).unwrap_err().contains("deeply"));
        // Each paragraph is two nodes (the element and its text).
        let many: Vec<Value> = (0..3000).map(|_| p("")).collect();
        assert!(validate_doc(&json!(many)).unwrap_err().contains("too many"));
        let big = "x".repeat(250_000);
        assert!(validate_doc(&json!([p(&big)])).is_err());
    }

    #[test]
    fn pages_have_larger_bounds_than_fields() {
        let many: Vec<Value> = (0..6000).map(|_| p("")).collect();
        let d = json!(many);
        assert!(validate_doc(&d).is_err());
        assert_eq!(validate_doc_with(&d, Limits::PAGE), Ok(()));
        let mut deep = p("x");
        for _ in 0..40 {
            deep = json!({"type": "callout", "children": [deep]});
        }
        assert!(validate_doc_with(&json!([deep]), Limits::PAGE).is_err());
    }

    #[test]
    fn accepts_the_wiki_and_import_elements() {
        let d = json!([
            {"type": "h6", "children": [{"text": "Deep"}]},
            {"type": "table", "colSizes": [120, 0], "children": [
                {"type": "tr", "children": [
                    {"type": "th", "children": [p("Key")]},
                    {"type": "th", "children": [{"type": "p", "align": "right", "children": [{"text": "Value"}]}]}
                ]},
                {"type": "tr", "children": [
                    {"type": "td", "colSpan": 2, "background": "#f0f0f0",
                     "borders": {"bottom": {"size": 0}, "left": {"color": "#cccccc", "size": 1, "style": "solid"}},
                     "children": [p("both")]}
                ]}
            ]},
            void("img", json!({"fileId": ID, "alt": "Diagram", "width": 640, "align": "center"})),
            void("file", json!({"fileId": ID, "name": "Plan.pdf", "contentType": "application/pdf", "size": 2048})),
            {"type": "callout", "variant": "warning", "children": [{"text": "Careful"}]},
            {"type": "callout", "variant": "info", "children": [p("a"), {"type": "p", "listStyleType": "disc", "indent": 1, "children": [{"text": "b"}]}]},
            {"type": "toggle", "id": "t1", "children": [{"text": "Details"}]},
            {"type": "p", "indent": 1, "children": [{"text": "hidden"}]},
            {"type": "p", "children": [
                {"text": ""},
                void("mention", json!({"userId": ID, "value": "Ada"})),
                {"text": " "},
                void("status", json!({"label": "IN REVIEW", "color": "blue"})),
                {"text": " "},
                void("date", json!({"date": "2026-12-10"})),
                {"text": "marked", "highlight": true, "backgroundColor": "#fff3b0", "color": "#C0392B",
                 "superscript": true, "subscript": true, "underline": true}
            ]},
            void("legacy_macro", json!({"name": "drawio", "format": "storage",
                "params": "{\"diagramName\":\"x\"}", "body": "<ac:structured-macro ac:name=\"drawio\"/>"}))
        ]);
        assert_eq!(validate_doc(&d), Ok(()));
    }

    #[test]
    fn rejects_unsafe_or_broken_wiki_elements() {
        let inline = |n: Value| json!({"type": "p", "children": [{"text": ""}, n, {"text": ""}]});
        let bad = [
            void("img", json!({"fileId": "../../etc/passwd"})),
            void("img", json!({})),
            void("file", json!({})),
            void("file", json!({"fileId": "../../etc/passwd"})),
            json!({"type": "img", "fileId": ID, "children": [p("x")]}),
            json!({"type": "callout", "variant": "<script>", "children": [{"text": "x"}]}),
            json!({"type": "table", "children": [{"type": "tr", "children": [{"type": "td", "colSpan": 0, "children": [p("x")]}]}]}),
            json!({"type": "table", "children": [{"type": "tr", "children": [{"type": "td", "background": "url(x)", "children": [p("x")]}]}]}),
            json!({"type": "table", "children": [{"type": "tr", "children": [{"type": "td", "borders": {"top": {"color": "red;x:y"}}, "children": [p("x")]}]}]}),
            json!({"type": "table", "children": [{"type": "tr", "children": [{"type": "td", "borders": {"middle": {"size": 1}}, "children": [p("x")]}]}]}),
            inline(void("mention", json!({"userId": "admin", "value": "x"}))),
            inline(void("mention", json!({"userId": ID}))),
            inline(void("date", json!({"date": "next tuesday"}))),
            inline(void("date", json!({"date": "2026-02-30"}))),
            inline(void("status", json!({"label": "x", "color": "url(x)"}))),
            inline(void("status", json!({"color": "red"}))),
            json!({"type": "p", "children": [{"text": "x", "highlight": "yes"}]}),
            json!({"type": "p", "listStyleType": "url(x)", "children": [{"text": "x"}]}),
            json!({"type": "p", "listStyleType": "todo", "checked": "yes", "children": [{"text": "x"}]}),
            json!({"type": "p", "indent": 99, "children": [{"text": "x"}]}),
            void("legacy_macro", json!({"name": "x", "format": "html"})),
            json!({"type": "code_line", "children": [{"text": "x"}]}),
            json!({"type": "code_block", "lang": "a b", "children": [{"type": "code_line", "children": [{"text": "x"}]}]}),
        ];
        for node in bad {
            let d = json!([node]);
            assert!(validate_doc(&d).is_err(), "{d}");
        }
    }

    #[test]
    fn markdown_roundtrips_for_what_the_editor_shows() {
        let md = "# Title\n\nSome **bold** text with `code` and a [link](https://example.test).\n\n- one\n- two\n\n1. first\n2. second\n\n> quoted\n\n```rust\nfn main() {}\n```";
        let d = from_markdown(md).unwrap();
        assert_eq!(validate_doc(&d), Ok(()));
        assert_eq!(to_markdown(&d), md);
    }

    #[test]
    fn markdown_roundtrips_nested_lists_tables_tasks_and_callouts() {
        let md = "#### Fourth\n\n- [x] done\n- [ ] open\n\n- top\n  - nested\n    1. deep\n    2. deeper\n- back\n\n| Key | Value |\n| --- | --- |\n| a \\| b | 1 |\n| c |  |\n\n> [!WARNING]\n> Careful **now**";
        let d = from_markdown(md).unwrap();
        assert_eq!(validate_doc(&d), Ok(()));
        let s = d.to_string();
        assert!(
            s.contains("\"todo\"") && s.contains("\"checked\":true"),
            "{s}"
        );
        assert!(s.contains("\"th\"") && s.contains("a | b"), "{s}");
        assert!(
            s.contains("\"callout\"") && s.contains("\"warning\""),
            "{s}"
        );
        assert_eq!(to_markdown(&d), md);
    }

    #[test]
    fn markdown_never_yields_unsafe_links_or_unknown_elements() {
        let d = from_markdown(
            "[x](javascript:alert(1)) and <script>alert(1)</script> ![i](https://x.test/a.png)",
        )
        .unwrap();
        assert_eq!(validate_doc(&d), Ok(()));
        // It stays visible as text, but never becomes a link; an image becomes a plain https link.
        assert!(!d.to_string().contains("\"url\":\"javascript"), "{d}");
        assert!(
            d.to_string().contains("\"url\":\"https://x.test/a.png\""),
            "{d}"
        );
        assert_eq!(to_markdown(&json!("legacy")), "legacy");
        assert_eq!(to_markdown(&json!(null)), "");
        assert!(from_markdown(&"x".repeat(250_000)).is_err());
        assert_eq!(validate_doc(&from_markdown("").unwrap()), Ok(()));
    }

    #[test]
    fn markdown_shows_atoms_as_readable_text() {
        let d = json!([
            {"type": "p", "children": [
                {"text": "Ask "},
                void("mention", json!({"userId": ID, "value": "Ada"})),
                {"text": " by "},
                void("date", json!({"date": "2026-12-10"})),
                {"text": " "},
                void("status", json!({"label": "DONE", "color": "green"})),
                {"text": ""}
            ]},
            void("img", json!({"fileId": ID, "alt": "Plan"})),
            void("legacy_macro", json!({"name": "jira-chart"})),
            {"type": "toggle", "children": [{"text": "More"}]},
            {"type": "p", "indent": 1, "children": [{"text": "inside"}]}
        ]);
        assert_eq!(validate_doc(&d), Ok(()));
        assert_eq!(
            to_markdown(&d),
            format!("Ask @Ada by 2026-12-10 [DONE]\n\n![Plan](/api/v1/files/{ID})\n\n{{{{macro:jira-chart}}}}\n\n<details>\n<summary>More</summary>\n\ninside\n\n</details>")
        );
    }

    // ---- conversion of the earlier editor's documents ----

    fn pm(content: Value) -> Value {
        json!({"type": "doc", "content": content})
    }

    fn pm_para(t: &str) -> Value {
        json!({"type": "paragraph", "content": [{"type": "text", "text": t}]})
    }

    /// Every node and mark the earlier editor knew, as stored documents have them.
    fn every_prosemirror_node() -> Value {
        pm(json!([
            {"type": "heading", "attrs": {"level": 2, "textAlign": "center"}, "content": [{"type": "text", "text": "Title"}]},
            {"type": "paragraph", "content": [
                {"type": "text", "text": "bold", "marks": [{"type": "bold"}, {"type": "italic"}]},
                {"type": "hardBreak"},
                {"type": "text", "text": "a ", "marks": [{"type": "link", "attrs": {"href": "https://example.test", "target": "_blank"}}]},
                {"type": "text", "text": "link", "marks": [{"type": "link", "attrs": {"href": "https://example.test"}}, {"type": "bold"}]},
                {"type": "text", "text": " bad", "marks": [{"type": "link", "attrs": {"href": "javascript:alert(1)"}}]},
                {"type": "mention", "attrs": {"id": ID, "label": "Ada"}},
                {"type": "mention", "attrs": {"id": "admin", "label": "Root"}},
                {"type": "status", "attrs": {"text": "DONE", "color": "green"}},
                {"type": "date", "attrs": {"value": "2026-12-10"}},
                {"type": "text", "text": "colours", "marks": [
                    {"type": "highlight", "attrs": {"color": "#fff3b0"}}, {"type": "highlight"},
                    {"type": "textStyle", "attrs": {"color": "#C0392B"}}, {"type": "strike"},
                    {"type": "code"}, {"type": "underline"}, {"type": "subscript"}, {"type": "superscript"}
                ]}
            ]},
            {"type": "bulletList", "content": [
                {"type": "listItem", "content": [pm_para("one"), pm_para("more of one"),
                    {"type": "orderedList", "attrs": {"start": 3}, "content": [
                        {"type": "listItem", "content": [pm_para("three")]},
                        {"type": "listItem", "content": [pm_para("four")]}
                    ]}
                ]},
                {"type": "listItem", "content": []}
            ]},
            {"type": "taskList", "content": [
                {"type": "taskItem", "attrs": {"checked": true}, "content": [pm_para("done")]},
                {"type": "taskItem", "attrs": {"checked": false}, "content": [pm_para("open")]}
            ]},
            {"type": "blockquote", "content": [pm_para("q1"), pm_para("q2")]},
            {"type": "codeBlock", "attrs": {"language": "rust"}, "content": [{"type": "text", "text": "a\nb"}]},
            {"type": "codeBlock", "content": []},
            {"type": "horizontalRule"},
            {"type": "image", "attrs": {"fileId": ID, "alt": "Diagram", "title": "t", "width": 640, "align": "center"}},
            {"type": "image", "attrs": {"fileId": "nope"}},
            {"type": "panel", "attrs": {"kind": "warning"}, "content": [pm_para("Careful")]},
            {"type": "panel", "attrs": {"kind": "tip"}, "content": [pm_para("a"), {"type": "bulletList", "content": [{"type": "listItem", "content": [pm_para("bee")]}]}]},
            {"type": "expand", "attrs": {"title": "Details"}, "content": [pm_para("hidden"), {"type": "taskList", "content": [{"type": "taskItem", "attrs": {"checked": true}, "content": [pm_para("x")]}]}]},
            {"type": "table", "content": [
                {"type": "tableRow", "content": [
                    {"type": "tableHeader", "attrs": {"colspan": 1, "rowspan": 1, "colwidth": [120]}, "content": [pm_para("Key")]},
                    {"type": "tableHeader", "attrs": {"colspan": 1, "rowspan": 1, "colwidth": null, "align": "right"}, "content": [pm_para("Value")]}
                ]},
                {"type": "tableRow", "content": [
                    {"type": "tableCell", "attrs": {"colspan": 2, "rowspan": 1}, "content": []}
                ]}
            ]},
            {"type": "legacyMacro", "attrs": {"name": "drawio", "format": "storage", "params": "{}", "body": "<x/>"}},
            {"type": "paragraph"},
            {"type": "script", "content": [pm_para("dropped")]}
        ]))
    }

    #[test]
    fn every_earlier_document_converts_to_a_valid_value() {
        let v = from_prosemirror(&every_prosemirror_node());
        assert_eq!(validate_doc(&v), Ok(()), "{v:#}");
        let s = v.to_string();
        // Text and marks.
        assert!(
            s.contains(r#"{"bold":true,"italic":true,"text":"bold\n"}"#)
                || s.contains(r#""text":"bold""#),
            "{s}"
        );
        assert!(
            s.contains(r##""backgroundColor":"#fff3b0""##) && s.contains(r#""highlight":true"#),
            "{s}"
        );
        assert!(
            s.contains(r##""color":"#C0392B""##) && s.contains(r#""strikethrough":true"#),
            "{s}"
        );
        // One link element for the two texts of one link; the unsafe link is plain text.
        assert_eq!(s.matches(r#""type":"a""#).count(), 1, "{s}");
        assert!(!s.contains("javascript"), "{s}");
        assert!(s.contains(" bad"), "{s}");
        // Mentions: kept with their user, or their text when the id is broken.
        assert!(
            s.contains(&format!(r#""userId":"{ID}""#)) && s.contains("@Root"),
            "{s}"
        );
        assert!(
            s.contains(r#""type":"status""#) && s.contains(r#""date":"2026-12-10""#),
            "{s}"
        );
        // Lists are flat, by level.
        let blocks = v.as_array().unwrap();
        let find = |t: &str| {
            blocks
                .iter()
                .find(|b| b.to_string().contains(&format!(r#""text":"{t}""#)))
                .unwrap_or_else(|| panic!("{t} missing in {s}"))
        };
        assert_eq!(find("one")["listStyleType"], "disc");
        assert_eq!(find("one")["indent"], 1);
        assert_eq!(find("more of one").get("listStyleType"), None);
        assert_eq!(find("more of one")["indent"], 1);
        assert_eq!(find("three")["listStyleType"], "decimal");
        assert_eq!(find("three")["indent"], 2);
        assert_eq!(find("three")["listStart"], 3);
        assert_eq!(find("four")["listStart"], 4);
        assert_eq!(find("done")["checked"], true);
        assert_eq!(find("open")["checked"], false);
        // Quotes, code, callouts, toggles, tables.
        assert_eq!(find("q1")["type"], "blockquote");
        assert_eq!(find("q1")["children"][1]["children"][0]["text"], "q2");
        assert_eq!(find("Careful")["type"], "callout");
        assert_eq!(find("Careful")["variant"], "warning");
        assert_eq!(find("bee")["type"], "callout");
        assert_eq!(find("Details")["type"], "toggle");
        assert_eq!(find("hidden")["indent"], 1);
        assert_eq!(find("x")["indent"], 2);
        assert_eq!(find("x")["listStyleType"], "todo");
        assert!(
            s.contains(r#""lang":"rust""#) && s.contains(r#""text":"a"}"#),
            "{s}"
        );
        let table = blocks.iter().find(|b| b["type"] == "table").unwrap();
        assert_eq!(table["colSizes"], json!([120, 0]));
        assert_eq!(table["children"][1]["children"][0]["colSpan"], 2);
        assert_eq!(
            table["children"][0]["children"][1]["children"][0]["align"],
            "right"
        );
        assert!(
            s.contains(r#""type":"legacy_macro""#) && s.contains(r#""name":"drawio""#),
            "{s}"
        );
        // One image kept, the broken one and unknown nodes dropped.
        assert_eq!(s.matches(r#""type":"img""#).count(), 1, "{s}");
        assert!(
            !s.contains("dropped") && !s.contains(r#""type":"script""#),
            "{s}"
        );
        assert_eq!(find("Title")["type"], "h2");
        assert_eq!(find("Title")["align"], "center");
    }

    #[test]
    fn conversion_is_idempotent_and_keeps_markdown() {
        let old = every_prosemirror_node();
        let v = from_prosemirror(&old);
        assert_eq!(from_prosemirror(&v), v);
        assert_eq!(from_prosemirror(&json!("plain")), json!("plain"));
        let empty = from_prosemirror(&pm(json!([])));
        assert_eq!(validate_doc(&empty), Ok(()));
        // Markdown of an old document is the Markdown of its conversion.
        assert_eq!(to_markdown(&old), to_markdown(&v));
        let md = "# Title\n\n- one\n  1. two\n\n> [!NOTE]\n> hi";
        assert_eq!(to_markdown(&from_markdown(md).unwrap()), md);
    }

    #[test]
    fn page_properties_come_from_the_first_two_column_table() {
        let cell = |ty: &str, t: &str| json!({"type": ty, "children": [{"type": "p", "children": [{"text": t}]}]});
        let doc = json!([
            {"type": "p", "children": [{"text": "intro"}]},
            {"type": "table", "children": [
                {"type": "tr", "children": [cell("th", "Owner"), cell("td", "Ada")]},
                {"type": "tr", "children": [cell("th", "Status"), cell("td", "Done")]},
                {"type": "tr", "children": [cell("th", ""), cell("td", "ignored")]},
                {"type": "tr", "children": [cell("th", "Owner"), cell("td", "twice")]},
            ]},
            {"type": "table", "children": [{"type": "tr", "children": [cell("td", "Other"), cell("td", "x")]}]},
        ]);
        assert_eq!(
            page_properties(&doc),
            [
                ("Owner".to_owned(), "Ada".to_owned()),
                ("Status".to_owned(), "Done".to_owned())
            ]
        );
        assert!(page_properties(&json!([{"type": "p", "children": [{"text": "x"}]}])).is_empty());
    }

    #[test]
    fn columns_hold_blocks_and_their_properties_are_found() {
        let cell = |ty: &str, t: &str| json!({"type": ty, "children": [{"type": "p", "children": [{"text": t}]}]});
        let col = |w: &str, kids: Value| json!({"type": "column", "id": "c1", "width": w, "children": kids});
        let doc = json!([{"type": "column_group", "id": "g1", "children": [
            col("40%", json!([{"type": "toc", "children": [{"text": ""}]}])),
            col("60%", json!([{"type": "table", "children": [
                {"type": "tr", "children": [cell("th", "Owner"), cell("td", "Ada")]},
            ]}])),
        ]}]);
        assert_eq!(validate_doc(&doc), Ok(()));
        assert_eq!(
            page_properties(&doc),
            [("Owner".to_owned(), "Ada".to_owned())]
        );
        assert!(to_markdown(&doc).contains("Owner"));
        let bad = [
            // a column outside a group, a group holding text, a width that is no percentage
            json!([{"type": "column", "width": "50%", "children": [p("x")]}]),
            json!([{"type": "column_group", "children": [p("x")]}]),
            json!([{"type": "column_group", "children": [{"type": "column", "width": "wide", "children": [p("x")]}]}]),
            json!([{"type": "column_group", "children": [{"type": "column", "width": "0%", "children": [p("x")]}]}]),
        ];
        for d in bad {
            assert!(validate_doc(&d).is_err(), "{d}");
        }
    }

    #[test]
    fn inlines_are_normalized_as_slate_expects() {
        let n = normalize_inlines(vec![
            json!({"text": "a"}),
            json!({"text": "b"}),
            void("mention", json!({"userId": ID, "value": "Ada"})),
        ]);
        assert_eq!(
            Value::Array(n),
            json!([{"text": "ab"}, void("mention", json!({"userId": ID, "value": "Ada"})), {"text": ""}])
        );
        assert_eq!(normalize_inlines(vec![]), vec![json!({"text": ""})]);
    }
}
