-- Own logos for boards, board groups and wiki spaces: a small image instead of the icon.
CREATE TABLE logos (
    owner_kind   text NOT NULL CHECK (owner_kind IN ('list', 'space', 'wiki_space')),
    owner_id     uuid NOT NULL,
    content_type text NOT NULL,
    bytes        bytea NOT NULL CHECK (octet_length(bytes) BETWEEN 1 AND 262144),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    updated_by   uuid REFERENCES users(id) ON DELETE SET NULL,
    PRIMARY KEY (owner_kind, owner_id)
);

-- A logo goes with what it belongs to.
CREATE FUNCTION drop_logo() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM logos WHERE owner_kind = TG_ARGV[0] AND owner_id = OLD.id;
    RETURN OLD;
END $$;
CREATE TRIGGER lists_drop_logo AFTER DELETE ON lists FOR EACH ROW EXECUTE FUNCTION drop_logo('list');
CREATE TRIGGER spaces_drop_logo AFTER DELETE ON spaces FOR EACH ROW EXECUTE FUNCTION drop_logo('space');
CREATE TRIGGER wiki_spaces_drop_logo AFTER DELETE ON wiki_spaces FOR EACH ROW EXECUTE FUNCTION drop_logo('wiki_space');
