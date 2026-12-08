import { QueryClient } from '@tanstack/react-query';
import { describe, expect, it } from 'vitest';
import type { ActivityOut } from '../api/generated/model';
import { patchActivities, upsertActivity } from './activity-live';

const entry = (id: string, at: string, text = id): ActivityOut => ({
  id,
  card_id: 'c1',
  type: 'comment',
  content: { content: text },
  created_by: 'u1',
  created_by_type: 'user',
  created_at: at,
});

describe('live activity', () => {
  it('replaces an entry by id instead of adding it twice, in time order', () => {
    const list = [
      entry('a', '2026-01-01T10:00:00Z'),
      entry('b', '2026-01-01T11:00:00Z'),
    ];
    const shown = upsertActivity(list, entry('c', '2026-01-01T10:30:00Z'));
    expect(shown.map((a) => a.id)).toEqual(['a', 'c', 'b']);
    // The server's copy of an entry shown before the answer replaces it.
    const saved = upsertActivity(
      shown,
      entry('c', '2026-01-01T10:30:01Z', 'saved'),
    );
    expect(saved).toHaveLength(3);
    expect(saved[1].content).toEqual({ content: 'saved' });
  });

  it('patches the cached list of the issue only', () => {
    const qc = new QueryClient();
    const key = ['/api/v1/cards/c1/activities'];
    qc.setQueryData(key, { status: 200, data: [], headers: new Headers() });
    patchActivities(qc, 'c1', (l) =>
      upsertActivity(l, entry('x', '2026-01-01T00:00:00Z')),
    );
    patchActivities(qc, 'other', (l) =>
      upsertActivity(l, entry('y', '2026-01-01T00:00:00Z')),
    );
    expect(
      (qc.getQueryData(key) as { data: ActivityOut[] }).data.map((a) => a.id),
    ).toEqual(['x']);
    expect(qc.getQueryData(['/api/v1/cards/other/activities'])).toBeUndefined();
  });
});
