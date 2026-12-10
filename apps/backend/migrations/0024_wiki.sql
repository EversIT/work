-- The wiki: spaces of pages per workspace (what the app calls a project), like Confluence.
--
-- * A wiki space is public to the members of the project or private (admins and explicit grants,
--   through `resource_grants` with type `wiki_space`), exactly like the spaces of lists.
-- * Pages form a tree. `position` orders siblings; moving a page between two others takes the
--   midpoint, so a move writes one row.
-- * A page restricted for viewing hides it and everything below it from everyone not listed; an
--   edit restriction applies to that page only (Confluence's rules). Space admins are never locked
--   out.
-- * Every saved change is a version. `pages` holds the current one, `page_versions` all of them,
--   including the current one, so history needs no join with `pages`.
-- * `body_text` is the page as plain text (Markdown); the server writes it with every body, and
--   the full-text index is built from it and the title.

ALTER TABLE resource_grants DROP CONSTRAINT resource_grants_resource_type_check;
ALTER TABLE resource_grants ADD CONSTRAINT resource_grants_resource_type_check
    CHECK (resource_type IN ('space','list','wiki_space'));

CREATE TABLE wiki_spaces (
    id           uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    key          text NOT NULL CHECK (key ~ '^[A-Z][A-Z0-9]{1,9}$'),
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    description  text NOT NULL DEFAULT '' CHECK (char_length(description) <= 2000),
    access_type  text NOT NULL DEFAULT 'public' CHECK (access_type IN ('public','private')),
    homepage_id  uuid,
    created_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    deleted_at   timestamptz
);
-- A key names one space of the workspace; a deleted space gives its key back.
CREATE UNIQUE INDEX wiki_spaces_key_idx ON wiki_spaces(workspace_id, key) WHERE deleted_at IS NULL;

CREATE TABLE pages (
    id          uuid PRIMARY KEY,
    space_id    uuid NOT NULL REFERENCES wiki_spaces(id) ON DELETE CASCADE,
    parent_id   uuid REFERENCES pages(id) ON DELETE CASCADE,
    position    double precision NOT NULL DEFAULT 0,
    title       text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 255),
    body        jsonb NOT NULL,
    body_text   text NOT NULL DEFAULT '',
    kind        text NOT NULL DEFAULT 'page' CHECK (kind IN ('page','blog')),
    version     integer NOT NULL DEFAULT 1,
    created_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    updated_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    deleted_at  timestamptz,
    search      tsvector GENERATED ALWAYS AS (
        setweight(to_tsvector('simple', title), 'A') ||
        setweight(to_tsvector('simple', left(body_text, 500000)), 'B')
    ) STORED,
    CHECK (parent_id IS NULL OR parent_id <> id)
);
CREATE INDEX pages_children_idx ON pages(space_id, parent_id, position) WHERE deleted_at IS NULL;
CREATE INDEX pages_search_idx ON pages USING gin(search);

ALTER TABLE wiki_spaces ADD CONSTRAINT wiki_spaces_homepage_fk
    FOREIGN KEY (homepage_id) REFERENCES pages(id) ON DELETE SET NULL;

CREATE TABLE page_versions (
    page_id    uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    version    integer NOT NULL,
    title      text NOT NULL,
    body       jsonb NOT NULL,
    author_id  uuid REFERENCES users(id) ON DELETE SET NULL,
    message    text NOT NULL DEFAULT '' CHECK (char_length(message) <= 500),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (page_id, version)
);

CREATE TABLE page_restrictions (
    page_id uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    kind    text NOT NULL CHECK (kind IN ('view','edit')),
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (page_id, kind, user_id)
);
CREATE INDEX page_restrictions_user_idx ON page_restrictions(user_id);

-- The live editing state of a page (Yjs), like `collab_docs` for issue fields.
CREATE TABLE page_collab_docs (
    page_id    uuid PRIMARY KEY REFERENCES pages(id) ON DELETE CASCADE,
    state      bytea NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);
