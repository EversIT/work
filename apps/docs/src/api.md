# Using the API

Everything the web app does is a documented REST call, and your own scripts, integrations and AI agents can make
the same calls. This page covers signing in with a token, what to expect back and where the full reference is.

## The reference is on your instance

Every instance describes its own API as an OpenAPI document:

```text
https://work.example.com/api/v1/openapi.json
```

It lists every endpoint with its parameters, bodies and answers, and always matches the version you run. Feed it
to a client generator (for example [orval](https://orval.dev), [openapi-generator](https://openapi-generator.tech)
or `openapi-typescript`) to get a typed client in your language. The web app itself uses a client generated this
way, so nothing the app can do is out of your reach.

::: tip Finding the call behind a screen
Open your browser's developer tools on the **Network** tab, do the thing in work, and look at the `/api/v1/...` call
it made. The path and body are what you send from a script.
:::

## Signing in with a token

Create a token under **Settings → API tokens** (see [Your account](/account)). It starts with `wrk_`, is shown
**once**, and has:

| Property   | Meaning                                                                                      |
| ---------- | -------------------------------------------------------------------------------------------- |
| **Scope**  | `read` (only `GET` requests) or `write` (everything you may do).                             |
| **Expiry** | 1 to 365 days, or none.                                                                      |
| **Name**   | For you, to remember what uses it. Revoke a token at any time; it stops working immediately. |

A token acts **as you, with your permissions**: it can never see or change more than you can, and if you lose a
role in a project the token loses it too. Send it as a bearer token, or as the password of HTTP Basic with your
e-mail address:

```sh
curl -H "Authorization: Bearer wrk_…" https://work.example.com/api/v1/me
curl -u you@example.com:wrk_… https://work.example.com/api/v1/projects
```

Managing tokens, passwords, sessions and the account itself needs a browser session, so a leaked token cannot mint
more tokens or sign you out elsewhere.

::: warning Give a token as little as it needs
For a dashboard or a report use a `read` token. For an integration that writes, make a separate account with only
the roles it needs and a token of that account, so a leak reaches only what that account can reach.
:::

## Making a change

Send JSON and the header `content-type: application/json`. To create an issue in a list:

```sh
curl -X POST \
  -H "Authorization: Bearer wrk_…" -H "content-type: application/json" \
  -d '{"data":{"title":"Created through the API"}}' \
  https://work.example.com/api/v1/lists/<list-id>/cards
```

The fields of an issue go in `data`, keyed by the field's slug (`title` above). Which fields an issue type has is
served by the issue-type endpoints in the OpenAPI document; reading an existing issue first also shows the shape.

## Answers and errors

A successful call answers with a `2xx` status and JSON. A failed one answers with a status and a body of one
field:

```json
{ "error": "not found" }
```

| Status | Meaning                                                                                          |
| ------ | ------------------------------------------------------------------------------------------------ |
| `400`  | The request is not valid: the `error` says what is wrong.                                        |
| `401`  | No valid sign-in: the token is missing, expired or revoked.                                      |
| `403`  | You are known but not allowed: for example a `read` token used for a change.                     |
| `404`  | Not found, **or not visible to you**. work does not tell the two apart, so ids cannot be probed. |
| `409`  | The change conflicts with the current state.                                                     |
| `429`  | Too many requests. Wait and try again.                                                           |

An API token may make 600 requests per minute. Sign-in attempts are limited separately and more strictly.

## AI agents and MCP

work also speaks the Model Context Protocol, so an AI agent can search, read, create and comment on issues with the
same token and the same permission checks. See [AI assistant and MCP](/ai).

## Apps

An app that runs inside work has its own, narrower way in to this API: only what its administrator approved, and
only for the person using it. See [Build an app](/build-apps).

Next: [Your account](/account), [AI assistant and MCP](/ai), [Build an app](/build-apps).

<!-- throw-away change to try the documentation-only skip of the browser tests -->
