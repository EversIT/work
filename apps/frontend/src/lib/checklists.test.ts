import { describe, expect, it } from 'vitest';
import { dueState, groupTasks, moveItem, progress } from './checklists';

describe('checklists', () => {
  it('counts what is ticked', () => {
    expect(
      progress([{ done: true }, { done: false }, { done: false }]),
    ).toEqual({
      done: 1,
      total: 3,
      percent: 33,
    });
    expect(progress([]).percent).toBe(0);
  });

  it('places due dates from today on', () => {
    const today = '2026-12-12';
    expect(dueState('2026-12-11', today)).toBe('overdue');
    expect(dueState('2026-12-12', today)).toBe('today');
    expect(dueState('2026-12-19', today)).toBe('week');
    expect(dueState('2026-12-20', today)).toBe('later');
    expect(dueState(null, today)).toBeNull();
  });

  it('groups tasks as a to-do app does', () => {
    const groups = groupTasks(
      [
        { id: 'a', done: false, due_date: '2026-12-01' },
        { id: 'b', done: false, due_date: null },
        { id: 'c', done: true, due_date: '2026-12-01' },
        { id: 'd', done: false, due_date: '2026-12-12' },
      ],
      '2026-12-12',
    );
    expect(groups.map((g) => [g.group, g.tasks.map((t) => t.id)])).toEqual([
      ['overdue', ['a']],
      ['today', ['d']],
      ['someday', ['b']],
      ['done', ['c']],
    ]);
  });

  it('moves an item in front of another, or to the end', () => {
    expect(moveItem(['a', 'b', 'c'], 'c', 'a')).toEqual(['c', 'a', 'b']);
    expect(moveItem(['a', 'b', 'c'], 'a', null)).toEqual(['b', 'c', 'a']);
  });
});
