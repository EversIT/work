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
    let system = format!(
        "{BASE_RULES}\n\nTask: turn the DESCRIPTION into an automation rule for an issue tracker. \
Answer with one JSON object only, no code fence, no explanation:\n\
{{\"name\": \"short rule name\", \"when\": {{...}}, \"then\": [{{...}}, ...]}}\n\
\"when\" is exactly one of:\n\
{{\"type\":\"card_created\"}} (an issue is created); \
{{\"type\":\"stage_changed\",\"to\":\"<stage>\"}} (moved to a status; \"from\" is optional); \
{{\"type\":\"field_updated\",\"field\":\"<field>\",\"to\":\"<value>\"}} (a field changes; \"to\" is optional); \
{{\"type\":\"comment_created\"}}; {{\"type\":\"assignee_added\",\"user\":\"<person>\"}} (\"user\" is optional); \
{{\"type\":\"assignee_removed\"}}; {{\"type\":\"date_arrives\",\"field\":\"<date field>\",\"offset_minutes\":0}} \
(a date is reached; negative minutes = before); {{\"type\":\"manual\"}} (a person starts the rule by hand); \
{{\"type\":\"scheduled\",\"every\":\"hour|day|week|month\",\"at\":\"08:00\",\"weekday\":0,\"day\":1,\"stage\":\"<stage>\"}} \
(on a timetable, UTC; \"weekday\" 0 = Monday for week, \"day\" 1-28 for month; \"stage\" runs it for every issue in that status).\n\
\"then\" has one to {MAX_STEPS} steps in order, each exactly one of:\n\
{{\"type\":\"condition\",\"field\":\"<field>\",\"operator\":\"equals|not_equals|contains|is_empty|is_not_empty|greater|less\",\"value\":\"...\"}} \
(go on only if true; use \"stage\" as the field to test the status); \
{{\"type\":\"set_stage\",\"stage\":\"<stage>\"}}; {{\"type\":\"set_field\",\"field\":\"<field>\",\"value\":\"...\"}}; \
{{\"type\":\"change_assignee\",\"add\":\"<person>\"}} (or \"remove\"); {{\"type\":\"create_comment\",\"content\":\"...\"}}; \
{{\"type\":\"create_sub_card\",\"title\":\"...\"}}; {{\"type\":\"send_email\",\"to\":\"<person>\",\"subject\":\"...\",\"body\":\"...\"}}; \
{{\"type\":\"send_webhook\",\"url\":\"https://...\",\"text\":\"...\"}} (calls the address with the whole issue as JSON and the text next to it; leave \"url\" empty when none is named); \
{{\"type\":\"log_action\",\"message\":\"...\"}}; {{\"type\":\"else_branch\"}} (what follows runs only when the condition before failed); \
{{\"type\":\"clone_card\"}}; {{\"type\":\"link_issues\",\"link_type\":\"blocks|duplicates|relates\",\"issue_key\":\"WORK-12\"}}.\n\
Use only these stages: {stages}. Only these people: {people}. Only these fields: {fields}. \
Texts you write (comments, titles, mails) are in {lang}. Use placeholders like {{{{issue.key}}}} or {{{{issue.title}}}} only where useful. \
Write only what the DESCRIPTION asks for.\n\n\
Example for \"when an issue moves to Done, say thanks in a comment and tell Anna\":\n\
{{\"name\":\"Thank on done\",\"when\":{{\"type\":\"stage_changed\",\"to\":\"Done\"}},\"then\":[\
{{\"type\":\"create_comment\",\"content\":\"Thanks, this is done.\"}},\
{{\"type\":\"send_email\",\"to\":\"Anna\",\"subject\":\"{{{{issue.key}}}} is done\",\"body\":\"{{{{issue.title}}}} was finished.\"}}]}}\n\n\
Example for \"when a comment is added, send a webhook to https://example.com/hook with the text test\":\n\
{{\"name\":\"Comment webhook\",\"when\":{{\"type\":\"comment_created\"}},\"then\":[\
{{\"type\":\"send_webhook\",\"url\":\"https://example.com/hook\",\"text\":\"test\"}}]}}",
        stages = list(&known.stages),
        people = list(&known.people),
    );
    (system, fenced("DESCRIPTION", description))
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
                let url = text(&raw["url"], 2000).unwrap_or_default();
                let mut body = json!({"issue": "{{issue}}"});
                if let Some(t) = text(&raw["text"], 500) {
                    body["text"] = json!(t);
                }
                json!({"url": url, "body": body})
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
        assert_eq!(d.steps[0].config["body"]["issue"], "{{issue}}");
        assert_eq!(d.steps[0].config["body"]["text"], "test");
        assert_eq!(d.steps[0].config["url"], "");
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
