import { describe, expect, it } from 'vitest';
import type { CardOut, StageOut } from '../api/generated/model';
import {
  moveColumn,
  moveInPage,
  orderWithNew,
  splitOld,
  olderQuery,
} from './board';

const NOW = new Date('2026-12-12T12:00:00Z').getTime();
const card = (id: string, since: string | null): CardOut =>
  ({
    id,
    updated_at: '2026-12-12T00:00:00Z',
    lists: [
      {
        id: `p-${id}`,
        list_id: 'L',
        list_stage_id: 'S',
        sort_order: 0,
        stage_since: since,
      },
    ],
  }) as unknown as CardOut;
const stage = (id: string, done = false) =>
  ({ id, name: id, is_completed: done }) as unknown as StageOut;

describe('board helpers', () => {
  it('folds away issues done for more than a week and a half, only in done columns', () => {
    const cards = [
      card('fresh', '2026-12-10T00:00:00Z'),
      card('old', '2026-11-01T00:00:00Z'),
    ];
    const done = splitOld(cards, 'L', true, NOW);
    expect(done.recent.map((c) => c.id)).toEqual(['fresh']);
    expect(done.old.map((c) => c.id)).toEqual(['old']);
    expect(splitOld(cards, 'L', false, NOW).old).toEqual([]);
  });

  it('puts a new column in front of the done columns', () => {
    const stages = [
      stage('todo'),
      stage('doing'),
      stage('done', true),
      stage('new'),
    ];
    expect(orderWithNew(stages, 'new')).toEqual([
      'todo',
      'doing',
      'new',
      'done',
    ]);
    expect(orderWithNew([stage('a'), stage('new')], 'new')).toEqual([
      'a',
      'new',
    ]);
  });

  it('moves a column one place', () => {
    const stages = [stage('a'), stage('b'), stage('c')];
    expect(moveColumn(stages, 'b', -1)).toEqual(['b', 'a', 'c']);
    expect(moveColumn(stages, 'c', 1)).toEqual(['a', 'b', 'c']);
  });

  it('drops an issue at a position and moves the others down', () => {
    const at = (id: string, stage: string, order: number) =>
      ({
        id,
        lists: [
          { id: id, list_id: 'L', list_stage_id: stage, sort_order: order },
        ],
      }) as unknown as CardOut;
    const cards = [at('a', 'S', 100), at('b', 'S', 200), at('x', 'T', 100)];
    const moved = moveInPage(cards, 'L', 'x', 'S', 200);
    expect(moved.map((c) => c.id)).toEqual(['a', 'x', 'b']);
    expect(moved.find((c) => c.id === 'b')!.lists[0].sort_order).toBe(201);
    const end = moveInPage(cards, 'L', 'x', 'S');
    expect(end.find((c) => c.id === 'x')!.lists[0]).toMatchObject({
      list_stage_id: 'S',
      sort_order: 300,
    });
  });
});

describe('olderQuery', () => {
  it('asks for what the column folds away, in that list and status', () => {
    expect(olderQuery('Mobile app', 'Done')).toBe(
      'list = "Mobile app" AND status = "Done" AND updated < -252h ORDER BY updated DESC',
    );
  });
  it('cannot be cut short by quotes in names', () => {
    expect(olderQuery('A" OR 1=1 "', 'Done')).toContain('list = "A OR 1=1 "');
  });
});
