-- Approvals on issues, like the approvals of Jira Service Management: somebody with access to the
-- issue asks a person to approve or decline it, and that person decides.
CREATE TABLE card_approvals (
    id           uuid PRIMARY KEY,
    card_id      uuid NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    approver_id  uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    requested_by uuid REFERENCES users(id) ON DELETE SET NULL,
    status       text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','approved','declined')),
    comment      text NOT NULL DEFAULT '' CHECK (char_length(comment) <= 1000),
    created_at   timestamptz NOT NULL DEFAULT now(),
    decided_at   timestamptz,
    UNIQUE (card_id, approver_id)
);
CREATE INDEX card_approvals_approver_idx ON card_approvals (approver_id, status);
