# Apps

Apps extend work: a panel on every issue, a page in a project, a connection to another service, a reaction to a
new issue. They are small programs that someone else wrote. An administrator decides which ones an instance
runs, and every app can do only what the administrator approved when it was installed.

This page is for administrators. If you write apps, read [Build apps](/build-apps) instead.

## Where to find them

Everything is under **Administration**, in the group **Apps**. It has three tabs.

| Tab              | What it is for                                        |
| ---------------- | ----------------------------------------------------- |
| **Repositories** | Where apps come from, and the keys you trust.         |
| **Marketplace**  | Find and install apps from your repositories.         |
| **Apps**         | Installed apps: what they may do, switch off, remove. |

Only administrators can add repositories and install, change or remove apps.

What an app adds shows up where people work:

- A panel or an action on an issue.
- A page in the project's side menu, under **Apps**.
- A page in the **Apps** menu of the top bar. That menu appears once an installed app adds a page of its own.

## How apps stay safe

Apps do not get trust from where they come from. work enforces the same rules for every app:

- An app can do only what its **permissions** allow. You read them in plain words before you install.
- An app acts for the person using it, never with more rights than that person has.
- The pages of an app run in a sandboxed frame without access to your session. They reach work only through a
  channel that checks the permissions.
- Every package is signed. work installs it only if the signature matches a key you confirmed.

A signature says who published a package, not that it is harmless. The permission list is what protects your
instance. The [Security model](/SECURITY-MODEL) has the detailed table.

## Add a repository

A repository is a list of apps published at a web address. Nobody runs a server for it: it is static files.

1. Open **Administration → Repositories** and choose **Add repository**.
2. Enter the address of its `repository.json`, or of the folder that holds it, and choose **Read repository**.
3. work shows **Add this repository?** with the publisher, how many apps it offers and **Keys you would trust**.
4. Compare the fingerprints with what the publisher shows somewhere else, such as their website or README.
5. Tick **I compared the fingerprints and trust this repository**, then choose **Trust and add**.

::: warning Not reviewed
A repository you add is not reviewed by EversIT. Its apps can do only what you allow them to, but you decide
whether to trust whoever runs it.
:::

### What pinning the keys means

The keys you confirm are pinned. From then on a package is installed only if its signature was made with one of
these keys, and the signature covers the app, the version and the exact bytes of the package. A package that was
changed on the way, or signed with another key, is refused.

If the repository later offers a different set of keys, its status changes to **New keys** and nothing is
installed from it. Under **This repository now offers other keys** compare the fingerprints again. Choose
**Trust these keys** only if the publisher confirms them somewhere else. If you cannot check, do not trust them.

### Keep a list tidy

Each repository shows its status: **Working**, **New keys** or **Not reachable**, and when it was last read.
**Read {name} again** refreshes it. The **Use** switch stops showing its apps in the marketplace without
removing it. **Remove** deletes the repository; apps already installed from it keep running but are no longer
updated.

work reads every repository again in the background, by default every 60 minutes
(`WORK_EXTENSIONS_REFRESH_MINUTES`, see [Configuration](/CONFIGURATION)). Repositories on a private network and
plain `http://` addresses are refused unless you allow them there.

## Browse the store

**Marketplace** looks like a store. Each card shows the icon and a short description. Use **Search apps** to
filter, or open a card for its page. A page can show:

- **Pictures of the app**, which you can step through.
- **About this app**, a longer description in plain text.
- **What's new** in the version offered.
- **What it asks for**, the permissions the app will ask you to agree to.
- **Information**: **Made by**, **Version**, **License**, **Size**, **Categories**, and links to the **Website**,
  **Support**, **Privacy** and **Source code**.

work fetches the pictures itself and checks that they really are images, so your browser never contacts the
repository's server.

A card says **Installed** for an app you already have, or **Installed from another source** if the same app came
from a different repository. **No release fits this version of work** means the repository has no version this
instance can run.

## Install an app

Installing takes two steps, and nothing is installed before you agree.

1. Choose **Install** on the card. work downloads the package and checks it (**Downloading and checking the
   package…**): its size and hash, its signature, that the repository has not withdrawn it, and that it is a
   well-formed package.
2. The dialog **Install {name}** shows what the package really contains: the description, publisher, license, how
   it runs, its size and the repository, then **This app asks to be allowed to:** with every permission and the
   reason the publisher gives for it, and every internet address it may call.

Tick **I agree to these permissions** and choose **Install**. If the check fails, you see **The package could not
be installed** and the reason.

The list in the dialog comes from the package itself, not from the repository's description of it.

### What the permissions mean

Each permission appears with its plain-language name. Permissions that reach furthest are highlighted.

| You see                                                                                      | In practice                                                                                            |
| -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| **See projects**, **See workspaces**                                                         | Read the projects and workspaces the acting person can see.                                            |
| **Read issues you can open**                                                                 | Read issues, only those the acting person could open.                                                  |
| **Create and change issues**                                                                 | Create and edit issues as that person.                                                                 |
| **Read comments**, **Write comments**                                                        | Read and write comments.                                                                               |
| **Read wiki pages**, **Create and change wiki pages**                                        | Read, create and edit wiki pages.                                                                      |
| **Read assets**, **Create and change assets**                                                | Read, create and edit assets.                                                                          |
| **See people, including e-mail addresses**                                                   | See who people are and their e-mail addresses.                                                         |
| **Keep its own data**                                                                        | A storage area in work for the app's own data, with a size limit.                                      |
| **Be told about changes**                                                                    | Receive events such as a new issue or a comment.                                                       |
| **Offer actions to automations**                                                             | Show its own actions in automations.                                                                   |
| **Show pages and panels**                                                                    | Add panels, pages and dialogs to work.                                                                 |
| **Call the internet addresses listed below**                                                 | Send requests to exactly the addresses shown as **May call these addresses**.                          |
| **Take calls from outside services at addresses on this server and pass them on to the app** | Outside services, such as a code host, can send messages to the app through work.                      |
| **Act on its own, without a person, in the projects you add it to**                          | The app gets an account of its own. See [The access of the app itself](#the-access-of-the-app-itself). |

An app acts for a person. What it may do is what its permissions and that person's own rights allow together. An
app never sees an issue the person could not open. Changes an app makes are recorded in the audit log.

## Settings and secrets

An app can ask for settings, such as an address or an API key. Choose **Settings** in the row of the app; the
dialog is **Settings of {name}**. The button appears for apps that run on their own server and for apps that run
in a sandbox and have settings. Apps that only show pages have none. Fields marked with `*` are required.

- Normal settings show their value and can be changed.
- **Secrets are never shown again.** After you save one, the field says **Set. Leave empty to keep it.** You can
  replace a secret, never read it back. The audit log records which settings were saved, never their values.
- Under a secret, **Expires (optional)** lets you set a date. After it work stops handing out the secret and the
  field says **Expired: the app is not given this secret until you enter a new one.** Enter a new value to renew it.
- In the list of apps, **Secret expires soon** and **Secret expired** mark an app that needs attention. If your
  instance can send mail, the administrators are mailed 14 days before a secret runs out.

::: info Encryption key
Apps with secret settings, and apps with their own server, can be installed only if the instance has
`WORK_ENCRYPTION_KEY` set. See [Configuration](/CONFIGURATION).
:::

### Apps with their own server

An app that runs on its own server needs to be **Connected**. Enter its address, then choose **Save and
connect**. Connecting hands the app a secret that signs every call work makes to it. Connect again whenever the
address changes. For an app that runs in a sandbox, connecting runs its setup call; the app counts as connected
once it has answered.

**Allow a server on an internal address** lets work call addresses inside your network for this app. Agree only
if you trust the app and the server.

## Connections to services

Some apps work with a service such as a CRM that wants a token that runs out. work can hold and renew that
token, so the app never sees it. The section **Connections to services** in the app's settings lists each one
with its status: **Connected**, **Not connected** or **Needs to be connected again**.

| Button                     | What it does                                                              |
| -------------------------- | ------------------------------------------------------------------------- |
| **Sign in at the service** | Opens the service's sign-in in your browser. Use **Sign in again** later. |
| **Check the connection**   | Asks the service for a token to see that it works.                        |
| **Disconnect**             | Forgets the token.                                                        |

Some connections need a return address registered at the service first. If the section shows **Register this
return address at the service:**, copy the address into the service's settings. If it says **Fill in and save the
settings above first.**, save the settings, then sign in.

When a service refuses the token, the status becomes **Needs to be connected again** with the reason. The
administrators get one mail when that happens while the app is in use, if the instance can send mail.

## The access of the app itself

Normally an app acts as the person who uses it. Where nobody is present, such as when an event arrives, it cannot
act at all. An app that was granted **Act on its own, without a person, in the projects you add it to** can get an
account of its own.

The section **Access of the app itself** appears in the app's settings:

1. Choose a **Project** and a **Role**: **Can read**, **Can read and change** or **Can manage**.
2. Choose **Add to a project**.

The app sees nothing until you add it to a project, and then only what that role allows. The account has no
password and no session and can never be an administrator or an owner. Choose **Remove** next to a project to
take it away. Everything the app changes there is written to the audit log as the app.

## Update an app

A newer version of an installed app appears in the marketplace as **Update to {version}**. Updates are never
applied by themselves. The dialog **Update {name}** shows the new package, and marks permissions the old version
did not have as **New**. The old version keeps running until you agree. An app is updated only from the repository
it was installed from.

## Switch off, withdraw and remove

Use the **Enabled** switch to turn an app off and on without losing anything. A switched-off app has no pages and
receives no events.

If a repository withdraws a package, the app is switched off automatically, shown as **Withdrawn**, and the
administrators are told. It cannot be turned on again. Update it from the marketplace, or remove it.

**Remove** ends the app's permissions. If the app keeps data in work, or wants to be told that it is removed, the
dialog **Remove {name}** asks **What happens to its data**:

- **Keep its data**: a later reinstall finds it again.
- **Delete its data**: gone for everyone who used the app, and it cannot be undone.

You must choose before you can continue. The app is told that it is removed, and whether its data goes, so it can
clean up its own. Data you keep appears under **Data of removed apps** below the list, with **Delete data** to
remove it later. Backups of your instance include app data while it exists.

## The audit log

Under **Administration → Audit log**, work records what administrators do with apps and what apps change:

- Adding or removing a repository, confirming new keys, using or not using a repository.
- Installing, updating, turning on or off and removing an app, including which repository and permissions.
- Saving settings (the names of the settings, never the values) and connecting an app.
- Signing in at or disconnecting from a service.
- Adding an app to a project or taking it out.
- Deleting kept data.
- A package withdrawn by its repository.
- Changes an app makes in work, as "app X for person Y". Reads are not recorded.

## What is and is not safe

work limits what apps can do, so you do not have to read their code. Still:

- **Safe by design**: an app cannot exceed its permissions or the rights of the person using it, cannot read your
  session, and cannot call an internet address you did not see. A sandboxed app runs with limits on memory and
  time, and a secret setting is never handed to its code.
- **Not guaranteed**: a signature does not mean the code is harmless, and a publisher can ship a bad version.
  Read each permission and its reason, and ask whether the app needs it.
- **Your job**: install from publishers you trust, check fingerprints when you add a repository, read what an
  update asks for, and remove apps you no longer use.

The [Security model](/SECURITY-MODEL) lists each threat and how it is handled.

Next: build your own in [Build apps](/build-apps), or see [People and access](/access) for who may administer.
