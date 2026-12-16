# Get started

This page takes you from the sign-in screen to a first board with a few issues and a teammate working beside you.
It needs about fifteen minutes. Administrators who still have to install work start at [Install](/install).

## Sign up or sign in

Open the address of your work instance. You land on **Sign in**.

1. New here? Choose **No account yet? Register**.
2. Enter your **First name**, **Last name** and **Email**. The password needs at least 12 characters, must not be a
   common password and must not contain your name or e-mail address.
3. Choose **Create account**.

Depending on how your administrator set up the instance, one of two things happens next. Either you are signed in
at once, or work says it sent a confirmation link to your address. In that case you choose your password on the page
the link opens and finish with **Create account**.

If you were sent an invitation link, open it, sign in or register, and choose **Join** (see
[Invite people](#invite-people)). If the instance offers it, you can also choose **Continue with** a provider such as
Google or GitHub, or **Sign in with a passkey**. **Forgot your password?** sends a reset link by e-mail.

::: info
If registration is closed, the register link is not usable and you need an invitation. The **first account** of a new
instance becomes the instance administrator.
:::

## What you see first

After signing in you are on **Home**: the apps you can open, the places you opened lately, the issues **Assigned to
me**, and **What happened**, a feed of new and changed issues and pages.

If you are not in any workspace yet, Home tells you so. Only administrators create workspaces by default, so ask
someone to invite you, or create one yourself if you are allowed to (next section).

## Create a workspace

A workspace is the home of a team. Skip this step if someone has already invited you into one.

1. On the welcome card, enter a **Workspace name**.
2. Choose **Create workspace**.

work opens the workspace and derives its **key** from the name, for example `ACME` from _Acme Corp_. Every issue key
starts with it (`ACME-12`). The key cannot be changed afterwards. With several workspaces, use the app switcher in
the top bar and choose **Create workspace**; only people allowed to create workspaces see it.

## Create your first project

Your workspace is empty at first: **Create your first project**.

1. Choose **Create project** (also under **Projects** in the top bar).
2. Enter a **Project name**.
3. Pick a **Template**: **Kanban (board)**, **Scrum (backlog and sprints)** or **Service desk (requests by portal and
   e-mail)**. The template is fixed once the project exists. If you are unsure, take Kanban.
4. Optionally pick a **Space**, or switch on **Private list (only people you grant access to)**. Without any space,
   work creates one called _General_.
5. Choose **Create**.

Instead of starting empty you can choose **Import a board** and bring over a Trello JSON export, a Jira CSV, a
Microsoft To Do export or any CSV; the dialog explains how to get each file. See [Concepts](/concepts) for what
projects, spaces and boards are.

A new Kanban or Scrum project opens on its **Board** with the columns **To Do**, **In Progress** and **Done**
(a service desk starts with the statuses of a support queue, see [Service desks](/service-desk)). The sidebar holds
the project's other views (**List**, **Calendar**, **Timeline**) and, for Scrum, the **Backlog**. See
[Boards, backlog and sprints](/projects).

![A Scrum project with its board](/screenshots/board.png)

## Create issues

An issue is one piece of work. There are two quick ways to make one.

- Choose **Create** in the top bar. Pick the **Project** and **Issue type**, write the **Summary**, fill what you
  want of the other fields and choose **Create**. Fields marked with an asterisk are required. Tick **Create another
  issue** to keep the dialog open.
- Choose **Create issue** at the bottom of a column on the board. The new issue starts in that column.

A message shows the new key, for example `ACME-1`. Click an issue on the board to open it, set the assignee and
priority, and write a description. Everything about issues is in [Working with issues](/issues).

To move an issue to the next stage, drag its card to another column, or open it and use the status button.

## Invite people

work is for teams, so bring yours in. You need the **Admin** role.

1. For the whole workspace, open the gear icon in the top bar, then **Workspace settings → People**. For a single
   project, open **Project settings → Access**.
2. Choose **Invite people** (in the project: **Invite**).
3. Pick a **Role**, how long the link is valid (**Expires after (hours)**) and how often it may be used (**Maximum
   uses**), then choose **Create invite**. Copy the **Invite link**; it is shown only once.
4. If the instance can send mail, you can enter an e-mail address under **Or invite by e-mail** instead. The link then
   works for that address only.

Roles, limited access and private projects are explained in [People and access](/access).

## Find your way around

| Where                     | What it is                                                                                                                           |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| App switcher (grid icon)  | Switch between **Home**, **Boards**, **Wiki** and **Assets**, and between workspaces. **Alt+Shift+W** opens it from anywhere.        |
| **Your work**             | Your starting page in a workspace: issues **Assigned to me** and all **Projects**.                                                   |
| **Tasks**                 | Your own task lists and the checklist items assigned to you.                                                                         |
| **Filters**               | Search issues with the filter builder or the [query language](/queries), and keep searches you use often.                            |
| **Projects**              | Recent projects, **View all projects** and **Create project**.                                                                       |
| **Create**                | Makes an issue.                                                                                                                      |
| **Search**                | Type at least two characters to find issues by summary. An issue key such as `ACME-12` plus Enter opens that issue.                  |
| Bell                      | **Notifications**, with a count of unread ones. See [Notifications](/notifications).                                                 |
| Gear                      | The settings of the app you are in: **Workspace settings** in Boards, **Wiki settings** in the wiki.                                 |
| Your avatar               | **Settings** (your account, see [Your account](/account)), **Service portal**, **Administration** for instance admins, **Sign out**. |
| Sidebar, inside a project | The project's views, **Backlog** for Scrum projects, and **Project settings**. **All projects** leads back.                          |

The sidebar can be collapsed to icons and resized. The search box moves behind a magnifier icon on small screens.

Next: [How work is organised](/concepts), [Boards, backlog and sprints](/projects), [Working with issues](/issues).
