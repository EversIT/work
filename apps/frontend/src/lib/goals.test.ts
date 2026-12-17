import { describe, expect, it } from 'vitest';
import { goalOverdue, goalProgress } from './goals';

describe('goals', () => {
  it('derives progress from the linked issues', () => {
    expect(
      goalProgress({ status: 'on_track', issue_count: 0, done_count: 0 }),
    ).toBe(0);
    expect(
      goalProgress({ status: 'on_track', issue_count: 3, done_count: 1 }),
    ).toBe(33);
    expect(
      goalProgress({ status: 'achieved', issue_count: 3, done_count: 1 }),
    ).toBe(100);
  });
  it('is overdue only when open and past its date', () => {
    const today = '2030-05-01';
    expect(
      goalOverdue({ status: 'at_risk', due_date: '2030-04-30' }, today),
    ).toBe(true);
    expect(
      goalOverdue({ status: 'at_risk', due_date: '2030-05-01' }, today),
    ).toBe(false);
    expect(
      goalOverdue({ status: 'achieved', due_date: '2030-04-30' }, today),
    ).toBe(false);
    expect(goalOverdue({ status: 'on_track', due_date: null }, today)).toBe(
      false,
    );
  });
});
