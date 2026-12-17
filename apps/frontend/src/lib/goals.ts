export const GOAL_STATUSES = [
  'on_track',
  'at_risk',
  'off_track',
  'achieved',
] as const;
export type GoalStatus = (typeof GOAL_STATUSES)[number];

/** Share of the linked issues that are done, in whole percent (an achieved goal is whole). */
export function goalProgress(g: {
  status: string;
  issue_count: number;
  done_count: number;
}): number {
  if (g.status === 'achieved') return 100;
  if (g.issue_count === 0) return 0;
  return Math.round((g.done_count / g.issue_count) * 100);
}

/** Past its due date and not achieved. `today` is a `YYYY-MM-DD` date. */
export function goalOverdue(
  g: { status: string; due_date?: string | null },
  today: string,
): boolean {
  return g.status !== 'achieved' && !!g.due_date && g.due_date < today;
}

/** Tailwind classes for the status chip and its progress bar. */
export const STATUS_STYLE: Record<GoalStatus, { chip: string; bar: string }> = {
  on_track: { chip: 'bg-success/15 text-success', bar: 'bg-success' },
  at_risk: { chip: 'bg-warning/15 text-warning', bar: 'bg-warning' },
  off_track: { chip: 'bg-danger/15 text-danger', bar: 'bg-danger' },
  achieved: { chip: 'bg-accent/15 text-accent', bar: 'bg-accent' },
};
