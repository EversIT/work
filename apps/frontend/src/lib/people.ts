/** Somebody who can be tagged with `@` in a document. */
export type Person = { id: string; label: string };

/** People offered after `@`; read when typing, so the list is always the current one. */
export type People = () => Person[];

const MAX = 8;

/** The people whose name matches what was typed after `@`, best first. */
export function matchPeople(people: Person[], query: string): Person[] {
  const q = query.trim().toLowerCase();
  if (!q) return people.slice(0, MAX);
  const starts = people.filter((p) =>
    p.label
      .toLowerCase()
      .split(/\s+/)
      .some((w) => w.startsWith(q)),
  );
  const contains = people.filter(
    (p) => !starts.includes(p) && p.label.toLowerCase().includes(q),
  );
  return [...starts, ...contains].slice(0, MAX);
}

/** Up to two letters for a person's avatar: first and last word of the name. */
export function initials(label: string): string {
  const words = label.trim().split(/\s+/).filter(Boolean);
  const first = words[0]?.[0] ?? '?';
  const last = words.length > 1 ? words[words.length - 1][0] : '';
  return (first + last).toUpperCase();
}
