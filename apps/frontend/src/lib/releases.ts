import type { ReleaseOut } from '../api/generated/model';

const DAY = 86_400_000;

export type ReleaseState =
  /** Has shipped. */
  | 'shipped'
  /** Past its due date and not shipped. */
  | 'overdue'
  /** Everything in it is done: it can go out. */
  | 'ready'
  /** Started, with work left. */
  | 'active'
  /** Not started yet (or without dates). */
  | 'planned';

/** A date `YYYY-MM-DD` as a local day number, so days compare without time zones. */
export function dayNumber(date: string): number {
  const [y, m, d] = date.split('-').map(Number);
  return Math.floor(Date.UTC(y, m - 1, d) / DAY);
}

/** Today (the reader's) in the same numbering. */
export function todayNumber(now = new Date()): number {
  return Math.floor(
    Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) / DAY,
  );
}

export function releaseState(r: ReleaseOut, today: number): ReleaseState {
  if (r.released_at) return 'shipped';
  if (r.due_on && dayNumber(r.due_on) < today) return 'overdue';
  if (r.issue_count > 0 && r.done_count === r.issue_count) return 'ready';
  if (r.starts_on && dayNumber(r.starts_on) <= today) return 'active';
  return 'planned';
}

/** Share of the release that is done, 0 to 100. */
export function releaseProgress(r: ReleaseOut): number {
  return r.issue_count === 0
    ? 0
    : Math.round((r.done_count / r.issue_count) * 100);
}

export type Bar = { id: string; left: number; width: number };

/**
 * Where each release sits on a shared time axis, as percentages: from its start (or, without one,
 * a month before it is due) to its due date. Releases without a due date are left out. The axis
 * runs from the first bar to the last, with today inside it, and a little air at both ends.
 */
export function timeline(
  releases: ReleaseOut[],
  today: number,
): { bars: Bar[]; from: number; to: number; today: number } | null {
  const spans = [...releases]
    .sort((a, b) => (a.due_on ?? '').localeCompare(b.due_on ?? ''))
    .flatMap((r) => {
      if (!r.due_on) return [];
      const end = dayNumber(r.due_on);
      const start = r.starts_on ? dayNumber(r.starts_on) : end - 30;
      return [{ id: r.id, start, end: Math.max(end, start + 1) }];
    });
  if (spans.length === 0) return null;
  const from = Math.min(today, ...spans.map((s) => s.start)) - 3;
  const to = Math.max(today, ...spans.map((s) => s.end)) + 3;
  const total = to - from;
  return {
    from,
    to,
    today: ((today - from) / total) * 100,
    bars: spans.map((s) => ({
      id: s.id,
      left: ((s.start - from) / total) * 100,
      width: ((s.end - s.start) / total) * 100,
    })),
  };
}

export type NoteIssue = { key: string; title: string; type: string };

/**
 * The release notes as text people can paste: the finished issues of the release, grouped by
 * type, and below them what did not make it.
 */
export function releaseNotes(
  name: string,
  done: NoteIssue[],
  open: NoteIssue[],
  labels: { notes: string; unfinished: string },
): string {
  const lines = [`# ${name}`, ''];
  const byType = new Map<string, NoteIssue[]>();
  for (const i of done) byType.set(i.type, [...(byType.get(i.type) ?? []), i]);
  for (const [type, list] of [...byType].sort((a, b) =>
    a[0].localeCompare(b[0]),
  )) {
    lines.push(`## ${type}`, ...list.map((i) => `- ${i.title} (${i.key})`), '');
  }
  if (done.length === 0) lines.push(labels.notes, '');
  if (open.length > 0)
    lines.push(
      `## ${labels.unfinished}`,
      ...open.map((i) => `- ${i.title} (${i.key})`),
      '',
    );
  return lines.join('\n').trimEnd() + '\n';
}
