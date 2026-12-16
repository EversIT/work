# How work is organised

work has a few building blocks, and most confusion comes from using one name for two things. This page says what each
one is for, what the interface calls it, and how they fit together. The reference for who may do what is
[People and access](/access).

## The hierarchy

```text
Workspace  (key ACME)            people, issue types, fields, automations
 └─ Space  (a folder)            groups projects, can be private
     └─ Project                  Kanban, Scrum or Service desk
         ├─ Views                Board, List, Calendar, Timeline
         ├─ Backlog, Sprints     Scrum projects only
         └─ Issues  (ACME-12)    child issues, checklists, links, comments

Wiki   ─ Wiki space (ENG) ─ Pages
Assets ─ Object schema (IT) ─ Object types ─ Objects
```

The top bar's app switcher offers **Home**, **Boards**, **Wiki** and **Assets**. Projects, issues and service desks
live in **Boards**; the wiki and assets are apps of their own.

| Name              | What it is                                                                                               | Where you manage it                             |
| ----------------- | -------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| **Workspace**     | The home of one team. It has a **Key** that every issue key starts with, its people and its issue types. | Gear icon → **Workspace settings**              |
| **Space**         | A folder of projects. You never have to make one first: work creates _General_ when needed.              | **Workspace settings → Spaces**                 |
| **Project**       | Where the work of a team is tracked. It has statuses, views and its own access.                          | Sidebar → **Project settings**                  |
| **Issue**         | One piece of work with a key such as `ACME-12`.                                                          | Open it from a board, list or search            |
| **Wiki space**    | A set of documentation pages with a short key such as `ENG`. Not the same as a space of projects.        | **Wiki** app, see [Wiki](/wiki)                 |
| **Object schema** | A database of things your organisation owns or runs.                                                     | **Assets** app, see [Assets](/asset-management) |

Workspaces belong to an organisation, the account of your team on the instance. You rarely meet it: it matters
mainly because object schemas of [Assets](/asset-management) are shared across all workspaces of one organisation.

## Projects, boards and the backlog

A **project** is created from a template that cannot be changed later.

- **Kanban (board):** issues move across the columns of a board. There is no backlog and there are no sprints.
- **Scrum (backlog and sprints):** adds a **Backlog** and **sprints**. Work is planned into a sprint, and the board
  shows only the active sprint.
- **Service desk (requests by portal and e-mail):** a queue of requests raised by customers. See
  [Service desks](/service-desk).

A project shows its issues in **views**. A **Board** has one **column** per **status**; **List**, **Table**,
**Calendar** and **Timeline** show the same issues in other shapes. A new project has a Board, a List, a Calendar
and a Timeline; you can add more views with **New view**. The **backlog** is the list of issues in a Scrum project
that are not yet in a sprint. A **sprint** is a time box of one to four weeks. See
[Boards, backlog and sprints](/projects).

## Issues, types and fields

An **issue** is the unit of work: a task, a bug, a story. It has a **Summary**, a **Description**, a **status** and
more fields. Issues can have **child issues** (a story with sub-tasks) and **checklists**, and can be linked to other
issues, for example one **blocks** another. See [Working with issues](/issues).

An **issue type** says what kind of work it is and which fields it has. A new workspace starts with **Task**,
**Epic**, **Story**, **Bug** and **Sub-task**. All projects of a workspace share the issue types. Admins add types and
fields under **Workspace settings → Issue types**, and each project chooses which fields to show in **Project
settings → Fields**. A type can also use a CRM layout (**Contact (CRM)**, **Company (CRM)** or **Deal (CRM)**).

A **field** holds one value of an issue. The field types you can create are:

| Type                                     | Holds                                    |
| ---------------------------------------- | ---------------------------------------- |
| **Short text**, **Long text**            | Plain text                               |
| **Rich text**                            | Formatted text, as in a description      |
| **Number**, **Percentage**, **Currency** | A number                                 |
| **Checkbox**                             | Yes or no                                |
| **Date**, **Date & time**                | A day, or a day and a time               |
| **Dropdown**                             | One of a list of options you define      |
| **Labels**                               | Free tags                                |
| **User**                                 | One or more people                       |
| **Email**, **URL**                       | An address or a link                     |
| **Asset**                                | Objects from [Assets](/asset-management) |

A new workspace comes with **Summary**, **Description**, **Assignee**, **Reporter**, **Priority**, **Story points**,
**Labels**, **Start date**, **Due date** and **Original estimate (hours)**.

A **status** is a stage of the work, such as **To Do**, **In Progress** and **Done**. The statuses of a project are
the columns of its board. One or more can be marked **Completes**, which makes issues in them count as done.

## Which one do I need?

| You want to...                                      | Use                                                            |
| --------------------------------------------------- | -------------------------------------------------------------- |
| Track tasks with a visible flow and no fixed rhythm | A **Kanban** project                                           |
| Plan work in fixed periods and see what is left     | A **Scrum** project with sprints                               |
| Handle requests from people outside the team        | A **Service desk** project, see [Service desks](/service-desk) |
| Split a big piece of work into steps for one person | **Checklists** on the issue                                    |
| Split it into pieces that are tracked and assigned  | **Child issues**                                               |
| Say that one issue depends on or repeats another    | **Linked work items**                                          |
| Write down how something works, or a decision       | A page in the [Wiki](/wiki)                                    |
| Keep an inventory of servers, devices or contracts  | [Assets](/asset-management)                                    |
| Keep a private to-do list                           | **Tasks** in the top bar                                       |
| Hide work from most of the workspace                | A private space or project, see [People and access](/access)   |

Next: [Get started](/getting-started), [Boards, backlog and sprints](/projects), [Working with issues](/issues).
