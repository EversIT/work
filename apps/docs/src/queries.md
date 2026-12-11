# Searching with queries

Besides the filter builder, issues can be searched with a query language much like Jira's JQL. Open
**Filters** in the top bar for a search across every workspace of the organisation, or switch a board
or list to **Query** next to its filters. The input suggests fields, operators, values and functions as
you type, colours the query, and underlines the first mistake.

```text
project = WEB AND status != Done AND assignee = currentUser() ORDER BY priority DESC
```

## Conditions

A condition is a field, an operator and a value. Conditions are joined with `AND`, `OR` and `NOT`,
and grouped with parentheses. Keywords are case-insensitive. Quote names and values that have
spaces: `"Story points" > 3`, `status = "In Progress"`.

| Operator                  | Meaning                                                            |
| ------------------------- | ------------------------------------------------------------------ |
| `=` `!=`                  | is / is not (`!=` leaves out issues with no value, as in Jira)     |
| `<` `<=` `>` `>=`         | numbers, dates, issue keys and ranked options (`priority >= High`) |
| `~` `!~`                  | contains / does not contain; `*` and `?` are wildcards             |
| `IN (…)` `NOT IN (…)`     | one of several values; `EMPTY` may be one of them                  |
| `IS EMPTY` `IS NOT EMPTY` | has no value / has a value                                         |
| `WAS` `WAS NOT` `WAS IN`  | held a value at some time (status, sprint and issue fields)        |
| `CHANGED`                 | was changed                                                        |

`WAS` and `CHANGED` take conditions on the change: `FROM`, `TO` (only `CHANGED`), `BY`, `AFTER`,
`BEFORE`, `ON` and `DURING (from, to)`:

```text
status changed from "In Progress" to Done by currentUser() after startOfWeek()
assignee was ada@example.org during (2026-11-01, 2026-11-30)
```

The history is kept from this version on; field changes made before were taken over from the
activity feed, status and sprint changes were not recorded before.

## Fields

| Field                                | Values                                                                               |
| ------------------------------------ | ------------------------------------------------------------------------------------ |
| `project`                            | workspace key or name                                                                |
| `key`, `issue`                       | issue key (`WEB-12`), `linkedIssues(WEB-12[, "is blocked by"])`                      |
| `type`                               | issue type name                                                                      |
| `status`, `statusCategory`           | status name; category `"To Do"`, `"In Progress"` or `Done`                           |
| `list`, `space`                      | name of a board/list or space                                                        |
| `sprint`                             | sprint name, `openSprints()`, `closedSprints()`, `futureSprints()`                   |
| `parent`                             | issue key                                                                            |
| `created`, `updated`                 | date or time                                                                         |
| `creator`                            | person                                                                               |
| `text`                               | full-text search over all text of an issue (`text ~ "login error"`)                  |
| `comment`                            | full-text search over its comments                                                   |
| `issueLinkType`                      | `blocks`, `"is blocked by"`, `duplicates`, `relates to`, `clones`, …                 |
| `summary`, `description`, `assignee` | the title, description and assignee field of every issue type                        |
| any issue field                      | by its name or slug (`priority`, `labels`, `"Due date"`, `story_points`)             |
| asset fields                         | object keys or names, `aql("objectType = Server")` ([Assets](./asset-management.md)) |

People are written as their e-mail address, their full name or `currentUser()`.

## Dates

Dates are `2026-12-24`, `24.12.2026` or `"2026-12-24 14:30"` (UTC). A day compares as the whole
day: `due = 2026-12-24` finds the issues due that day. Relative to now: `-7d`, `2w`, `-3h` (units
`y M w d h m`). Functions: `now()`, `startOfDay()`, `endOfDay()`, `startOfWeek()`, `endOfWeek()`,
`startOfMonth()`, `endOfMonth()`, `startOfYear()`, `endOfYear()`, each with an optional offset such
as `startOfWeek(-1)`. Weeks start on Monday.

## Sorting

`ORDER BY` takes up to five fields, each `ASC` or `DESC`. Options sort in their order, the first one
highest: `ORDER BY priority DESC` puts _Highest_ first.

## Saved filters

A search can be saved under a name. Saved filters are private until shared with the project; anyone
can star a filter they see. A filter's owner can change it; project admins can delete shared ones.

## API and MCP

`POST /api/v1/projects/{id}/issues/query` runs a query (`start_at`, `limit` up to 100),
`…/issues/query/validate` checks one and `…/issues/query/catalog` lists what queries can name. The
MCP server offers the same search as the `query_issues` tool. Results only ever contain issues the
caller may see.
