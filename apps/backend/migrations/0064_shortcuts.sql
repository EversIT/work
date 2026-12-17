-- Shortcuts of a project: named links (the CI, the design file, the status page) shown in the
-- project's side navigation. Only web addresses.
CREATE TABLE shortcuts (
    id           uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 60),
    url          text NOT NULL CHECK (char_length(url) <= 2000),
    created_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX shortcuts_workspace_idx ON shortcuts(workspace_id, created_at);
