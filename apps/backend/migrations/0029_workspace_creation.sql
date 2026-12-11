-- Who may start organisations and workspaces, set in the admin panel. `admins`: instance
-- administrators; `granted`: they and the people given the right; `everyone`: every account.
-- NULL keeps the instance's configured default (WORK_WORKSPACE_CREATION).
CREATE TABLE instance_policy (
    id                 boolean PRIMARY KEY DEFAULT true CHECK (id),
    workspace_creation text CHECK (workspace_creation IN ('admins', 'granted', 'everyone')),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    updated_by         uuid REFERENCES users(id) ON DELETE SET NULL
);
INSERT INTO instance_policy (id) VALUES (true);

ALTER TABLE users ADD COLUMN can_create_workspaces boolean NOT NULL DEFAULT false;
