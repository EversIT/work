# Build apps

An app extends work: it adds a panel to every issue, reacts to events, talks to another service. You describe it
in a `manifest.json`, ship it as a signed `.workext` package, and list it in a repository that administrators
add to their instance. There is no server to run for the repository and no review before publishing, so the
instance enforces the limits.

This page is a guided overview. The reference lives in the public
[work extension SDK](https://github.com/EversIT/work-extension-sdk); every section links to the page that
holds the details. Administrators who install apps read [Apps](/apps).

## What an app is

An app is a folder with a `manifest.json` and the files it names: pages, a WebAssembly module, an icon,
screenshots, translations. The manifest declares:

- **who it is**: a permanent `id` in reverse DNS form (`com.example.tempo`), a `version`, an author and a license;
- **what it may do**: a list of **scopes**, each with a reason that the administrator reads before installing;
- **where it plugs in**: panels, pages, actions, events, endpoints;
- **how it runs**: the **runtime**.

An app acts for a person. What it can do is the overlap of its scopes and that person's own rights, so an app never
sees an issue the person could not open.

## Choose a runtime

| Runtime | Code runs                                 | Choose it when                                                         |
| ------- | ----------------------------------------- | ---------------------------------------------------------------------- |
| `ui`    | Pages only, in a sandboxed frame          | You need a screen and small amounts of state. No server at all.        |
| `http`  | On your own server; work calls it         | You need a database, a schedule, or a server you already run.          |
| `wasm`  | In work, in a sandbox, one call at a time | You need logic but no state of your own and no server to keep running. |

`runtime.type` must match exactly one of the blocks `ui`, `http` or `wasm`.

A `ui` app keeps its state in work's key-value storage. An `http` app is called with signed requests; its
`baseUrl` is an https address, or comes from a `url` setting the administrator fills in (the manifest reference
shows the syntax). A `wasm` app has no file or network access except through four host calls, and nothing survives
from one call to the next.

## The manifest

Unknown fields are rejected, so a typo is an error and not a silently ignored setting. This is a complete, valid
manifest of a `ui` app with one issue panel:

```json
{
  "schemaVersion": 1,
  "id": "com.example.hello-panel",
  "name": "Hello panel",
  "version": "1.0.0",
  "description": "Shows a greeting on every issue.",
  "author": { "name": "Example" },
  "license": "MIT",
  "compatibility": { "work": ">=0.1.0" },
  "runtime": { "type": "ui", "ui": {} },
  "scopes": [
    { "scope": "ui:contribute", "reason": "Adds a panel to the issue view." }
  ],
  "contributes": {
    "issuePanels": [
      { "id": "hello", "title": "Hello", "entry": "ui/panel.html" }
    ]
  }
}
```

Required: `schemaVersion` (always `1`), `id`, `name`, `version` (semver), `description`, `author`, `license`,
`compatibility.work` and `runtime`. Optional fields:

| Field                        | What it does                                                                                                                      |
| ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `icon`, `homepage`, `source` | An icon in the package and links. https addresses only.                                                                           |
| `categories`                 | Up to five of `time-tracking`, `reporting`, `automation`, `integration`, `import-export`, `planning`, `developer-tools`, `other`. |
| `listing`                    | What the marketplace shows: `details`, `screenshots`, `support`, `privacy`.                                                       |
| `egress`                     | Up to ten `https://host[:port]` origins a module may call. The administrator approves them.                                       |
| `contributes`                | `issuePanels`, `issueActions`, `projectPages`, `adminPages`, `userPages`, `automationActions`, `events`, `endpoints`.             |
| `settings`                   | A flat form for the administrator, up to 20 entries. Types: `string`, `number`, `boolean`, `url`, `select`.                       |
| `credentials`                | Tokens that work gets and renews for a service (modules only).                                                                    |
| `storage.quotaKiB`           | The key-value storage you want, up to 102400.                                                                                     |
| `dataOnUninstall`            | `ask`, `delete` or `keep`: what the removal dialog preselects. Data is deleted only if the administrator chooses it.              |
| `i18n`                       | Message files by language. User-facing text may also be an object with `en` and other language tags.                              |

`compatibility.work` is a semver range with comparators separated by spaces, for example `>=0.1.0 <0.3.0`, not
commas. The `id` is permanent: it is the app's identity across versions and repositories.

work also checks rules a schema cannot express: every path in the manifest exists in the package, a scope is listed
once, and page and action ids are unique. The full list, including every field, is in the
[manifest reference](https://github.com/EversIT/work-extension-sdk/blob/main/docs/manifest.md) and the
[JSON Schema](https://github.com/EversIT/work-extension-sdk/blob/main/schemas/manifest.schema.json). Add
`"$schema"` to your manifest to get checking in your editor.

## Scopes

Every capability needs a scope, and an administrator approves them in plain words before installing. They approve
again when an update asks for more scopes, more egress hosts or another runtime.

| Scope                                         | Allows                                                                                   |
| --------------------------------------------- | ---------------------------------------------------------------------------------------- |
| `read:project`, `read:workspace`, `read:user` | Read projects, workspaces and people the acting user can see.                            |
| `read:issue`, `write:issue`                   | Read or change issues the acting user can access.                                        |
| `read:comment`, `write:comment`               | Comments.                                                                                |
| `read:wiki`, `write:wiki`                     | Wiki pages.                                                                              |
| `read:asset`, `write:asset`                   | Assets.                                                                                  |
| `storage:own`                                 | The app's own key-value storage.                                                         |
| `events:receive`                              | Events listed in `contributes.events`.                                                   |
| `automation:action`                           | Actions offered to automations.                                                          |
| `ui:contribute`                               | Pages and panels. Required by every page, panel and action with an `entry`.              |
| `network:egress`                              | Calls to the hosts in `egress`, and to token services of credentials.                    |
| `network:inbound`                             | Calls from outside services at `contributes.endpoints`.                                  |
| `identity:service`                            | Act on its own, without a person, in projects an administrator adds it to. Modules only. |

Ask only for what the app needs and give each scope an honest reason. Users decide from your reasons.

## Pages and the bridge

A page is an HTML file in your package, shown in a frame with `sandbox="allow-scripts"` and a content security
policy that allows no network access and no inline scripts. It has no cookies, no token and no access to the page
around it. Put your code in a file of the package and load it with `<script type="module" src="panel.js">`.

The page talks to work through the **bridge**, a message channel over which the host checks every call against
your scopes. Copy `bridge/bridge.js` from the SDK into your package and use it:

```js
import { connect } from './bridge.js';

const bridge = await connect();
const ctx = await bridge.context(); // user, locale, theme, issue or project
const saved = await bridge.storage.get('greeting', 'user'); // needs storage:own
bridge.ready(); // until then work shows a loading state
```

What the bridge offers:

- `context`: who is looking at which issue or project, language and theme. Needs only `ui:contribute`.
- `storage.get`, `set`, `delete`, `list`: key-value storage, per person (`user`) or shared (`app`), values up to 64 KiB.
- `api`: work's REST API as the acting person, within your scopes. Changes go to the audit log.
- `app`: your own server or module, so the page never needs the network.
- `resize`, `toast`, `navigate`, `close`: frame height, short messages, links inside work, closing a dialog.

Messages are limited to 256 KiB, a request that gets no answer fails after 30 seconds, and a page may send 30
requests per second. Only operations that carry an `x-work-scope` annotation in work's OpenAPI description can be
called through `api`; sign-in, tokens, administration and deletes are never offered. See the
[bridge reference](https://github.com/EversIT/work-extension-sdk/blob/main/docs/bridge.md) for the protocol,
error codes and every limit. Treat values from work as data: write them with `textContent`, never `innerHTML`.

## Events and endpoints

**Events.** List them in `contributes.events` and ask for `events:receive`, plus `read:issue` (and `read:comment`
for comments). The events are `issue.created`, `issue.updated`, `issue.stage_changed` and `comment.created`.
(`app.installed` and `app.uninstalled` are still accepted in a manifest but are not delivered.)

- An `http` app gets a signed POST at its `eventsPath` (default `/events`).
- A module gets the event as a call to `handle`.
- Delivery is at least once and not ordered. Failures are retried with growing delays (30 seconds to 6 hours);
  an app that fails 30 times in a row is switched off.

**Endpoints.** Declare `contributes.endpoints` as `{ "name": "github", "path": "/hooks/github" }` and ask for
`network:inbound`. Outside services, such as a code host, then call `POST /api/v1/apps/<installation>/hooks/<name>`
with no sign-in, and work passes the call on to your server or module. work does **not** check who is calling:
your app must verify the sender's own signature. The caller learns only whether it worked.

Nobody is behind an event or an endpoint call, so there is no acting person and the `api` call is refused. To act
anyway, an app that runs a module can ask for `identity:service` (below).

Signed requests, the headers work sends and how to check them are in the
[signing reference](https://github.com/EversIT/work-extension-sdk/blob/main/docs/signing.md).

## Lifecycle

When an administrator connects, switches on, switches off or removes the app, work can tell it. Name what you want
to hear: for an `http` app, a path for each of `installed`, `enabled`, `disabled` and `uninstalled` in
`runtime.http.lifecycle`; for a module, a list in `runtime.wasm.lifecycle`.

- `installed` runs when the administrator connects the app, after saving its settings and secrets. Answer 2xx or
  the app is not connected. An `http` app gets its signing secret in this call.
- `uninstalled` is sent before removal, while settings and secrets still exist, and carries `deleteData`: whether the
  administrator deletes what the app keeps in work's storage. If your server keeps data of its own, do the same.
- The others never wait on you; what you answer is only written to the audit log.

work itself deletes nothing unless `deleteData` is `true`.

## WebAssembly modules

A module is a WebAssembly **component** for the interface in
[`wit/work-app.wit`](https://github.com/EversIT/work-extension-sdk/blob/main/wit/work-app.wit). It exports one
function, `handle`, and may import four host calls. Both sides exchange JSON in strings.

| Host call | What it does                                                                                                              |
| --------- | ------------------------------------------------------------------------------------------------------------------------- |
| `api`     | Calls work's API as the person whose call this is, within your scopes. Without a person it answers 403.                   |
| `fetch`   | HTTP request to an origin in `egress` (needs `network:egress`). https only, no private addresses, redirects not followed. |
| `setting` | Reads a setting that is not secret.                                                                                       |
| `verify`  | Checks a webhook signature against a secret setting, without handing you the secret (needs `network:inbound`).            |

There is no WASI: a module that imports anything else is refused.

**Limits per call.** Declare them in `runtime.wasm.limits`. The instance may lower them, never raise them:

| Limit       | Default | Highest the instance allows |
| ----------- | ------- | --------------------------- |
| Memory      | 32 MiB  | 64 MiB                      |
| `timeoutMs` | 2000    | 5000                        |
| `fuel`      | 10⁹     | 2·10⁹ instructions          |

A request and an answer may each be 1 MiB. A call that runs out of memory, time or fuel ends, and the page sees a 502. At most 20 host calls are allowed in one call, and `fetch` is limited to 60 requests a minute per app.

::: warning The memory field is spelled differently
work's backend reads the memory limit as `memoryMib`, while the JSON Schema in the SDK names it `memoryMiB`, and
each rejects the other. Until this is resolved, leave the memory limit out, or check which spelling your version of
work accepts.
:::

**Secrets.** A setting with `"secret": true` (type `string`, no default) is never handed to the module. To use one,
write a placeholder that names it in a header value of `fetch`; work puts the real value in when the request goes
out, and only to an approved host. The exact syntax is on the
[WebAssembly reference page](https://github.com/EversIT/work-extension-sdk/blob/main/docs/wasm.md). A secret in the
address or body is refused. Apps with secret settings need an instance that has `WORK_ENCRYPTION_KEY` set.

**Credentials.** For a service that wants a token that expires, declare `credentials` with a `grant` of
`client_credentials`, `refresh_token` or `authorization_code`. work obtains and renews the token and fills it in
like a secret, so the module never sees it. The origin of `tokenUrl` must be in `egress`.

**Acting on its own.** With `identity:service`, work creates an account for the app once an administrator adds it to
a project, with a role of viewer, member or admin. It works in those projects only, and its changes are audited as the
app. A person who is present always wins.

## Package and sign

A `.workext` file is a gzip-compressed tar archive named `<id>-<version>.workext`, with `manifest.json` at its root.
No symlinks, no absolute paths, at most 50 MiB packed, 200 MiB unpacked and 5000 entries. See the
[packaging reference](https://github.com/EversIT/work-extension-sdk/blob/main/docs/packaging.md).

Every release is signed with **Ed25519**. The signature covers the app id, the version and the SHA-256 of the
package. The public key goes into the repository index and is pinned by every administrator who adds your
repository. Keep the private key out of the repository, build logs and manifests. **Private keys are never
committed.** The [signing reference](https://github.com/EversIT/work-extension-sdk/blob/main/docs/signing.md)
covers key rotation and what to do if a key leaks.

## Publish a repository

A repository is a `repository.json` plus the packages it lists, served over https. It can be a GitHub repository
published with Pages, or any web server. It lists your apps and releases, your public keys and a `revoked` list of
package hashes you want instances to stop. Never edit the index by hand: the example repository's build script
writes the hash, size and signature. A release is immutable; to ship a change, raise the `version`. Set `yanked`
on a release to stop new installs, or list its hash under `revoked` to stop running copies.

See the [repository reference](https://github.com/EversIT/work-extension-sdk/blob/main/docs/repository.md) and
[what an instance checks](https://github.com/EversIT/work-extension-sdk/blob/main/docs/install-flow.md).

## Your first app in ten minutes

This path uses the [example marketplace](https://github.com/EversIT/work-marketplace-example). You need Git and
Node.js (its workflow uses Node 22) and OpenSSL, or Node alone for the key.

**1. Get the example and the SDK side by side.** The example finds the SDK's schemas in a sibling folder, or in the
folder named by `WORK_EXT_SCHEMAS`.

```sh
git clone https://github.com/EversIT/work-extension-sdk.git
git clone https://github.com/EversIT/work-marketplace-example.git my-apps
cd my-apps
npm install
```

To publish it as your own, remove the example's history and start a new one with `rm -rf .git && git init`.

**2. Create your signing key.** It is generated locally and never leaves your machine. `*.pem` is already ignored by
the example's `.gitignore`.

```sh
openssl genpkey -algorithm ed25519 -out my-repo-key.pem
node -e "const c=require('crypto');const k=c.createPublicKey(c.createPrivateKey(require('fs').readFileSync('my-repo-key.pem')));console.log(k.export({type:'spki',format:'der'}).subarray(-32).toString('base64'))"
```

The second command prints the public half. On macOS the system `openssl` may lack Ed25519; use Homebrew's, or
generate the key pair with Node's `crypto.generateKeyPairSync('ed25519')`.

**3. Say who you are.** In `repository.config.json` set your own `id`, `name`, `maintainer` (with a `contact` for
security reports) and a key: a key `id` such as `myname-2026`, the printed value as `publicKey`, and `status` of
`active`. The key in the example is a demo key whose private half does not exist, so you must replace it.

**4. Make an app.** Copy `apps/hello-panel` to `apps/my-app`, then in its `manifest.json` change the `id` to one
you own, the `name`, and the texts. Delete the apps you do not need. Because the example's releases were signed
with the demo key, also delete `repository.json` and the files in `releases/`; the build writes them again.
The app's page is `ui/panel.html`, which loads `panel.js` and `bridge.js`.

**5. Build and check.**

```sh
WORK_EXT_SIGNING_KEY_FILE=./my-repo-key.pem npm run build
npm run verify
```

The build packs each app, signs each new version and rewrites `repository.json`. A version that is already in the
index is never rebuilt: to ship a change, raise `version`. `npm run verify` checks the result the way an instance
does: schema, size, hash, signature and manifest.

**6. Try it in work.** An instance reads repositories over https. For a test on your own machine, serve the folder
and allow what a local test needs on the instance (see [Configuration](/CONFIGURATION)):

```sh
python3 -m http.server 8000
```

Set `WORK_EXTENSIONS_ALLOW_HTTP` and `WORK_EXTENSIONS_ALLOW_PRIVATE` to `true` for the test only. Then open
**Administration → Repositories**, choose **Add repository**, enter `http://localhost:8000/repository.json`, compare
the fingerprint with the key you made, and add it. In **Marketplace**, install your app and agree to its
permissions. Open an issue to see your panel.

**7. Publish.** Commit `repository.json`, `releases/` and `apps/`. The example's GitHub workflow publishes them with
Pages when you push a tag (`git tag v1 && git push --tags`). It only verifies what you committed; the signing key
stays on your machine and never reaches CI. Tell your users the key fingerprint somewhere else, such as your README,
so they can compare it when they add the repository.

## Test locally

Run `npm run verify` after every build, and raise the version for each change, because a released version is
immutable. Install from a development instance as in step 6, and watch the audit log under **Administration** to see
what your app changes. `npm test` in the SDK tests the bridge client.

## Reference

All in the [SDK repository](https://github.com/EversIT/work-extension-sdk): the
[overview](https://github.com/EversIT/work-extension-sdk/blob/main/docs/overview.md),
[manifest](https://github.com/EversIT/work-extension-sdk/blob/main/docs/manifest.md),
[bridge](https://github.com/EversIT/work-extension-sdk/blob/main/docs/bridge.md),
[WebAssembly](https://github.com/EversIT/work-extension-sdk/blob/main/docs/wasm.md),
[packaging](https://github.com/EversIT/work-extension-sdk/blob/main/docs/packaging.md),
[repository](https://github.com/EversIT/work-extension-sdk/blob/main/docs/repository.md),
[signing](https://github.com/EversIT/work-extension-sdk/blob/main/docs/signing.md) and
[install flow](https://github.com/EversIT/work-extension-sdk/blob/main/docs/install-flow.md) pages, and the
[manifest schema](https://github.com/EversIT/work-extension-sdk/blob/main/schemas/manifest.schema.json) and
[repository schema](https://github.com/EversIT/work-extension-sdk/blob/main/schemas/repository.schema.json),
which are the source of truth.

Next: see how administrators install and manage apps in [Apps](/apps), and read the [Security model](/SECURITY-MODEL).
