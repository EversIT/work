-- Goals of a project: an outcome somebody owns, with a due date and a status they keep up to
-- date. Progress is not typed in: it comes from the issues linked to the goal.
CREATE TABLE goals (
    id           uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 150),
    description  text NOT NULL DEFAULT '' CHECK (char_length(description) <= 4000),
    owner_id     uuid REFERENCES users(id) ON DELETE SET NULL,
    due_date     date,
    status       text NOT NULL DEFAULT 'on_track' CHECK (status IN ('on_track', 'at_risk', 'off_track', 'achieved')),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX goals_workspace_idx ON goals(workspace_id, created_at);

CREATE TABLE goal_cards (
    goal_id uuid NOT NULL REFERENCES goals(id) ON DELETE CASCADE,
    card_id uuid NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    PRIMARY KEY (goal_id, card_id)
);
CREATE INDEX goal_cards_card_idx ON goal_cards(card_id);
