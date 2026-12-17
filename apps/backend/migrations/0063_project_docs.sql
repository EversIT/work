-- Docs of a project: the wiki spaces or single pages that belong to it, shown with the project
-- (side navigation, summary). Only a link: what a reader sees stays up to the wiki's own rules.
CREATE TABLE project_docs (
    id           uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    space_id     uuid NOT NULL REFERENCES wiki_spaces(id) ON DELETE CASCADE,
    page_id      uuid REFERENCES pages(id) ON DELETE CASCADE,
    added_by     uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX project_docs_unique_idx
    ON project_docs(workspace_id, space_id, COALESCE(page_id, '00000000-0000-0000-0000-000000000000'));
