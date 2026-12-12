/** A board read from another tool, before its texts become rich text. Texts are Markdown. */
export type ImportedBoard = {
  /** The board's name in the other tool, as a suggestion for the new one. */
  name?: string;
  statuses: { name: string; done: boolean }[];
  cards: ImportedCard[];
};

export type ImportedCard = {
  title: string;
  description?: string;
  status?: string;
  labels: string[];
  due_date?: string | null;
  created_at?: string | null;
  checklists: {
    title: string;
    items: { text: string; done: boolean; due_date?: string | null }[];
  }[];
  comments: { author?: string; text: string; created_at?: string | null }[];
};

/** Names that mean "done" in the tools people come from. */
export const DONE_NAME =
  /^(done|closed|resolved|complete(d)?|finished|fertig|erledigt|abgeschlossen|geschlossen|archiv(ed|iert)?)$/i;

/** A day (`YYYY-MM-DD`) from a date and time the other tool wrote; `null` if unreadable. */
export function toDay(v: string | null | undefined): string | null {
  if (!v) return null;
  const iso = /^(\d{4}-\d{2}-\d{2})/.exec(v.trim());
  if (iso) return iso[1];
  const t = parseLoose(v);
  if (!t) return null;
  const m = String(t.getMonth() + 1).padStart(2, '0');
  const d = String(t.getDate()).padStart(2, '0');
  return `${t.getFullYear()}-${m}-${d}`;
}

/** A point in time from what the other tool wrote; `null` if unreadable. */
export function toTime(v: string | null | undefined): string | null {
  if (!v) return null;
  const t = parseLoose(v);
  return t ? t.toISOString() : null;
}

const MONTHS: Record<string, number> = {
  jan: 0,
  feb: 1,
  mar: 2,
  mär: 2,
  apr: 3,
  may: 4,
  mai: 4,
  jun: 5,
  jul: 6,
  aug: 7,
  sep: 8,
  oct: 9,
  okt: 9,
  nov: 10,
  dec: 11,
  dez: 11,
};

/**
 * Dates as exports write them: ISO, Jira's `12/Dec/26 10:00 AM`, German `12.12.2026 10:00` or
 * US `12/31/2026`.
 */
function parseLoose(v: string): Date | null {
  const s = v.trim();
  const jira =
    /^(\d{1,2})\/([A-Za-zä]{3})\/(\d{2,4})(?:\s+(\d{1,2}):(\d{2})\s*(AM|PM)?)?/i.exec(
      s,
    );
  if (jira) {
    const month = MONTHS[jira[2].toLowerCase()];
    if (month === undefined) return null;
    let year = Number(jira[3]);
    if (year < 100) year += 2000;
    let hour = Number(jira[4] ?? 0);
    if (jira[6]?.toUpperCase() === 'PM' && hour < 12) hour += 12;
    if (jira[6]?.toUpperCase() === 'AM' && hour === 12) hour = 0;
    return new Date(year, month, Number(jira[1]), hour, Number(jira[5] ?? 0));
  }
  const de = /^(\d{1,2})\.(\d{1,2})\.(\d{2,4})(?:\s+(\d{1,2}):(\d{2}))?/.exec(
    s,
  );
  if (de) {
    let year = Number(de[3]);
    if (year < 100) year += 2000;
    return new Date(
      year,
      Number(de[2]) - 1,
      Number(de[1]),
      Number(de[4] ?? 0),
      Number(de[5] ?? 0),
    );
  }
  const us = /^(\d{1,2})\/(\d{1,2})\/(\d{4})/.exec(s);
  if (us) return new Date(Number(us[3]), Number(us[1]) - 1, Number(us[2]));
  const t = Date.parse(s);
  return Number.isNaN(t) ? null : new Date(t);
}

/** Statuses in the order they first appear, done ones marked by name (or by `doneOf`). */
export function statusesOf(
  names: (string | undefined)[],
  doneOf: (name: string) => boolean = (n) => DONE_NAME.test(n),
): { name: string; done: boolean }[] {
  const seen = new Map<string, { name: string; done: boolean }>();
  for (const n of names) {
    const name = n?.trim();
    if (name && !seen.has(name.toLowerCase()))
      seen.set(name.toLowerCase(), { name, done: doneOf(name) });
  }
  return [...seen.values()];
}
