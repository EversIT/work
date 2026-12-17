# Assets

Assets is a database for what your organisation runs and owns: servers, services, devices,
licences, contracts, locations. **Object schemas** hold **object
types** with **attributes**, and **objects** of those types point at each other through
**references**. Issues can hold objects in a field, so an incident names the service it hit.

Open **Assets** in the app switcher.

## Object schemas

A schema belongs to the organisation (all its workspaces) and has a key such as `IT`: its
objects are `IT-1`, `IT-2`, … Members of the organisation can create schemas; whoever creates one
administers it.

- **Access:** a _public_ schema can be read by every member of the organisation, and members edit
  its objects (viewers only read). A _private_ schema is only seen by the people it is shared
  with. Grants give a person **read**, **edit** or **manage**. Organisation admins manage every
  schema. Restricted members only see schemas shared with them.
- **Manage** means changing the schema itself: object types, attributes, access.

## Object types and attributes

Object types form a tree. A type inherits the attributes of its parent: a _Server_ below
_Hardware_ has Hardware's _Status_ and _Owner_ and its own _Operating system_.

Every object has a key and a name. Attributes add to that:

| Type                                | Holds                                                          |
| ----------------------------------- | -------------------------------------------------------------- |
| Text, Long text, URL, Email         | text                                                           |
| IP address                          | an IPv4/IPv6 address or a network (`10.0.0.0/8`)               |
| Number, Yes/No, Date, Date and time | as named                                                       |
| Select, Status                      | one of its options (Select: several, if allowed)               |
| Person                              | members of the organisation                                    |
| Object reference                    | other objects, of a chosen type or one below it, in any schema |
| Issue                               | issues of the organisation                                     |

Attributes can be required. Deleting an attribute deletes its values; deleting a type deletes its
subtypes and their objects; deleting an object removes it from every reference.

Every change to an object is kept in its **history**. An object's page also shows what it points
at, what points at it, and the issues that hold it.

## Searching with AQL

Objects are searched with AQL, the same language as [issue queries](./queries.md):

```text
objectType = Server AND Status = Active ORDER BY name
"Operating system" = Linux AND Owner = currentUser()
objectType in objectTypeAndChildren(Hardware)
"Runs on" = IT-12
text ~ "web" AND updated >= -7d
```

Fields: `objectType` (and the function `objectTypeAndChildren()`), `key`, `name`,
`objectSchema`, `created`, `updated`, `text` (full text over name and values), and every
attribute by its name. A reference attribute takes object keys or names and `~` searches the names
of the objects it points at. Operators and functions are those of issue queries; `WAS` and
`CHANGED` are for issues only.

## Assets on issues

Add a field of type **Asset** to an issue type (workspace settings → issue types) and choose the
object type it holds. In issue queries the field takes object keys or names, or `aql()` for the
objects an AQL query finds:

```text
"Affected service" = IT-12
"Affected service" in aql("objectType = Service AND Status = Active")
"Affected service" ~ shop
```

## Storage and backups

Assets live in their own database schema (`assets`) of the instance's PostgreSQL, behind a store
interface in the backend: they scale with the backend instances like everything else and are part
of every [backup](./operate.md). The API is under `/api/v1/assets/…` and
`/api/v1/projects/{id}/assets/…`; the MCP server offers `search_assets`, `get_asset`, `list_asset_types`, `create_asset` and `update_asset`.
