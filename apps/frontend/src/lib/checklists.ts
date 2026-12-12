/** How far a checklist is: ticked items of all, and the share as a whole percentage. */
export function progress(items: { done: boolean }[]) {
  const done = items.filter((i) => i.done).length;
  return {
    done,
    total: items.length,
    percent: items.length ? Math.round((done / items.length) * 100) : 0,
  };
}

/** A day as `YYYY-MM-DD` in local time (what a date field holds). */
export function dayOf(d: Date): string {
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${d.getFullYear()}-${m}-${day}`;
}

export type Due = 'overdue' | 'today' | 'week' | 'later';

/** Where a due date stands from `today` on (both `YYYY-MM-DD`); `null` without one. */
export function dueState(
  date: string | null | undefined,
  today: string,
): Due | null {
  if (!date) return null;
  if (date < today) return 'overdue';
  if (date === today) return 'today';
  const week = new Date(`${today}T00:00:00`);
  week.setDate(week.getDate() + 7);
  return date <= dayOf(week) ? 'week' : 'later';
}

export type TaskGroup =
  'overdue' | 'today' | 'week' | 'later' | 'someday' | 'done';
export const TASK_GROUPS: TaskGroup[] = [
  'overdue',
  'today',
  'week',
  'later',
  'someday',
  'done',
];

/** Tasks sorted into the groups a to-do app shows: by when they are due, ticked ones last. */
export function groupTasks<
  T extends { done: boolean; due_date?: string | null },
>(tasks: T[], today: string): { group: TaskGroup; tasks: T[] }[] {
  const by = new Map<TaskGroup, T[]>();
  for (const t of tasks) {
    const g: TaskGroup = t.done
      ? 'done'
      : (dueState(t.due_date, today) ?? 'someday');
    by.set(g, [...(by.get(g) ?? []), t]);
  }
  return TASK_GROUPS.filter((g) => by.has(g)).map((group) => ({
    group,
    tasks: [...by.get(group)!].sort((a, b) =>
      (a.due_date ?? '9999').localeCompare(b.due_date ?? '9999'),
    ),
  }));
}

/** The ids in their new order after `id` is dropped in front of `before` (or at the end). */
export function moveItem(
  ids: string[],
  id: string,
  before: string | null,
): string[] {
  const rest = ids.filter((x) => x !== id);
  const at = before ? rest.indexOf(before) : -1;
  rest.splice(at < 0 ? rest.length : at, 0, id);
  return rest;
}
