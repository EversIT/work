-- Comments, attachments and labels of wiki pages.
--
-- * Comments sit below a page and can be answered (one level of replies, as in Confluence). A
--   deleted comment that has replies stays as a placeholder, so the conversation keeps its shape.
-- * Attachments link uploaded files (`files`) to a page. A file that belongs to pages can only be
--   downloaded by someone who can read one of them (see `routes/files.rs`).
-- * Labels are short lower-case words; pages are found by them in the search.

CREATE TABLE page_comments (
    id         uuid PRIMARY KEY,
    page_id    uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    parent_id  uuid REFERENCES page_comments(id) ON DELETE CASCADE,
    author_id  uuid REFERENCES users(id) ON DELETE SET NULL,
    body       jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz
);
CREATE INDEX page_comments_page_idx ON page_comments(page_id, created_at);

CREATE TABLE page_attachments (
    page_id  uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    file_id  uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    added_by uuid REFERENCES users(id) ON DELETE SET NULL,
    added_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (page_id, file_id)
);
CREATE INDEX page_attachments_file_idx ON page_attachments(file_id);

CREATE TABLE page_labels (
    page_id uuid NOT NULL REFERENCES pages(id) ON DELETE CASCADE,
    label   text NOT NULL CHECK (label ~ '^[a-z0-9][a-z0-9_-]{0,49}$'),
    PRIMARY KEY (page_id, label)
);
CREATE INDEX page_labels_label_idx ON page_labels(label);

-- Notifications can point at a page (a mention in a page comment).
ALTER TABLE notifications DROP CONSTRAINT notifications_related_resource_type_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_related_resource_type_check
    CHECK (related_resource_type IN ('card','list','page'));
