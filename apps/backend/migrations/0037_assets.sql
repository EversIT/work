-- Assets (like Jira Assets): object schemas of an organisation, object types with attributes (and
-- inheritance), objects, references between objects, and their history. They live in a schema of
-- their own, behind the `AssetStore` of the backend, so they can move to another store later
-- without touching the issue tables.

CREATE SCHEMA assets;

CREATE TABLE assets.schemas (
    id          uuid PRIMARY KEY,
    project_id  uuid NOT NULL REFERENCES public.projects(id) ON DELETE CASCADE,
    key         text NOT NULL CHECK (key ~ '^[A-Z][A-Z0-9]{1,9}$'),
    name        text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    description text NOT NULL DEFAULT '' CHECK (char_length(description) <= 2000),
    -- Public: every member of the project reads, members edit objects. Private: grants only.
    access_type text NOT NULL DEFAULT 'public' CHECK (access_type IN ('public','private')),
    next_number integer NOT NULL DEFAULT 1,
    created_by  uuid REFERENCES public.users(id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX schemas_key_idx ON assets.schemas (project_id, key);

CREATE TABLE assets.schema_grants (
    schema_id uuid NOT NULL REFERENCES assets.schemas(id) ON DELETE CASCADE,
    user_id   uuid NOT NULL REFERENCES public.users(id) ON DELETE CASCADE,
    role      text NOT NULL CHECK (role IN ('viewer','editor','admin')),
    PRIMARY KEY (schema_id, user_id)
);
CREATE INDEX schema_grants_user_idx ON assets.schema_grants (user_id);

-- A type inherits the attributes of its parent.
CREATE TABLE assets.object_types (
    id          uuid PRIMARY KEY,
    schema_id   uuid NOT NULL REFERENCES assets.schemas(id) ON DELETE CASCADE,
    parent_id   uuid REFERENCES assets.object_types(id) ON DELETE CASCADE,
    name        text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    description text NOT NULL DEFAULT '' CHECK (char_length(description) <= 2000),
    icon        text NOT NULL DEFAULT 'box' CHECK (char_length(icon) <= 64),
    position    integer NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (parent_id IS DISTINCT FROM id)
);
CREATE UNIQUE INDEX object_types_name_idx ON assets.object_types (schema_id, lower(name));

-- Every object has a key (`IT-12`) and a name; attributes come on top of those.
CREATE TABLE assets.attributes (
    id                uuid PRIMARY KEY,
    object_type_id    uuid NOT NULL REFERENCES assets.object_types(id) ON DELETE CASCADE,
    name              text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    type              text NOT NULL CHECK (type IN ('text','textarea','number','boolean','date','datetime','url','email',
                                                    'ipaddress','select','status','user','reference','issue')),
    description       text NOT NULL DEFAULT '' CHECK (char_length(description) <= 1000),
    required          boolean NOT NULL DEFAULT false,
    multiple          boolean NOT NULL DEFAULT false,
    -- The options of `select` and `status`, in order.
    options           jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(options) = 'array'),
    -- What a `reference` points at (objects of this type or of its subtypes).
    reference_type_id uuid REFERENCES assets.object_types(id) ON DELETE SET NULL,
    position          integer NOT NULL DEFAULT 0,
    created_at        timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX attributes_name_idx ON assets.attributes (object_type_id, lower(name));
CREATE INDEX attributes_reference_idx ON assets.attributes (reference_type_id);

CREATE TABLE assets.objects (
    id             uuid PRIMARY KEY,
    schema_id      uuid NOT NULL REFERENCES assets.schemas(id) ON DELETE CASCADE,
    object_type_id uuid NOT NULL REFERENCES assets.object_types(id) ON DELETE CASCADE,
    number         integer NOT NULL,
    name           text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 255),
    -- Attribute values by attribute id. An empty value is an absent key.
    data           jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(data) = 'object'),
    created_by     uuid REFERENCES public.users(id) ON DELETE SET NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    search         tsvector GENERATED ALWAYS AS (
                       to_tsvector('simple'::regconfig, name) || jsonb_to_tsvector('simple'::regconfig, data, '["string"]'::jsonb)) STORED
);
CREATE UNIQUE INDEX objects_number_idx ON assets.objects (schema_id, number);
CREATE INDEX objects_type_idx ON assets.objects (object_type_id, lower(name));
CREATE INDEX objects_data_idx ON assets.objects USING gin (data jsonb_path_ops);
CREATE INDEX objects_search_idx ON assets.objects USING gin (search);

-- The values of `reference` attributes as rows, for the inbound side ("what points here").
CREATE TABLE assets.object_references (
    from_object_id uuid NOT NULL REFERENCES assets.objects(id) ON DELETE CASCADE,
    attribute_id   uuid NOT NULL REFERENCES assets.attributes(id) ON DELETE CASCADE,
    to_object_id   uuid NOT NULL REFERENCES assets.objects(id) ON DELETE CASCADE,
    PRIMARY KEY (from_object_id, attribute_id, to_object_id)
);
CREATE INDEX object_references_to_idx ON assets.object_references (to_object_id);

CREATE TABLE assets.object_history (
    id           uuid PRIMARY KEY,
    object_id    uuid NOT NULL REFERENCES assets.objects(id) ON DELETE CASCADE,
    -- NULL: the object itself (created, renamed, moved to another type).
    attribute_id uuid REFERENCES assets.attributes(id) ON DELETE SET NULL,
    -- What changed, as it was called then: `created`, `name`, `type` or the attribute's name.
    field        text NOT NULL CHECK (char_length(field) BETWEEN 1 AND 100),
    from_value   jsonb,
    to_value     jsonb,
    changed_by   uuid REFERENCES public.users(id) ON DELETE SET NULL,
    changed_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX object_history_object_idx ON assets.object_history (object_id, changed_at);

-- Issue fields that hold objects: `asset`, limited to objects of one type (and its subtypes).
ALTER TABLE public.fields DROP CONSTRAINT fields_type_check;
ALTER TABLE public.fields ADD CONSTRAINT fields_type_check
    CHECK (type IN ('text','text_area','dropdown','label','user','date','date_time','number','percentage','checkbox',
                    'email','url','currency','stage','rich','card','asset'));
ALTER TABLE public.fields ADD COLUMN data_asset_type_id uuid REFERENCES assets.object_types(id) ON DELETE SET NULL;
