//! A rule from a sentence: the model writes the rule as small JSON with names (a stage, a person, a
//! field by its name), this module checks it against what the builder knows, and the editor turns
//! the names into ids and shows the draft for the person to review. Nothing is saved here.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use utoipa::ToSchema;

use super::ai::{fenced, BASE_RULES};

/// What the builder knows, as names: the model never sees an id.
#[derive(Deserialize, ToSchema, Default)]
pub struct Known {
    pub stages: Vec<String>,
    /// Field names, each with the values it can take (a select's options), if it has some.
    pub fields: Vec<KnownField>,
    pub people: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct KnownField {
    pub name: String,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct DraftStep {
    pub action_type: String,
    /// The step as the model wrote it, with names where the builder keeps ids.
    #[schema(value_type = Object)]
    pub config: Value,
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct DraftRule {
    pub name: String,
    pub trigger_type: String,
    #[schema(value_type = Object)]
    pub trigger_config: Value,
    pub steps: Vec<DraftStep>,
}

const MAX_STEPS: usize = 8;

fn list(items: &[String]) -> String {
    if items.is_empty() {
        "(none)".into()
    } else {
        items
            .iter()
            .take(40)
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub fn prompt(description: &str, known: &Known, language: Option<&str>) -> (String, String) {
    let lang = language.unwrap_or("the language of the DESCRIPTION");
    let fields = known
        .fields
        .iter()
        .take(40)
        .map(|f| {
            if f.options.is_empty() {
                format!("\"{}\"", f.name)
            } else {
                format!(
                    "\"{}\" (values: {})",
                    f.name,
                    f.options
                        .iter()
                        .take(12)
                        .map(|o| format!("\"{o}\""))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        })
        .collect::<Vec<_>>()
        .join("; ");
    let system = REFERENCE
        .replace("{BASE}", BASE_RULES)
        .replace("{MAX}", &MAX_STEPS.to_string())
        .replace("{stages}", &list(&known.stages))
        .replace("{people}", &list(&known.people))
        .replace(
            "{fields}",
            &if fields.is_empty() {
                "(none)".into()
            } else {
                fields
            },
        )
        .replace("{lang}", lang);
    (system, fenced("DESCRIPTION", description))
}

/// Everything the model may use and where: the one reference it gets with every sentence. The names
/// of the project (statuses, fields, people) are put in where `{...}` stands.
const REFERENCE: &str = r#"{BASE}

TASK: turn the DESCRIPTION into one automation rule for an issue tracker. Answer with ONE JSON object and nothing else (no code fence, no explanation):
{"name": "short rule name", "plan": ["one short item per thing the DESCRIPTION asks for"], "when": {...}, "then": [ {...}, {...} ]}

== "when": exactly ONE trigger, the moment the rule starts ==
{"type":"card_created"}                         an issue is created
{"type":"comment_created"}                      a comment is added to an issue ("comment added", "commented")
{"type":"stage_changed","to":"<status>"}        an issue moves to a status ("from":"<status>" is optional)
{"type":"field_updated","field":"<field>","to":"<value>"}   a field changes ("to" and "from" are optional)
{"type":"assignee_added","user":"<person>"}     someone is assigned ("user" is optional); {"type":"assignee_removed"} the same for removing
{"type":"date_arrives","field":"<date field>","offset_minutes":-1440}   a date is reached; negative = before, 0 = on the day
{"type":"scheduled","every":"hour|day|week|month","at":"08:00","weekday":0,"day":1,"stage":"<status>"}   on a timetable (UTC); weekday 0 = Monday (week), day 1-28 (month); "stage" runs it once for every issue in that status
{"type":"manual"}                               a person starts it from the issue menu

== "then": 1 to {MAX} steps, run in order. Each step is exactly one of ==
CHECKS
{"type":"condition","field":"<field>","operator":"equals|not_equals|contains|not_contains|is_empty|is_not_empty|greater|less","value":"..."}
    Goes on only when true, otherwise the rule stops. Use "stage" as the field to test the status. Put it BEFORE the steps it guards.
{"type":"else_branch"}
    Only after a condition: the steps after it run when that condition was NOT met; when it was met the rule ends here. At most one.
CHANGES TO THE ISSUE
{"type":"set_stage","stage":"<status>"}                       move the issue to a status ("move", "set the status", "push to")
{"type":"set_field","field":"<field>","value":"..."}         set a field
{"type":"change_assignee","add":"<person>"}                   assign ("remove":"<person>" takes someone off)
{"type":"link_issues","link_type":"blocks|duplicates|relates","issue_key":"WORK-12"}
CREATE
{"type":"create_comment","content":"..."}                     write a comment on the issue
{"type":"create_sub_card","title":"..."}                      create a sub-task
{"type":"clone_card"}                                         copy the issue
TELL SOMEONE / CALL A SYSTEM
{"type":"send_email","to":"<person>","subject":"...","body":"..."}
{"type":"send_webhook","url":"https://...","method":"POST","text":"...","with_issue":true,"headers":[{"name":"Authorization","value":"..."}],"wait":true}
    Calls a web address. "with_issue":true sends the whole issue as JSON, "text" is sent next to it (it may be left out). "method" is POST unless GET, PUT, PATCH or DELETE is asked for. "headers" and "wait" only when asked. Use the address of the DESCRIPTION; when it names none, use "" (empty).
{"type":"log_action","message":"..."}                         write a line into the log of the run

== Placeholders for texts you write (comment, mail, webhook text, log) ==
{{issue.key}} {{issue.summary}} {{issue.status.name}} {{issue.priority.name}} {{issue.assignee.displayName}} {{issue.url}} {{trigger.comment.text}} {{trigger.actor.name}}
Use one only where it helps; write plain sentences otherwise.

== Rules ==
1. First write "plan": one short item for EVERY thing the DESCRIPTION asks for, in its order. Each "and then", "after that", "also", "danach", "dann noch" starts another item. Then "then" has exactly one step for every item of the plan. Do not skip an item and do not add things it did not ask for.
2. "if ... / only when ... / nur wenn ..." about the issue is a condition step, placed before the steps it guards. "otherwise / sonst" is an else_branch after that condition.
3. When the DESCRIPTION leaves the wording of a text to you ("think of something good", "a friendly note"), write a short, fitting text yourself. Never leave a text empty.
4. Write your own texts in the language of the DESCRIPTION. Names, keys and types stay as above.
5. The examples only show the format. Never copy their names or texts; write the rule for the DESCRIPTION.

== Examples ==
DESCRIPTION: when an issue moves to Done, say thanks in a comment and tell Anna
{"name":"Thank on done","plan":["say thanks in a comment","tell Anna by mail"],"when":{"type":"stage_changed","to":"Done"},"then":[{"type":"create_comment","content":"Thanks, this is done."},{"type":"send_email","to":"Anna","subject":"{{issue.key}} is done","body":"{{issue.summary}} was finished."}]}

DESCRIPTION: when a comment is added, send a webhook with the issue and the text test, then comment that it was sent for processing and move the issue to In Progress
{"name":"Comment to webhook","plan":["send the issue and the text test to a webhook","comment that it was sent for processing","move the issue to In Progress"],"when":{"type":"comment_created"},"then":[{"type":"send_webhook","url":"","method":"POST","text":"test","with_issue":true},{"type":"create_comment","content":"Sent for processing."},{"type":"set_stage","stage":"In Progress"}]}

DESCRIPTION: when an issue is created: if the priority is High assign Anna and comment "urgent", otherwise comment "added to the backlog"
{"name":"Triage by priority","plan":["if the priority is High: assign Anna and comment urgent","otherwise: comment that it was added to the backlog"],"when":{"type":"card_created"},"then":[{"type":"condition","field":"Priority","operator":"equals","value":"High"},{"type":"change_assignee","add":"Anna"},{"type":"create_comment","content":"urgent"},{"type":"else_branch"},{"type":"create_comment","content":"Added to the backlog."}]}

DESCRIPTION: every Monday at 9 remind everyone with issues in In Progress to add an update
{"name":"Weekly nudge","plan":["every Monday at 9 comment on every issue in In Progress"],"when":{"type":"scheduled","every":"week","weekday":0,"at":"09:00","stage":"In Progress"},"then":[{"type":"create_comment","content":"Please add a short update on this issue."}]}

== THIS PROJECT: use ONLY these names, spelled exactly like this ==
Statuses: {stages}
People: {people}
Fields: {fields}
If the DESCRIPTION names a status, person or field that is not in these lists, pick the closest one, or leave that step out.
Texts you write are in {lang}. Now write the rule for the DESCRIPTION below."#;

/// A small model sometimes breaks an umlaut into a replacement character ("pr\u{FFFD}fen"). Such a
/// word is mended from the words of the sentence (same length, the other letters equal); a lone
/// character that cannot be matched is dropped, so no broken sign reaches the rule.
pub fn mend_umlauts(answer: &str, description: &str) -> String {
    if !answer.contains('\u{FFFD}') {
        return answer.to_owned();
    }
    let words: Vec<Vec<char>> = description
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.chars().collect())
        .collect();
    let mut out = String::new();
    let mut word: Vec<char> = Vec::new();
    let flush = |word: &mut Vec<char>, out: &mut String| {
        if word.contains(&'\u{FFFD}') {
            let hit = words.iter().find(|w| {
                w.len() == word.len()
                    && w.iter()
                        .zip(word.iter())
                        .all(|(a, b)| *b == '\u{FFFD}' || a.to_lowercase().eq(b.to_lowercase()))
            });
            match hit {
                Some(w) => out.extend(w.iter()),
                None => out.extend(word.iter().filter(|c| **c != '\u{FFFD}')),
            }
        } else {
            out.extend(word.iter());
        }
        word.clear();
    };
    for c in answer.chars() {
        if c.is_alphanumeric() || c == '\u{FFFD}' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// What the sentence asks for that the draft does not do: a small model drops the end of a long
/// sentence or copies an example. The names are the cues the sentence gives for sure (a webhook, a
/// mail, a status or person of the project), so what is left out can be told back to the model.
pub fn left_out(description: &str, known: &Known, draft: &DraftRule) -> Vec<String> {
    let d = description.to_lowercase();
    let all = serde_json::to_string(draft)
        .unwrap_or_default()
        .to_lowercase();
    let has = |t: &str| draft.steps.iter().any(|s| s.action_type == t);
    let on_people = draft.trigger_type.starts_with("assignee");
    let mut out = Vec::new();
    let mut want = |cond: bool, what: &str| {
        if cond {
            out.push(what.to_owned());
        }
    };
    want(
        d.contains("webhook") && !has("send_webhook"),
        "a send_webhook step",
    );
    want(
        d.contains("mail") && !has("send_email"),
        "a send_email step",
    );
    want(
        (d.contains("assign") || d.contains("zuweis")) && !on_people && !has("change_assignee"),
        "a change_assignee step",
    );
    want(
        (d.contains("clone") || d.contains("klon")) && !has("clone_card"),
        "a clone_card step",
    );
    want(
        ["otherwise", "sonst", " else "]
            .iter()
            .any(|w| d.contains(w))
            && !has("else_branch"),
        "an else_branch step",
    );
    // A small model likes to hand back an example. Its texts are not the sentence's.
    for copied in [
        "thanks, this is done.",
        "sent for processing.",
        "added to the backlog.",
        "please add a short update on this issue.",
    ] {
        if all.contains(copied) && !d.contains(copied.trim_end_matches('.')) {
            out.push(format!(
                "the text \"{copied}\" is copied from an example: write texts for the DESCRIPTION"
            ));
        }
    }
    for st in known.stages.iter().filter(|s| s.chars().count() >= 3) {
        if d.contains(&st.to_lowercase()) && !all.contains(&st.to_lowercase()) {
            out.push(format!("the status \"{st}\""));
        }
    }
    for who in known.people.iter() {
        let first = who.split_whitespace().next().unwrap_or(who).to_lowercase();
        if first.chars().count() >= 3 && d.contains(&first) && !all.contains(&first) {
            out.push(format!("the person \"{who}\""));
        }
    }
    out
}

fn text(v: &Value, max: usize) -> Option<String> {
    let s = match v {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return None,
    };
    (!s.is_empty()).then(|| s.chars().take(max).collect())
}

/// The first JSON object in the answer, however much prose or fencing is around it.
fn object_in(answer: &str) -> Option<Value> {
    let start = answer.find('{')?;
    let mut depth = 0usize;
    let (mut in_str, mut esc) = (false, false);
    for (i, c) in answer[start..].char_indices() {
        if in_str {
            match (esc, c) {
                (true, _) => esc = false,
                (_, '\\') => esc = true,
                (_, '"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return serde_json::from_str(&answer[start..start + i + 1]).ok();
                }
            }
            _ => {}
        }
    }
    None
}

/// Keeps only keys a type knows, as short texts: whatever else the model added is dropped.
fn pick(v: &Value, keys: &[&str]) -> Value {
    let mut out = Map::new();
    for k in keys {
        if let Some(t) = text(&v[*k], 2000) {
            out.insert((*k).into(), json!(t));
        }
    }
    Value::Object(out)
}

/// Reads the model's answer into a draft. `None` when there is no usable trigger or no step.
pub fn parse(answer: &str) -> Option<DraftRule> {
    let root = object_in(answer)?;
    let when = root.get("when")?;
    let kind = when["type"].as_str()?;
    let trigger_config = match kind {
        "card_created" | "comment_created" | "assignee_removed" | "manual" => json!({}),
        "stage_changed" => pick(when, &["from", "to"]),
        "field_updated" => pick(when, &["field", "from", "to"]),
        "assignee_added" => pick(when, &["user"]),
        "scheduled" => {
            let mut c = pick(when, &["every", "at", "stage"]);
            for k in ["weekday", "day"] {
                if let Some(n) = when[k].as_u64() {
                    c[k] = json!(n);
                }
            }
            c
        }
        "date_arrives" => {
            let mut c = pick(when, &["field"]);
            if let Some(n) = when["offset_minutes"].as_i64() {
                c["offset_minutes"] = json!(n.clamp(-525_600, 525_600));
            }
            c
        }
        _ => return None,
    };
    let mut steps = Vec::new();
    for raw in root.get("then")?.as_array()?.iter().take(MAX_STEPS) {
        let Some(t) = raw["type"].as_str() else {
            continue;
        };
        let config = match t {
            "condition" => {
                let c = pick(raw, &["field", "operator", "value"]);
                let op = c["operator"].as_str().unwrap_or_default();
                let known = [
                    "equals",
                    "not_equals",
                    "contains",
                    "not_contains",
                    "is_empty",
                    "is_not_empty",
                    "greater",
                    "less",
                ];
                if c["field"].is_null() || !known.contains(&op) {
                    continue;
                }
                c
            }
            "set_stage" => pick(raw, &["stage"]),
            "set_field" => pick(raw, &["field", "value"]),
            "change_assignee" => pick(raw, &["add", "remove"]),
            "create_comment" => pick(raw, &["content"]),
            "create_sub_card" => pick(raw, &["title"]),
            "send_email" => pick(raw, &["to", "subject", "body"]),
            "send_webhook" => {
                let mut c = Map::new();
                c.insert(
                    "url".into(),
                    json!(text(&raw["url"], 2000).unwrap_or_default()),
                );
                let method = text(&raw["method"], 10)
                    .map(|m| m.to_ascii_uppercase())
                    .filter(|m| ["GET", "POST", "PUT", "PATCH", "DELETE"].contains(&m.as_str()));
                if let Some(m) = method {
                    c.insert("method".into(), json!(m));
                }
                // The issue goes with it unless the model says it should not.
                c.insert(
                    "with_issue".into(),
                    json!(raw["with_issue"] != json!(false)),
                );
                if let Some(t) = text(&raw["text"], 500) {
                    c.insert("text".into(), json!(t));
                }
                if raw["wait"] == json!(false) {
                    c.insert("wait".into(), json!(false));
                }
                let headers: Vec<Value> = raw["headers"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .take(10)
                            .filter_map(|h| {
                                let name = text(&h["name"], 100)?;
                                Some(json!({"name": name, "value": text(&h["value"], 2000).unwrap_or_default()}))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !headers.is_empty() {
                    c.insert("headers".into(), Value::Array(headers));
                }
                Value::Object(c)
            }
            "log_action" => pick(raw, &["message"]),
            "link_issues" => pick(raw, &["link_type", "issue_key"]),
            "else_branch" | "clone_card" => json!({}),
            _ => continue,
        };
        let bare = matches!(t, "else_branch" | "clone_card");
        if !bare && config.as_object().is_none_or(|o| o.is_empty()) {
            continue;
        }
        steps.push(DraftStep {
            action_type: t.into(),
            config,
        });
    }
    if steps.is_empty() {
        return None;
    }
    Some(DraftRule {
        name: text(&root["name"], 100).unwrap_or_else(|| "New rule".into()),
        trigger_type: kind.into(),
        trigger_config,
        steps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_webhook_carries_the_issue_and_a_text() {
        let d = parse(
            "{\"name\":\"Hook\",\"when\":{\"type\":\"comment_created\"},\"then\":[{\"type\":\"send_webhook\",\"url\":\"\",\"text\":\"test\"}]}",
        )
        .unwrap();
        assert_eq!(d.steps[0].action_type, "send_webhook");
        assert_eq!(d.steps[0].config["with_issue"], true);
        assert_eq!(d.steps[0].config["text"], "test");
        assert_eq!(d.steps[0].config["url"], "");
    }

    #[test]
    fn reads_several_steps_with_a_condition_and_an_otherwise() {
        let d = parse(
            r#"{"name":"x","when":{"type":"comment_created"},"then":[
            {"type":"send_webhook","url":"https://example.com/h","method":"put","text":"test","headers":[{"name":"X-Token","value":"abc"}],"wait":false},
            {"type":"create_comment","content":"Sent for processing."},
            {"type":"condition","field":"Priority","operator":"equals","value":"High"},
            {"type":"set_stage","stage":"In Progress"},
            {"type":"else_branch"},
            {"type":"log_action","message":"normal"}]}"#,
        )
        .unwrap();
        let kinds: Vec<&str> = d.steps.iter().map(|s| s.action_type.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "send_webhook",
                "create_comment",
                "condition",
                "set_stage",
                "else_branch",
                "log_action"
            ]
        );
        let hook = &d.steps[0].config;
        assert_eq!(hook["method"], "PUT");
        assert_eq!(hook["wait"], false);
        assert_eq!(hook["headers"][0]["name"], "X-Token");
    }

    /// `cargo test prints_the_prompt -- --ignored --nocapture`: the prompt as the model gets it, to
    /// try a model by hand. The names are those of the demo project.
    #[test]
    #[ignore]
    fn prints_the_prompt() {
        let known = Known {
            stages: vec!["To do".into(), "In Progress".into(), "Done".into()],
            fields: vec![KnownField {
                name: "Priority".into(),
                options: vec!["High".into(), "Medium".into(), "Low".into()],
            }],
            people: vec!["Anna Meyer".into(), "Tom Weber".into()],
        };
        let d = std::env::var("DESCRIPTION")
            .unwrap_or_else(|_| "when an issue is created, comment hello".into());
        let (system, msg) = prompt(&d, &known, Some("German"));
        println!("<<<SYSTEM\n{system}\n>>>\n<<<USER\n{msg}\n>>>");
    }

    #[test]
    fn a_draft_that_forgot_the_end_of_the_sentence_is_told_so() {
        let known = Known {
            stages: vec!["To do".into(), "In Progress".into()],
            fields: vec![],
            people: vec!["Anna Meyer".into()],
        };
        let draft = parse(
            r#"{"when":{"type":"comment_created"},"then":[{"type":"send_webhook","url":"","text":"test"}]}"#,
        )
        .unwrap();
        let said = "when a comment is added send a webhook, mail Anna and move it to in progress";
        assert_eq!(
            left_out(said, &known, &draft),
            [
                "a send_email step".to_string(),
                "the status \"In Progress\"".to_string(),
                "the person \"Anna Meyer\"".to_string(),
            ]
        );
        assert!(left_out("send a webhook", &known, &draft).is_empty());
    }

    #[test]
    fn broken_umlauts_are_mended_from_the_sentence() {
        let said = "kommentieren \"Bitte prüfen\" und Größe";
        assert_eq!(
            mend_umlauts(
                "{\"content\":\"Bitte pr\u{FFFD}fen\",\"x\":\"Gr\u{FFFD}\u{FFFD}e\"}",
                said
            ),
            "{\"content\":\"Bitte prüfen\",\"x\":\"Größe\"}"
        );
        assert_eq!(mend_umlauts("na\u{FFFD}me ü", said), "name ü");
    }

    #[test]
    fn the_reference_names_every_trigger_and_action() {
        let (system, _) = prompt("x", &Known::default(), None);
        for t in [
            "card_created",
            "comment_created",
            "stage_changed",
            "field_updated",
            "assignee_added",
            "assignee_removed",
            "date_arrives",
            "scheduled",
            "manual",
            "condition",
            "else_branch",
            "set_stage",
            "set_field",
            "change_assignee",
            "link_issues",
            "create_comment",
            "create_sub_card",
            "clone_card",
            "send_email",
            "send_webhook",
            "log_action",
        ] {
            assert!(
                system.contains(&format!("\"{t}\"")),
                "{t} missing from the reference"
            );
        }
        assert!(system.contains("Statuses: (none)"));
    }

    #[test]
    fn reads_a_rule_from_a_fenced_answer() {
        let d = parse(
            "Here you go:\n```json\n{\"name\":\"Thank\",\"when\":{\"type\":\"stage_changed\",\"to\":\"Done\"},\"then\":[{\"type\":\"create_comment\",\"content\":\"Thanks {{issue.key}}\"},{\"type\":\"bogus\"},{\"type\":\"condition\",\"field\":\"Priority\",\"operator\":\"equals\",\"value\":\"High\"}]}\n```",
        )
        .unwrap();
        assert_eq!(d.trigger_type, "stage_changed");
        assert_eq!(d.trigger_config["to"], "Done");
        assert_eq!(d.steps.len(), 2);
        assert_eq!(d.steps[1].config["operator"], "equals");
    }

    #[test]
    fn drops_unknown_things_and_needs_a_step() {
        assert!(parse("no json here").is_none());
        assert!(parse(
            "{\"when\":{\"type\":\"nope\"},\"then\":[{\"type\":\"log_action\",\"message\":\"x\"}]}"
        )
        .is_none());
        assert!(parse(
            "{\"when\":{\"type\":\"card_created\"},\"then\":[{\"type\":\"drop_database\"}]}"
        )
        .is_none());
        let d = parse("{\"when\":{\"type\":\"card_created\",\"evil\":1},\"then\":[{\"type\":\"log_action\",\"message\":\"x\",\"url\":\"y\"}]}").unwrap();
        assert_eq!(d.steps[0].config, json!({"message": "x"}));
    }

    #[test]
    fn quotes_in_text_do_not_end_the_object_early() {
        let d = parse("{\"when\":{\"type\":\"card_created\"},\"then\":[{\"type\":\"create_comment\",\"content\":\"say \\\"hi}\\\"\"}]} trailing").unwrap();
        assert_eq!(d.steps[0].config["content"], "say \"hi}\"");
    }
}
