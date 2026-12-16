-- Status and sprint moves were only kept for the query language (`card_history`); an issue's
-- history shows them too. This adds the ones made so far, with the names as they are now.
INSERT INTO card_activities (id, card_id, type, content, created_by, created_by_type, created_at)
SELECT gen_random_uuid(), h.card_id, 'update',
       jsonb_build_object('changes', jsonb_build_array(jsonb_build_object(
           'field', h.field,
           'system', true,
           'from', CASE h.field
                     WHEN 'status' THEN (SELECT name FROM list_stages WHERE id::text = h.from_value #>> '{}')
                     ELSE (SELECT name FROM sprints WHERE id::text = h.from_value #>> '{}') END,
           'to', CASE h.field
                   WHEN 'status' THEN (SELECT name FROM list_stages WHERE id::text = h.to_value #>> '{}')
                   ELSE (SELECT name FROM sprints WHERE id::text = h.to_value #>> '{}') END))),
       h.changed_by,
       -- `system` keeps old moves out of the start page's feed.
       'system',
       h.changed_at
  FROM card_history h
 WHERE h.field IN ('status', 'sprint') AND h.list_id IS NOT NULL;
