-- More of Jira's actions: delete the issue, add or remove watchers, log work.
ALTER TABLE automation_steps DROP CONSTRAINT automation_steps_action_type_check;
ALTER TABLE automation_steps ADD CONSTRAINT automation_steps_action_type_check
    CHECK (action_type IN ('create_card','create_sub_card','set_field','create_comment','change_assignee',
                           'set_stage','send_webhook','send_email','condition','log_action',
                           'else_branch','clone_card','link_issues',
                           'delete_issue','manage_watchers','log_work'));
