//! The use cases of the AI writing menu: each has a task, the exact shape of the answer and a short
//! example. A small model follows an example far better than a description, so every template
//! shows one. The example is about something else than any real issue, so nothing leaks from it.

/// A named job for `write`. The id is what the editor sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Continue,
    Summarize,
    UserStory,
    Acceptance,
    Subtasks,
    EdgeCases,
    TestCases,
    BugReport,
    ReleaseNotes,
    StatusUpdate,
    MeetingActions,
    Simple,
}

impl Template {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "continue" => Self::Continue,
            "summarize" => Self::Summarize,
            "user_story" => Self::UserStory,
            "acceptance" => Self::Acceptance,
            "subtasks" => Self::Subtasks,
            "edge_cases" => Self::EdgeCases,
            "test_cases" => Self::TestCases,
            "bug_report" => Self::BugReport,
            "release_notes" => Self::ReleaseNotes,
            "status_update" => Self::StatusUpdate,
            "meeting_actions" => Self::MeetingActions,
            "simple" => Self::Simple,
            _ => return None,
        })
    }

    /// The instruction, with the shape and an example of the answer.
    pub fn instruction(self) -> &'static str {
        match self {
            Self::Continue => "Continue the TEXT where it stops: write only what comes next (one to three paragraphs or list items), \
in the same language, tone and formatting. Do not repeat the text and do not conclude it with a summary.",
            Self::Summarize => "Turn the TEXT (rough notes) into a clear description. Shape: first one or two sentences that say what and why, \
then the heading **Details** with a bullet list of the facts from the notes, and the heading **Open questions** with a bullet list only if the notes leave something open. \
Example:\nThe export fails for boards with more than 200 cards, so the weekly report cannot be sent.\n\n**Details**\n- Fails after about 30 seconds\n- Smaller boards work\n\n**Open questions**\n- Is there a size limit on purpose?",
            Self::UserStory => "Write a user story from the TEXT. Shape: one sentence \"As a <who>, I want <what>, so that <why>.\", then the heading **Acceptance criteria** and three to six bullets, each a checkable statement. \
Where who, what or why is not given, write a short placeholder in square brackets such as [role]. \
Example:\nAs a project lead, I want to export a board as a PDF, so that I can bring it to the weekly meeting.\n\n**Acceptance criteria**\n- The board menu has an Export as PDF entry\n- The PDF shows every column and card title\n- A board with 200 cards exports in under 30 seconds",
            Self::Acceptance => "Write acceptance criteria for the TEXT. Shape: the heading **Acceptance criteria**, then four to eight bullets. Each bullet is one statement a tester can check with yes or no, \
written as \"Given <state>, when <action>, then <result>\" or as a plain testable sentence. Cover the normal case, an error case and who may do it. Use only what the text says or clearly implies. \
Example:\n**Acceptance criteria**\n- Given a signed-in member, when they open the board menu, then Export as PDF is listed\n- Given a board without cards, when they export it, then the PDF has the column titles only\n- Given a viewer, when they open the menu, then the entry is hidden",
            Self::Subtasks => "Break the work in the TEXT down into three to eight subtasks that together finish it, in the order they would be done. \
Shape: one bullet per subtask, each a short imperative title of at most 80 characters, no sentences, no sub-bullets. \
Example:\n- Add the export entry to the board menu\n- Render the columns and cards to a PDF\n- Handle boards with many cards\n- Write tests for the export\n- Describe the export in the help",
            Self::EdgeCases => "List the edge cases and failure cases that should be tested for the TEXT. Shape: the heading **Edge cases**, then bullets grouped under the bold labels \
**Input**, **State**, **Permissions** and **Timing**, leaving out a label that has nothing. Each bullet one short, concrete case. \
Example:\n**Edge cases**\n\n**Input**\n- Empty title\n- Title with 300 characters\n\n**Permissions**\n- A viewer opens the same page",
            Self::TestCases => "Write test cases for the TEXT. Shape: four to six cases, each a bullet that starts with a bold name and then continues with \"Steps:\" (short, numbered inline as 1) 2) 3)) and \"Expected:\" (one sentence). \
Example:\n- **Export a small board** Steps: 1) open a board with 3 cards 2) choose Export as PDF. Expected: a PDF with all 3 cards downloads.",
            Self::BugReport => "Write a bug report from the TEXT. Shape: the bold headings **Summary** (one sentence), **Steps to reproduce** (numbered), **Expected result**, **Actual result** and **Environment**. \
Use only what the text says; where it does not say, write a short placeholder in square brackets such as [browser version]. \
Example:\n**Summary**\nSaving a card with an empty title shows no error.\n\n**Steps to reproduce**\n1. Open any card\n2. Clear the title\n3. Press Save\n\n**Expected result**\nA message says the title is required.\n\n**Actual result**\nNothing happens.\n\n**Environment**\n[browser version]",
            Self::ReleaseNotes => "Write release notes from the TEXT for the people who use the product, not for developers. Shape: the bold headings **New**, **Improved** and **Fixed**, each with bullets, leaving out a heading that has nothing. \
Every bullet one sentence in plain words that says what a person can do or no longer suffers from; no ticket numbers, no internal names. \
Example:\n**New**\n- You can export a board as a PDF.\n\n**Fixed**\n- Cards no longer jump back to the old column after a drag.",
            Self::StatusUpdate => "Write a short status update from the TEXT for people who are not in the team. Shape: one sentence with the overall state, then the bold headings **Done**, **In progress**, **Risks and blockers** and **Next**, each with one to four bullets, leaving out a heading that has nothing. \
Say plainly when something is late. Do not invent progress or dates. \
Example:\nOn track, with one open risk.\n\n**Done**\n- PDF export is finished\n\n**Risks and blockers**\n- Large boards are still slow\n\n**Next**\n- Speed up large exports",
            Self::MeetingActions => "Find the decisions and the action items in the TEXT (meeting notes). Shape: the heading **Decisions** with bullets, then the heading **Action items** with one bullet per item in the form \"<what> (owner: <name>, due: <date>)\"; write only the owner and the due date the text names, leave the brackets out when it names none. \
Leave a heading out when the text has nothing for it. \
Example:\n**Decisions**\n- Export ships in the next release\n\n**Action items**\n- Send the layout to the client (owner: Sam, due: Friday)\n- Check the size limit",
            Self::Simple => "Explain the TEXT in simple, plain words that a colleague from another team understands. Short sentences, no jargon, no abbreviations unless you explain them; keep every fact. \
Shape: two to five sentences, or a short bullet list if the text is a list.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_has_a_shape_and_an_example() {
        for id in [
            "continue",
            "summarize",
            "user_story",
            "acceptance",
            "subtasks",
            "edge_cases",
            "test_cases",
            "bug_report",
            "release_notes",
            "status_update",
            "meeting_actions",
            "simple",
        ] {
            let t = Template::parse(id).expect(id);
            let text = t.instruction();
            assert!(text.len() > 80, "{id}");
            if t != Template::Continue && t != Template::Simple {
                assert!(text.contains("Example:"), "{id} has no example");
            }
        }
        assert!(Template::parse("nope").is_none());
    }
}

/// The prompt that asks the model what to do with a text: a few short instructions that fit this
/// very text, for the "suggested" part of the writing menu.
pub fn suggestions_prompt(text: &str, kind: &str, language: Option<&str>) -> (String, String) {
    let lang = language.unwrap_or("the language of the TEXT");
    let what = match kind {
        "page" => "a wiki page",
        "comment" => "a comment",
        _ => "an issue description",
    };
    let system = format!(
        "{}\n\nTask: the TEXT is {what}. Suggest four different things an editor could ask an AI to do with it, \
that fit exactly this text (what is missing, unclear or could be added). One instruction per line, \
an order such as \"List the open questions\", at most eight words, in {lang}, no numbering, no quotes, \
no explanation. Write the instructions in the language of the TEXT: a German TEXT gets German instructions (for example \"Nenne die offenen Fragen\"). Do not repeat the TEXT.",
        super::ai::BASE_RULES
    );
    (system, super::ai::fenced("TEXT", text))
}

/// The instructions in the model's answer: one per line, cleaned of bullets and numbers, short,
/// different from each other; at most four.
pub fn parse_suggestions(answer: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in answer.lines() {
        let t = line
            .trim()
            .trim_start_matches(|c: char| {
                c.is_ascii_digit() || matches!(c, '-' | '*' | '.' | ')' | '•' | ' ')
            })
            .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '“' | '”' | ' '))
            .trim_end_matches(|c: char| matches!(c, '.' | '"' | '“' | '”' | ' '))
            .to_owned();
        let words = t.split_whitespace().count();
        if t.is_empty()
            || t.ends_with(':')
            || !(2..=10).contains(&words)
            || t.chars().count() > 80
            || out.iter().any(|o| o.eq_ignore_ascii_case(&t))
        {
            continue;
        }
        out.push(t);
        if out.len() == 4 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod suggestion_tests {
    use super::parse_suggestions;

    #[test]
    fn reads_one_instruction_per_line() {
        let got = parse_suggestions(
            "Here are ideas:\n1. List the open questions\n- \"Add a rollback plan\".\n* List the open questions\n\nx\nA very long line that goes on and on and on and on and on and on and on and on and on and on",
        );
        assert_eq!(got, vec!["List the open questions", "Add a rollback plan"]);
    }
}
