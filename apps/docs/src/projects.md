# Boards, backlog and sprints

A project shows its issues as a board of columns, and a Scrum project adds a backlog and sprints on top. This page
covers how to read and use them. Open a project from **Projects** in the top bar or from **Your work**; its views are
in the sidebar.

## Kanban and Scrum

You choose the **Template** when you create a project, and it cannot be changed afterwards.

|               | **Kanban (board)**                                        | **Scrum (backlog and sprints)**                |
| ------------- | --------------------------------------------------------- | ---------------------------------------------- |
| Sidebar       | Views only                                                | **Backlog** plus the views                     |
| Board shows   | All issues of the project                                 | Only the issues of the active sprint           |
| Planning      | Continuous: add issues to the board and pull them through | Issues are planned into sprints in the backlog |
| Sprint banner | None                                                      | Name, days left and goal of the active sprint  |

A Kanban project that is opened on **Backlog** says it has no backlog or sprints.

## The board

![The board of a Scrum project](/screenshots/board.png)

Each **column** is a **status**, and each card is an issue showing its type, key, priority, story points, a checklist
count such as 2/5 and the assignee. Click a card to open the issue in a panel. A new project starts with **To Do**,
**In Progress** and **Done**.

### Move issues

Drag a card to another column to change its status. Drop it between two cards to place it there; the place is kept
while the view is sorted by **Manual order**. If the project's workflow limits where an issue may go from a status
(see [Workflow](#statuses-and-the-workflow)), the columns that are not allowed fade out and do not take the card.

In a done column, issues that have been there for about ten days fold away under **Load older**. The board hides
child issues by default (**Hide sub cards** in **View settings**), so only the parent shows as a card.

### Add, rename and move columns

Project admins manage columns right on the board:

- **Add column** at the right end, type a name, **Create column**.
- The menu of a column has **Rename**, **Move left**, **Move right** and **Delete column**. Admins can also drag a
  column by its header.
- A column that still has issues cannot be deleted; move them out first. A project keeps at least one status.

Colours, the order and the **Completes** flag are set in **Project settings → Workflow**.

### Find issues on the board

Above the board:

- **Search issues** narrows by text.
- The round avatars filter by assignee; click one or several. **Only my issues** shows what is assigned to you.
- **All types** filters by issue type.
- **Filters** opens the filter builder: **Add filter**, choose a **Field**, an **Operator** (for example **is**, **is
  not**, **contains**, **is any of**, **is empty**) and a **Value**. The filters are saved with the view.
- **Query** switches to the [query language](/queries). It keeps the query with the view and offers **Open in search**.

work has no swimlanes; use **Group by** in a list or table view instead.

## Views

Besides the board, every project has more views, listed in the sidebar. Choose the **View options** menu (three dots)
→ **New view** to add one: pick a **View name** and a **View type**.

| View         | Shows                                                                                                                             |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| **Board**    | Columns by status, with drag and drop                                                                                             |
| **List**     | One dense row per issue with type, key, summary, due date, priority, points, status and assignee. Change the status from the row. |
| **Table**    | Paged table of issues with a column per field                                                                                     |
| **Calendar** | Issues on a month grid by their **Due date**. It needs a field with the key `due_at`, which a new workspace has.                  |
| **Timeline** | Bars between **Start date** and **Due date**; issues without dates are listed below.                                              |

The **View settings** button next to the filters sets **Sort by** (**Manual order**, **Created**, **Updated** or a
field), **Group by** (list and table views: by **Status** or a field), **Hide completed** and **Hide sub cards**. They
are stored with the view. **Delete view** removes it; a project keeps at least one. Table views show 50 issues per
page; others show the first 200 and say so.

## The backlog

In a Scrum project, open **Backlog** in the sidebar. It lists each planned or active sprint and, below, the
**Backlog** of issues that are in no sprint.

![The backlog with an active sprint](/screenshots/backlog.png)

- **Create issue** at the bottom of a section adds an issue there.
- Drag an issue onto another section to move it into or out of a sprint, or between two issues to order it. With the
  keyboard, focus the summary of an issue and press **Alt+Up** or **Alt+Down**.
- The status chip on a row changes the status without opening the issue.
- Each section header counts the issues in To Do, in progress and done, and adds up their **Story points**.
- A section collapses with the arrow in front of its name.

An issue can also be put into a sprint from its **Sprint** field in the issue's details.

## Sprints

1. In the backlog choose **Create sprint**. It is named after the project key, for example _ACME Sprint 2_. You cannot
   rename it or set a goal in the interface; the API can.
2. Drag the issues of the next period into it. An empty sprint says _Plan a sprint by dragging issues here._
3. Choose **Start sprint**. Pick a **Duration** of one to four weeks and a **Start date**, then **Start sprint**.
   Only one sprint can be active; start is disabled while another runs.
4. Work on the **Board**, which now shows this sprint. The banner counts down the days left and has **Complete
   sprint**.
5. To finish, choose **Complete sprint**, in the banner or in the backlog. The dialog says how many issues are done
   and how many are open. Choose where open issues go with **Move open issues to**: the **Backlog** or another planned
   sprint. Then **Complete sprint**.

**Delete sprint** is in the sprint's menu; its issues move back to the backlog.

## Estimation

Estimates are fields. **Story points** is a number that shows as a badge on cards and rows and is added up per sprint.
**Original estimate (hours)** is a second number field. Both come with a new workspace and can be switched off per
project in **Project settings → Fields**.

If the [AI assistant](/ai) is switched on, the backlog also offers **Suggest sprint** (issues that fit the velocity of
past sprints), **Estimate** (points from similar issues), **Group by topic** and **Generate sprint notes** when you
complete a sprint. A board has a **Summarize** button.

## Statuses and the workflow

Open **Project settings → Workflow** (project admins). Under **Statuses** you add, rename, colour, reorder and delete
statuses, and mark the ones that count as done with **Completes**. Under **Transitions** you can say, for each
status, where an issue may go from there. Without a rule an issue may go to any status. An issue that is not allowed
anywhere shows _The workflow allows no move from here._ on its status button.

Other project settings are **Details** (name, default issue type), **Access** (see [People and access](/access)),
**Fields** and **Automation** (see [Automations](/automations)).

Next: [Working with issues](/issues), [Searching with queries](/queries), [Automations](/automations).
