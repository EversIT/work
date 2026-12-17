# Automations

An automation is a rule that does work for you: _when_ something happens to an issue, _then_ work moves it, assigns
it, comments, creates another issue, calls a web address or sends an e-mail. Use them for the routine steps nobody
should have to remember.

Where to open them:

- Rules of **one project**: **Project settings → Automation**. They run only for issues of that project.
- Rules for the **whole workspace**: **Workspace settings → Automations**. The table has a **Scope** column that shows where each rule applies. A project's list also says how many workspace rules apply to it.

Automations act without the permission checks of single lists, so only **admins** can create and change them. See [People and access](/access).

## The list of rules

The table shows each rule's **Name**, its **Rule** (the trigger and the actions in short), its **Scope** and an **Enabled** switch. The **Manage** menu of a row offers:

| Entry                                        | What it does                                             |
| -------------------------------------------- | -------------------------------------------------------- |
| **Edit**                                     | Opens the rule in the builder.                           |
| **Runs**                                     | Shows the history of the rule (see below).               |
| **Create webhook URL** / **New webhook URL** | Only for the **Incoming webhook** trigger.               |
| **Signing secret**                           | Shows the key that signs outgoing webhooks of this rule. |
| **Delete**                                   | Deletes the rule after you confirm.                      |

**New automation** opens the builder. **Create with AI** asks you to describe the rule in a sentence, for example
_when an issue is created, assign it to Anna and comment "Welcome"_. The draft opens in the builder, where you check
every step before you save it. It understands the usual ways to say a trigger and an action; if it cannot, it says
so and tells you how to start the sentence.

## Building a rule

Give the rule a **Rule name**, choose **When** it should run and add actions under **Then**.

1. Pick the **Trigger** and, if the trigger has them, its settings.
2. Under **Applies to** (the rule's settings) you can limit a project rule to one **List**; the default is **All lists**.
3. Take an action from the palette on the left and drop it on the line, or click it to add it at the end. You can have 1 to 20 actions.
4. Click a box to set it up. Drag the handle of an action to change the order, or use **Move up** and **Move down**. **Remove step** deletes one.
5. Switch the rule **On** and **Save**.

The bar at the top has **Explain this rule**, which says in one sentence what the rule does.

## Triggers

| Trigger              | Runs when                                                                                |
| -------------------- | ---------------------------------------------------------------------------------------- |
| **Issue created**    | A new issue appears.                                                                     |
| **Field updated**    | A field changes. Optionally only a given **Field**, and only **From** or **To** a value. |
| **Stage changed**    | An issue changes its status. Optionally only **From** or **To** chosen statuses.         |
| **Comment created**  | Someone comments.                                                                        |
| **Comment edited**   | A comment is edited.                                                                     |
| **Comment deleted**  | A comment is deleted.                                                                    |
| **Issue deleted**    | An issue is deleted.                                                                     |
| **File attached**    | A file is added to an issue.                                                             |
| **File removed**     | A file is taken off an issue.                                                            |
| **Assignee added**   | Someone is assigned. Optionally only a chosen **User**.                                  |
| **Assignee removed** | Someone is unassigned. Optionally only a chosen **User**.                                |
| **Incoming webhook** | Another system calls the rule's secret address.                                          |
| **Date arrives**     | The moment of a date field is reached.                                                   |

The settings of a trigger are the only conditions a rule has: a rule runs for every event that fits them. There is no
separate if-then step inside the actions.

**Date arrives** takes a **Date field** and **Hours before (-) or after (+) the date**. It runs once when the moment
is reached, and again if the date is moved. Dates without a time count as 00:00 UTC.

### Incoming webhook

Choose **Create webhook URL** in the **Manage** menu. The address is shown once; treat it like a password. If it is
lost or leaked, **New webhook URL** makes a new one and the old one stops working at once. Send an HTTP POST with a
JSON body to it. Include `card_id` in the body to let the actions act on an issue; without it, actions that need an
issue fail. The body is limited to 64 KB, and the address answers with "accepted" while the rule runs in the
background. Calls are rate-limited per address and per sender.

## Actions

| Action                | What it does                                                                               |
| --------------------- | ------------------------------------------------------------------------------------------ |
| **Set a field**       | Sets a **Field** to a **Value**.                                                           |
| **Set stage**         | Moves the issue to a **Stage** (a status of the issue's own project).                      |
| **Change assignee**   | **Add** and/or **Remove** people on the issue.                                             |
| **Create a comment**  | Adds a **Comment** to the issue.                                                           |
| **Create an issue**   | Creates an issue in a **List** with an **Issue summary**, optionally in a given **Stage**. |
| **Create a sub-task** | Creates a child issue of the triggering issue.                                             |
| **Send a webhook**    | Calls a **URL** with a signed JSON **Payload** (see below).                                |
| **Send an e-mail**    | Sends a message to a person (**To**) with a **Subject** and a **Message**.                 |

Actions run in order. If one fails, the run stops there and is marked as failed.

### Placeholders

Texts and values of actions can contain placeholders: a path to a value of the triggering issue, written between
double braces. They are plain lookups, never code. The builder shows the list next to the field. The main ones:

- The issue: its key, summary, status, type, priority, assignee, reporter, due date and every field by its slug. Placeholders starting with `issue.` are a short form of `trigger.issue.`.
- Who did it (`trigger.actor.name`), the link to the issue (`trigger.card.url`) and the time of the run (`trigger.at`).
- What changed (`trigger.change.field`, `trigger.change.from`, `trigger.change.to`), a comment's text (`trigger.comment.text`) and a file's name (`trigger.file.name`).

For an **Incoming webhook**, the fields of the call's body are available below `trigger.body`.

### Webhooks and e-mail

An outgoing webhook is a POST with a JSON envelope. Every call carries the headers `X-Work-Event`,
`X-Work-Delivery` (the run) and `X-Work-Signature`, which is `sha256=` followed by the HMAC-SHA256 of the body with the
rule's **Signing secret**. Verify it on your server. A target that has its own format, such as a Discord webhook, needs
the payload as is: switch on **Send the payload as is** and write the body the target expects.

An e-mail goes to a member of the project (by name or address). If the instance has no mail set up, the run fails; see
[Configuration](/CONFIGURATION).

## Two examples

**Welcome new issues.** Trigger **Issue created**. Actions: **Change assignee** with the person who triages, then
**Create a comment** saying who looks at it.

**Tell the channel when work is done.** Trigger **Stage changed**, **To** the status _Done_. Action **Send a webhook**
to the address of your chat tool, with **Send the payload as is** on and a body that uses the issue's key, summary and
link placeholders.

## Run history

**Runs** in the **Manage** menu lists the last 50 runs of a rule with their status, time and, for a failed run, the
reason in plain words, for example that a webhook address is private or that the person who created the rule has lost
access. **Summarize failures** gives an overview of why runs failed.

## Limits and safety

- A rule runs as the person who last saved it, and only while that person is still a member of the project with the member role or higher. If they leave, runs fail until an admin opens the rule and saves it again.
- A rule that triggers another rule is followed for three levels at most. Rules cannot loop forever.
- Outgoing webhook addresses must be public `https://` addresses. Redirects are not followed and a call times out after 10 seconds. The target must answer with a success status. A payload may be 256 KB at most.
- An administrator can relax this with `WORK_WEBHOOK_ALLOW_HTTP` (plain `http://`) and `WORK_WEBHOOK_ALLOW_PRIVATE` (internal addresses; for local development only). See [Configuration](/CONFIGURATION).
- E-mail goes to project members only, unless an administrator sets `WORK_ALLOW_EXTERNAL_EMAIL`. One rule may send 20 e-mails per hour. A message may be 20,000 characters long.

Next: [People and access](/access), [Service desks](/service-desk), [Using the API](/api).
