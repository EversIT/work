-- Guests of the wiki: an invitation to one wiki space. Whoever accepts becomes a limited-access
-- member of the organisation (or keeps their membership) and is granted the role on that space
-- only, as list invitations do for one project, the way Confluence has guests in one space.
ALTER TABLE invites ADD COLUMN wiki_space_id uuid REFERENCES wiki_spaces(id) ON DELETE CASCADE;
ALTER TABLE invites ADD CONSTRAINT invites_one_target CHECK (list_id IS NULL OR wiki_space_id IS NULL);
