/** Working time as people write it (`1d 2h 30m`): a day is 8 hours, a week 5 days, as in Jira. */
const UNITS: Record<string, number> = { w: 5 * 8 * 60, d: 8 * 60, h: 60, m: 1 };

/** Minutes from `2h 30m`, `1d`, `90m` or a bare number of minutes; `null` when it is not a time. */
export function parseDuration(text: string): number | null {
  const t = text.trim().toLowerCase();
  if (!t) return null;
  if (/^\d+$/.test(t)) return Number(t);
  let total = 0;
  let rest = t;
  while (rest) {
    const m = /^(\d+(?:[.,]\d+)?)\s*([wdhm])\s*/.exec(rest);
    if (!m) return null;
    total += Math.round(Number(m[1].replace(',', '.')) * UNITS[m[2]]);
    rest = rest.slice(m[0].length);
  }
  return total;
}

/** `2h 30m` from minutes; `0m` for nothing. */
export function formatDuration(minutes: number): string {
  if (minutes <= 0) return '0m';
  const parts: string[] = [];
  let left = minutes;
  for (const [unit, size] of [
    ['w', UNITS.w],
    ['d', UNITS.d],
    ['h', UNITS.h],
    ['m', UNITS.m],
  ] as const) {
    const n = Math.floor(left / size);
    if (n > 0) parts.push(`${n}${unit}`);
    left -= n * size;
  }
  return parts.join(' ');
}
