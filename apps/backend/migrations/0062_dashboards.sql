-- Dashboards of a project: a page of widgets, each one a question put to the issues (a count, a
-- breakdown, a short list) in the query language. They are shared with the whole project.
CREATE TABLE dashboards (
    id           uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    owner_id     uuid REFERENCES users(id) ON DELETE SET NULL,
    -- [{ "id", "kind": "count"|"breakdown"|"list"|"goals", "title", "query", "group_by", "wide" }]
    widgets      jsonb NOT NULL DEFAULT '[]',
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX dashboards_workspace_idx ON dashboards(workspace_id, created_at);
