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
    /// `process`, `decision`, `terminal` (start and end), `circle`, or `aws:<icon>:<colour>` for an AWS
    /// service (the icon name of draw.io's AWS library and its category colour).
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
When the DESCRIPTION is about AWS or names AWS services, make every service its own node and write its name as AWS does (Lambda, S3, API Gateway, DynamoDB, RDS, SQS, CloudFront ...): the editor draws it with its AWS icon. A node is never an action (\"save orders\", \"process the queue\"): write what a service does as the label of the link to it. \
Show only the steps the DESCRIPTION names or clearly implies. No explanation, no code fence.\n\n\
Example for \"customer orders, we check the payment, ship if paid, otherwise cancel\":\n\
flowchart TD\n\
A([Order placed]) --> B{{Payment ok?}}\n\
B -->|yes| C[Ship order]\n\
B -->|no| D[Cancel order]\n\
C --> E([Done])\n\
D --> E\n\n\
Example for \"users call an API Gateway that runs a Lambda which reads DynamoDB and stores files in S3\":\n\
flowchart LR\n\
A([Users]) --> B[API Gateway]\n\
B --> C[Lambda]\n\
C --> D[DynamoDB]\n\
C --> E[S3]\n\n\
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
        icons(&mut d);
        tidy(&mut d);
        architecture(&mut d);
        d
    })
}

/// AWS services by the words a label names them with (whole words, lower case), the draw.io icon of
/// the service (`mxgraph.aws4.<icon>`) and the colour of its category. More specific names come first.
const AWS: &[(&[&str], &str, &str)] = &[
    (&["s3 glacier", "glacier"], "glacier", "7AA116"),
    (&["api gateway"], "api_gateway", "E7157B"),
    (
        &["step functions", "step function"],
        "step_functions",
        "E7157B",
    ),
    (
        &["eventbridge", "event bridge", "cloudwatch events"],
        "eventbridge",
        "E7157B",
    ),
    (&["appsync"], "appsync", "E7157B"),
    (&["sqs", "simple queue service"], "sqs", "E7157B"),
    (&["sns", "simple notification service"], "sns", "E7157B"),
    (&["amazon mq"], "mq", "E7157B"),
    (&["cloudwatch"], "cloudwatch_2", "E7157B"),
    (&["cloudformation"], "cloudformation", "E7157B"),
    (&["cloudtrail"], "cloudtrail", "E7157B"),
    (&["systems manager", "ssm"], "systems_manager", "E7157B"),
    (&["lambda"], "lambda", "ED7100"),
    (&["ec2"], "ec2", "ED7100"),
    (&["fargate"], "fargate", "ED7100"),
    (&["ecs", "elastic container service"], "ecs", "ED7100"),
    (&["eks", "elastic kubernetes service"], "eks", "ED7100"),
    (&["ecr", "container registry"], "ecr", "ED7100"),
    (&["lightsail"], "lightsail", "ED7100"),
    (
        &["elastic beanstalk", "beanstalk"],
        "elastic_beanstalk",
        "ED7100",
    ),
    (
        &[
            "load balancer",
            "elb",
            "alb",
            "nlb",
            "elastic load balancing",
        ],
        "elastic_load_balancing",
        "8C4FFF",
    ),
    (&["cloudfront", "cdn"], "cloudfront", "8C4FFF"),
    (&["route 53", "route53"], "route_53", "8C4FFF"),
    (&["vpc", "virtual private cloud"], "vpc", "8C4FFF"),
    (&["transit gateway"], "transit_gateway", "8C4FFF"),
    (&["direct connect"], "direct_connect", "8C4FFF"),
    (&["site to site vpn", "vpn"], "site_to_site_vpn", "8C4FFF"),
    (
        &["privatelink", "private link"],
        "vpc_privatelink",
        "8C4FFF",
    ),
    (&["global accelerator"], "global_accelerator", "8C4FFF"),
    (&["athena"], "athena", "8C4FFF"),
    (&["kinesis"], "kinesis", "8C4FFF"),
    (&["glue"], "glue", "8C4FFF"),
    (
        &["opensearch", "elasticsearch"],
        "elasticsearch_service",
        "8C4FFF",
    ),
    (
        &["msk", "managed streaming for kafka"],
        "managed_streaming_for_kafka",
        "8C4FFF",
    ),
    (&["emr"], "emr", "8C4FFF"),
    (&["dynamodb", "dynamo db"], "dynamodb", "C925D1"),
    (&["aurora"], "aurora", "C925D1"),
    (&["rds"], "rds", "C925D1"),
    (&["elasticache"], "elasticache", "C925D1"),
    (&["redshift"], "redshift", "C925D1"),
    (
        &["documentdb"],
        "documentdb_with_mongodb_compatibility",
        "C925D1",
    ),
    (&["neptune"], "neptune", "C925D1"),
    (&["timestream"], "timestream", "C925D1"),
    (&["memorydb"], "memorydb_for_redis", "C925D1"),
    (
        &["database migration service", "dms"],
        "database_migration_service",
        "C925D1",
    ),
    (&["codepipeline"], "codepipeline", "C925D1"),
    (&["codebuild"], "codebuild", "C925D1"),
    (&["codecommit"], "codecommit", "C925D1"),
    (&["codedeploy"], "codedeploy", "C925D1"),
    (&["x ray", "xray"], "xray", "C925D1"),
    (&["s3", "simple storage service"], "s3", "7AA116"),
    (
        &["efs", "elastic file system"],
        "elastic_file_system",
        "7AA116",
    ),
    (
        &["ebs", "elastic block store"],
        "elastic_block_store",
        "7AA116",
    ),
    (&["storage gateway"], "storage_gateway", "7AA116"),
    (&["aws backup"], "backup", "7AA116"),
    (&["cognito"], "cognito", "DD344C"),
    (
        &["iam", "identity and access management"],
        "identity_and_access_management",
        "DD344C",
    ),
    (
        &["kms", "key management service"],
        "key_management_service",
        "DD344C",
    ),
    (&["secrets manager"], "secrets_manager", "DD344C"),
    (&["waf"], "waf", "DD344C"),
    (&["guardduty"], "guardduty", "DD344C"),
    (
        &["certificate manager", "acm"],
        "certificate_manager_3",
        "DD344C",
    ),
    (
        &["ses", "simple email service"],
        "simple_email_service",
        "DD344C",
    ),
    (&["amplify"], "amplify", "DD344C"),
    (&["bedrock"], "bedrock", "01A88D"),
    (&["sagemaker"], "sagemaker_2", "01A88D"),
    (&["comprehend"], "comprehend", "01A88D"),
    (&["polly"], "polly", "01A88D"),
    (&["transfer family"], "transfer_family", "01A88D"),
    (&["workspaces"], "workspaces", "01A88D"),
];

/// The AWS icon for a label, as `aws:<icon>:<colour>` for the editor: the label names a service as
/// whole words ("API Gateway", "S3 bucket", "Lambda function").
fn aws_shape(label: &str) -> Option<String> {
    let words: Vec<String> = label
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let has = |phrase: &str| {
        let p: Vec<&str> = phrase.split(' ').collect();
        words
            .windows(p.len())
            .any(|w| w.iter().zip(&p).all(|(a, b)| a == b))
    };
    AWS.iter()
        .find(|(keys, _, _)| keys.iter().any(|k| has(k)))
        .map(|(_, icon, colour)| format!("aws:{icon}:{colour}"))
}

/// A node that names an AWS service is drawn with that service's icon (a decision stays a decision).
fn icons(d: &mut Diagram) {
    for n in &mut d.nodes {
        if n.shape != "decision" {
            if let Some(shape) = aws_shape(&n.label) {
                n.shape = shape;
            }
        }
    }
}

/// Makes what a small model drew read right: the shape of a node follows from what it does in the
/// flow, not from what the model called it. A decision has two ways out (and ends with a question
/// mark), a step has one and does not; only the start and the end are rounded terminals; a link
/// that leaves a step carries no label; a step nothing follows is an end.
/// A diagram of cloud services is an architecture, not a flow: it reads left to right, whoever uses
/// it is drawn as people, and the "start" and "end" boxes of a flowchart go away.
fn architecture(d: &mut Diagram) {
    if !d.nodes.iter().any(|n| n.shape.starts_with("aws:")) {
        return;
    }
    d.direction = "LR".into();
    let incoming: Vec<String> = d.edges.iter().map(|e| e.to.clone()).collect();
    for n in &mut d.nodes {
        if n.shape != "decision" && !n.shape.starts_with("aws:") && !incoming.contains(&n.id) {
            let people = n.label.split(|c: char| !c.is_alphanumeric()).find(|w| {
                [
                    "user",
                    "users",
                    "client",
                    "clients",
                    "customer",
                    "customers",
                    "visitor",
                    "visitors",
                    "benutzer",
                    "nutzer",
                    "kunde",
                    "kunden",
                    "besucher",
                ]
                .contains(&w.to_lowercase().as_str())
            });
            if let Some(word) = people {
                // "Users open the page" is who, not what they do.
                n.label = word.to_owned();
                n.shape = "aws:users:232F3E".into();
            }
        }
    }
    let gone: Vec<String> = d
        .nodes
        .iter()
        .filter(|n| {
            [
                "start",
                "end",
                "ende",
                "stop",
                "fertig",
                "done",
                "finished",
                "erledigt",
                "beendet",
                "abgeschlossen",
            ]
            .contains(&n.label.to_lowercase().as_str())
        })
        .map(|n| n.id.clone())
        .collect();
    d.nodes.retain(|n| !gone.contains(&n.id));
    d.edges
        .retain(|e| !gone.contains(&e.from) && !gone.contains(&e.to));
    actions_become_link_labels(d);
    // An answer is not drawn as a way back: between two parts one link says they talk.
    let mut seen: Vec<(String, String)> = Vec::new();
    d.edges.retain(|e| {
        let back = seen.contains(&(e.to.clone(), e.from.clone()));
        seen.push((e.from.clone(), e.to.clone()));
        !back
    });
}

/// Small models also draw what a service does as a box of its own ("save orders" after the
/// database). Such a box goes; its words stay as the label of the link.
fn actions_become_link_labels(d: &mut Diagram) {
    const VERBS: [&str; 22] = [
        "speichern",
        "speichert",
        "verarbeiten",
        "verarbeitet",
        "senden",
        "sendet",
        "schicken",
        "schickt",
        "lesen",
        "liest",
        "schreiben",
        "schreibt",
        "store",
        "stores",
        "save",
        "saves",
        "process",
        "processes",
        "send",
        "sends",
        "read",
        "write",
    ];
    let actions: Vec<(String, String)> = d
        .nodes
        .iter()
        .filter(|n| n.shape != "decision" && !n.shape.starts_with("aws:"))
        .filter(|n| {
            let label = n.label.to_lowercase();
            label
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| VERBS.contains(&w))
        })
        .map(|n| (n.id.clone(), n.label.clone()))
        .collect();
    for (id, label) in actions {
        let before: Vec<String> = d
            .edges
            .iter()
            .filter(|e| e.to == id)
            .map(|e| e.from.clone())
            .collect();
        // Only where nothing is lost: services lead there, over links without words of their own.
        let service = |from: &str| {
            d.nodes
                .iter()
                .any(|n| n.id == from && n.shape.starts_with("aws:"))
        };
        let plain = d
            .edges
            .iter()
            .filter(|e| e.to == id)
            .all(|e| e.label.is_none());
        if before.is_empty() || !plain || !before.iter().all(|from| service(from)) {
            continue;
        }
        let after: Vec<String> = d
            .edges
            .iter()
            .filter(|e| e.from == id)
            .map(|e| e.to.clone())
            .collect();
        d.edges.retain(|e| e.from != id && e.to != id);
        d.nodes.retain(|n| n.id != id);
        if after.is_empty() {
            // The action of the last service: said on the way into it.
            for e in &mut d.edges {
                if before.contains(&e.to) && e.label.is_none() {
                    e.label = Some(label.clone());
                }
            }
        } else {
            for from in &before {
                for to in &after {
                    d.edges.push(Edge {
                        from: from.clone(),
                        to: to.clone(),
                        label: Some(label.clone()),
                    });
                }
            }
        }
    }
}

fn tidy(d: &mut Diagram) {
    let outs = |d: &Diagram, id: &str| d.edges.iter().filter(|e| e.from == id).count();
    let ins = |d: &Diagram, id: &str| d.edges.iter().filter(|e| e.to == id).count();
    let counts: Vec<(usize, usize)> = d
        .nodes
        .iter()
        .map(|n| (ins(d, &n.id), outs(d, &n.id)))
        .collect();
    for (n, (inn, out)) in d.nodes.iter_mut().zip(counts) {
        // An AWS service keeps its icon, however many ways lead out of it.
        if n.shape.starts_with("aws:") {
            continue;
        }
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
    fn aws_services_get_their_icon() {
        let d = parse(
            "flowchart LR\nA([Users]) --> B[API Gateway]\nB --> C[Lambda function]\nC --> D[DynamoDB]\nC --> E[S3 bucket]\nC --> F{File in S3?}\nF -->|yes| G[Send via SES]\nF -->|no| H[Process data]",
        )
        .unwrap();
        let shape = |id: &str| d.nodes.iter().find(|n| n.id == id).unwrap().shape.clone();
        assert_eq!(shape("A"), "aws:users:232F3E");
        assert_eq!(shape("B"), "aws:api_gateway:E7157B");
        assert_eq!(shape("C"), "aws:lambda:ED7100");
        assert_eq!(shape("D"), "aws:dynamodb:C925D1");
        assert_eq!(shape("E"), "aws:s3:7AA116");
        assert_eq!(shape("F"), "decision");
        assert_eq!(shape("G"), "aws:simple_email_service:DD344C");
        assert_eq!(shape("H"), "terminal");
    }

    #[test]
    fn an_architecture_reads_across_and_needs_no_start_or_end() {
        let d =
            parse("flowchart TD\nA([Benutzer]) --> B[CloudFront]\nB --> C[S3]\nC --> D([Ende])")
                .unwrap();
        assert_eq!(d.direction, "LR");
        assert_eq!(d.nodes.len(), 3);
        assert_eq!(d.edges.len(), 2);
        assert_eq!(d.nodes[0].shape, "aws:users:232F3E");

        let d = parse(
            "flowchart LR\nA([Benutzer rufen Seite]) --> B[Lambda]\nB --> C[DynamoDB]\nC --> B\nC --> D([Done])",
        )
        .unwrap();
        assert_eq!(d.nodes[0].label, "Benutzer");
        assert_eq!(d.nodes.len(), 3);
        assert_eq!(d.edges.len(), 2);
    }

    #[test]
    fn an_action_box_becomes_the_label_of_a_link() {
        let d = parse(
            "flowchart LR\nA[Lambda] --> B[DynamoDB]\nB --> C[Bestellungen speichern]\nA --> D[SQS]\nD --> E[Warteschlange verarbeiten]\nE --> F[SES]",
        )
        .unwrap();
        let ids: Vec<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["A", "B", "D", "F"]);
        let label = |from: &str, to: &str| {
            d.edges
                .iter()
                .find(|e| e.from == from && e.to == to)
                .and_then(|e| e.label.clone())
        };
        assert_eq!(label("A", "B").as_deref(), Some("Bestellungen speichern"));
        assert_eq!(
            label("D", "F").as_deref(),
            Some("Warteschlange verarbeiten")
        );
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
