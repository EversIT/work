-- Automations on edited and deleted comments, deleted issues and attached or removed files.
ALTER TABLE automations DROP CONSTRAINT automations_trigger_type_check;
ALTER TABLE automations ADD CONSTRAINT automations_trigger_type_check
    CHECK (trigger_type IN ('card_created','field_updated','stage_changed','comment_created',
                            'comment_updated','comment_deleted','card_deleted',
                            'attachment_added','attachment_removed',
                            'assignee_added','assignee_removed','webhook','date_arrives'));
