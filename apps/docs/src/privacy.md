# Privacy and the GDPR

work runs on your own servers: you are the controller of the data in it, and nobody else receives it
unless you connect a service that does. This page lists what work stores about people, how long, who
can receive it, and what supports you in meeting the GDPR. It is a starting point for your records,
not legal advice.

## What is stored about people

| Category                 | What                                                                                  | Why                             |
| ------------------------ | ------------------------------------------------------------------------------------- | ------------------------------- |
| Account                  | Name, e-mail address, password (Argon2 hash), two-factor secret (encrypted), passkeys | Signing in                      |
| Sessions                 | Time, IP address and browser of each sign-in                                          | Security, showing your devices  |
| Memberships and rights   | Projects, workspaces, wiki spaces and roles                                           | Access control                  |
| Work content             | Issues, comments, wiki pages, files, checklists and their history, with their authors | The purpose of the tool         |
| Notifications            | What happened and for whom                                                            | Telling people about their work |
| Service desk             | Name and e-mail address of people who write in, their messages                        | Answering requests              |
| On-call                  | Rotations, overrides, incident roles                                                  | Running operations              |
| Administration log       | Which administrator changed what, and when                                            | Accountability, security        |
| Automation runs, imports | Steps and errors of runs; raw copies and problems of imports                          | Troubleshooting                 |

## How long

A daily clean-up removes records once they are older than their retention period. Set a period to
`0` to keep those records for good.

| Records                                                          | Variable                           | Default |
| ---------------------------------------------------------------- | ---------------------------------- | ------- |
| Administration log                                               | `WORK_RETAIN_AUDIT_DAYS`           | 365     |
| Notifications, read or not                                       | `WORK_RETAIN_NOTIFICATIONS_DAYS`   | 90      |
| Automation runs                                                  | `WORK_RETAIN_AUTOMATION_RUNS_DAYS` | 30      |
| Ended sessions, with their IP address and browser                | `WORK_RETAIN_SESSIONS_DAYS`        | 30      |
| Finished imports: raw copies, problems and the stored access key | `WORK_RETAIN_IMPORTS_DAYS`         | 30      |

Work content stays until people delete it. Deleted issues and pages first go to the trash.

## Rights of the people concerned

- **Access and portability (Art. 15, 20):** everyone can download all data stored about them as one
  JSON file under **Account settings → Profile → Your data**. Hashes, keys and secrets are left out.
- **Erasure (Art. 17):** people delete their own account in the same place. Administrators delete
  an account in **Administration → Users**: open the person and choose **Erase account**.
  - What is removed: sign-in methods, sessions, tokens, notifications, watches, private filters and
    to-do lists, memberships, and projects only that person was in.
  - What stays: issues, comments and pages written in shared projects. Their author is shown as
    "Deleted user", and nothing links them back to the person.
- **Rectification (Art. 16):** people change their name in their account settings; administrators
  can change the rest.

## Who receives data

Apart from the update check, nothing leaves your servers by default. The services below receive data only when you set them up. The update check sends no data about the instance or its people; GitHub sees the server's IP address. Turn it off with `WORK_UPDATE_CHECK=false`.

| Service                        | Receives                                                | Set up with                            |
| ------------------------------ | ------------------------------------------------------- | -------------------------------------- |
| Your mail server               | E-mail address, name and text of notifications          | `WORK_SMTP_*`                          |
| Your AI model server           | The text of the issues and pages it is asked about      | `WORK_AI_MODEL_URL` or the app         |
| Slack                          | Notification text                                       | `WORK_SLACK_*`                         |
| Webhook targets of automations | What each automation sends                              | The automation                         |
| Object storage (S3, Azure)     | Uploaded files, encrypted with `WORK_ENCRYPTION_KEY`    | `WORK_STORAGE=s3` or `azure`           |
| Single sign-on provider        | The sign-in, as with any SSO                            | `WORK_SSO_*`                           |
| GitHub                         | Only a request for the newest release, no instance data | On; off with `WORK_UPDATE_CHECK=false` |

Each of these is a processor or a separate controller. Put a data processing agreement (Art. 28) in
place where one is needed, and check transfers outside the EU.

## Technical and organisational measures (Art. 32)

These are the measures work provides. Hosting, access to the servers and your own processes are
your part.

- **Encryption in transit:** TLS at your reverse proxy, and `sslmode=verify-full` to the database.
- **Encryption at rest:**
  - Stored files are encrypted with AES-256-GCM (see [Encryption at rest](./operate#encryption-at-rest)).
  - Two-factor secrets and integration secrets are encrypted.
  - Backups are encrypted with `WORK_BACKUP_KEY`.
  - Disk encryption protects the database itself.
- **Passwords and tokens:** passwords are stored as Argon2 hashes; tokens and recovery codes only
  as SHA-256. Two-factor sign-in and passkeys are available.
- **Access control:** roles per project, workspace and wiki space; guests who see only what they
  were invited to; page restrictions.
- **Accountability:** a log of administrator actions, and history of issues and pages.
- **Limiting storage:** the retention periods above.
- **Recoverability:** backups and restore (see [Backup and restore](./operate#backup-and-restore)).

## Record of processing activities (Art. 30)

A template for the entry about work. Fill in the parts in angle brackets.

| Field                                 | Entry                                                                                                                      |
| ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| Processing activity                   | Project, issue and knowledge management with work                                                                          |
| Controller                            | `<organisation, address, contact>`; data protection officer `<name, contact>`                                              |
| Purposes                              | Planning and tracking work, documentation, service requests, on-call operations                                            |
| Legal basis                           | Art. 6(1)(b) GDPR (employment or contract); Art. 6(1)(f) for logs and security; `<§ 26 BDSG for employees, if applicable>` |
| People concerned                      | Employees, contractors, guests, customers who write to the service desk                                                    |
| Categories of data                    | See [What is stored about people](#what-is-stored-about-people)                                                            |
| Recipients                            | Members of the same projects and spaces; the services set up under [Who receives data](#who-receives-data)                 |
| Transfers to third countries          | `<none / which, with which safeguard>`                                                                                     |
| Retention periods                     | See [How long](#how-long); work content `<your rule, e.g. until the project is archived>`                                  |
| Technical and organisational measures | See [above](#technical-and-organisational-measures-art-32); hosting `<provider, location>`                                 |
