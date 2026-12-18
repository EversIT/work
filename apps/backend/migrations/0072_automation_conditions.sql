-- Conditions ("if ...") and a log line in a rule, rules a person starts by hand, and a run that a
-- condition stopped.
ALTER TABLE automations DROP CONSTRAINT automations_trigger_type_check;
ALTER TABLE automations ADD CONSTRAINT automations_trigger_type_check
    CHECK (trigger_type IN ('card_created','field_updated','stage_changed','comment_created',
                            'comment_updated','comment_deleted','card_deleted',
                            'attachment_added','attachment_removed',
                            'assignee_added','assignee_removed','webhook','date_arrives','manual'));
ALTER TABLE automation_steps DROP CONSTRAINT automation_steps_action_type_check;
ALTER TABLE automation_steps ADD CONSTRAINT automation_steps_action_type_check
    CHECK (action_type IN ('create_card','create_sub_card','set_field','create_comment','change_assignee',
                           'set_stage','send_webhook','send_email','condition','log_action'));
ALTER TABLE automation_runs DROP CONSTRAINT automation_runs_status_check;
ALTER TABLE automation_runs ADD CONSTRAINT automation_runs_status_check
    CHECK (status IN ('running','completed','failed','stopped'));
ALTER TABLE automation_runs ADD COLUMN log text;
