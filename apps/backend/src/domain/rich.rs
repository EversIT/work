//! Rich text is stored as a ProseMirror/TipTap document (JSON). The server never trusts its shape:
//! only the nodes, marks and attributes the editor offers are accepted, links may only point at
//! `http(s)` or `mailto`, and size and depth are bounded. Clients render the document themselves
//! from this structure (no HTML is stored or injected anywhere), so an accepted document cannot carry
//! script. Plain strings stay valid for content written before the editor existed.

use serde_json::{json, Value};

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
    #[allow(dead_code)] // wiki pages, which follow in the next change
    pub const PAGE: Limits = Limits {
        bytes: 5_000_000,
        depth: 32,
        nodes: 200_000,
        text: 2_000_000,
    };
}

const MAX_BYTES: usize = Limits::FIELD.bytes;

/// node type -> allowed `attrs` keys
fn node_attrs(ty: &str) -> Option<&'static [&'static str]> {
    Some(match ty {
        "doc" | "bulletList" | "listItem" | "blockquote" | "hardBreak" | "horizontalRule"
        | "text" | "table" | "tableRow" | "taskList" => &[],
        "paragraph" => &["textAlign"],
        "heading" => &["level", "textAlign"],
        "orderedList" => &["start", "type"],
        "codeBlock" => &["language"],
        "tableHeader" | "tableCell" => &["colspan", "rowspan", "colwidth", "align"],
        "taskItem" => &["checked"],
        "image" => &["fileId", "alt", "title", "width", "align"],
        "mention" => &["id", "label"],
        "panel" => &["kind"],
        "expand" => &["title"],
        "status" => &["text", "color"],
        "date" => &["value"],
        // Content the editor cannot show (a Confluence or Jira macro without an equivalent) is kept
        // verbatim here, so an import loses nothing; it is shown as a placeholder.
        "legacyMacro" => &["name", "format", "params", "body"],
        _ => return None,
    })
}

/// Attributes a node is useless without.
fn required_attrs(ty: &str) -> &'static [&'static str] {
    match ty {
        "image" => &["fileId"],
        "mention" => &["id"],
        "status" => &["text"],
        "date" => &["value"],
        "legacyMacro" => &["name"],
        _ => &[],
    }
}

/// Nodes that never have children.
fn is_leaf(ty: &str) -> bool {
    matches!(
        ty,
        "hardBreak" | "horizontalRule" | "image" | "mention" | "status" | "date" | "legacyMacro"
    )
}

fn mark_attrs(ty: &str) -> Option<&'static [&'static str]> {
    Some(match ty {
        "bold" | "italic" | "strike" | "code" | "underline" | "subscript" | "superscript" => &[],
        "link" => &["href", "target", "rel", "class", "title"],
        "highlight" | "textStyle" => &["color"],
        _ => return None,
    })
}

fn only_keys(obj: &serde_json::Map<String, Value>, allowed: &[&str]) -> bool {
    obj.keys().all(|k| allowed.contains(&k.as_str()))
}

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

fn check_attrs(attrs: Option<&Value>, allowed: &[&str], ty: &str) -> Result<(), String> {
    let required = required_attrs(ty);
    let Some(attrs) = attrs.filter(|a| !a.is_null()) else {
        return if required.is_empty() {
            Ok(())
        } else {
            Err(format!("{ty}: needs {}", required.join(", ")))
        };
    };
    let obj = attrs
        .as_object()
        .ok_or_else(|| format!("{ty}: attrs must be an object"))?;
    if !only_keys(obj, allowed) {
        return Err(format!("{ty}: unknown attribute"));
    }
    if let Some(missing) = required
        .iter()
        .find(|k| obj.get(**k).is_none_or(Value::is_null))
    {
        return Err(format!("{ty}: needs {missing}"));
    }
    for (k, v) in obj {
        let ok = match (ty, k.as_str()) {
            ("heading", "level") => v.as_i64().is_some_and(|l| (1..=6).contains(&l)),
            ("orderedList", "start") => v.as_i64().is_some_and(|n| (0..=100_000).contains(&n)),
            ("orderedList", "type") | ("link", "rel") | ("link", "class") | ("link", "title") => {
                opt_str(v, 100)
            }
            ("codeBlock", "language") => {
                v.is_null()
                    || v.as_str().is_some_and(|s| {
                        s.len() <= 32
                            && s.chars()
                                .all(|c| c.is_ascii_alphanumeric() || "+-_#.".contains(c))
                    })
            }
            ("paragraph" | "heading", "textAlign") => {
                v.is_null() || matches!(v.as_str(), Some("left" | "center" | "right" | "justify"))
            }
            ("link", "href") => v.as_str().is_some_and(safe_href),
            ("link", "target") => v.is_null() || matches!(v.as_str(), Some("_blank" | "_self")),
            ("tableHeader" | "tableCell", "colspan" | "rowspan") => {
                v.is_null() || v.as_i64().is_some_and(|n| (1..=1_000).contains(&n))
            }
            ("tableHeader" | "tableCell", "colwidth") => {
                v.is_null()
                    || v.as_array().is_some_and(|a| {
                        a.len() <= 1_000
                            && a.iter().all(|w| {
                                w.is_null() || w.as_i64().is_some_and(|n| (0..=10_000).contains(&n))
                            })
                    })
            }
            ("tableHeader" | "tableCell", "align") => {
                v.is_null() || matches!(v.as_str(), Some("left" | "center" | "right"))
            }
            ("taskItem", "checked") => v.is_null() || v.is_boolean(),
            ("image" | "mention", "fileId" | "id") => {
                v.as_str().is_some_and(|s| uuid::Uuid::parse_str(s).is_ok())
            }
            ("image", "alt" | "title") => opt_str(v, 1_000),
            ("image", "width") => {
                v.is_null() || v.as_i64().is_some_and(|n| (1..=10_000).contains(&n))
            }
            ("image", "align") => {
                v.is_null() || matches!(v.as_str(), Some("left" | "center" | "right"))
            }
            ("mention", "label") => opt_str(v, 200),
            ("panel", "kind") => matches!(
                v.as_str(),
                Some("info" | "note" | "tip" | "success" | "warning" | "error")
            ),
            ("expand", "title") => opt_str(v, 500),
            ("status", "text") => short_str(v, 100),
            ("status", "color") => {
                v.is_null()
                    || matches!(
                        v.as_str(),
                        Some("neutral" | "purple" | "blue" | "red" | "yellow" | "green")
                    )
            }
            ("date", "value") => v.as_str().is_some_and(iso_date),
            ("legacyMacro", "name") => short_str(v, 200),
            ("legacyMacro", "format") => {
                v.is_null() || matches!(v.as_str(), Some("adf" | "storage" | "wiki"))
            }
            // The original source, kept as text and only ever shown as text.
            ("legacyMacro", "params" | "body") => v.is_null() || v.is_string(),
            ("highlight" | "textStyle", "color") => {
                v.is_null() || v.as_str().is_some_and(hex_color)
            }
            _ => false,
        };
        if !ok {
            return Err(format!("{ty}: invalid value for {k}"));
        }
    }
    Ok(())
}

struct Walk {
    limits: Limits,
    nodes: usize,
    text: usize,
}

fn walk(v: &Value, depth: usize, w: &mut Walk, top: bool) -> Result<(), String> {
    if depth > w.limits.depth {
        return Err("document is nested too deeply".into());
    }
    w.nodes += 1;
    if w.nodes > w.limits.nodes {
        return Err("document has too many nodes".into());
    }
    let obj = v.as_object().ok_or("a node must be an object")?;
    if !only_keys(obj, &["type", "attrs", "content", "marks", "text"]) {
        return Err("unknown node property".into());
    }
    let ty = obj
        .get("type")
        .and_then(Value::as_str)
        .ok_or("a node needs a type")?;
    if top != (ty == "doc") {
        return Err("`doc` must be the root and only the root".into());
    }
    let allowed = node_attrs(ty).ok_or_else(|| format!("node type `{ty}` is not allowed"))?;
    check_attrs(obj.get("attrs"), allowed, ty)?;
    if ty == "text" {
        let text = obj
            .get("text")
            .and_then(Value::as_str)
            .ok_or("a text node needs text")?;
        w.text += text.chars().count();
        if w.text > w.limits.text {
            return Err("document has too much text".into());
        }
        if obj.contains_key("content") {
            return Err("a text node has no content".into());
        }
    } else if obj.contains_key("text") {
        return Err("only text nodes carry text".into());
    }
    if is_leaf(ty) && obj.contains_key("content") {
        return Err(format!("`{ty}` has no content"));
    }
    if let Some(marks) = obj.get("marks") {
        if ty != "text" {
            return Err("only text can be marked".into());
        }
        for m in marks.as_array().ok_or("marks must be a list")? {
            let mo = m.as_object().ok_or("a mark must be an object")?;
            if !only_keys(mo, &["type", "attrs"]) {
                return Err("unknown mark property".into());
            }
            let mt = mo
                .get("type")
                .and_then(Value::as_str)
                .ok_or("a mark needs a type")?;
            let allowed = mark_attrs(mt).ok_or_else(|| format!("mark `{mt}` is not allowed"))?;
            check_attrs(mo.get("attrs"), allowed, mt)?;
        }
    }
    if let Some(content) = obj.get("content") {
        for child in content.as_array().ok_or("content must be a list")? {
            walk(child, depth + 1, w, false)?;
        }
    }
    Ok(())
}

/// `Ok` for a document the editor could have produced, within the bounds of an issue field.
pub fn validate_doc(v: &Value) -> Result<(), String> {
    validate_doc_with(v, Limits::FIELD)
}

/// `Ok` for a document the editor could have produced, within the given bounds.
pub fn validate_doc_with(v: &Value, limits: Limits) -> Result<(), String> {
    if v.to_string().len() > limits.bytes {
        return Err("document is too large".into());
    }
    walk(
        v,
        0,
        &mut Walk {
            limits,
            nodes: 0,
            text: 0,
        },
        true,
    )
}

/// A rich-text field value: legacy plain text or a valid document.
pub fn validate_value(v: &Value) -> Result<(), String> {
    match v {
        Value::String(s) if s.len() <= MAX_BYTES => Ok(()),
        Value::String(_) => Err("text is too large".into()),
        Value::Object(_) => validate_doc(v),
        _ => Err("expected text or a document".into()),
    }
}

// ---- plain text and Markdown <-> document ---------------------------------------------------
//
// Machines (the MCP server, the AI assistant) talk Markdown, the editor stores a document. These
// two functions translate between them for the part of Markdown the editor can show. Everything
// `from_markdown` returns has passed `validate_doc`.

/// The text of a rich-text value as Markdown. Legacy plain text comes back unchanged.
pub fn to_markdown(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(_) => blocks_to_md(v, 0).trim_end().to_owned(),
        _ => String::new(),
    }
}

fn inline_to_md(nodes: &[Value]) -> String {
    let mut out = String::new();
    for n in nodes {
        match n.get("type").and_then(Value::as_str) {
            Some("text") => {
                let mut t = n
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                for m in n
                    .get("marks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    t = match m.get("type").and_then(Value::as_str) {
                        Some("bold") => format!("**{t}**"),
                        Some("italic") => format!("_{t}_"),
                        Some("strike") => format!("~~{t}~~"),
                        Some("code") => format!("`{t}`"),
                        Some("link") => {
                            let href = m
                                .pointer("/attrs/href")
                                .and_then(Value::as_str)
                                .unwrap_or_default();
                            format!("[{t}]({href})")
                        }
                        _ => t,
                    };
                }
                out.push_str(&t);
            }
            Some("hardBreak") => out.push('\n'),
            Some("mention") => {
                out.push('@');
                out.push_str(attr_str(n, "label").unwrap_or("?"));
            }
            Some("status") => {
                out.push_str(&format!("[{}]", attr_str(n, "text").unwrap_or_default()));
            }
            Some("date") => out.push_str(attr_str(n, "value").unwrap_or_default()),
            _ => {}
        }
    }
    out
}

fn attr_str<'a>(n: &'a Value, key: &str) -> Option<&'a str> {
    n.get("attrs")?.get(key)?.as_str()
}

/// Panels in GitHub's alert syntax (`> [!WARNING]`), which `from_markdown` reads back.
const PANEL_KINDS: [&str; 6] = ["info", "note", "tip", "success", "warning", "error"];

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
                    blocks_to_md(cell, 1)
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

fn children(v: &Value) -> &[Value] {
    v.get("content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn blocks_to_md(node: &Value, depth: usize) -> String {
    let pad = "  ".repeat(depth);
    let mut blocks: Vec<String> = vec![];
    for b in children(node) {
        let text = match b.get("type").and_then(Value::as_str) {
            Some("paragraph") => inline_to_md(children(b)),
            Some("heading") => {
                let level = b
                    .pointer("/attrs/level")
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
                format!(
                    "{} {}",
                    "#".repeat(level.clamp(1, 6) as usize),
                    inline_to_md(children(b))
                )
            }
            Some(kind @ ("bulletList" | "orderedList" | "taskList")) => {
                let start = b
                    .pointer("/attrs/start")
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
                children(b)
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        let marker = match kind {
                            "bulletList" => "-".to_owned(),
                            "taskList" => {
                                let done = item
                                    .pointer("/attrs/checked")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false);
                                format!("- [{}]", if done { 'x' } else { ' ' })
                            }
                            _ => format!("{}.", start + i as u64),
                        };
                        let body = blocks_to_md(item, depth + 1);
                        let mut lines = body.trim_end().lines();
                        let first = lines.next().unwrap_or_default().trim_start().to_owned();
                        let rest: String = lines.map(|l| format!("\n{l}")).collect();
                        format!("{pad}{marker} {first}{rest}")
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            Some("blockquote") => quote(&blocks_to_md(b, depth)),
            Some("panel") => {
                let kind = attr_str(b, "kind").unwrap_or("info").to_uppercase();
                quote(&format!("[!{kind}]\n{}", blocks_to_md(b, 0)))
            }
            Some("expand") => format!(
                "<details>\n<summary>{}</summary>\n\n{}\n\n</details>",
                attr_str(b, "title").unwrap_or_default(),
                blocks_to_md(b, 0)
            ),
            Some("table") => table_to_md(b),
            Some("image") => format!(
                "![{}](/api/v1/files/{})",
                attr_str(b, "alt").unwrap_or_default(),
                attr_str(b, "fileId").unwrap_or_default()
            ),
            Some("legacyMacro") => format!("{{{{macro:{}}}}}", attr_str(b, "name").unwrap_or("?")),
            Some("codeBlock") => {
                let lang = b
                    .pointer("/attrs/language")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let code: String = children(b)
                    .iter()
                    .filter_map(|t| t.get("text").and_then(Value::as_str))
                    .collect();
                format!("```{lang}\n{code}\n```")
            }
            Some("horizontalRule") => "---".to_owned(),
            _ => continue,
        };
        blocks.push(text);
    }
    // Inside a list item the blocks sit on consecutive lines; at the top they are paragraphs apart.
    blocks.join(if depth == 0 { "\n\n" } else { "\n" })
}

/// Lines longer than this stay plain text: the inline scan below looks ahead for closing marks,
/// and bounding the line keeps that cheap whatever a client sends.
const MAX_INLINE_LINE: usize = 1_000;

/// Marks of the inline Markdown we read: `**bold**`, `` `code` `` and `[text](https://...)`.
fn inline_from_md(line: &str) -> Vec<Value> {
    if line.len() > MAX_INLINE_LINE {
        return vec![json!({"type": "text", "text": line})];
    }
    let mut out: Vec<Value> = vec![];
    let mut plain = String::new();
    let flush = |plain: &mut String, out: &mut Vec<Value>| {
        if !plain.is_empty() {
            out.push(json!({"type": "text", "text": std::mem::take(plain)}));
        }
    };
    let mut i = 0; // byte offset, always on a char boundary
    while i < line.len() {
        let rest = &line[i..];
        let marked = if let Some((inner, _)) =
            rest.strip_prefix("**").and_then(|r| r.split_once("**"))
        {
            Some((inner, json!({"type": "bold"}), inner.len() + 4))
        } else if let Some((inner, _)) = rest.strip_prefix('`').and_then(|r| r.split_once('`')) {
            Some((inner, json!({"type": "code"}), inner.len() + 2))
        } else {
            None
        };
        if let Some((inner, mark, len)) = marked.filter(|(inner, ..)| !inner.is_empty()) {
            flush(&mut plain, &mut out);
            out.push(json!({"type": "text", "text": inner, "marks": [mark]}));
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
            out.push(json!({"type": "text", "text": label,
                "marks": [{"type": "link", "attrs": {"href": href.trim()}}]}));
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

fn paragraph(lines: &[&str]) -> Value {
    let mut content = vec![];
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            content.push(json!({"type": "hardBreak"}));
        }
        content.extend(inline_from_md(l));
    }
    if content.is_empty() {
        json!({"type": "paragraph"})
    } else {
        json!({"type": "paragraph", "content": content})
    }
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

fn table_cell(kind: &str, text: &str) -> Value {
    let lines: Vec<String> = text
        .replace("\\|", "|")
        .split("<br>")
        .map(str::to_owned)
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    json!({"type": kind, "content": [paragraph(&refs)]})
}

fn list_marker(line: &str) -> Option<(bool, &str)> {
    let t = line.trim_start();
    if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return Some((false, r));
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && digits <= 4 {
        if let Some(r) = t[digits..].strip_prefix(". ") {
            return Some((true, r));
        }
    }
    None
}

/// Turns Markdown (headings, lists, quotes, code fences, bold, code, links) into a document the
/// editor shows. Anything else stays text. The result is validated; `Err` means it was too large.
pub fn from_markdown(text: &str) -> Result<Value, String> {
    if text.len() > MAX_BYTES {
        return Err("text is too large".into());
    }
    let lines: Vec<&str> = text.lines().collect();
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
            let mut node = json!({"type": "codeBlock"});
            if !lang.is_empty()
                && lang.len() <= 32
                && lang
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-_#.".contains(c))
            {
                node["attrs"] = json!({"language": lang});
            }
            if !code.is_empty() {
                node["content"] = json!([{"type": "text", "text": code.join("\n")}]);
            }
            blocks.push(node);
        } else if t.starts_with('#') && t.trim_start_matches('#').starts_with(' ') {
            flush_para!();
            let level = t.chars().take_while(|c| *c == '#').count().min(6);
            blocks.push(json!({"type": "heading", "attrs": {"level": level},
                "content": inline_from_md(t.trim_start_matches('#').trim())}));
            i += 1;
        } else if task_marker(line).is_some() {
            flush_para!();
            let mut items = vec![];
            while let Some((checked, item)) = lines.get(i).and_then(|l| task_marker(l)) {
                items.push(json!({"type": "taskItem", "attrs": {"checked": checked},
                    "content": [paragraph(&[item])]}));
                i += 1;
            }
            blocks.push(json!({"type": "taskList", "content": items}));
        } else if table_cells(line).is_some() && lines.get(i + 1).is_some_and(|l| is_table_rule(l))
        {
            flush_para!();
            let header = table_cells(line).unwrap_or_default();
            let mut rows = vec![json!({"type": "tableRow",
                "content": header.iter().map(|c| table_cell("tableHeader", c)).collect::<Vec<_>>()})];
            i += 2;
            while let Some(cells) = lines.get(i).and_then(|l| table_cells(l)) {
                let mut cells: Vec<Value> =
                    cells.iter().map(|c| table_cell("tableCell", c)).collect();
                cells.resize_with(header.len(), || table_cell("tableCell", ""));
                rows.push(json!({"type": "tableRow", "content": cells}));
                i += 1;
            }
            blocks.push(json!({"type": "table", "content": rows}));
        } else if let Some((ordered, _)) = list_marker(line) {
            flush_para!();
            let mut items = vec![];
            while i < lines.len() {
                match list_marker(lines[i]) {
                    Some((o, item)) if o == ordered => {
                        items.push(json!({"type": "listItem", "content": [paragraph(&[item])]}));
                        i += 1;
                    }
                    _ => break,
                }
            }
            blocks.push(if ordered {
                json!({"type": "orderedList", "attrs": {"start": 1}, "content": items})
            } else {
                json!({"type": "bulletList", "content": items})
            });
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
            // `> [!WARNING]` on the first line makes it a panel (GitHub's alert syntax).
            let panel = quoted
                .first()
                .and_then(|f| f.strip_prefix("[!"))
                .and_then(|f| f.strip_suffix(']'))
                .map(str::to_lowercase)
                .filter(|k| PANEL_KINDS.contains(&k.as_str()));
            blocks.push(match panel {
                Some(kind) => {
                    let body = from_markdown(&quoted[1..].join("\n"))?;
                    json!({"type": "panel", "attrs": {"kind": kind}, "content": body["content"]})
                }
                None => json!({"type": "blockquote", "content": [paragraph(&quoted)]}),
            });
        } else if matches!(t, "---" | "***" | "___") {
            flush_para!();
            blocks.push(json!({"type": "horizontalRule"}));
            i += 1;
        } else {
            para.push(t);
            i += 1;
        }
    }
    flush_para!();
    if blocks.is_empty() {
        blocks.push(json!({"type": "paragraph"}));
    }
    let doc = json!({"type": "doc", "content": blocks});
    validate_doc(&doc)?;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc(content: Value) -> Value {
        json!({"type": "doc", "content": content})
    }

    #[test]
    fn accepts_what_the_editor_produces() {
        let d = doc(json!([
            {"type": "heading", "attrs": {"level": 2}, "content": [{"type": "text", "text": "Title"}]},
            {"type": "paragraph", "content": [
                {"type": "text", "text": "bold ", "marks": [{"type": "bold"}]},
                {"type": "text", "text": "link", "marks": [{"type": "link", "attrs": {"href": "https://example.test/a?b=1", "target": "_blank", "rel": "noopener noreferrer nofollow", "class": null, "title": null}}]},
                {"type": "hardBreak"},
                {"type": "text", "text": "mail", "marks": [{"type": "link", "attrs": {"href": "mailto:a@example.test"}}]}
            ]},
            {"type": "bulletList", "content": [{"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "one"}]}]}]},
            {"type": "orderedList", "attrs": {"start": 1, "type": null}, "content": [{"type": "listItem", "content": [{"type": "paragraph"}]}]},
            {"type": "codeBlock", "attrs": {"language": "rust"}, "content": [{"type": "text", "text": "fn main() {}"}]},
            {"type": "blockquote", "content": [{"type": "paragraph"}]},
            {"type": "horizontalRule"}
        ]));
        assert_eq!(validate_doc(&d), Ok(()));
        assert_eq!(validate_value(&json!("legacy plain text")), Ok(()));
    }

    #[test]
    fn rejects_active_and_unknown_content() {
        let bad = [
            doc(
                json!([{"type": "paragraph", "content": [{"type": "text", "text": "x", "marks": [{"type": "link", "attrs": {"href": "javascript:alert(1)"}}]}]}]),
            ),
            doc(
                json!([{"type": "paragraph", "content": [{"type": "text", "text": "x", "marks": [{"type": "link", "attrs": {"href": " JaVaScRiPt:alert(1)"}}]}]}]),
            ),
            doc(
                json!([{"type": "paragraph", "content": [{"type": "text", "text": "x", "marks": [{"type": "link", "attrs": {"href": "data:text/html,<script>"}}]}]}]),
            ),
            doc(json!([{"type": "script", "content": []}])),
            doc(json!([{"type": "image", "attrs": {"src": "https://example.test/x.png"}}])),
            doc(json!([{"type": "paragraph", "attrs": {"onclick": "alert(1)"}}])),
            doc(
                json!([{"type": "paragraph", "content": [{"type": "text", "text": "x", "marks": [{"type": "style", "attrs": {"css": "x"}}]}]}]),
            ),
            doc(json!([{"type": "heading", "attrs": {"level": 9}}])),
            doc(json!([{"type": "paragraph", "html": "<b>x</b>"}])),
            doc(json!([{"type": "doc"}])),
            json!({"type": "paragraph"}),
            json!({"type": "doc", "content": "text"}),
            json!([1, 2]),
        ];
        for d in bad {
            assert!(validate_doc(&d).is_err(), "{d}");
        }
        assert!(validate_value(&json!(5)).is_err());
        assert!(validate_value(&json!(null)).is_err());
    }

    #[test]
    fn bounds_depth_size_and_node_count() {
        let mut deep = json!({"type": "paragraph"});
        for _ in 0..20 {
            deep = json!({"type": "blockquote", "content": [deep]});
        }
        assert!(validate_doc(&doc(json!([deep])))
            .unwrap_err()
            .contains("deeply"));
        let many: Vec<Value> = (0..6000).map(|_| json!({"type": "paragraph"})).collect();
        assert!(validate_doc(&doc(json!(many)))
            .unwrap_err()
            .contains("too many"));
        let big = "x".repeat(250_000);
        assert!(validate_doc(&doc(
            json!([{"type": "paragraph", "content": [{"type": "text", "text": big}]}])
        ))
        .is_err());
    }

    #[test]
    fn markdown_roundtrips_for_what_the_editor_shows() {
        let md = "# Title\n\nSome **bold** text with `code` and a [link](https://example.test).\n\n- one\n- two\n\n1. first\n2. second\n\n> quoted\n\n```rust\nfn main() {}\n```";
        let d = from_markdown(md).unwrap();
        assert_eq!(validate_doc(&d), Ok(()));
        assert_eq!(to_markdown(&d), md);
    }

    #[test]
    fn markdown_never_yields_unsafe_links_or_unknown_nodes() {
        let d = from_markdown(
            "[x](javascript:alert(1)) and <script>alert(1)</script> ![i](https://x.test/a.png)",
        )
        .unwrap();
        assert_eq!(validate_doc(&d), Ok(()));
        // It stays visible as text, but never becomes a link; an image becomes a plain https link.
        assert!(!d.to_string().contains("\"href\":\"javascript"), "{d}");
        assert!(
            d.to_string().contains("\"href\":\"https://x.test/a.png\""),
            "{d}"
        );
        assert_eq!(to_markdown(&json!("legacy")), "legacy");
        assert_eq!(to_markdown(&json!(null)), "");
        assert!(from_markdown(&"x".repeat(250_000)).is_err());
        assert_eq!(validate_doc(&from_markdown("").unwrap()), Ok(()));
    }

    const ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

    fn para(text: &str) -> Value {
        json!({"type": "paragraph", "content": [{"type": "text", "text": text}]})
    }

    #[test]
    fn accepts_the_wiki_and_import_nodes() {
        let d = doc(json!([
            {"type": "heading", "attrs": {"level": 6}, "content": [{"type": "text", "text": "Deep"}]},
            {"type": "table", "content": [
                {"type": "tableRow", "content": [
                    {"type": "tableHeader", "attrs": {"colspan": 1, "rowspan": 1, "colwidth": [120]}, "content": [para("Key")]},
                    {"type": "tableHeader", "attrs": {"colspan": 1, "rowspan": 1, "colwidth": null, "align": "right"}, "content": [para("Value")]}
                ]},
                {"type": "tableRow", "content": [
                    {"type": "tableCell", "attrs": {"colspan": 2, "rowspan": 1, "colwidth": [100, null]}, "content": [para("both")]}
                ]}
            ]},
            {"type": "taskList", "content": [
                {"type": "taskItem", "attrs": {"checked": true}, "content": [para("done")]},
                {"type": "taskItem", "attrs": {"checked": false}, "content": [para("open")]}
            ]},
            {"type": "image", "attrs": {"fileId": ID, "alt": "Diagram", "title": null, "width": 640, "align": "center"}},
            {"type": "panel", "attrs": {"kind": "warning"}, "content": [para("Careful")]},
            {"type": "expand", "attrs": {"title": "Details"}, "content": [para("hidden")]},
            {"type": "paragraph", "content": [
                {"type": "mention", "attrs": {"id": ID, "label": "Ada"}},
                {"type": "status", "attrs": {"text": "IN REVIEW", "color": "blue"}},
                {"type": "date", "attrs": {"value": "2026-12-10"}},
                {"type": "text", "text": "marked", "marks": [
                    {"type": "highlight", "attrs": {"color": "#fff3b0"}},
                    {"type": "textStyle", "attrs": {"color": "#C0392B"}},
                    {"type": "superscript"}, {"type": "subscript"}, {"type": "underline"}
                ]}
            ]},
            {"type": "legacyMacro", "attrs": {"name": "drawio", "format": "storage",
                "params": "{\"diagramName\":\"x\"}", "body": "<ac:structured-macro ac:name=\"drawio\"/>"}}
        ]));
        assert_eq!(validate_doc(&d), Ok(()));
    }

    #[test]
    fn rejects_unsafe_or_broken_wiki_nodes() {
        let bad = [
            json!({"type": "image", "attrs": {"src": "https://example.test/x.png"}}),
            json!({"type": "image", "attrs": {"fileId": "../../etc/passwd"}}),
            json!({"type": "image"}),
            json!({"type": "image", "attrs": {"fileId": ID}, "content": [para("x")]}),
            json!({"type": "panel", "attrs": {"kind": "<script>"}, "content": [para("x")]}),
            json!({"type": "tableRow", "content": [{"type": "tableCell", "attrs": {"colspan": 0}}]}),
            json!({"type": "paragraph", "content": [{"type": "mention", "attrs": {"id": "admin"}}]}),
            json!({"type": "paragraph", "content": [{"type": "date", "attrs": {"value": "next tuesday"}}]}),
            json!({"type": "paragraph", "content": [{"type": "date", "attrs": {"value": "2026-02-30"}}]}),
            json!({"type": "paragraph", "content": [{"type": "status", "attrs": {"text": "x", "color": "url(x)"}}]}),
            json!({"type": "paragraph", "content": [{"type": "status", "attrs": {"color": "red"}}]}),
            json!({"type": "paragraph", "content": [{"type": "text", "text": "x", "marks": [{"type": "textStyle", "attrs": {"color": "red;background:url(https://x.test)"}}]}]}),
            json!({"type": "paragraph", "content": [{"type": "text", "text": "x", "marks": [{"type": "highlight", "attrs": {"color": "#12345"}}]}]}),
            json!({"type": "taskList", "content": [{"type": "taskItem", "attrs": {"checked": "yes"}}]}),
            json!({"type": "legacyMacro", "attrs": {"name": "x", "format": "html"}}),
            json!({"type": "heading", "attrs": {"level": 7}}),
        ];
        for node in bad {
            let d = doc(json!([node]));
            assert!(validate_doc(&d).is_err(), "{d}");
        }
    }

    #[test]
    fn pages_have_larger_bounds_than_fields() {
        let many: Vec<Value> = (0..6000).map(|_| json!({"type": "paragraph"})).collect();
        let d = doc(json!(many));
        assert!(validate_doc(&d).is_err());
        assert_eq!(validate_doc_with(&d, Limits::PAGE), Ok(()));
        let mut deep = json!({"type": "paragraph"});
        for _ in 0..40 {
            deep = json!({"type": "blockquote", "content": [deep]});
        }
        assert!(validate_doc_with(&doc(json!([deep])), Limits::PAGE).is_err());
    }

    #[test]
    fn markdown_roundtrips_tables_tasks_and_panels() {
        let md = "#### Fourth\n\n- [x] done\n- [ ] open\n\n| Key | Value |\n| --- | --- |\n| a \\| b | 1 |\n| c |  |\n\n> [!WARNING]\n> Careful **now**";
        let d = from_markdown(md).unwrap();
        assert_eq!(validate_doc(&d), Ok(()));
        let s = d.to_string();
        assert!(
            s.contains("\"taskList\"") && s.contains("\"checked\":true"),
            "{s}"
        );
        assert!(s.contains("\"tableHeader\"") && s.contains("a | b"), "{s}");
        assert!(s.contains("\"panel\"") && s.contains("\"warning\""), "{s}");
        assert_eq!(to_markdown(&d), md);
    }

    #[test]
    fn markdown_shows_atoms_as_readable_text() {
        let d = doc(json!([
            {"type": "paragraph", "content": [
                {"type": "text", "text": "Ask "},
                {"type": "mention", "attrs": {"id": ID, "label": "Ada"}},
                {"type": "text", "text": " by "},
                {"type": "date", "attrs": {"value": "2026-12-10"}},
                {"type": "text", "text": " "},
                {"type": "status", "attrs": {"text": "DONE", "color": "green"}}
            ]},
            {"type": "image", "attrs": {"fileId": ID, "alt": "Plan"}},
            {"type": "legacyMacro", "attrs": {"name": "jira-chart"}},
            {"type": "expand", "attrs": {"title": "More"}, "content": [para("inside")]}
        ]));
        assert_eq!(
            to_markdown(&d),
            format!("Ask @Ada by 2026-12-10 [DONE]\n\n![Plan](/api/v1/files/{ID})\n\n{{{{macro:jira-chart}}}}\n\n<details>\n<summary>More</summary>\n\ninside\n\n</details>")
        );
    }
}
