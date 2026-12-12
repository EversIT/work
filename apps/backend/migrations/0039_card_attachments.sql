-- Files attached to an issue (dropped into its description, or added to its attachments).
CREATE TABLE card_attachments (
    card_id  uuid NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    file_id  uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    added_by uuid REFERENCES users(id) ON DELETE SET NULL,
    added_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (card_id, file_id)
);
CREATE INDEX card_attachments_file_idx ON card_attachments(file_id);
