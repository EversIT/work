import type { SlaGoal } from '../api/generated/model';

export type SlaState = 'met' | 'metLate' | 'running' | 'breached';

/** Where a service level target stands at `now` (milliseconds). */
export function slaState(goal: SlaGoal, now: number): SlaState {
  const due = Date.parse(goal.due_at);
  if (goal.met_at) return Date.parse(goal.met_at) <= due ? 'met' : 'metLate';
  return now <= due ? 'running' : 'breached';
}

/** Minutes until the target is due; negative once it is over. */
export const minutesLeft = (goal: SlaGoal, now: number) =>
  Math.round((Date.parse(goal.due_at) - now) / 60_000);
