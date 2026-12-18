//! A diagram from words: the model writes a Mermaid flowchart (the form language models know best),
//! this module reads it into nodes and edges, and the editor draws it as a draw.io diagram. Only the
//! small part of Mermaid a flowchart needs is understood; anything else on a line is skipped.

use serde::Serialize;
use utoipa::ToSchema;

use super::ai::{fenced, BASE_RULES};

const MAX_NODES: usize = 30;
const MAX_EDGES: usize = 60;
const MAX_LABEL: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct Node {
    pub id: String,
    pub label: String,
    /// `process`, `decision`, `terminal` (start and end) or `circle`.
    pub shape: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, ToSchema)]
pub struct Diagram {
    /// `TD` (top down) or `LR` (left to right).
    pub direction: String,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

pub fn prompt(description: &str, language: Option<&str>) -> (String, String) {
    let lang = language.unwrap_or("the language of the DESCRIPTION");
    let system = format!(
        "{BASE_RULES}\n\nTask: draw the process, flow or structure in the DESCRIPTION as a Mermaid flowchart. \
Answer with the Mermaid code only: the first line is `flowchart TD` (top down; use `flowchart LR` for a left to right timeline), \
then one line per node or link. Rules: at most 12 nodes; node ids are single capital letters A, B, C ...; \
write every node once as id[label]; a decision is id{{question?}} with two links labelled |yes| and |no|; \
the start and the end are id([label]); links are `A --> B` or `A -->|label| B`. \
Labels are short (at most five words), in {lang}, without quotes and without line breaks. \
Write the labels in the language of the DESCRIPTION: German text gets German labels. \
A step is an action (a verb and what it acts on); only a decision ends with a question mark, and every decision has two links. \
The first node is the first step of the process, never its result; the last node is the end. \
Put the steps in the order they happen; a step that repeats links back to the earlier step. \
Show only the steps the DESCRIPTION names or clearly implies. No explanation, no code fence.\n\n\
Example for \"customer orders, we check the payment, ship if paid, otherwise cancel\":\n\
flowchart TD\n\
A([Order placed]) --> B{{Payment ok?}}\n\
B -->|yes| C[Ship order]\n\
B -->|no| D[Cancel order]\n\
C --> E([Done])\n\
D --> E\n\n\
Example for \"Fehler melden, Ticket anlegen, beheben, testen, bei Fehlschlag erneut beheben\" (German, with a loop):\n\
flowchart TD\n\
A([Fehler gemeldet]) --> B[Ticket anlegen]\n\
B --> C[Fehler beheben]\n\
C --> D[Fix testen]\n\
D --> E{{Test bestanden?}}\n\
E -->|ja| F([Erledigt])\n\
E -->|nein| C"
    );
    (system, fenced("DESCRIPTION", description))
}

struct Cursor<'a> {
    s: &'a [char],
    i: usize,
}

impl Cursor<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_whitespace() {
            self.i += 1;
        }
    }
    fn starts(&self, p: &str) -> bool {
        p.chars()
            .enumerate()
            .all(|(k, c)| self.s.get(self.i + k) == Some(&c))
    }
    fn done(&self) -> bool {
        self.i >= self.s.len()
    }
    /// Text up to `close` (not included); the cursor moves past `close`.
    fn until(&mut self, close: &str) -> Option<String> {
        let start = self.i;
        while self.i < self.s.len() {
            if self.starts(close) {
                let t: String = self.s[start..self.i].iter().collect();
                self.i += close.chars().count();
                return Some(t);
            }
            self.i += 1;
        }
        None
    }
}

fn clean(label: &str) -> String {
    // `<br/>` and other tags become spaces; quotes around the whole label go.
    let mut out = String::new();
    let mut in_tag = false;
    for c in label.chars() {
        match c {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            _ => out.push(c),
        }
    }
    let t = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_matches(|c| c == '"' || c == '\'' || c == '`');
    t.trim_start_matches(['/', '\\'])
        .trim_end_matches(['/', '\\'])
        .chars()
        .take(MAX_LABEL)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// `A`, `A[text]`, `A{text}`, `A([text])`, `A((text))`, `A(text)` ...
fn node(c: &mut Cursor) -> Option<(String, Option<(String, &'static str)>)> {
    let start = c.i;
    while c.i < c.s.len() && (c.s[c.i].is_alphanumeric() || c.s[c.i] == '_') {
        c.i += 1;
    }
    if c.i == start {
        return None;
    }
    let id: String = c.s[start..c.i].iter().collect();
    // opener, closer, shape
    const FORMS: [(&str, &str, &str); 7] = [
        ("([", "])", "terminal"),
        ("((", "))", "circle"),
        ("[[", "]]", "process"),
        ("{{", "}}", "process"),
        ("[", "]", "process"),
        ("{", "}", "decision"),
        ("(", ")", "process"),
    ];
    for (open, close, shape) in FORMS {
        if c.starts(open) {
            c.i += open.len();
            let text = if c.starts("\"") {
                c.i += 1;
                let t = c.until("\"")?;
                c.until(close)?;
                t
            } else {
                c.until(close)?
            };
            return Some((id, Some((clean(&text), shape))));
        }
    }
    Some((id, None))
}

/// `-->`, `---`, `==>`, `-.->`, each with `|label|` after it, or `-- label -->`.
fn edge(c: &mut Cursor) -> Option<Option<String>> {
    c.ws();
    let start = c.i;
    while c.i < c.s.len() && matches!(c.s[c.i], '-' | '=' | '.' | '>') {
        c.i += 1;
    }
    let op: String = c.s[start..c.i].iter().collect();
    if op.is_empty() {
        return None;
    }
    if op.len() == 2 && !op.contains('>') {
        // `-- label -->`
        c.ws();
        let from = c.i;
        for arrow in ["-->", "---", "==>", "-.->"] {
            let mut probe = Cursor { s: c.s, i: from };
            if let Some(text) = probe.until(arrow) {
                c.i = probe.i;
                return Some(Some(clean(&text)).filter(|t| !t.is_empty()));
            }
        }
        return None;
    }
    if op.len() < 2 {
        return None;
    }
    c.ws();
    if c.starts("|") {
        c.i += 1;
        let t = c.until("|")?;
        return Some(Some(clean(&t)).filter(|t| !t.is_empty()));
    }
    Some(None)
}

/// Reads the Mermaid code the model wrote. `None` when there is no diagram in it (fewer than two
/// nodes). Too large a diagram is cut at its first 30 nodes and 60 links.
pub fn parse(text: &str) -> Option<Diagram> {
    let mut direction = "TD";
    let mut nodes: Vec<Node> = Vec::new();
    let mut edges: Vec<Edge> = Vec::new();
    let add = |id: &str, def: Option<(String, &'static str)>, nodes: &mut Vec<Node>| match nodes
        .iter_mut()
        .find(|n| n.id == id)
    {
        Some(n) => {
            if let Some((label, shape)) = def {
                if !label.is_empty() {
                    n.label = label;
                    n.shape = shape.into();
                }
            }
        }
        None => {
            if nodes.len() < MAX_NODES {
                let (label, shape) = def.unwrap_or_else(|| (id.to_owned(), "process"));
                nodes.push(Node {
                    id: id.to_owned(),
                    label: if label.is_empty() {
                        id.to_owned()
                    } else {
                        label
                    },
                    shape: shape.into(),
                });
            }
        }
    };
    for raw in text.lines().flat_map(|l| l.split(';')) {
        let line = raw.trim();
        let lower = line.to_lowercase();
        if line.is_empty() || line.starts_with("```") || line.starts_with("%%") {
            continue;
        }
        if lower.starts_with("flowchart") || lower.starts_with("graph") {
            if lower
                .split_whitespace()
                .nth(1)
                .is_some_and(|d| d == "lr" || d == "rl")
            {
                direction = "LR";
            }
            continue;
        }
        if [
            "subgraph",
            "end",
            "style",
            "classdef",
            "class ",
            "linkstyle",
            "click",
            "direction",
        ]
        .iter()
        .any(|k| lower == *k || lower.starts_with(k))
        {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        let mut c = Cursor { s: &chars, i: 0 };
        let Some((mut prev, def)) = node(&mut c) else {
            continue;
        };
        add(&prev, def, &mut nodes);
        loop {
            c.ws();
            if c.done() {
                break;
            }
            let Some(label) = edge(&mut c) else { break };
            c.ws();
            let Some((next, def)) = node(&mut c) else {
                break;
            };
            add(&next, def, &mut nodes);
            if edges.len() < MAX_EDGES {
                edges.push(Edge {
                    from: prev.clone(),
                    to: next.clone(),
                    label,
                });
            }
            prev = next;
        }
    }
    edges.retain(|e| {
        e.from != e.to && nodes.iter().any(|n| n.id == e.from) && nodes.iter().any(|n| n.id == e.to)
    });
    (nodes.len() >= 2).then(|| {
        let mut d = Diagram {
            direction: direction.into(),
            nodes,
            edges,
        };
        tidy(&mut d);
        d
    })
}

/// Makes what a small model drew read right: the shape of a node follows from what it does in the
/// flow, not from what the model called it. A decision has two ways out (and ends with a question
/// mark), a step has one and does not; only the start and the end are rounded terminals; a link
/// that leaves a step carries no label; a step nothing follows is an end.
fn tidy(d: &mut Diagram) {
    let outs = |d: &Diagram, id: &str| d.edges.iter().filter(|e| e.from == id).count();
    let ins = |d: &Diagram, id: &str| d.edges.iter().filter(|e| e.to == id).count();
    let counts: Vec<(usize, usize)> = d
        .nodes
        .iter()
        .map(|n| (ins(d, &n.id), outs(d, &n.id)))
        .collect();
    for (n, (inn, out)) in d.nodes.iter_mut().zip(counts) {
        let was = n.shape.clone();
        n.shape = if out >= 2 {
            "decision"
        } else if was == "decision" {
            "process"
        } else if was == "terminal" && inn > 0 && out > 0 {
            // A rounded start or end in the middle of the flow is a step.
            "process"
        } else if out == 0 && inn > 0 {
            "terminal"
        } else {
            was.as_str()
        }
        .into();
        let label = n.label.trim_end_matches(['?', '？', ' ']).to_owned();
        n.label = match n.shape.as_str() {
            "decision" if !label.is_empty() => format!("{label}?"),
            _ => label,
        };
    }
    let decisions: Vec<String> = d
        .nodes
        .iter()
        .filter(|n| n.shape == "decision")
        .map(|n| n.id.clone())
        .collect();
    for e in &mut d.edges {
        if !decisions.contains(&e.from) {
            e.label = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_flowchart_with_decisions_and_labels() {
        let d = parse(
            "```mermaid\nflowchart TD\nA([Order placed]) --> B{Payment ok?}\nB -->|yes| C[Ship order]\nB -- no --> D[Cancel order]\nC --> E([Done])\nD --> E\n```",
        )
        .unwrap();
        assert_eq!(d.direction, "TD");
        assert_eq!(d.nodes.len(), 5);
        assert_eq!(d.nodes[0].shape, "terminal");
        assert_eq!(d.nodes[1].shape, "decision");
        assert_eq!(d.nodes[1].label, "Payment ok?");
        assert_eq!(d.edges.len(), 5);
        assert_eq!(d.edges[1].label.as_deref(), Some("yes"));
        assert_eq!(d.edges[2].label.as_deref(), Some("no"));
    }

    #[test]
    fn follows_chains_and_left_to_right() {
        let d = parse("graph LR\nA[Plan] --> B[Build] --> C[Ship]").unwrap();
        assert_eq!(d.direction, "LR");
        assert_eq!(d.edges.len(), 2);
        assert_eq!(
            (d.edges[1].from.as_str(), d.edges[1].to.as_str()),
            ("B", "C")
        );
    }

    #[test]
    fn nodes_named_only_in_a_link_get_their_id_as_label() {
        let d = parse("A[Start] --> B").unwrap();
        assert_eq!(d.nodes[1].label, "B");
    }

    #[test]
    fn tidy_fixes_shapes_by_what_a_node_does() {
        // A "decision" with one way out is a step; a start in the middle is a step; a step
        // nothing follows is an end; a link leaving a step has no label.
        let d = parse(
            "flowchart TD\nA([Start]) --> B{Ticket anlegen?}\nB -->|yes| C[Beheben]\nC --> D([Daten eingeben])\nD --> E{Test ok}\nE -->|ja| F[Fertig]\nE -->|nein| C",
        )
        .unwrap();
        let shape = |id: &str| d.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(shape("A").shape, "terminal");
        assert_eq!(shape("B").shape, "process");
        assert_eq!(shape("B").label, "Ticket anlegen");
        assert_eq!(shape("D").shape, "process");
        assert_eq!(shape("E").shape, "decision");
        assert_eq!(shape("E").label, "Test ok?");
        assert_eq!(shape("F").shape, "terminal");
        let b_to_c = d.edges.iter().find(|e| e.from == "B").unwrap();
        assert_eq!(b_to_c.label, None);
        let e_to_f = d
            .edges
            .iter()
            .find(|e| e.from == "E" && e.to == "F")
            .unwrap();
        assert_eq!(e_to_f.label.as_deref(), Some("ja"));
    }

    #[test]
    fn prose_or_a_single_node_is_no_diagram() {
        assert!(parse("Here is your diagram, I hope it helps.").is_none());
        assert!(parse("flowchart TD\nA[Only one]").is_none());
    }

    #[test]
    fn too_large_a_diagram_is_cut() {
        let text: String = (0..60).map(|i| format!("N{i} --> N{}\n", i + 1)).collect();
        let d = parse(&text).unwrap();
        assert!(d.nodes.len() <= 30 && d.edges.len() <= 60);
    }

    #[test]
    fn labels_lose_tags_and_quotes() {
        let d = parse("A[\"Check<br/>the order\"] --> B[End]").unwrap();
        assert_eq!(d.nodes[0].label, "Check the order");
    }
}
