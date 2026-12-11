-- Service desks: a board (list) of type `service_desk` takes requests from a portal and by e-mail,
-- like Jira Service Management. The requests are ordinary issues of the board, so agents (the
-- board's members) work them with the same views, statuses and workflow as any other issue.

ALTER TABLE lists DROP CONSTRAINT lists_type_check;
ALTER TABLE lists ADD CONSTRAINT lists_type_check
    CHECK (type IN ('default_list','crm_contacts','crm_organizations','crm_deals','service_desk'));

CREATE TABLE service_desks (
    list_id           uuid PRIMARY KEY REFERENCES lists(id) ON DELETE CASCADE,
    -- Who may open the portal and raise requests. Always signed-in users:
    -- `everyone`: every user of the instance; `customers`: only those given the customer role.
    portal_access     text NOT NULL DEFAULT 'customers' CHECK (portal_access IN ('everyone','customers')),
    portal_intro      text NOT NULL DEFAULT '' CHECK (char_length(portal_intro) <= 2000),
    -- The local part of the desk's own address on the instance's service desk mail domain
    -- (`support` -> support@<domain>). NULL: the desk has no address of its own.
    email_local       text CHECK (email_local ~ '^[a-z0-9][a-z0-9._-]{0,62}$'),
    -- Mail from addresses without an account (or without portal access) still opens requests.
    email_open        boolean NOT NULL DEFAULT true,
    created_at        timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX service_desks_email_local_uniq ON service_desks (email_local) WHERE email_local IS NOT NULL;

-- The customer role: who may use a desk whose portal is not open to everyone.
CREATE TABLE service_desk_customers (
    list_id    uuid NOT NULL REFERENCES lists(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    added_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (list_id, user_id)
);
CREATE INDEX service_desk_customers_user_idx ON service_desk_customers(user_id);

-- A mail server of the customer's own, read over IMAP. The password is encrypted with
-- WORK_ENCRYPTION_KEY (AES-256-GCM, bound to the mailbox id) and never returned by the API.
CREATE TABLE service_desk_mailboxes (
    id              uuid PRIMARY KEY,
    list_id         uuid NOT NULL REFERENCES lists(id) ON DELETE CASCADE,
    address         citext NOT NULL CHECK (char_length(address) BETWEEN 3 AND 254),
    host            text NOT NULL CHECK (char_length(host) BETWEEN 1 AND 253),
    port            integer NOT NULL CHECK (port BETWEEN 1 AND 65535),
    tls             boolean NOT NULL DEFAULT true,
    username        text NOT NULL CHECK (char_length(username) BETWEEN 1 AND 254),
    secret          bytea NOT NULL,
    folder          text NOT NULL DEFAULT 'INBOX' CHECK (char_length(folder) BETWEEN 1 AND 200),
    enabled         boolean NOT NULL DEFAULT true,
    last_checked_at timestamptz,
    last_error      text,
    created_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX service_desk_mailboxes_list_idx ON service_desk_mailboxes(list_id);
CREATE UNIQUE INDEX service_desk_mailboxes_address_uniq ON service_desk_mailboxes(list_id, address);

-- Who asked: one row per request. The reporter may have no account (e-mail), so the address is kept.
CREATE TABLE service_requests (
    card_id        uuid PRIMARY KEY REFERENCES cards(id) ON DELETE CASCADE,
    list_id        uuid NOT NULL REFERENCES lists(id) ON DELETE CASCADE,
    channel        text NOT NULL CHECK (channel IN ('portal','email')),
    reporter_id    uuid REFERENCES users(id) ON DELETE SET NULL,
    reporter_email citext NOT NULL,
    reporter_name  text NOT NULL DEFAULT '' CHECK (char_length(reporter_name) <= 200),
    created_at     timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX service_requests_reporter_idx ON service_requests(reporter_id);
CREATE INDEX service_requests_email_idx ON service_requests(reporter_email);
CREATE INDEX service_requests_list_idx ON service_requests(list_id, created_at);

-- Mails already taken in, so a message read twice (two instances, a crash before it was marked
-- read) never opens two requests.
CREATE TABLE service_desk_inbound (
    message_id  text NOT NULL CHECK (char_length(message_id) <= 1000),
    list_id     uuid NOT NULL REFERENCES lists(id) ON DELETE CASCADE,
    card_id     uuid REFERENCES cards(id) ON DELETE SET NULL,
    sender      citext NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (list_id, message_id)
);
CREATE INDEX service_desk_inbound_sender_idx ON service_desk_inbound(list_id, sender, received_at);
