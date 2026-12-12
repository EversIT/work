-- Checklists: on an issue, or a person's own (a to-do list of their own, not tied to an issue).
CREATE TABLE checklists (
    id         uuid PRIMARY KEY,
    card_id    uuid REFERENCES cards(id) ON DELETE CASCADE,
    owner_id   uuid REFERENCES users(id) ON DELETE CASCADE,
    title      text NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    sort_order integer NOT NULL DEFAULT 0,
    created_by uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((card_id IS NULL) <> (owner_id IS NULL))
);
CREATE INDEX checklists_card_idx ON checklists(card_id) WHERE card_id IS NOT NULL;
CREATE INDEX checklists_owner_idx ON checklists(owner_id) WHERE owner_id IS NOT NULL;

CREATE TABLE checklist_items (
    id           uuid PRIMARY KEY,
    checklist_id uuid NOT NULL REFERENCES checklists(id) ON DELETE CASCADE,
    text         text NOT NULL CHECK (length(text) BETWEEN 1 AND 1000),
    done         boolean NOT NULL DEFAULT false,
    done_at      timestamptz,
    done_by      uuid REFERENCES users(id) ON DELETE SET NULL,
    due_date     date,
    assignee_id  uuid REFERENCES users(id) ON DELETE SET NULL,
    sort_order   integer NOT NULL DEFAULT 0,
    created_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX checklist_items_list_idx ON checklist_items(checklist_id, sort_order);
CREATE INDEX checklist_items_assignee_idx ON checklist_items(assignee_id) WHERE NOT done;
