# Working with issues

An issue is one piece of work: a task, a bug, a story. It has a key such as `ACME-12`, a status, an assignee and
whatever else your team tracks. Issues open in a panel over the board, list or search result, and on a page of their
own at `/browse/ACME-12` (use **Copy link** to share it).

![An issue](/screenshots/issue.png)

## Create an issue

Choose **Create** in the top bar, or **Create issue** in a column of the board or a section of the backlog.

1. Pick the **Project** (not asked when you create from inside a project) and the **Issue type**.
2. Write the **Summary**. Other fields of the type follow, such as **Description**, **Assignee**, **Priority**,
   **Labels**, **Story points** and **Due date**. Required fields are marked with an asterisk. **Reporter** is you.
3. **Assign to me** fills the assignee with yourself.
4. Choose **Create**. A message shows the key. Tick **Create another issue** to stay in the dialog.

While you type the summary, work may suggest similar issues if the [AI assistant](/ai) is switched on. Issues created
from a column start in that column, and from a sprint of the backlog in that sprint.

You need the **Member** role to create and edit issues; **Viewer**s see them but cannot change anything
([People and access](/access)).

## Edit and move

Click the summary to rewrite it; Enter or leaving the field saves it, Escape takes the change back. The **Details**
panel on the right holds the other fields. Text, number and date fields save when you leave them, choices as soon as
you pick one. In a Scrum project it also has **Sprint**, where you choose
a sprint or the **Backlog**.

The status button above **Details** shows the current status. Click it and pick another one. If the project's workflow
allows no move from there, it says so. Moving an issue also works by dragging it on the
[board](/projects).

| Field type                          | How you edit it                                |
| ----------------------------------- | ---------------------------------------------- |
| Text, number, date                  | Type in place                                  |
| Dropdown, **Labels**                | Choose from the options; labels can be several |
| **User** (for example **Assignee**) | Choose a person from the workspace             |
| **Rich text**                       | The editor described below                     |

Which fields show depends on the issue type and on **Project settings → Fields**. See
[How work is organised](/concepts#issues-types-and-fields).

## Description

The description is a rich-text editor. Its toolbar offers text style (text and headings), bold, italic, underline,
strikethrough, inline code, text and background colour, bulleted, numbered and task lists, alignment, links, tables
and images. Type **@** to mention a person.

Descriptions are edited live: if two people have the same issue open, each sees the other's changes and the editor
says **Also editing** with their names. The editor shows **Live** while it is connected, and **Offline, retrying** if
the connection drops. Changes save by themselves.

With the [AI assistant](/ai) you can improve, shorten or translate a description. Everything it proposes is shown
first and applied only when you choose.

## Child issues

**Add a child issue** below the summary creates an issue under this one, for example a story with sub-tasks. A child
has the type **Sub-task** by default. The **Child issues** section lists them with their progress (**2 of 5 done**);
**Add subtask** creates one by name right there. Sub-tasks cannot have children of their own.

## Checklists

A checklist breaks the work into small steps that need no issue of their own. Use **+ Checklist** in the **Checklists**
section.

- Type in **Add an item …** and press Enter.
- Tick items off; a bar shows the **Progress**. The board card shows the count as 2/5.
- An item can have a **Due date** and an assignee (**Assign**). Drag the handle to reorder.
- The menu of a checklist has **Hide done items**, **Rename** and **Delete**.

Items assigned to you appear in **Tasks** in the top bar, next to your own task lists.

## Attachments

**Attach** adds files to an issue, or drop them on the issue. Images show as thumbnails, and a click opens a viewer with
zoom, previous and next, and **Download**. Text files show their beginning only. Images you put into the description
are listed here too.

The size limit of a file is set by your administrator ([Configuration](/CONFIGURATION)). **Remove** deletes an
attachment.

## Link issues

**Linked work items** connects issues that are related without being parent and child.

1. Choose **Add linked work item**.
2. Pick the **Relationship**: **blocks**, **is blocked by**, **duplicates**, **is duplicated by**, **relates to**,
   **clones** or **is cloned by**.
3. Search by key or summary, pick the issue and choose **Link**.

The other issue shows the opposite relationship, and both histories record the link. Remove a link with the button
beside it. With the AI assistant on, **Similar issues** are offered first and likely duplicates are marked
**Possible duplicate**.

## Comments and mentions

**Activity** at the bottom has three tabs: **All**, **Comments** and **History**.

- Click **Add a comment…**, write, and choose **Comment**. Comments use the same editor as descriptions, and files can
  be attached to them.
- Type **@** and pick a person to mention them. Everyone mentioned is notified ([Notifications](/notifications)).
- Authors can edit their own comments (the pencil icon) and project admins can moderate them; the server decides who
  may edit or delete a given comment.

## History

The **History** tab lists every change: who changed which field and from what to what, and links added or removed. Entries made by an automation say **Automation** instead of a name. The tab **All** mixes
history and comments by time.

## Watch an issue

**Watch** in the top right of the issue means you get notifications about it under **Issues I follow**; the button then
reads **Stop watching**. What you receive, and by e-mail or in the app, is set in your
[account settings](/account).

## More actions

The three dots (**More actions**) hold **Delete**, which removes the issue and its child issues after a confirmation.
**Copy link** is the link icon beside it.

work has no bulk edit: issues are changed one at a time, or by [automations](/automations) and the [API](/api).

## Find issues

- The **Search** box in the top bar finds issues by summary as you type (two characters or more). Enter opens the first
  hit, and typing a whole key such as `ACME-12` and pressing Enter goes straight to that issue.
- Boards and lists have **Search issues**, quick filters and the filter builder; see [Boards, backlog and
  sprints](/projects#find-issues-on-the-board).
- **Filters** in the top bar opens search across the whole organisation. Switch from **Basic** to **Query** to write
  conditions in the query language, described in [Searching with queries](/queries). **Save** a search as a filter,
  star it and **Share with the project**; saved filters are listed as **Starred**, **My filters** and **Shared with me**.

Next: [Searching with queries](/queries), [Notifications](/notifications), [Automations](/automations).
