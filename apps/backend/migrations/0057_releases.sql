-- Releases of a project (Jira's "versions"): a name, when it starts and is due, whether it went
-- out, and the issues that belong to it (an issue can ship in several).
CREATE TABLE releases (
    id           uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    description  text NOT NULL DEFAULT '' CHECK (char_length(description) <= 2000),
    starts_on    date,
    due_on       date,
    released_at  timestamptz,
    created_at   timestamptz NOT NULL DEFAULT now(),
    CHECK (starts_on IS NULL OR due_on IS NULL OR starts_on <= due_on)
);
CREATE UNIQUE INDEX releases_name_idx ON releases(workspace_id, lower(name));

CREATE TABLE card_releases (
    card_id    uuid NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    release_id uuid NOT NULL REFERENCES releases(id) ON DELETE CASCADE,
    PRIMARY KEY (card_id, release_id)
);
CREATE INDEX card_releases_release_idx ON card_releases(release_id);
