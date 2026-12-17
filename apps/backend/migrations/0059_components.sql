-- Components of a project: the parts of the product issues belong to ("API", "Mobile app"), each
-- with an optional lead. An issue can belong to several.
CREATE TABLE components (
    id           uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    description  text NOT NULL DEFAULT '' CHECK (char_length(description) <= 2000),
    lead_id      uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX components_name_idx ON components(workspace_id, lower(name));

CREATE TABLE card_components (
    card_id      uuid NOT NULL REFERENCES cards(id) ON DELETE CASCADE,
    component_id uuid NOT NULL REFERENCES components(id) ON DELETE CASCADE,
    PRIMARY KEY (card_id, component_id)
);
CREATE INDEX card_components_component_idx ON card_components(component_id);
