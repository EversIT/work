# Wiki

Every project has a wiki: **spaces** of pages for documentation, plans, decisions and meeting notes, in the spirit
of Confluence. Pages are written by several people at once, every change is kept as a version, and a page can be
limited to the people who should see or change it.

Open it with **Wiki** in the top bar.

## Spaces

A space holds the pages of a team or a topic. It has a **name** and a short **key** such as `ENG` (2 to 10 capital
letters or digits, unique in the project; the app suggests one from the name). Creating a space also creates its
**home page**, which the space opens on.

A space is **public** to everyone in the project or **private**: then only project admins and the people it is
shared with see it, exactly like a private space of boards. Members with limited access only see the spaces shared
with them.

## Pages

Pages form a tree, shown beside the page you read. Create a page with **+** next to _Pages_, or a child page from
the **⋯** menu of a page. Drag a page in the tree onto another page to move it below that page, or onto the top
edge of a page to place it just before it. A page is never moved below itself.

**Edit** opens the editor. Everyone editing the same page sees the others' carets and selections, with their
names, and avatars next to the live status. What you type is saved a moment later; **Done** goes back to reading.
Pages offer everything issue descriptions do, plus tables, task lists, info, tip, warning and error panels,
expandable sections, status labels and dates. Long pages are fine: a page may hold far more than an issue field.

## Images, mentions and attachments

In the editor, **Insert image** uploads a picture into the project and places it in the page. A click on a picture
or diagram of a page shows it large, to zoom, move around, download or step to the next one. Typing **@** offers the
people of the project: the mention shows their name and, in a comment, tells them.

**⋯ → Attachments** lists all files of a page, pictures and diagrams included, and adds more. Files of the same name
are versions of one attachment; a draw.io diagram keeps its name, so every save is a new version of it. A file the
page shows cannot be removed there.

A file attached to pages is only shown to people who can read one of those pages: restricting a page restricts
its files too.

## Comments and labels

Below every page people comment and answer comments (one level of replies). To comment on a passage, select it and
press **Comment**: the passage is marked, and clicking it opens the thread at the side (also under
**⋯ → Inline comments**, where resolved ones are found). Authors edit their own comments;
authors and space admins delete them. A deleted comment that was answered stays as _deleted_, so the replies
keep their context. New comments appear for everyone reading the page at once. Mentioning someone in a comment
notifies them, but only if they can read the page.

**Labels** are short lower-case words under the title (`How To` becomes `how-to`). Clicking one lists all pages
with that label.

## History

**⋯ → Page history** lists the versions of a page, newest first, with their author and time. Choosing a version
shows what changed against the one before (or any other you pick): new blocks in green, removed ones in red.
**Restore this version** makes it the current one again, as a new version; the history itself never changes.

The editor saves every few seconds, so one person's quick saves are kept as **one version** for ten minutes.
Another author, or a save with a message (from the API), starts the next version.

## Restrictions

**⋯ → Restrictions** limits a page:

- **Can view**: only the people ticked see the page **and every page below it**. Others do not find it in the tree,
  the search or by its address.
- **Can edit**: only the people ticked change the page; everyone else who can see it reads it.

Nobody ticked means no restriction. Whoever changes a list stays on it, so you cannot lock yourself out, and the
admins of a space always keep access, so a page can never be lost.

## Search and trash

The search on the wiki's start page looks through the titles and text of all pages you may read, best matches
first, with a short excerpt. Words are matched as they are written (no stemming), so `laptop` does not find
`laptops`.

**⋯ → Move to trash** deletes a page with everything below it. The **Trash** of a space lists deleted pages to
its admins, who can restore them with their children. The home page of a space cannot be deleted.

## API

Everything above is in the [REST API](/api) under the `wiki` tag: `/workspaces/{id}/wiki/spaces`,
`/wiki/spaces/{id}/pages`, `/pages/{id}` with `versions`, `restrictions`, `move`, `restore`, `comments`,
`attachments` and `labels`, and `/workspaces/{id}/wiki/search` (with `q` and/or `label`). Page bodies are the same rich-text documents as issue descriptions.
