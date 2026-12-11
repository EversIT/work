-- A workflow: which status may follow which, as in Jira. A status without rows may move to any
-- other (the default, and how every existing project stays); once a status has rows, issues in it
-- may only move to the statuses listed.
CREATE TABLE list_stage_transitions (
    from_stage uuid NOT NULL REFERENCES list_stages(id) ON DELETE CASCADE,
    to_stage   uuid NOT NULL REFERENCES list_stages(id) ON DELETE CASCADE,
    PRIMARY KEY (from_stage, to_stage),
    CHECK (from_stage <> to_stage)
);
CREATE INDEX list_stage_transitions_to_idx ON list_stage_transitions(to_stage);
