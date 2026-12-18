-- Rules on a timetable ("every day at 8:00"), the otherwise-branch of a condition, and the actions
-- that clone an issue or link two issues.
ALTER TABLE automations DROP CONSTRAINT automations_trigger_type_check;
ALTER TABLE automations ADD CONSTRAINT automations_trigger_type_check
    CHECK (trigger_type IN ('card_created','field_updated','stage_changed','comment_created',
                            'comment_updated','comment_deleted','card_deleted',
                            'attachment_added','attachment_removed',
                            'assignee_added','assignee_removed','webhook','date_arrives','manual','scheduled'));
ALTER TABLE automation_steps DROP CONSTRAINT automation_steps_action_type_check;
ALTER TABLE automation_steps ADD CONSTRAINT automation_steps_action_type_check
    CHECK (action_type IN ('create_card','create_sub_card','set_field','create_comment','change_assignee',
                           'set_stage','send_webhook','send_email','condition','log_action',
                           'else_branch','clone_card','link_issues'));
-- A scheduled rule fires once per moment, whichever instance of the server notices it first.
CREATE TABLE automation_scheduled_fires (
    automation_id uuid NOT NULL REFERENCES automations(id) ON DELETE CASCADE,
    fire_at       timestamptz NOT NULL,
    PRIMARY KEY (automation_id, fire_at)
);
