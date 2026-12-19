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
    /// What the sentence names that the draft does not do (after the model's second look).
    #[serde(default)]
    pub left_out: Vec<String>,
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
    let mut user = fenced("DESCRIPTION", description);
    if let Some(h) = hint(&skeleton(description, known)) {
        user.push_str(&h);
    }
    (system, user)
}

/// Everything the model may use and where: the one reference it gets with every sentence. The names
/// of the project (statuses, fields, people) are put in where `{...}` stands.
const REFERENCE: &str = r#"{BASE}

You turn a DESCRIPTION into an automation rule for an issue tracker. Answer ONLY with lines, nothing else:
NAME: short rule name
WHEN: one trigger
THEN: one action
THEN: the next action
Write one THEN line for EVERY thing the DESCRIPTION asks for, in its order. "and then", "after that", "also", "danach", "dann noch" each start another THEN line. Never skip one, never add one it did not ask for.

TRIGGERS (exactly one WHEN line, the moment the rule starts):
card_created                                an issue is created
comment_created                             a comment is added
stage_changed to="<status>"                 an issue moves to a status (from="<status>" optional)
field_updated field="<field>" to="<value>"  a field changes
assignee_added user="<person>"              someone is assigned (user optional)
assignee_removed                            someone is taken off
date_arrives field="<date field>" offset_minutes=-1440    a date is reached (negative = before)
scheduled every="day" at="08:00"            on a timetable; every = hour|day|week|month; week also weekday=0 (0 = Monday); month also day=1; stage="<status>" runs it for every issue in that status
manual                                      a person starts it by hand

ACTIONS (THEN lines):
condition field="<field>" operator="equals" value="..."   goes on only if true. operator = equals|not_equals|contains|not_contains|is_empty|is_not_empty|greater|less. For the status use field="stage". Put it BEFORE the actions it guards.
else_branch                                  right after a condition: the lines after it run when the condition was NOT met
set_stage stage="<status>"                   move to a status
set_field field="<field>" value="..."        set a field
change_assignee add="<person>"               assign (remove="<person>" takes off)
create_comment content="..."                 write a comment
create_sub_card title="..."                  create a sub-task
clone_card                                   copy the issue
link_issues link_type="blocks" issue_key="WORK-12"    link_type = blocks|duplicates|relates
send_email to="<person>" subject="..." body="..."
send_webhook url="https://..." text="..."    calls a web address with the whole issue as JSON plus the text; url="" when the DESCRIPTION gives none; optional method="PUT" (default POST)
log_action message="..."                     a line in the log of the run
delete_issue                                 delete the issue; ONLY when the DESCRIPTION asks to delete it
manage_watchers add="<person>"               add a watcher (remove="<person>" takes off); reporter, assignee, initiator work too
log_work hours="0.5" comment="..."           book working time on the issue (30 minutes = 0.5)

In texts you write you may use {{issue.key}} {{issue.summary}} {{issue.status.name}} {{issue.url}} {{trigger.comment.text}}. When the DESCRIPTION leaves a text to you ("think of something good"), write a short fitting one yourself; never leave a text empty.

THIS PROJECT, use ONLY these names, spelled exactly like this:
Statuses: {stages}
People: {people}
Fields: {fields}
If the DESCRIPTION names a status, person or field not listed, take the closest one.

EXAMPLE 1
DESCRIPTION: when an issue moves to Done, say thanks in a comment and mail Anna
NAME: Thank on done
WHEN: stage_changed to="Done"
THEN: create_comment content="Thanks, this is done."
THEN: send_email to="Anna" subject="{{issue.key}} is done" body="{{issue.summary}} was finished."

EXAMPLE 2
DESCRIPTION: if a new issue has priority High assign Anna and comment urgent, otherwise comment that it is in the backlog
NAME: Triage
WHEN: card_created
THEN: condition field="Priority" operator="equals" value="High"
THEN: change_assignee add="Anna"
THEN: create_comment content="urgent"
THEN: else_branch
THEN: create_comment content="In the backlog."

EXAMPLE 3
DESCRIPTION: every Monday at 9 comment on all issues in In Progress to ask for an update
NAME: Weekly nudge
WHEN: scheduled every="week" weekday=0 at="09:00" stage="In Progress"
THEN: create_comment content="Please add a short update."

The examples only show the format: never copy their names or texts. Texts you write are in {lang}. Now write the rule for the DESCRIPTION below."#;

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

/// The trigger and the actions a sentence asks for, found by the words it uses (German and English).
/// A small model is told them as a hint, and its draft is brought into line with them, so a long
/// sentence loses no step and gets no step it did not ask for.
#[derive(Debug, Default, PartialEq)]
pub struct Skeleton {
    pub trigger: Option<&'static str>,
    pub steps: Vec<&'static str>,
    /// Where the trigger clause ends in the lower-cased sentence.
    pub split: usize,
}

fn find_all(d: &str, stems: &[&str]) -> Vec<usize> {
    let mut out = Vec::new();
    for s in stems {
        let mut at = 0;
        while let Some(i) = d[at..].find(s) {
            out.push(at + i);
            at += i + s.len();
        }
    }
    out
}

/// The part of a field name that a sentence may spell differently ("Priority", "Priorität").
fn stem(name: &str) -> String {
    let n = name.to_lowercase();
    if n.chars().count() >= 6 {
        n.chars().take(6).collect()
    } else {
        n
    }
}

/// A byte position `n` characters before `i` (or the start).
fn back(t: &str, i: usize, n: usize) -> usize {
    t[..i].char_indices().rev().nth(n).map_or(0, |(k, _)| k)
}

pub fn skeleton(description: &str, known: &Known) -> Skeleton {
    if is_long(description) {
        return Skeleton::default();
    }
    let d = description.to_lowercase();
    let any = |t: &str, words: &[&str]| words.iter().any(|w| t.contains(w));
    let fields: Vec<(String, String)> = known
        .fields
        .iter()
        .filter(|f| f.name.chars().count() >= 3)
        .map(|f| (stem(&f.name), f.name.to_lowercase()))
        .collect();
    let stages: Vec<String> = known
        .stages
        .iter()
        .filter(|s| s.chars().count() >= 3)
        .map(|s| s.to_lowercase())
        .collect();

    let scheduled = any(
        &d,
        &[
            "jeden ",
            "jede ",
            "täglich",
            "wöchentlich",
            "monatlich",
            "stündlich",
            "every ",
            "daily",
            "weekly",
            "monthly",
            "hourly",
        ],
    ) && !d.starts_with("wenn")
        && !d.starts_with("when");
    let date = any(
        &d,
        &["fälligkeit", "due date", "fällig", "deadline", "frist "],
    );

    // Where the trigger clause ends: at a sign that the actions start ...
    let seps = [
        ",",
        ":",
        ";",
        " soll ",
        " sollen ",
        " dann ",
        " then ",
        " should ",
        " muss ",
        " und sende",
        " and send",
    ];
    let mut split = seps
        .iter()
        .filter_map(|s| d.find(s))
        .filter(|i| *i >= 6)
        .min()
        .unwrap_or(d.len());
    if scheduled {
        split = 0;
    } else if date {
        // "one day before the due date comment ...": the clause ends with the date phrase.
        if let Some(e) = [
            "fälligkeitsdatum",
            "fälligkeit",
            "due date",
            "deadline",
            "fällig",
        ]
        .iter()
        .find_map(|w| d.find(w).map(|i| i + w.len()))
        {
            split = split.min(e).max(e.min(split));
            if split == d.len() || e < split {
                split = e;
            }
        }
    } else {
        // ... or with its verb ("is moved to Done", "wird hinzugefügt"), whichever comes first.
        let verbs = [
            "hinzugefügt",
            "hinzugefuegt",
            "geschrieben",
            "geschriben",
            "erstellt",
            "angelegt",
            "verschoben",
            "zugewiesen",
            "geändert",
            "ändert",
            "aktualisiert",
            "moved",
            "created",
            "added",
            "assigned",
            "changed",
            "updated",
            "posted",
            "kommentiert",
            "commented",
            " geht",
        ];
        if let Some(mut end) = verbs
            .iter()
            .filter_map(|v| d.find(v).map(|i| i + v.len()))
            .min()
        {
            for w in [" wird", " ist", " worden", " wurde", " is", " has been"] {
                if d[end..].starts_with(w) {
                    end += w.len();
                    break;
                }
            }
            // ... and the status it moves to: "is moved to Done".
            for w in [" to ", " nach ", " auf ", " in ", " zu "] {
                if d[end..].starts_with(w)
                    && stages
                        .iter()
                        .any(|s| d[end + w.len()..].starts_with(s.as_str()))
                {
                    let name = stages
                        .iter()
                        .find(|s| d[end + w.len()..].starts_with(s.as_str()))
                        .map_or(0, |s| s.len());
                    end += w.len() + name;
                    break;
                }
            }
            if end < split {
                split = end;
            }
        }
    }
    let (head, tail) = d.split_at(split);
    // What a text says ("... a comment that it was copied") is not another step: a clause that
    // starts with "dass" / "that" is blanked up to the next "und", comma or semicolon.
    let tail_owned = {
        let mut t = tail.to_owned();
        let mut at = 0;
        while let Some(i) = ["dass ", " that ", "damit "]
            .iter()
            .filter_map(|w| t[at..].find(w).map(|k| at + k))
            .min()
        {
            let end = [" und ", " and ", ",", ";"]
                .iter()
                .filter_map(|w| t[i + 3..].find(w).map(|k| i + 3 + k))
                .min()
                .unwrap_or(t.len());
            t.replace_range(i..end, &" ".repeat(end - i));
            at = end;
        }
        t
    };
    let tail = tail_owned.as_str();

    let trigger = if scheduled {
        Some("scheduled")
    } else if any(head, &["manuell", "manual", "von hand", "per knopf"]) {
        Some("manual")
    } else if date {
        Some("date_arrives")
    } else if any(head, &["kommentar", "komentar", "comment"])
        && any(
            head,
            &[
                "hinzugef",
                "geschrieb",
                "geschrib",
                "erstellt",
                "added",
                "posted",
                "kommentiert",
                "commented",
                "written",
                "wird",
                "ist",
            ],
        )
        || any(head, &["kommentiert", "commented", "comments"])
    {
        Some("comment_created")
    } else if any(
        head,
        &[
            "zuweisung entfernt",
            "assignee removed",
            "nicht mehr zugewiesen",
            "unassigned",
        ],
    ) || (any(head, &["entfernt", "removed"])
        && any(head, &["jemand", "someone", "person", "assignee"]))
    {
        Some("assignee_removed")
    } else if any(head, &["zugewiesen", "assigned", "zuweisung"]) {
        Some("assignee_added")
    } else if any(
        head,
        &[
            "geändert",
            "ändert",
            "changed",
            "aktualisiert",
            "updated",
            "wird auf",
        ],
    ) && fields.iter().any(|(st, _)| head.contains(st.as_str()))
    {
        Some("field_updated")
    } else if any(
        head,
        &[
            "verschoben",
            "moved",
            "geht",
            "wechselt",
            "status geändert",
            "status changed",
            "landet in",
        ],
    ) || (stages.iter().any(|s| head.contains(s.as_str()))
        && any(head, &[" auf ", " nach ", " to "]))
    {
        Some("stage_changed")
    } else if any(
        head,
        &[
            "erstellt",
            "created",
            "neues issue",
            "neue aufgabe",
            "angelegt",
            "neuer issue",
            "new issue",
            "neuem issue",
            "neues ticket",
            "bei neuen",
            "neue issue",
        ],
    ) {
        Some("card_created")
    } else {
        None
    };

    let mut found: Vec<(usize, &'static str)> = Vec::new();
    let ignore_else = any(&d, &["sonst nichts", "otherwise nothing", "sonst keine"]);
    for (stems, kind) in [
        (&["webhook"][..], "send_webhook"),
        (&["e-mail", "email", " mail", "mail "][..], "send_email"),
        (
            &["kommentar", "komentar", "comment", "kommentier"][..],
            "create_comment",
        ),
        (
            &["zuweis", "assign", "zuordn", " weise ", " weis "][..],
            "change_assignee",
        ),
        (
            &[
                "unteraufgabe",
                "sub-task",
                "subtask",
                "sub task",
                "unterticket",
                "teilaufgabe",
            ][..],
            "create_sub_card",
        ),
        (&["kopier", "klon", "clone", "duplizier"][..], "clone_card"),
        (
            &[
                "lösche den",
                "lösche das",
                "lösche die aufgabe",
                "lösche ihn",
                "lösche es",
                "vorgang lösch",
                "issue lösch",
                "ticket lösch",
                "aufgabe lösch",
                "delete the issue",
                "delete the ticket",
                "delete the task",
                "delete issue",
                "delete it",
            ][..],
            "delete_issue",
        ),
        (&["beobacht", "watcher"][..], "manage_watchers"),
        (
            &[
                "arbeitszeit",
                "zeit erfass",
                "stunden erfass",
                "minuten erfass",
                "erfasse ",
                "zeit buch",
                "log work",
                "log time",
                "book time",
            ][..],
            "log_work",
        ),
        (
            &["verlink", "verknüpf", "blockiert", "blocked by", "link "][..],
            "link_issues",
        ),
        (
            &["ins log", "in den log", "log ", "protokoll"][..],
            "log_action",
        ),
    ] {
        for i in find_all(tail, stems) {
            found.push((split + i, kind));
        }
    }
    // A new issue: "create a new issue called ...".
    for i in find_all(
        tail,
        &[
            "neues issue",
            "neue aufgabe",
            "neues ticket",
            "new issue",
            "new task",
            "new ticket",
            "an issue called",
            "ein issue ",
        ],
    ) {
        let lead = &tail[back(tail, i, 24)..i];
        if ["erstell", "create", "anleg", "add "]
            .iter()
            .any(|w| lead.contains(w))
        {
            found.push((split + i, "create_card"));
        }
    }
    // "Log work", "log 30 minutes" book time; they are no line in the log.
    found.retain(|(i, k)| {
        !(*k == "log_action"
            && d.get(*i..)
                .and_then(|r| r.strip_prefix("log "))
                .is_some_and(|r| {
                    r.starts_with("work")
                        || r.starts_with("time")
                        || r.starts_with(|c: char| c.is_ascii_digit())
                }))
    });
    // "Assignee removed" written inside a text (a log line, a comment) is no step.
    found.retain(|(i, k)| {
        !(*k == "change_assignee"
            && d.get(*i..).is_some_and(|r| {
                let near: String = r.chars().take(26).collect();
                near.contains("entfernt") || near.contains("removed")
            }))
    });
    if !ignore_else {
        for i in find_all(
            tail,
            &[
                "sonst",
                "otherwise",
                "andernfalls",
                " else ",
                "ansonsten",
                "falls nicht",
                "wenn nicht",
                "if not",
                "if it is not",
                "wenn nicht, ",
            ],
        ) {
            found.push((split + i, "else_branch"));
        }
    }
    // A condition: a field compared with a value ("... only if the priority is High").
    let cond_words = ["wenn", "if ", "falls", "nur", "und ", "and ", "when"];
    let mut cond_at: Vec<usize> = Vec::new();
    let mut cond_end: Vec<(usize, usize)> = Vec::new();
    // The status is compared like a field, though no project lists it as one.
    let status = [("status".to_owned(), "status".to_owned())];
    let status = status
        .iter()
        .filter(|_| !fields.iter().any(|(st, _)| st == "status"));
    for (st, _) in fields.iter().chain(status) {
        for i in find_all(tail, &[st.as_str()]) {
            let after = &tail[i..];
            let upto: String = after.chars().take(40).collect();
            let is_cmp = [
                " ist ", " ist,", " is ", " is,", " == ", "=", " equals ", " gleich ",
            ]
            .iter()
            .any(|w| upto.contains(w))
                || upto.trim_end().ends_with(" ist")
                || upto.trim_end().ends_with(" is");
            let name_end = after.find(char::is_whitespace).unwrap_or(after.len());
            let rest = after[name_end..].trim_start();
            let set_to = rest.starts_with("auf ") || rest.starts_with("to ");
            let lead = &tail[back(tail, i, 22)..i];
            if is_cmp && !set_to && cond_words.iter().any(|w| lead.contains(w)) {
                cond_at.push(i);
                // The condition ends after the word that follows "is" / "ist".
                let end = [
                    " ist ", " ist,", " is ", " is,", " equals ", " gleich ", "=",
                ]
                .iter()
                .filter_map(|w| after.find(w).map(|k| k + w.len()))
                .min()
                .map_or(after.len(), |k| {
                    k + after[k..]
                        .find(char::is_whitespace)
                        .unwrap_or(after.len() - k)
                });
                cond_end.push((i, i + end));
            }
        }
    }
    // A condition on a person: "if the user is Fabian Evers".
    let everyone: Vec<String> = known
        .people
        .iter()
        .flat_map(|p| {
            let first = p.split_whitespace().next().unwrap_or(p).to_owned();
            [p.clone(), first]
        })
        .collect();
    let named = mentions(tail, &everyone);
    for i in find_all(
        tail,
        &[
            "benutzer",
            "nutzer",
            "user ",
            "bearbeiter",
            "ersteller",
            "reporter",
            "autor",
            "author",
            "zugewiesene",
            "assignee is",
            "person ist",
        ],
    ) {
        let close = named.iter().any(|(at, n)| {
            *at > i && *at - i < 40 && {
                let after = &tail[*at + n.len()..];
                [" ist", " is", " ==", "="]
                    .iter()
                    .any(|w| after.starts_with(w))
            }
        });
        let lead = &tail[back(tail, i, 22)..i];
        if close && cond_words.iter().any(|w| lead.contains(w)) {
            cond_at.push(i);
            if let Some((at, n)) = named.iter().find(|(at, _)| *at > i) {
                cond_end.push((i, *at + n.len()));
            }
        }
    }
    cond_at.sort_unstable();
    cond_at.dedup_by(|b, a| *b - *a < 30);
    let in_condition = |i: usize| cond_end.iter().any(|(a, b)| i >= *a && i < *b);
    for i in &cond_at {
        found.push((split + *i, "condition"));
    }
    {
        // A status or a field named after "auf/to/nach" is set (not inside a condition).
        for name in &stages {
            for i in find_all(tail, &[name.as_str()]) {
                let lead = tail[..i].trim_end();
                // A schedule says which issues it runs on ("alle issues in To do"): only "auf" sets one.
                let leads: &[&str] = if scheduled {
                    &[" auf", " to", " nach", " as"]
                } else {
                    &[" auf", " to", " nach", " in", "status", " as"]
                };
                if leads.iter().any(|w| lead.ends_with(w)) && !in_condition(i) {
                    found.push((split + i, "set_stage"));
                }
            }
        }
        for (st, _) in fields.iter().filter(|_| !scheduled) {
            for i in find_all(tail, &[st.as_str()]) {
                let word_end = tail[i..]
                    .find(char::is_whitespace)
                    .map_or(tail.len(), |k| i + k);
                let after = tail[word_end..].trim_start();
                if (after.starts_with("auf ") || after.starts_with("to ") || after.starts_with('='))
                    && !in_condition(i)
                    && !tail[back(tail, i, 22)..i].contains("wenn")
                {
                    found.push((split + i, "set_field"));
                }
            }
        }
    }
    found.sort_by_key(|(i, _)| *i);
    let mut steps: Vec<&'static str> = Vec::new();
    let mut last: Option<(usize, &'static str)> = None;
    for (i, kind) in found {
        // The same cue twice within a few words is one thing (a word and a longer form of it).
        if let Some((j, k)) = last {
            if k == kind && i.saturating_sub(j) < 30 {
                continue;
            }
        }
        last = Some((i, kind));
        steps.push(kind);
    }
    // An "otherwise" only comes after a condition.
    let mut seen_cond = false;
    steps.retain(|k| match *k {
        "condition" => {
            seen_cond = true;
            true
        }
        "else_branch" => seen_cond,
        _ => true,
    });
    Skeleton {
        trigger,
        steps,
        split,
    }
}

/// The line a trigger or an action has in the template the model fills in.
fn template_line(kind: &str) -> String {
    match kind {
        "stage_changed" => "stage_changed to=\"<status>\"".into(),
        "field_updated" => "field_updated field=\"<field>\" to=\"<value>\"".into(),
        "assignee_added" => "assignee_added user=\"<person>\"".into(),
        "scheduled" => "scheduled every=\"<hour, day, week or month>\" at=\"08:00\"".into(),
        "date_arrives" => "date_arrives field=\"<date field>\" offset_minutes=0".into(),
        "condition" => "condition field=\"<field>\" operator=\"equals\" value=\"<value>\"".into(),
        "set_stage" => "set_stage stage=\"<status>\"".into(),
        "set_field" => "set_field field=\"<field>\" value=\"<value>\"".into(),
        "change_assignee" => "change_assignee add=\"<person>\"".into(),
        "create_comment" => "create_comment content=\"<text>\"".into(),
        "create_sub_card" => "create_sub_card title=\"<title>\"".into(),
        "link_issues" => "link_issues link_type=\"blocks\" issue_key=\"<KEY-1>\"".into(),
        "send_email" => "send_email to=\"<person>\" subject=\"<subject>\" body=\"<text>\"".into(),
        "send_webhook" => "send_webhook url=\"<address, or empty>\" text=\"<text>\"".into(),
        "log_action" => "log_action message=\"<text>\"".into(),
        "manage_watchers" => "manage_watchers add=\"<person>\"".into(),
        "log_work" => "log_work hours=\"<hours>\" comment=\"<text>\"".into(),
        other => other.into(),
    }
}

/// What the model gets after the sentence: the rule as a template with the lines the sentence needs,
/// so it only fills in the values.
pub fn hint(sk: &Skeleton) -> Option<String> {
    if sk.steps.is_empty() {
        return None;
    }
    let trigger = sk.trigger.unwrap_or(
        "<the trigger from the list: card_created, comment_created, stage_changed, ...>",
    );
    let mut s = String::from(
        "\nFill in this template for the DESCRIPTION: keep every line and its order, replace every <...> with the value from the DESCRIPTION (a status, person or field from the list, or a text you write), and answer with the filled template only.\nNAME: <short name>\n",
    );
    s.push_str(&format!("WHEN: {}\n", template_line(trigger)));
    for step in &sk.steps {
        s.push_str(&format!("THEN: {}\n", template_line(step)));
    }
    Some(s)
}

/// A description of several sentences. The cue words only read one sentence reliably: in a long
/// one "E-Mail tickets" or "monitoring webhooks" name no action, and bringing the draft into line
/// with such cues would throw away what the model understood. So its draft is kept as written.
fn is_long(description: &str) -> bool {
    // One long sentence listing what to do is still read by its cues.
    description.chars().count() > 300 && description.matches(". ").count() >= 2
}

/// The draft brought into line with what the sentence plainly asks for: the trigger it names, and
/// the steps in its order. The model's own values are kept; a step it forgot is reported.
pub fn reconcile(mut d: DraftRule, sk: &Skeleton) -> DraftRule {
    if let Some(t) = sk.trigger {
        if d.trigger_type != t {
            d.trigger_type = t.into();
            d.trigger_config = json!({});
        }
    }
    if sk.steps.is_empty() {
        return d;
    }
    let mut pool: Vec<Option<DraftStep>> = d.steps.drain(..).map(Some).collect();
    let mut out = Vec::new();
    for kind in &sk.steps {
        if let Some(slot) = pool
            .iter_mut()
            .find(|s| s.as_ref().is_some_and(|x| x.action_type == *kind))
        {
            out.push(slot.take().unwrap());
        } else if matches!(
            *kind,
            "else_branch" | "clone_card" | "condition" | "create_comment"
        ) {
            out.push(DraftStep {
                action_type: (*kind).into(),
                config: json!({}),
            });
        } else {
            d.left_out.push(format!("a {kind} step"));
        }
    }
    if out.is_empty() {
        // Nothing of what the words say is in the draft: leave the model's own.
        d.steps = pool.into_iter().flatten().collect();
        d.left_out.clear();
    } else {
        d.steps = out;
    }
    d
}

// ---------------------------------------------------------------------------------------------
// Values the sentence states plainly (an address, a time, a weekday, a key, a status, a person) are
// read from the sentence itself and put into the draft: a small model fills a template well but
// copies `<status>` or invents an address now and then.
// ---------------------------------------------------------------------------------------------

fn is_placeholder(v: &str) -> bool {
    let t = v.trim();
    (t.contains('<') && t.contains('>')) || t.is_empty()
}

/// The names of `names` that the (lower-case) text mentions as whole words, in order of position.
fn mentions(text: &str, names: &[String]) -> Vec<(usize, String)> {
    let mut hits: Vec<(usize, usize, String)> = Vec::new();
    for n in names {
        let low = n.to_lowercase();
        if low.chars().count() < 3 {
            continue;
        }
        let mut at = 0;
        while let Some(i) = text[at..].find(&low) {
            let s = at + i;
            let e = s + low.len();
            let before_ok = text[..s]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            let after_ok = text[e..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric());
            if before_ok && after_ok {
                hits.push((s, e, n.clone()));
            }
            at = e;
        }
    }
    // The longer name wins where two overlap ("To do" inside "To do list").
    hits.sort_by(|a, b| a.0.cmp(&b.0).then((b.1 - b.0).cmp(&(a.1 - a.0))));
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut end = 0;
    for (s, e, n) in hits {
        if s >= end {
            out.push((s, n));
            end = e;
        }
    }
    out
}

fn clock(d: &str) -> Option<String> {
    let b: Vec<char> = d.chars().collect();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_digit()) {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let hour: u32 = b[i..j].iter().collect::<String>().parse().ok()?;
            let mut minute = 0u32;
            let mut k = j;
            if k + 2 < b.len()
                && (b[k] == ':' || b[k] == '.')
                && b[k + 1].is_ascii_digit()
                && b[k + 2].is_ascii_digit()
            {
                minute = b[k + 1..k + 3].iter().collect::<String>().parse().ok()?;
                k += 3;
            }
            let rest: String = b[k..].iter().take(8).collect();
            let rest = rest.trim_start();
            let lead: String = b[i.saturating_sub(4)..i].iter().collect();
            let pm = rest.starts_with("pm");
            let marked = rest.starts_with("uhr")
                || rest.starts_with("am")
                || pm
                || rest.starts_with("h ")
                || rest.starts_with("o'clock")
                || lead.ends_with("um ")
                || lead.ends_with("at ")
                || (k > j);
            if marked && hour < 24 && minute < 60 {
                let h = if pm && hour < 12 { hour + 12 } else { hour };
                return Some(format!("{h:02}:{minute:02}"));
            }
            i = k.max(j);
        } else {
            i += 1;
        }
    }
    None
}

fn weekday_of(d: &str) -> Option<u64> {
    const DAYS: [(&str, &str); 7] = [
        ("montag", "monday"),
        ("dienstag", "tuesday"),
        ("mittwoch", "wednesday"),
        ("donnerstag", "thursday"),
        ("freitag", "friday"),
        ("samstag", "saturday"),
        ("sonntag", "sunday"),
    ];
    DAYS.iter()
        .position(|(de, en)| d.contains(de) || d.contains(en))
        .map(|i| i as u64)
}

fn month_day(d: &str) -> Option<u64> {
    let b: Vec<char> = d.chars().collect();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_digit()) {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let n: u64 = b[i..j].iter().collect::<String>().parse().ok()?;
            let rest: String = b[j..].iter().take(3).collect();
            if (1..=28).contains(&n)
                && (rest.starts_with('.')
                    || rest.starts_with("st")
                    || rest.starts_with("nd")
                    || rest.starts_with("rd")
                    || rest.starts_with("th"))
            {
                return Some(n);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    None
}

/// "two days before" → -2880; "after an hour" → 60.
fn offset_minutes(d: &str) -> Option<i64> {
    let units: [(&[&str], i64); 4] = [
        (&["tage", "tagen", "tag ", "days", "day "][..], 1440),
        (&["stunden", "stunde", "hours", "hour"][..], 60),
        (&["wochen", "woche", "weeks", "week"][..], 10080),
        (&["minuten", "minute", "minutes"][..], 1),
    ];
    let words: [(&str, i64); 12] = [
        ("einen", 1),
        ("eine", 1),
        ("ein", 1),
        ("one", 1),
        ("zwei", 2),
        ("two", 2),
        ("drei", 3),
        ("three", 3),
        ("vier", 4),
        ("four", 4),
        ("fünf", 5),
        ("five", 5),
    ];
    for (stems, minutes) in units {
        for i in find_all(d, stems) {
            let lead = &d[back(d, i, 14)..i];
            let lead = lead.trim_end();
            let tok = lead
                .rsplit(|c: char| c.is_whitespace())
                .next()
                .unwrap_or("");
            let n = tok
                .parse::<i64>()
                .ok()
                .or_else(|| words.iter().find(|(w, _)| *w == tok).map(|(_, n)| *n));
            let Some(n) = n else { continue };
            let after: String = d[i..].chars().take(22).collect();
            if after.contains(" vor ") || after.contains("before") {
                return Some(-n * minutes);
            }
            if after.contains(" nach ") || after.contains("after") || after.contains(" später") {
                return Some(n * minutes);
            }
        }
    }
    None
}

fn url_in(description: &str) -> Option<String> {
    let i = description
        .find("http://")
        .or_else(|| description.find("https://"))?;
    let raw: String = description[i..]
        .chars()
        .take_while(|c| !c.is_whitespace())
        .collect();
    let u = raw
        .trim_end_matches(['.', ',', ';', ')', '"', '\'', '!'])
        .to_owned();
    (u.len() > 10).then_some(u)
}

fn method_in(description: &str) -> Option<&'static str> {
    let words: Vec<String> = description
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_uppercase()
        })
        .collect();
    for (i, w) in words.iter().enumerate() {
        let prev = i.checked_sub(1).map(|p| words[p].as_str()).unwrap_or("");
        let named = matches!(prev, "METHODE" | "METHOD" | "VERB");
        for m in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
            if w == m && (named || (m != "GET" && m != "POST" && description.contains(m))) {
                return Some(m);
            }
        }
    }
    None
}

fn issue_key_in(description: &str) -> Option<String> {
    for w in
        description.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '"'))
    {
        let w = w.trim_matches('.');
        if let Some((a, b)) = w.split_once('-') {
            if (2..=10).contains(&a.len())
                && a.chars().all(|c| c.is_ascii_uppercase())
                && !b.is_empty()
                && b.chars().all(|c| c.is_ascii_digit())
            {
                return Some(w.to_owned());
            }
        }
    }
    None
}

/// The draft with what the sentence states plainly put in, and what is left unfilled taken out.
pub fn refine(mut d: DraftRule, description: &str, known: &Known, sk: &Skeleton) -> DraftRule {
    let low = description.to_lowercase();
    let split = sk.split.min(low.len());
    let (head, tail) = if low.is_char_boundary(split) {
        low.split_at(split)
    } else {
        ("", low.as_str())
    };
    let scheduled = d.trigger_type == "scheduled";
    // 1. Placeholders the model copied from the template are no values.
    let clean = |v: &mut Value| {
        if let Some(o) = v.as_object_mut() {
            o.retain(|_, x| x.as_str().is_none_or(|s| !is_placeholder(s)));
        }
    };
    clean(&mut d.trigger_config);
    for st in &mut d.steps {
        clean(&mut st.config);
    }
    if is_placeholder(&d.name) || d.name.contains('<') {
        d.name = "New rule".into();
    }
    let stage_known = |v: &str| {
        known
            .stages
            .iter()
            .any(|s| s.eq_ignore_ascii_case(v.trim()))
    };
    // A condition the model forgot or left empty: the field and the value the sentence compares.
    // "If the status is Done": the status the sentence compares, and where it stands.
    let compared_status = tail.find("status").and_then(|at| {
        let (from, name) = mentions(&tail[at..], &known.stages).into_iter().next()?;
        let between = &tail[at..at + from];
        let after = tail[at + from + name.len()..].trim_start();
        let compares = [" ist", " is", "=", " gleich", " equals"]
            .iter()
            .any(|w| between.contains(w))
            || after.starts_with("ist")
            || after.starts_with("is ");
        compares.then_some((at + from, name))
    });
    let mut status_used = None;
    for st in d.steps.iter_mut().filter(|s| s.action_type == "condition") {
        let about_status = st.config["field"]
            .as_str()
            .is_none_or(|f| f.eq_ignore_ascii_case("status") || f.eq_ignore_ascii_case("stage"));
        if let (true, Some((at, name))) = (about_status, &compared_status) {
            st.config = json!({"field": "stage", "operator": "equals", "value": name});
            status_used = Some(*at);
            continue;
        }
        // A field the sentence never names was made up by the model: the condition is left to fill in.
        if let Some(f) = st.config["field"].as_str() {
            if !tail.contains(&stem(f)) {
                if let Some(o) = st.config.as_object_mut() {
                    o.remove("field");
                    o.remove("value");
                    o.remove("operator");
                }
            }
        }
        let has = |k: &str| st.config[k].as_str().is_some_and(|v| !v.trim().is_empty());
        if has("field") && has("value") {
            continue;
        }
        let Some(f) = known.fields.iter().find(|f| tail.contains(&stem(&f.name))) else {
            continue;
        };
        let at = tail.find(&stem(&f.name)).unwrap_or(0);
        let opt = mentions(&tail[at..], &f.options).into_iter().next();
        st.config["field"] = json!(f.name);
        st.config["operator"] = json!("equals");
        if let Some((_, o)) = opt {
            st.config["value"] = json!(o);
        }
    }
    // 2. Statuses: the n-th status the sentence names for the n-th status step.
    let mut stage_hits = mentions(if scheduled { &low } else { tail }, &known.stages);
    // The status a condition asks about is not one to move to.
    if !scheduled {
        stage_hits.retain(|(at, _)| Some(*at) != status_used);
    }
    let mut next_stage = 0;
    for st in d.steps.iter_mut().filter(|s| s.action_type == "set_stage") {
        let ok = st.config["stage"].as_str().is_some_and(stage_known);
        let hit = stage_hits.get(next_stage).map(|(_, n)| n.clone());
        next_stage += 1;
        if let (false, Some(h)) = (ok, hit) {
            st.config["stage"] = json!(h);
        } else if ok
            && (stage_hits.len() > 1 || status_used.is_some())
            && stage_hits.len() == d_stage_steps(&sk.steps)
        {
            // Several status steps: the order of the sentence decides.
            if let Some((_, h)) = stage_hits.get(next_stage - 1) {
                st.config["stage"] = json!(h);
            }
        }
    }
    if d.trigger_type == "stage_changed" {
        let ok = d.trigger_config["to"].as_str().is_some_and(stage_known);
        if !ok {
            if let Some((_, h)) = mentions(head, &known.stages).first() {
                d.trigger_config["to"] = json!(h);
            }
        }
    }
    // 3. People: the n-th person the sentence names for the n-th step that needs one.
    let first_names: Vec<String> = known
        .people
        .iter()
        .map(|p| p.split_whitespace().next().unwrap_or(p).to_owned())
        .collect();
    let person_known = |v: &str| {
        let v = v.trim().to_lowercase();
        known.people.iter().any(|p| {
            let p = p.to_lowercase();
            p == v || p.split_whitespace().next() == Some(v.as_str())
        })
    };
    let person_hits = mentions(tail, &first_names);
    let mut next_person = 0;
    for st in d.steps.iter_mut() {
        let key = match st.action_type.as_str() {
            "change_assignee" => {
                if st.config.get("remove").is_some() {
                    "remove"
                } else {
                    "add"
                }
            }
            "send_email" => "to",
            "manage_watchers" => {
                if st.config.get("remove").is_some() {
                    "remove"
                } else {
                    "add"
                }
            }
            _ => continue,
        };
        // "reporter" and the like stand for whoever that is on the issue.
        let ok = st.config[key].as_str().is_some_and(|v| {
            person_known(v)
                || ["reporter", "assignee", "initiator"]
                    .contains(&v.trim_start_matches('$').to_lowercase().as_str())
        });
        let hit = person_hits.get(next_person).map(|(_, n)| n.clone());
        next_person += 1;
        if let (false, Some(h)) = (ok, hit) {
            st.config[key] = json!(h);
        }
    }
    if d.trigger_type == "assignee_added" {
        let ok = d.trigger_config["user"].as_str().is_some_and(person_known);
        if !ok {
            if let Some((_, h)) = mentions(head, &first_names).first() {
                d.trigger_config["user"] = json!(h);
            }
        }
    }
    // 4. A trigger on a field: the field and value the sentence names.
    if d.trigger_type == "field_updated" {
        if let Some(o) = d.trigger_config.as_object_mut() {
            if let Some(v) = o.remove("value") {
                o.entry("to").or_insert(v);
            }
            o.retain(|k, _| matches!(k.as_str(), "field" | "from" | "to"));
        }
        let field_ok = d.trigger_config["field"]
            .as_str()
            .is_some_and(|f| known.fields.iter().any(|k| k.name.eq_ignore_ascii_case(f)));
        if !field_ok {
            if let Some(f) = known.fields.iter().find(|f| head.contains(&stem(&f.name))) {
                d.trigger_config["field"] = json!(f.name);
            }
        }
    }
    // 5. A timetable.
    if scheduled {
        let c = d.trigger_config.as_object_mut().unwrap();
        let every = if any_of(&low, &["stündlich", "hourly", "jede stunde", "every hour"]) {
            "hour"
        } else if any_of(
            &low,
            &[
                "monatlich",
                "jeden monat",
                "every month",
                "each month",
                "monthly",
            ],
        ) {
            "month"
        } else if weekday_of(&low).is_some()
            || any_of(
                &low,
                &[
                    "wöchentlich",
                    "jede woche",
                    "every week",
                    "weekly",
                    "jeder woche",
                ],
            )
        {
            "week"
        } else if any_of(
            &low,
            &[
                "täglich",
                "jeden tag",
                "every day",
                "daily",
                "jeden morgen",
                "jeden abend",
            ],
        ) {
            "day"
        } else {
            c.get("every")
                .and_then(Value::as_str)
                .filter(|e| ["hour", "day", "week", "month"].contains(e))
                .unwrap_or("day")
        };
        let every = every.to_owned();
        c.insert("every".into(), json!(every));
        c.insert(
            "at".into(),
            json!(clock(&low).unwrap_or_else(|| c
                .get("at")
                .and_then(Value::as_str)
                .filter(|a| a.len() == 5 && a.contains(':'))
                .unwrap_or("08:00")
                .to_owned())),
        );
        c.remove("weekday");
        c.remove("day");
        if every == "week" {
            if let Some(w) = weekday_of(&low) {
                c.insert("weekday".into(), json!(w));
            }
        } else if every == "month" {
            c.insert("day".into(), json!(month_day(&low).unwrap_or(1)));
        }
        c.remove("stage");
        let lead_ok = |i: usize| {
            let lead = low[..i].trim_end();
            [
                "issues in",
                "aufgaben in",
                "tickets in",
                "issues im status",
                "issues with status",
                "issues mit status",
                "alle in",
                "all in",
                "in status",
            ]
            .iter()
            .any(|w| lead.ends_with(w))
        };
        if let Some((_, name)) = mentions(&low, &known.stages)
            .into_iter()
            .find(|(i, _)| lead_ok(*i))
        {
            c.insert("stage".into(), json!(name));
        }
    }
    if d.trigger_type == "date_arrives" {
        if let Some(m) = offset_minutes(&low) {
            d.trigger_config["offset_minutes"] = json!(m);
        } else if d.trigger_config.get("offset_minutes").is_none() {
            d.trigger_config["offset_minutes"] = json!(0);
        }
    }
    // Deleting is never the model's idea.
    if !any_of(&description.to_lowercase(), &["lösch", "delet"]) {
        d.steps.retain(|s| s.action_type != "delete_issue");
    }
    // 6. Web requests and links.
    let url = url_in(description);
    let method = method_in(description);
    let key = issue_key_in(description);
    for st in d.steps.iter_mut() {
        match st.action_type.as_str() {
            "send_webhook" => {
                st.config["url"] = json!(url.clone().unwrap_or_default());
                if let Some(m) = method {
                    st.config["method"] = json!(m);
                }
                // The text of a web request is the sentence's, never the model's (it likes to copy the
                // text of a comment, or to write the JSON itself; the issue goes along anyway).
                match webhook_text(description) {
                    Some(t) => st.config["text"] = json!(t),
                    None => {
                        st.config.as_object_mut().unwrap().remove("text");
                    }
                }
            }
            "link_issues" => {
                if let Some(k) = &key {
                    st.config["issue_key"] = json!(k);
                }
                let t = if any_of(&low, &["duplikat", "duplicate"]) {
                    "duplicates"
                } else if any_of(&low, &["relates", "bezieht", "zusammenhang", "related"]) {
                    "relates"
                } else {
                    "blocks"
                };
                st.config["link_type"] = json!(t);
            }
            _ => {}
        }
    }
    d
}

/// The text a sentence says to send along: a quoted one after "text", or "test string" → `test`.
fn webhook_text(description: &str) -> Option<String> {
    let low = description.to_lowercase();
    for key in ["text", "string", "nachricht", "message"] {
        let mut at = 0;
        while let Some(i) = low[at..].find(key) {
            let after = description[at + i + key.len()..].trim_start();
            if let Some(q) = after
                .chars()
                .next()
                .filter(|c| matches!(c, '"' | '\'' | '„' | '“'))
            {
                let close = if q == '„' { '“' } else { q };
                if let Some(e) = after[q.len_utf8()..].find([close, '”', '"']) {
                    let t = after[q.len_utf8()..q.len_utf8() + e].trim();
                    if !t.is_empty() {
                        return Some(t.to_owned());
                    }
                }
            }
            at += i + key.len();
        }
    }
    any_of(
        &low,
        &[
            "test string",
            "teststring",
            "test-string",
            "test text",
            "testtext",
            "test-text",
            "testnachricht",
        ],
    )
    .then(|| "test".to_owned())
}

fn any_of(t: &str, words: &[&str]) -> bool {
    words.iter().any(|w| t.contains(w))
}

fn d_stage_steps(steps: &[&'static str]) -> usize {
    steps.iter().filter(|s| **s == "set_stage").count()
}

/// What the sentence asks for that the draft does not do: a small model drops the end of a long
/// sentence or copies an example. The names are the cues the sentence gives for sure (a webhook, a
/// mail, a status or person of the project), so what is left out can be told back to the model.
pub fn left_out(description: &str, known: &Known, draft: &DraftRule) -> Vec<String> {
    if is_long(description) {
        return Vec::new();
    }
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
        (d.contains("beobacht") || d.contains("watcher")) && !has("manage_watchers"),
        "a manage_watchers step",
    );
    want(
        (d.contains("arbeitszeit") || d.contains("log work")) && !has("log_work"),
        "a log_work step",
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
        // Whole words only: "to Done" does not name "To do".
        let named = !mentions(&d, std::slice::from_ref(st)).is_empty();
        if named && !all.contains(&st.to_lowercase()) {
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

/// `key="value"` pairs after the type word of a line; a bare word is a value too (`weekday=0`).
fn pairs(rest: &str) -> Map<String, Value> {
    let mut out = Map::new();
    let b: Vec<char> = rest.chars().collect();
    let mut i = 0;
    let mut headers: Vec<Value> = Vec::new();
    while i < b.len() {
        while i < b.len() && (b[i].is_whitespace() || b[i] == ',') {
            i += 1;
        }
        let k0 = i;
        while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_') {
            i += 1;
        }
        let key: String = b[k0..i].iter().collect();
        if key.is_empty() || i >= b.len() || b[i] != '=' {
            // Not a pair: skip the word.
            while i < b.len() && !b[i].is_whitespace() {
                i += 1;
            }
            continue;
        }
        i += 1;
        let value: String = if i < b.len() && (b[i] == '"' || b[i] == '\u{201c}' || b[i] == '\'') {
            let quote = b[i];
            i += 1;
            let mut v = String::new();
            while i < b.len() {
                let c = b[i];
                if c == '\\' && i + 1 < b.len() {
                    v.push(b[i + 1]);
                    i += 2;
                    continue;
                }
                // The closing quote is one that ends the value: followed by the next `key=` or by
                // the end. A quote inside a text stays in it.
                let closes = c == quote || (quote == '\u{201c}' && c == '\u{201d}');
                if closes {
                    let after: String = b[i + 1..].iter().collect();
                    let t = after.trim_start();
                    let next_is_pair = t
                        .split_whitespace()
                        .next()
                        .is_some_and(|w| w.contains('=') && !w.starts_with('='));
                    if t.is_empty() || next_is_pair {
                        i += 1;
                        break;
                    }
                }
                v.push(c);
                i += 1;
            }
            v
        } else {
            let v0 = i;
            while i < b.len() && !b[i].is_whitespace() {
                i += 1;
            }
            b[v0..i].iter().collect()
        };
        if key == "header" {
            if let Some((n, v)) = value.split_once(':') {
                headers.push(json!({"name": n.trim(), "value": v.trim()}));
            }
            continue;
        }
        let v = match (key.as_str(), value.parse::<i64>()) {
            ("weekday" | "day" | "offset_minutes", Ok(n)) => json!(n),
            _ if key == "wait" || key == "with_issue" => json!(value != "false"),
            _ => json!(value),
        };
        out.insert(key, v);
    }
    if !headers.is_empty() {
        out.insert("headers".into(), Value::Array(headers));
    }
    out
}

/// What one `WHEN:` / `THEN:` line says, as the JSON object `trigger_from` / `step_from` read.
fn line_object(rest: &str) -> Option<Value> {
    let rest = rest.trim();
    let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let kind = rest[..word_end].trim_matches(|c: char| !c.is_alphanumeric() && c != '_');
    if kind.is_empty() {
        return None;
    }
    let mut o = pairs(&rest[word_end..]);
    o.insert("type".into(), json!(kind.to_lowercase()));
    Some(Value::Object(o))
}

/// The label of a line (`NAME`, `WHEN`, `THEN`) and what follows it; bullets and numbers before
/// the label are ignored.
fn labelled(line: &str) -> Option<(&'static str, &str)> {
    let l = line.trim().trim_start_matches(|c: char| {
        matches!(c, '-' | '*' | '\u{2022}' | '>' | '.' | ')')
            || c.is_ascii_digit()
            || c.is_whitespace()
    });
    for label in ["NAME", "WHEN", "THEN"] {
        if l.len() > label.len()
            && l.is_char_boundary(label.len())
            && l[..label.len()].eq_ignore_ascii_case(label)
        {
            let rest = l[label.len()..].trim_start();
            if let Some(r) = rest.strip_prefix(':') {
                return Some((label, r));
            }
        }
    }
    // A line that starts with the word of a trigger or an action (the label left off).
    let first = l
        .split(|c: char| c.is_whitespace() || c == ':')
        .next()
        .unwrap_or("");
    let word = first.to_lowercase();
    if TRIGGER_WORDS.contains(&word.as_str()) {
        return Some(("WHEN", l));
    }
    if ACTION_WORDS.contains(&word.as_str()) {
        return Some(("THEN", l));
    }
    None
}

const TRIGGER_WORDS: [&str; 9] = [
    "card_created",
    "comment_created",
    "stage_changed",
    "field_updated",
    "assignee_added",
    "assignee_removed",
    "date_arrives",
    "scheduled",
    "manual",
];
const ACTION_WORDS: [&str; 15] = [
    "condition",
    "else_branch",
    "set_stage",
    "set_field",
    "change_assignee",
    "create_comment",
    "create_sub_card",
    "clone_card",
    "link_issues",
    "send_email",
    "send_webhook",
    "log_action",
    "delete_issue",
    "manage_watchers",
    "log_work",
];

/// The rule in the line form, from the lines that are finished (`whole`: the last line too).
fn lines_progress(answer: &str, whole: bool) -> Progress {
    let mut p = Progress::default();
    let mut text = answer.to_owned();
    if whole && !text.ends_with('\n') {
        text.push('\n');
    }
    // Only lines that end with a line break are finished.
    let done = text.rfind('\n').map_or(0, |i| i + 1);
    for line in text[..done].lines() {
        match labelled(line) {
            Some(("NAME", r)) => p.name = text_of(r, 100),
            Some(("WHEN", r)) if p.trigger.is_none() => {
                p.trigger = line_object(r).and_then(|o| trigger_from(&o));
            }
            Some(("THEN", r)) if p.steps.len() < MAX_STEPS => {
                if let Some(step) = line_object(r).and_then(|o| step_from(&o)) {
                    p.steps.push(step);
                }
            }
            _ => {}
        }
    }
    p
}

fn text_of(s: &str, max: usize) -> Option<String> {
    text(&Value::String(s.trim().trim_matches('"').to_owned()), max)
}

/// Whether the answer is in the line form.
fn is_lines(answer: &str) -> bool {
    answer
        .lines()
        .any(|l| matches!(labelled(l), Some(("WHEN" | "THEN", _))))
}

/// Reads the model's answer into a draft. `None` when there is no usable trigger or no step.
#[cfg(test)]
pub fn parse(answer: &str) -> Option<DraftRule> {
    parse_with(answer, &Skeleton::default())
}

/// `parse`, where a draft without a trigger line takes the one the sentence names.
pub fn parse_with(answer: &str, sk: &Skeleton) -> Option<DraftRule> {
    if is_lines(answer) {
        let p = lines_progress(answer, true);
        let (trigger_type, trigger_config) = p
            .trigger
            .or_else(|| sk.trigger.map(|t| (t.to_owned(), json!({}))))?;
        if p.steps.is_empty() {
            return None;
        }
        return Some(DraftRule {
            name: p.name.unwrap_or_else(|| "New rule".into()),
            trigger_type,
            trigger_config,
            steps: p.steps,
            left_out: Vec::new(),
        });
    }
    let root = object_in(answer)?;
    let (kind, trigger_config) = trigger_from(root.get("when")?)?;
    let mut steps = Vec::new();
    for raw in root.get("then")?.as_array()?.iter().take(MAX_STEPS) {
        if let Some(step) = step_from(raw) {
            steps.push(step);
        }
    }
    if steps.is_empty() {
        return None;
    }
    Some(DraftRule {
        name: text(&root["name"], 100).unwrap_or_else(|| "New rule".into()),
        trigger_type: kind,
        trigger_config,
        steps,
        left_out: Vec::new(),
    })
}

/// The trigger the model wrote, as type and a config of the keys that type knows.
fn trigger_from(when: &Value) -> Option<(String, Value)> {
    let kind = when["type"].as_str()?;
    let config = match kind {
        "card_created" | "comment_created" | "assignee_removed" | "manual" => json!({}),
        "stage_changed" => pick(when, &["from", "to"]),
        "field_updated" => {
            // A model sometimes writes it like a condition: field, operator, value.
            let mut c = pick(when, &["field", "from", "to", "value"]);
            if let Some(v) = c.as_object_mut().and_then(|o| o.remove("value")) {
                c["to"] = c.get("to").cloned().unwrap_or(v);
            }
            c
        }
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
    Some((kind.into(), config))
}

/// One step the model wrote; `None` when it is of an unknown type or lacks what it needs.
fn step_from(raw: &Value) -> Option<DraftStep> {
    let t = raw["type"].as_str()?;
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
                return None;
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
        "manage_watchers" => {
            let mut c = pick(raw, &["add", "remove"]);
            for key in ["add", "remove"] {
                // A small model writes "the reporter" as a placeholder: `{{issue.reporter}}`.
                let role = c[key].as_str().and_then(|v| {
                    let v = v.trim_matches(|x| matches!(x, '{' | '}' | '$' | ' '));
                    let word = v.rsplit('.').next()?.to_lowercase();
                    ["reporter", "assignee", "initiator"]
                        .contains(&word.as_str())
                        .then_some(word)
                });
                if let Some(word) = role {
                    c[key] = json!(word);
                }
            }
            c
        }
        "log_work" => {
            let mut c = pick(raw, &["comment"]);
            let number = |v: &Value| {
                v.as_f64()
                    .or_else(|| v.as_str()?.trim().replace(',', ".").parse().ok())
            };
            let minutes = number(&raw["hours"])
                .map(|h| h * 60.0)
                .or_else(|| number(&raw["minutes"]))
                .map(|m| m.round() as i64)
                .filter(|m| (1..=10080).contains(m));
            if let Some(m) = minutes {
                c["minutes"] = json!(m);
            }
            c
        }
        "link_issues" => pick(raw, &["link_type", "issue_key"]),
        "else_branch" | "clone_card" | "delete_issue" => json!({}),
        _ => return None,
    };
    // Time without a number is kept: the builder asks for the hours.
    let bare = matches!(
        t,
        "else_branch" | "clone_card" | "delete_issue" | "log_work"
    );
    if !bare && config.as_object().is_none_or(|o| o.is_empty()) {
        return None;
    }
    Some(DraftStep {
        action_type: t.into(),
        config,
    })
}

/// What can be read of an answer that is still being written: the plan items, the name, the
/// trigger and the steps that are complete so far, so the editor can show them as they come.
#[derive(Default, Debug, PartialEq)]
pub struct Progress {
    pub plan: Vec<String>,
    pub name: Option<String>,
    pub trigger: Option<(String, Value)>,
    pub steps: Vec<DraftStep>,
}

/// The value that starts at `from` (an object or an array) if it is complete, and where it ends.
fn complete_value(s: &str, from: usize) -> Option<(usize, Value)> {
    let open = s[from..].chars().next()?;
    let close = match open {
        '{' => '}',
        '[' => ']',
        _ => return None,
    };
    let (mut depth, mut in_str, mut esc) = (0usize, false, false);
    for (i, c) in s[from..].char_indices() {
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
            c if c == open => depth += 1,
            c if c == close => {
                depth -= 1;
                if depth == 0 {
                    let end = from + i + c.len_utf8();
                    return serde_json::from_str(&s[from..end]).ok().map(|v| (end, v));
                }
            }
            _ => {}
        }
    }
    None
}

/// Position right after `"key":` (and spaces) for the first `"key"` at or after `from`.
fn after_key(s: &str, key: &str, from: usize) -> Option<usize> {
    let needle = format!("\"{key}\"");
    let mut at = from;
    while let Some(i) = s.get(at..)?.find(&needle) {
        let rest = &s[at + i + needle.len()..];
        let trimmed = rest.trim_start();
        if let Some(r) = trimmed.strip_prefix(':') {
            let r2 = r.trim_start();
            return Some(s.len() - r2.len());
        }
        at += i + needle.len();
    }
    None
}

/// Reads the complete parts of a partly written answer.
pub fn progress(answer: &str) -> Progress {
    if is_lines(answer) {
        return lines_progress(answer, false);
    }
    let mut p = Progress::default();
    // The plan: the strings of its array that are finished.
    if let Some(i) = after_key(answer, "plan", 0).filter(|i| answer[*i..].starts_with('[')) {
        let mut rest = &answer[i + 1..];
        loop {
            rest = rest.trim_start_matches([' ', '\n', '\r', '\t', ',']);
            if !rest.starts_with('"') {
                break;
            }
            // A string is complete when its closing quote is there.
            let mut esc = false;
            let mut end = None;
            for (k, c) in rest.char_indices().skip(1) {
                match (esc, c) {
                    (true, _) => esc = false,
                    (_, '\\') => esc = true,
                    (_, '"') => {
                        end = Some(k);
                        break;
                    }
                    _ => {}
                }
            }
            let Some(e) = end else { break };
            if let Ok(Value::String(t)) = serde_json::from_str::<Value>(&rest[..=e]) {
                if let Some(t) = text(&Value::String(t), 200) {
                    p.plan.push(t);
                }
            }
            rest = &rest[e + 1..];
        }
        p.plan.truncate(MAX_STEPS + 2);
    }
    if let Some(i) = after_key(answer, "name", 0).filter(|i| answer[*i..].starts_with('"')) {
        if let Some((_, v)) = complete_value_str(answer, i) {
            p.name = text(&v, 100);
        }
    }
    let mut after_when = 0;
    if let Some(i) = after_key(answer, "when", 0).filter(|i| answer[*i..].starts_with('{')) {
        if let Some((end, v)) = complete_value(answer, i) {
            p.trigger = trigger_from(&v);
            after_when = end;
        }
    }
    // The steps: every finished object of every `"then"` array (a model sometimes writes the plan
    // into a first one), in order.
    let mut from = after_when;
    while let Some(i) = after_key(answer, "then", from) {
        from = i;
        if !answer[i..].starts_with('[') {
            continue;
        }
        let mut pos = i + 1;
        loop {
            let rest = &answer[pos..];
            let skip = rest.len() - rest.trim_start_matches([' ', '\n', '\r', '\t', ',']).len();
            pos += skip;
            if !answer[pos..].starts_with('{') {
                if answer[pos..].starts_with('"') {
                    // A plain string in the list: skip it.
                    if let Some((e, _)) = complete_value_str(answer, pos) {
                        pos = e;
                        continue;
                    }
                }
                break;
            }
            let Some((end, v)) = complete_value(answer, pos) else {
                break;
            };
            if p.steps.len() < MAX_STEPS {
                if let Some(step) = step_from(&v) {
                    p.steps.push(step);
                }
            }
            pos = end;
        }
        from = pos.max(i + 1);
    }
    p
}

/// A JSON string that starts at `from`, if its closing quote is there.
fn complete_value_str(s: &str, from: usize) -> Option<(usize, Value)> {
    let mut esc = false;
    for (k, c) in s[from..].char_indices().skip(1) {
        match (esc, c) {
            (true, _) => esc = false,
            (_, '\\') => esc = true,
            (_, '"') => {
                let end = from + k + 1;
                return serde_json::from_str(&s[from..end]).ok().map(|v| (end, v));
            }
            _ => {}
        }
    }
    None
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
        // DESCRIPTIONS_FILE: a JSON array of sentences, written out as a JSON array of prompts.
        if let Ok(path) = std::env::var("DESCRIPTIONS_FILE") {
            let list: Vec<String> =
                serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            let all: Vec<Value> = list
                .iter()
                .map(|d| {
                    let (system, user) = prompt(d, &known, Some("German"));
                    json!({"system": system, "user": user})
                })
                .collect();
            std::fs::write(
                std::env::var("PROMPTS_OUT").unwrap(),
                serde_json::to_string(&all).unwrap(),
            )
            .unwrap();
            return;
        }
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
    fn a_half_written_answer_gives_what_is_finished() {
        let full = r#"{"name":"Hook","plan":["send the webhook","comment","move"],"when":{"type":"comment_created"},"then":[{"type":"send_webhook","url":"","text":"t"},{"type":"create_comment","content":"Sent for processing."},{"type":"set_stage","stage":"In Pro"#;
        let p = progress(full);
        assert_eq!(p.plan.len(), 3);
        assert_eq!(p.name.as_deref(), Some("Hook"));
        assert_eq!(p.trigger.as_ref().unwrap().0, "comment_created");
        let kinds: Vec<&str> = p.steps.iter().map(|s| s.action_type.as_str()).collect();
        assert_eq!(kinds, ["send_webhook", "create_comment"]);
        assert_eq!(progress(r#"{"plan":["a","b"#).plan, ["a"]);
        assert_eq!(
            progress(r#"{"plan":["a"],"when":{"type":"comm"#).trigger,
            None
        );
        // a model that copies the plan into a first "then"
        let odd = r#"{"plan":["a"],"when":{"type":"manual"},"then":["a"],"then":[{"type":"create_comment","content":"x"}]}"#;
        assert_eq!(progress(odd).steps.len(), 1);
        // and the whole answer gives what `parse` gives
        let whole = format!("{full}gress\"}}]}}");
        assert_eq!(
            progress(&whole).steps.len(),
            parse(&whole).unwrap().steps.len()
        );
    }

    #[test]
    fn reads_a_rule_in_lines() {
        let a = "NAME: Comment to webhook\nWHEN: comment_created\nTHEN: send_webhook url=\"\" text=\"test\"\nTHEN: create_comment content=\"Sent for \"processing\".\"\n- THEN: set_stage stage=\"In Progress\"\nTHEN: condition field=\"Priority\" operator=\"equals\" value=\"High\"\nTHEN: else_branch\nTHEN: send_webhook url=\"https://e.com/h\" method=\"put\" header=\"X-Token: abc\" wait=false";
        let d = parse(a).unwrap();
        assert_eq!(d.name, "Comment to webhook");
        assert_eq!(d.trigger_type, "comment_created");
        let kinds: Vec<&str> = d.steps.iter().map(|s| s.action_type.as_str()).collect();
        assert_eq!(
            kinds,
            [
                "send_webhook",
                "create_comment",
                "set_stage",
                "condition",
                "else_branch",
                "send_webhook"
            ]
        );
        assert_eq!(d.steps[1].config["content"], "Sent for \"processing\".");
        assert_eq!(d.steps[5].config["method"], "PUT");
        assert_eq!(d.steps[5].config["headers"][0]["value"], "abc");
        assert_eq!(d.steps[5].config["wait"], false);
        let s = parse("WHEN: scheduled every=\"week\" weekday=0 at=\"09:00\"\nTHEN: create_comment content=\"hi\"").unwrap();
        assert_eq!(s.trigger_config["weekday"], 0);
        let p = progress("NAME: x\nWHEN: manual\nTHEN: create_comment content=\"a\"\nTHEN: set_stage stage=\"In Pro");
        assert_eq!(p.steps.len(), 1);
        assert!(p.trigger.is_some());
    }

    fn demo_known() -> Known {
        Known {
            stages: vec!["To do".into(), "In Progress".into(), "Done".into()],
            fields: vec![KnownField {
                name: "Priority".into(),
                options: vec!["High".into(), "Medium".into(), "Low".into()],
            }],
            people: vec!["Anna Meyer".into(), "Tom Weber".into()],
        }
    }

    #[test]
    fn sentences_are_read_into_a_trigger_and_steps() {
        let cases: [(&str, Option<&str>, &[&str]); 19] = [
            ("wenn ein kommentar hinzugefügt wird soll ein webhook gesendet werden mit dem json payload des issues und test string und danach einen kommentar setzen, zur bearbeitung gesendet und dann noch auf in progress schieben und wenn der benutzer Anna Meyer ist dann soll dieser auch noch in den kommentaren getaggt werden, falls nicht dann auf Done schieben", Some("comment_created"), &["send_webhook", "create_comment", "set_stage", "condition", "create_comment", "else_branch", "set_stage"]),
            ("wenn sich die priorität ändert schreibe ins log dass sie geändert wurde", Some("field_updated"), &["log_action"]),
            ("bei neuem issue: kopiere es und schreib einen kommentar mit dem hinweis dass es kopiert wurde", Some("card_created"), &["clone_card", "create_comment"]),
            ("wenn jemand von einem issue entfernt wird, kommentar schreiben dass niemand zuständig ist", Some("assignee_removed"), &["create_comment"]),
            ("when an issue is created, if the priority is Low move it to To do otherwise move it to In Progress", Some("card_created"), &["condition", "set_stage", "else_branch", "set_stage"]),
            ("wenn ein kommentar hinzugefügt wird soll ein webhook gesendet werden mit dem json payload des issues und test string und danach einen kommentar setzen, denke dir was gutes aus wie zur bearbeitung gesendet und dann noch auf in progress schieben", Some("comment_created"), &["send_webhook", "create_comment", "set_stage"]),
            ("Wenn ein Issue nach Done verschoben wird: nur wenn die Priorität High ist, Tom zuweisen und kommentieren \"Bitte prüfen\", sonst nur einen Kommentar \"Fertig\" schreiben", Some("stage_changed"), &["condition", "change_assignee", "create_comment", "else_branch", "create_comment"]),
            ("jeden Montag um 9 Uhr alle Issues in In Progress mit einem Kommentar an ein Update erinnern", Some("scheduled"), &["create_comment"]),
            ("wenn ein neues Issue erstellt wird, Anna zuweisen und eine Mail an Tom schicken mit dem Betreff Neues Issue", Some("card_created"), &["change_assignee", "send_email"]),
            ("when a issue is moved to Done create a sub-task called Review and send a webhook to https://example.com/done", Some("stage_changed"), &["create_sub_card", "send_webhook"]),
            ("wenn jemand zugewiesen wird, setze den status auf In Progress und schreibe einen kommentar dass die arbeit begonnen hat", Some("assignee_added"), &["set_stage", "create_comment"]),
            ("wenn die Priorität auf High geändert wird, Tom zuweisen, eine Mail an Anna senden und einen Kommentar schreiben dass es dringend ist", Some("field_updated"), &["change_assignee", "send_email", "create_comment"]),
            ("einen Tag vor dem Fälligkeitsdatum einen Kommentar Erinnerung schreiben und Anna per Mail informieren", Some("date_arrives"), &["create_comment", "send_email"]),
            ("wenn ein issue auf done geht, kopiere es und verlinke es als blockiert durch WORK-12", Some("stage_changed"), &["clone_card", "link_issues"]),
            ("wnn ein komentar geschriben wird, setz den staus auf to do", Some("comment_created"), &["set_stage"]),
            ("manuell: setze Priorität auf High, weise Tom zu und schreibe in den Log Eskaliert", Some("manual"), &["set_field", "change_assignee", "log_action"]),
            ("jeden Tag um 8 Uhr eine Mail an Anna schicken dass noch offene Aufgaben da sind", Some("scheduled"), &["send_email"]),
            ("wenn ein issue erstellt wird und die priorität high ist dann sende einen webhook mit dem issue an https://hooks.example.com/x mit methode PUT und schreibe einen kommentar", Some("card_created"), &["condition", "send_webhook", "create_comment"]),
            ("wenn jemand kommentiert, den Status auf Done setzen, sonst nichts", Some("comment_created"), &["set_stage"]),
        ];
        let known = demo_known();
        let mut bad = Vec::new();
        for (i, (text, trigger, steps)) in cases.iter().enumerate() {
            let sk = skeleton(text, &known);
            if sk.trigger != *trigger || sk.steps != *steps {
                bad.push(format!(
                    "#{i}: {:?} {:?} (want {:?} {:?})",
                    sk.trigger, sk.steps, trigger, steps
                ));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// The model's answer, read, brought into line with the sentence and filled in from it.
    fn pipeline(sentence: &str, answer: &str) -> DraftRule {
        let known = demo_known();
        let sk = skeleton(sentence, &known);
        let d = parse_with(answer, &sk).unwrap();
        refine(reconcile(d, &sk), sentence, &known, &sk)
    }

    #[test]
    fn a_condition_on_the_status_splits_the_rule() {
        let sentence = "Wenn ein Kommentar hinzugefügt wird: falls der Status Done ist, schiebe das Issue zurück nach In Progress und kommentiere \"Wieder geöffnet\", andernfalls kommentiere \"Danke für die Rückmeldung\"";
        let sk = skeleton(sentence, &demo_known());
        assert_eq!(
            sk.steps,
            [
                "condition",
                "set_stage",
                "create_comment",
                "else_branch",
                "create_comment"
            ]
        );
        // What the small model answers to it: no condition, the first status it read.
        let d = pipeline(
            sentence,
            "WHEN: comment_created\nTHEN: set_stage stage=\"Done\"\nTHEN: create_comment content=\"Wieder geöffnet\"\nTHEN: create_comment content=\"Danke für die Rückmeldung\"",
        );
        let types: Vec<&str> = d.steps.iter().map(|s| s.action_type.as_str()).collect();
        assert_eq!(types, sk.steps);
        assert_eq!(d.steps[0].config["field"], "stage");
        assert_eq!(d.steps[0].config["value"], "Done");
        assert_eq!(d.steps[1].config["stage"], "In Progress");
    }

    #[test]
    fn values_the_sentence_states_are_put_in() {
        // a weekday and a time
        let d = pipeline(
            "jede Woche am Freitag um 16 Uhr eine Mail an Tom senden",
            "NAME: <short name>\nWHEN: scheduled every=\"Friday\" at=\"08:00\"\nTHEN: send_email to=\"<person>\" subject=\"Update\" body=\"<text>\"",
        );
        assert_eq!(d.name, "New rule");
        assert_eq!(d.trigger_config["every"], "week");
        assert_eq!(d.trigger_config["weekday"], 4);
        assert_eq!(d.trigger_config["at"], "16:00");
        assert_eq!(d.steps[0].config["to"], "Tom");
        assert!(d.steps[0].config.get("body").is_none());
        // a month, a day of it, the status it runs for
        let d = pipeline(
            "every month on the 1st create a sub-task called Monthly review for all issues in To do",
            "WHEN: scheduled every=\"week\" weekday=0 at=\"08:00\"\nTHEN: create_sub_card title=\"Monthly review\"",
        );
        assert_eq!(d.trigger_config["every"], "month");
        assert_eq!(d.trigger_config["day"], 1);
        assert_eq!(d.trigger_config["stage"], "To do");
        assert!(d.trigger_config.get("weekday").is_none());
        // two status steps take the two statuses in the order of the sentence
        let d = pipeline(
            "when an issue is created, if the priority is Low move it to To do otherwise move it to In Progress",
            "WHEN: card_created\nTHEN: condition field=\"Priority\" operator=\"equals\" value=\"Low\"\nTHEN: set_stage stage=\"To do\"\nTHEN: else_branch\nTHEN: set_stage stage=\"To do\"",
        );
        assert_eq!(d.steps[1].config["stage"], "To do");
        assert_eq!(d.steps[3].config["stage"], "In Progress");
        // an offset before a date
        let d = pipeline(
            "zwei Tage vor dem Fälligkeitsdatum eine Mail an Tom und einen Kommentar Bald fällig",
            "WHEN: date_arrives field=\"<date field>\" offset_minutes=0\nTHEN: send_email to=\"Tom\" subject=\"x\" body=\"y\"\nTHEN: create_comment content=\"Bald fällig\"",
        );
        assert_eq!(d.trigger_config["offset_minutes"], -2880);
        // an address and a method are the sentence's, never the model's
        let d = pipeline(
            "wenn ein kommentar erstellt wird sende den webhook an https://a.b/c mit methode DELETE",
            "WHEN: comment_created\nTHEN: send_webhook url=\"https://your-tool.com/x\" text=\"DELETE\"",
        );
        assert_eq!(d.steps[0].config["url"], "https://a.b/c");
        assert_eq!(d.steps[0].config["method"], "DELETE");
        let d = pipeline(
            "wenn ein kommentar erstellt wird sende einen webhook",
            "WHEN: comment_created\nTHEN: send_webhook url=\"https://invented.example/x\"",
        );
        assert_eq!(d.steps[0].config["url"], "");
        assert!(d.steps[0].config.get("text").is_none());
        // the text is the sentence's: a test string, or a quoted text
        let d = pipeline(
            "wenn ein kommentar hinzugefügt wird soll ein webhook gesendet werden mit dem json payload des issues und test string und danach einen kommentar setzen",
            "WHEN: comment_created\nTHEN: send_webhook url=\"\" text=\"Thanks for the comment!\"\nTHEN: create_comment content=\"Zur Bearbeitung gesendet\"",
        );
        assert_eq!(d.steps[0].config["text"], "test");
        let d = pipeline(
            "wenn ein kommentar erstellt wird sende einen webhook mit dem text \"hallo welt\"",
            "WHEN: comment_created\nTHEN: send_webhook url=\"\" text=\"x\"",
        );
        assert_eq!(d.steps[0].config["text"], "hallo welt");
        // a field trigger written with the wrong keys
        let d = pipeline(
            "wenn die Priorität auf High geändert wird, Tom zuweisen",
            "WHEN: field_updated field=\"Priority\" operator=\"equals\" value=\"High\"\nTHEN: change_assignee add=\"Tom\"",
        );
        assert_eq!(d.trigger_config["to"], "High");
        assert!(d.trigger_config.get("operator").is_none());
        // a link
        let d = pipeline(
            "wenn ein issue nach Done verschoben wird, verlinke es mit WORK-5 als duplicate und sende eine mail an Tom",
            "WHEN: stage_changed to=\"Done\"\nTHEN: link_issues link_type=\"blocks\" issue_key=\"WORK-12\"\nTHEN: send_email to=\"Tom\" subject=\"a\" body=\"b\"",
        );
        assert_eq!(d.steps[0].config["issue_key"], "WORK-5");
        assert_eq!(d.steps[0].config["link_type"], "duplicates");
        // a step the model dropped is told, and the trigger is the sentence's
        let d = pipeline(
            "wenn ein kommentar hinzugefügt wird soll ein webhook gesendet werden und danach auf in progress schieben",
            "WHEN: card_created\nTHEN: send_webhook url=\"\"",
        );
        assert_eq!(d.trigger_type, "comment_created");
        assert_eq!(d.left_out, ["a set_stage step"]);
    }

    #[test]
    fn what_the_model_leaves_out_is_put_back_in_order() {
        let kinds = |d: &DraftRule| -> Vec<String> {
            d.steps.iter().map(|s| s.action_type.clone()).collect()
        };
        // the otherwise went missing
        let d = pipeline(
            "manuell: wenn die Priorität High ist weise Tom zu und schreibe ein Kommentar, sonst klone das issue und verlinke es mit WORK-9",
            "WHEN: manual\nTHEN: condition field=\"Priority\" operator=\"equals\" value=\"High\"\nTHEN: change_assignee add=\"Tom\"\nTHEN: create_comment content=\"x\"\nTHEN: clone_card\nTHEN: link_issues link_type=\"blocks\" issue_key=\"WORK-9\"",
        );
        assert_eq!(
            kinds(&d),
            [
                "condition",
                "change_assignee",
                "create_comment",
                "else_branch",
                "clone_card",
                "link_issues"
            ]
        );
        // a wrong trigger and a dropped condition
        let d = pipeline(
            "wenn ein issue erstellt wird und die priorität High ist, weise anna zu und kommentiere willkommen",
            "WHEN: stage_changed to=\"Done\"\nTHEN: change_assignee add=\"Anna\"\nTHEN: create_comment content=\"Willkommen\"",
        );
        assert_eq!(d.trigger_type, "card_created");
        assert_eq!(
            kinds(&d),
            ["condition", "change_assignee", "create_comment"]
        );
        // a comment that was forgotten
        let d = pipeline(
            "bei neuem issue: kopiere es und schreib einen kommentar mit dem hinweis dass es kopiert wurde",
            "WHEN: card_created\nTHEN: clone_card",
        );
        assert_eq!(kinds(&d), ["clone_card", "create_comment"]);
    }

    #[test]
    fn deleting_watching_and_logging_work_are_understood() {
        let kinds = |d: &DraftRule| {
            d.steps
                .iter()
                .map(|s| s.action_type.clone())
                .collect::<Vec<_>>()
        };
        let d = pipeline(
            "wenn ein issue erstellt wird, füge anna als beobachter hinzu, erfasse 30 minuten arbeitszeit und lösche den vorgang",
            "WHEN: card_created\nTHEN: manage_watchers add=\"Anna\"\nTHEN: log_work hours=\"0,5\"\nTHEN: delete_issue",
        );
        assert_eq!(kinds(&d), ["manage_watchers", "log_work", "delete_issue"]);
        assert_eq!(d.steps[1].config["minutes"], 30);
        let d = pipeline(
            "wenn ein issue erstellt wird, füge die meldende person als beobachter hinzu",
            "WHEN: card_created\nTHEN: manage_watchers add=\"{{issue.reporter}}\"",
        );
        assert_eq!(d.steps[0].config["add"], "reporter");
        // Deleting that nobody asked for is dropped.
        let d = pipeline(
            "when an issue is created log work of one hour",
            "WHEN: card_created\nTHEN: log_work hours=\"1\"\nTHEN: delete_issue",
        );
        assert_eq!(kinds(&d), ["log_work"]);
    }

    #[test]
    fn a_long_description_keeps_what_the_model_wrote() {
        let text = "Die Hauptregel startet beim Trigger Issue created, gefiltert auf die Issue-Typen Story, Task und Bug. Zuerst prüft eine Bedingung, ob das Feld Labels das Label auto-triaged noch nicht enthält. Danach klassifiziert ein If/Else-Block den Quellkanal: Portal-Tickets erhalten das Label channel-portal, E-Mail-Tickets channel-email und Monitoring-Webhooks channel-alert.";
        let d = pipeline(
            text,
            "WHEN: card_created\nTHEN: condition field=\"Labels\" operator=\"not_contains\" value=\"auto-triaged\"\nTHEN: set_field field=\"Labels\" value=\"channel-portal\"",
        );
        let kinds: Vec<_> = d.steps.iter().map(|s| s.action_type.as_str()).collect();
        assert_eq!(kinds, ["condition", "set_field"]);
        assert!(left_out(text, &Known::default(), &d).is_empty());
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
            "delete_issue",
            "manage_watchers",
            "log_work",
        ] {
            assert!(system.contains(t), "{t} missing from the reference");
        }
        assert!(system.contains("Statuses: (none)"));
        assert!(system.contains("EXAMPLE 3"));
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
