import { QueryClient } from '@tanstack/react-query';
import { describe, expect, it } from 'vitest';
import type { CardOut } from '../api/generated/model';
import {
  cachedCard,
  invalidateActivities,
  invalidateCards,
  invalidateList,
} from './query';

const card = (id: string) => ({ id }) as CardOut;
const ok = (data: unknown) => ({ status: 200, data, headers: new Headers() });

function client() {
  const qc = new QueryClient();
  for (const key of [
    ['cards', 'list-1', {}],
    ['/api/v1/cards/c1'],
    ['/api/v1/cards/c1/activities'],
    ['/api/v1/cards/c2/activities'],
    ['/api/v1/issues/ACME-1'],
    ['/api/v1/workspaces/w1/activities', { due_start: 'x' }],
    ['/api/v1/workspaces/w1/cards/search', { q: 'x' }],
    ['/api/v1/lists/list-1'],
    ['/api/v1/lists/list-1/sprints'],
    ['/api/v1/workspaces/w1/lists/by-slug/board'],
    // Not affected by issue changes:
    ['/api/v1/workspaces/w1/tree'],
    ['/api/v1/projects/p1/members'],
    ['/api/v1/me'],
    ['/api/v1/lists/list-2'],
  ])
    qc.setQueryData(key, ok(null));
  return qc;
}

const invalidated = (qc: QueryClient) =>
  qc
    .getQueryCache()
    .getAll()
    .filter((q) => q.state.isInvalidated)
    .map((q) => q.queryKey[0]);

describe('targeted invalidation', () => {
  it('refetches issue data, never the tree, members or the user', async () => {
    const qc = client();
    await invalidateCards(qc);
    expect(invalidated(qc).sort()).toEqual(
      [
        'cards',
        '/api/v1/cards/c1',
        '/api/v1/cards/c1/activities',
        '/api/v1/cards/c2/activities',
        '/api/v1/issues/ACME-1',
        '/api/v1/workspaces/w1/activities',
        '/api/v1/workspaces/w1/cards/search',
        '/api/v1/lists/list-1/sprints',
      ].sort(),
    );
  });

  it('a comment refetches only that issue’s activity and the feeds', async () => {
    const qc = client();
    await invalidateActivities(qc, 'c1');
    expect(invalidated(qc).sort()).toEqual(
      [
        '/api/v1/cards/c1/activities',
        '/api/v1/workspaces/w1/activities',
      ].sort(),
    );
  });

  it('a view change refetches that list only', async () => {
    const qc = client();
    await invalidateList(qc, 'list-1');
    expect(invalidated(qc).sort()).toEqual(
      [
        '/api/v1/lists/list-1',
        '/api/v1/lists/list-1/sprints',
        '/api/v1/workspaces/w1/lists/by-slug/board',
      ].sort(),
    );
  });
});

describe('cachedCard', () => {
  it('finds an issue in list views, children and lookups by key', () => {
    const qc = new QueryClient();
    qc.setQueryData(['cards', 'l1', {}], {
      total: 1,
      cards: [card('a')],
    });
    qc.setQueryData(['/api/v1/cards/p/children'], ok([card('b')]));
    qc.setQueryData(['/api/v1/issues/ACME-3'], ok(card('c')));
    expect(cachedCard(qc, 'a')?.id).toBe('a');
    expect(cachedCard(qc, 'b')?.id).toBe('b');
    expect(cachedCard(qc, 'c')?.id).toBe('c');
    expect(cachedCard(qc, 'missing')).toBeUndefined();
  });
});
