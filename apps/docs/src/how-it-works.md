# How work works

This page explains what runs when you run work, where your data lives and what the server does on its own. It is
for the people who install and look after an instance. You do not need it to use work, but it helps to understand
what to back up, what to monitor and what leaves your server.

## The parts

```text
browser ──▶ frontend ──/api/v1──▶ backend ──▶ PostgreSQL
            (Next.js)             (Rust)   └─▶ file storage: disk, S3 or Azure
                                           └─▶ mail server (SMTP), if you set one up
```

| Part                | What it does                                                                                                       |
| ------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **Frontend**        | Serves the web app and passes every `/api/v1` call on to the backend, so a browser only ever talks to one address. |
| **Backend**         | The API. It checks who you are and what you may do, stores everything and does the work in the background.         |
| **PostgreSQL**      | All the data: projects, issues, wiki pages, accounts, settings. Also where several backends pass live updates on.  |
| **File storage**    | Attachments, images and wiki files: a disk, an S3 bucket or Azure Blob Storage. Optionally encrypted.              |
| **Mail (optional)** | Invitations, password resets, notifications and automations that send mail. Without it work runs, without mail.    |

Only the frontend is reachable from outside. The backend lives on an internal network and trusts nobody: every call
is checked against the database, not against what the browser claims.

## What happens when someone does something

1. The browser calls the frontend, which forwards `/api/v1` to the backend.
2. The backend finds out who is asking: a sign-in session or a personal API token. The person's role on the project
   is **read from the database every time**, never taken from the token, so removing someone takes effect at once.
3. If the person may not see the thing, the answer is "not found", so nobody can find out what exists by guessing.
4. The change is saved and the answer goes back.
5. **Afterwards**, off that request, a background worker turns the change into notifications, mail and automation
   runs. A slow mail server never makes saving an issue slow.

## Where things are stored

| What                                      | Where                              | Back it up with                         |
| ----------------------------------------- | ---------------------------------- | --------------------------------------- |
| Projects, issues, pages, people, settings | PostgreSQL                         | Database backups and work's own backups |
| Uploaded files                            | The `uploads` volume, S3 or Azure  | Volume or bucket backups                |
| Backups made by work                      | A backup target: disk, S3 or Azure | Keep them somewhere else than the data  |
| Secrets and keys                          | Your `.env` or Kubernetes Secret   | Your secret store                       |
| Packages of installed apps                | The file storage                   | With the files                          |

The keys matter as much as the data: without `WORK_ENCRYPTION_KEY` what it encrypted (two-factor secrets, secrets
of apps, optionally files) cannot be read again, and without `WORK_BACKUP_KEY` an encrypted backup cannot be
restored. See [Upgrade and backup](/operate).

## What runs on its own

The backend starts a few jobs next to answering requests:

- **The event worker** turns changes into notifications, mail and automation runs.
- **The scheduler** fires date-based automation triggers, starts the daily backup when it is due, tells
  administrators by mail before a secret of an app runs out, and removes old records after their retention period
  (see [Privacy](/privacy)). Several backends can run it: a lock in the database lets one at a time work.
- **Live updates.** When you and a colleague edit the same page, or a notification arrives, the update goes through
  PostgreSQL (`LISTEN/NOTIFY`) so a reader connected to any backend gets it.
- **Reading app repositories.** The indexes of the repositories you added are refreshed now and then
  (`WORK_EXTENSIONS_REFRESH_MINUTES`).
- **Looking for a new release** (twice a day, unless you turn it off with `WORK_UPDATE_CHECK=false`). The request
  carries nothing about your instance.

## What happens when it starts

The backend connects to the database, applies the **migrations** that the new version needs (under a lock, so
several backends starting together do not collide) and then starts answering. Migrations only move forward; to go
back to an older version you restore a backup. Frontend and backend of an instance are always the same version.

## What leaves your server

work calls out only for things you set up:

| To                               | When                                                                                         |
| -------------------------------- | -------------------------------------------------------------------------------------------- |
| Your mail server                 | If `WORK_SMTP_HOST` is set.                                                                  |
| Slack                            | If you connect it.                                                                           |
| Sign-in providers (SSO)          | If you configure Google, GitHub, Microsoft, Slack, OpenID Connect or SAML.                   |
| Outgoing webhooks of automations | To the addresses someone put in an automation. Only public https hosts, unless you relax it. |
| Apps                             | Only to the addresses you approved when installing the app. See [Apps](/apps).               |
| Your language model              | If you set `WORK_AI_MODEL_URL`: your own server, see [AI assistant](/ai).                    |
| GitHub                           | The check for a newer release, unless switched off.                                          |

The only call that is not yours is the check for a new release, and it carries nothing about your instance.

## One instance or several

A single backend and a single frontend are enough for a team. For availability, run several of each: they hold no
state, so any of them can stop at any time. What must then be highly available is PostgreSQL and the file storage.
[Run on Kubernetes](/kubernetes) describes this, including what the database has to be like.

Next: [Install with Docker](/install), [Configuration](/CONFIGURATION), [Security model](/SECURITY-MODEL).
