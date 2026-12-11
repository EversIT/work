-- Operations, as Jira Service Management has it (formerly Opsgenie): alerts from monitoring tools,
-- who is on call, escalation when nobody answers, and incidents. Everything belongs to a workspace;
-- its members read it, members (role `member` or more) act on alerts and incidents, admins set up
-- teams, schedules, escalations and integrations.

CREATE TABLE ops_teams (
    id           uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ops_teams_workspace_idx ON ops_teams(workspace_id);

CREATE TABLE ops_team_members (
    team_id uuid NOT NULL REFERENCES ops_teams(id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (team_id, user_id)
);

-- An on-call schedule: one or more rotations, and overrides that take precedence.
CREATE TABLE ops_schedules (
    id           uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    team_id      uuid REFERENCES ops_teams(id) ON DELETE SET NULL,
    name         text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ops_schedules_workspace_idx ON ops_schedules(workspace_id);

-- Participants take turns of `length_minutes`, in order, from `starts_at` on.
CREATE TABLE ops_rotations (
    id             uuid PRIMARY KEY,
    schedule_id    uuid NOT NULL REFERENCES ops_schedules(id) ON DELETE CASCADE,
    name           text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    starts_at      timestamptz NOT NULL,
    ends_at        timestamptz,
    length_minutes integer NOT NULL CHECK (length_minutes BETWEEN 60 AND 525600),
    participants   uuid[] NOT NULL DEFAULT '{}' CHECK (cardinality(participants) <= 100),
    sort_order     integer NOT NULL DEFAULT 0,
    created_at     timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_at IS NULL OR ends_at > starts_at)
);
CREATE INDEX ops_rotations_schedule_idx ON ops_rotations(schedule_id, sort_order);

-- Someone else is on call for a while (a swap, an illness): replaces the rotations meanwhile.
CREATE TABLE ops_overrides (
    id          uuid PRIMARY KEY,
    schedule_id uuid NOT NULL REFERENCES ops_schedules(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    starts_at   timestamptz NOT NULL,
    ends_at     timestamptz NOT NULL,
    created_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_at > starts_at)
);
CREATE INDEX ops_overrides_schedule_idx ON ops_overrides(schedule_id, starts_at);

-- Who is told when an alert stays unanswered: steps after a delay, the whole run repeated.
CREATE TABLE ops_escalations (
    id                   uuid PRIMARY KEY,
    workspace_id         uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name                 text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    repeat_after_minutes integer CHECK (repeat_after_minutes BETWEEN 1 AND 1440),
    repeat_count         integer NOT NULL DEFAULT 0 CHECK (repeat_count BETWEEN 0 AND 20),
    created_at           timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ops_escalations_workspace_idx ON ops_escalations(workspace_id);

CREATE TABLE ops_escalation_steps (
    id            uuid PRIMARY KEY,
    escalation_id uuid NOT NULL REFERENCES ops_escalations(id) ON DELETE CASCADE,
    sort_order    integer NOT NULL,
    delay_minutes integer NOT NULL CHECK (delay_minutes BETWEEN 0 AND 1440),
    target_type   text NOT NULL CHECK (target_type IN ('user','schedule','team')),
    target_id     uuid NOT NULL
);
CREATE INDEX ops_escalation_steps_idx ON ops_escalation_steps(escalation_id, sort_order);

-- A monitoring tool sending alerts: an API key (only its SHA-256 is kept), and/or an address on
-- the service desk mail domain.
CREATE TABLE ops_integrations (
    id               uuid PRIMARY KEY,
    workspace_id     uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name             text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    token_hash       bytea NOT NULL UNIQUE,
    token_prefix     text NOT NULL,
    email_local      text CHECK (email_local ~ '^[a-z0-9][a-z0-9._-]{0,62}$'),
    team_id          uuid REFERENCES ops_teams(id) ON DELETE SET NULL,
    escalation_id    uuid REFERENCES ops_escalations(id) ON DELETE SET NULL,
    default_priority text NOT NULL DEFAULT 'P3' CHECK (default_priority IN ('P1','P2','P3','P4','P5')),
    enabled          boolean NOT NULL DEFAULT true,
    last_used_at     timestamptz,
    created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ops_integrations_workspace_idx ON ops_integrations(workspace_id);
CREATE UNIQUE INDEX ops_integrations_email_uniq ON ops_integrations(email_local) WHERE email_local IS NOT NULL;

CREATE TABLE ops_incidents (
    id                 uuid PRIMARY KEY,
    workspace_id       uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    number             integer NOT NULL,
    title              text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 255),
    description        text NOT NULL DEFAULT '' CHECK (char_length(description) <= 20000),
    priority           text NOT NULL DEFAULT 'P2' CHECK (priority IN ('P1','P2','P3','P4','P5')),
    status             text NOT NULL DEFAULT 'open' CHECK (status IN ('open','resolved','closed')),
    commander_id       uuid REFERENCES users(id) ON DELETE SET NULL,
    card_id            uuid REFERENCES cards(id) ON DELETE SET NULL,
    postmortem_page_id uuid,
    created_by         uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    resolved_at        timestamptz,
    UNIQUE (workspace_id, number)
);
CREATE INDEX ops_incidents_workspace_idx ON ops_incidents(workspace_id, status, created_at DESC);

-- The incident's timeline: status changes and updates to stakeholders.
CREATE TABLE ops_incident_updates (
    id          uuid PRIMARY KEY,
    incident_id uuid NOT NULL REFERENCES ops_incidents(id) ON DELETE CASCADE,
    kind        text NOT NULL CHECK (kind IN ('created','update','status','alert','link','postmortem')),
    message     text NOT NULL CHECK (char_length(message) <= 5000),
    author_id   uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ops_incident_updates_idx ON ops_incident_updates(incident_id, created_at);

-- People kept informed about an incident (they get its updates).
CREATE TABLE ops_incident_stakeholders (
    incident_id uuid NOT NULL REFERENCES ops_incidents(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (incident_id, user_id)
);

ALTER TABLE workspaces ADD COLUMN next_alert_number integer NOT NULL DEFAULT 1,
                       ADD COLUMN next_incident_number integer NOT NULL DEFAULT 1;

CREATE TABLE ops_alerts (
    id                 uuid PRIMARY KEY,
    workspace_id       uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    number             integer NOT NULL,
    message            text NOT NULL CHECK (char_length(message) BETWEEN 1 AND 255),
    description        text NOT NULL DEFAULT '' CHECK (char_length(description) <= 15000),
    -- The sender's key for "the same problem": a repeat of an open alert only counts up.
    alias              text NOT NULL CHECK (char_length(alias) BETWEEN 1 AND 512),
    priority           text NOT NULL DEFAULT 'P3' CHECK (priority IN ('P1','P2','P3','P4','P5')),
    status             text NOT NULL DEFAULT 'open' CHECK (status IN ('open','closed')),
    source             text NOT NULL DEFAULT '' CHECK (char_length(source) <= 100),
    entity             text NOT NULL DEFAULT '' CHECK (char_length(entity) <= 512),
    tags               text[] NOT NULL DEFAULT '{}' CHECK (cardinality(tags) <= 20),
    details            jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(details) = 'object'),
    occurrences        integer NOT NULL DEFAULT 1,
    integration_id     uuid REFERENCES ops_integrations(id) ON DELETE SET NULL,
    team_id            uuid REFERENCES ops_teams(id) ON DELETE SET NULL,
    escalation_id      uuid REFERENCES ops_escalations(id) ON DELETE SET NULL,
    owner_id           uuid REFERENCES users(id) ON DELETE SET NULL,
    incident_id        uuid REFERENCES ops_incidents(id) ON DELETE SET NULL,
    acknowledged_at    timestamptz,
    acknowledged_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    snoozed_until      timestamptz,
    closed_at          timestamptz,
    closed_by          uuid REFERENCES users(id) ON DELETE SET NULL,
    -- Escalation progress: the next step to run, in which round, and when.
    escalation_step    integer NOT NULL DEFAULT 0,
    escalation_round   integer NOT NULL DEFAULT 0,
    escalation_started timestamptz,
    next_escalation_at timestamptz,
    created_by         uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    last_occurred_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (workspace_id, number)
);
CREATE INDEX ops_alerts_workspace_idx ON ops_alerts(workspace_id, status, created_at DESC);
CREATE UNIQUE INDEX ops_alerts_open_alias ON ops_alerts(workspace_id, alias) WHERE status = 'open';
CREATE INDEX ops_alerts_escalation_idx ON ops_alerts(next_escalation_at) WHERE status = 'open' AND next_escalation_at IS NOT NULL;
CREATE INDEX ops_alerts_snooze_idx ON ops_alerts(snoozed_until) WHERE status = 'open' AND snoozed_until IS NOT NULL;
CREATE INDEX ops_alerts_incident_idx ON ops_alerts(incident_id);

CREATE TABLE ops_alert_log (
    id         uuid PRIMARY KEY,
    alert_id   uuid NOT NULL REFERENCES ops_alerts(id) ON DELETE CASCADE,
    kind       text NOT NULL CHECK (kind IN ('created','repeated','acknowledged','unacknowledged','closed','reopened','note','notified','escalated','snoozed','assigned','priority','incident')),
    message    text NOT NULL DEFAULT '' CHECK (char_length(message) <= 5000),
    actor_id   uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX ops_alert_log_idx ON ops_alert_log(alert_id, created_at);

-- Notifications can point at alerts and incidents.
ALTER TABLE notifications DROP CONSTRAINT notifications_type_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_type_check
    CHECK (type IN ('system_announcement','subscription','mention','comment','assigned','unassigned','stage_updated','automation','ops_alert','ops_incident'));
ALTER TABLE notifications DROP CONSTRAINT notifications_related_resource_type_check;
ALTER TABLE notifications ADD CONSTRAINT notifications_related_resource_type_check
    CHECK (related_resource_type IN ('card','list','page','ops_alert','ops_incident'));
