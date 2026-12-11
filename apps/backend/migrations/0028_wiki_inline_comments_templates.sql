-- Inline comments and page templates in the wiki.
--
-- * A comment belongs to a passage of the page: `quote` is the text it was written on and
--   `occurrence` which match of that text it is (0 = the first), counted over the page's text.
--   The page itself is not changed by commenting, so readers can comment and versions stay clean;
--   a comment whose passage was edited away is shown as detached. Without a quote a comment is
--   about the whole page (all comments written before this migration).
-- * A thread (a top-level comment and its replies) can be resolved and opened again.
-- * Templates are rich-text bodies a space offers for new pages, next to the built-in ones.

ALTER TABLE page_comments
    ADD COLUMN quote       text,
    ADD COLUMN occurrence  integer NOT NULL DEFAULT 0 CHECK (occurrence >= 0),
    ADD COLUMN resolved_at timestamptz,
    ADD COLUMN resolved_by uuid REFERENCES users(id) ON DELETE SET NULL;

CREATE TABLE page_templates (
    id          uuid PRIMARY KEY,
    space_id    uuid NOT NULL REFERENCES wiki_spaces(id) ON DELETE CASCADE,
    name        text NOT NULL,
    description text NOT NULL DEFAULT '',
    body        jsonb NOT NULL,
    created_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX page_templates_space_idx ON page_templates(space_id, name);
