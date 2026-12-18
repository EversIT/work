-- Service level targets of a desk, like Jira Service Management: how quickly an agent should
-- first answer a request and how quickly it should be resolved. NULL: no target.
ALTER TABLE service_desks
    ADD COLUMN sla_first_response_minutes integer CHECK (sla_first_response_minutes BETWEEN 1 AND 525600),
    ADD COLUMN sla_resolution_minutes     integer CHECK (sla_resolution_minutes BETWEEN 1 AND 525600);
