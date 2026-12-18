import { describe, expect, it } from 'vitest';
import { minutesLeft, slaState } from './sla';

const goal = (met_at: string | null) => ({
  target_minutes: 60,
  due_at: '2026-12-18T10:00:00Z',
  met_at,
});
const at = (t: string) => Date.parse(`2026-12-18T${t}:00Z`);

describe('slaState', () => {
  it('runs until it is due, then it is breached', () => {
    expect(slaState(goal(null), at('09:00'))).toBe('running');
    expect(slaState(goal(null), at('10:00'))).toBe('running');
    expect(slaState(goal(null), at('10:01'))).toBe('breached');
  });
  it('is met in time or late once it was reached', () => {
    expect(slaState(goal('2026-12-18T09:30:00Z'), at('12:00'))).toBe('met');
    expect(slaState(goal('2026-12-18T10:30:00Z'), at('12:00'))).toBe('metLate');
  });
  it('counts the minutes left', () => {
    expect(minutesLeft(goal(null), at('09:15'))).toBe(45);
    expect(minutesLeft(goal(null), at('10:20'))).toBe(-20);
  });
});
