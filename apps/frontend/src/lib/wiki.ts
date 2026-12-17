// Pure helpers of the wiki, kept apart from its components so they can be tested.
import { isElement, plainText, toDoc, type RichElement } from './rich';

export type BlockChange = {
  op: 'same' | 'added' | 'removed';
  node: RichElement;
};

/** Beyond this many block pairs the middle of a diff is shown as replaced, not aligned. */
const MAX_CELLS = 4_000_000;

const sig = (n: RichElement) => JSON.stringify(n);

/**
 * What changed between two versions of a page, block by block (paragraphs, headings, tables...):
 * blocks that stayed, that are new and that are gone, in reading order. Equal blocks at the start
 * and the end are matched first, so a small edit in a long page stays cheap.
 */
export function diffBlocks(before: unknown, after: unknown): BlockChange[] {
  const a = toDoc(before);
  const b = toDoc(after);
  const sa = a.map(sig);
  const sb = b.map(sig);
  let start = 0;
  while (start < a.length && start < b.length && sa[start] === sb[start])
    start++;
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && sa[endA - 1] === sb[endB - 1]) {
    endA--;
    endB--;
  }
  const head: BlockChange[] = a
    .slice(0, start)
    .map((node) => ({ op: 'same', node }));
  const tail: BlockChange[] = a
    .slice(endA)
    .map((node) => ({ op: 'same', node }));
  const midA = a.slice(start, endA);
  const midB = b.slice(start, endB);
  const n = midA.length;
  const m = midB.length;
  if (n * m > MAX_CELLS) {
    return [
      ...head,
      ...midA.map((node) => ({ op: 'removed' as const, node })),
      ...midB.map((node) => ({ op: 'added' as const, node })),
      ...tail,
    ];
  }
  // Longest common subsequence of the middle parts.
  const ka = sa.slice(start, endA);
  const kb = sb.slice(start, endB);
  const lcs = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1));
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--)
      lcs[i][j] =
        ka[i] === kb[j]
          ? lcs[i + 1][j + 1] + 1
          : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
  const mid: BlockChange[] = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (ka[i] === kb[j]) {
      mid.push({ op: 'same', node: midA[i] });
      i++;
      j++;
    } else if (lcs[i + 1][j] >= lcs[i][j + 1]) {
      mid.push({ op: 'removed', node: midA[i++] });
    } else {
      mid.push({ op: 'added', node: midB[j++] });
    }
  }
  while (i < n) mid.push({ op: 'removed', node: midA[i++] });
  while (j < m) mid.push({ op: 'added', node: midB[j++] });
  return [...head, ...mid, ...tail];
}

/** How many blocks were added and removed. */
export function diffStats(changes: BlockChange[]) {
  return {
    added: changes.filter((c) => c.op === 'added').length,
    removed: changes.filter((c) => c.op === 'removed').length,
  };
}

/** `ENG`, `HR2`: what the server accepts as a space key. */
export function isSpaceKey(v: string): boolean {
  return /^[A-Z][A-Z0-9]{1,9}$/.test(v);
}

/** A key suggested from a space name: `Engineering Docs` -> `ED`, `Marketing` -> `MAR`. */
export function suggestKey(name: string): string {
  const words = name
    .normalize('NFKD')
    .replace(/[^A-Za-z0-9 ]/g, '')
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  let key =
    words.length > 1
      ? words.map((w) => w[0]).join('')
      : (words[0] ?? '').slice(0, 3);
  key = key.toUpperCase().replace(/^[0-9]+/, '');
  if (key.length < 2) key = (key + 'WIKI').slice(0, 2);
  return key.slice(0, 10);
}

/** A page heading for the outline: its level and text. */
export function headings(doc: unknown): { level: number; text: string }[] {
  // Columns sit side by side but read as one text: their headings count, in reading order.
  const walk = (nodes: RichElement[]): RichElement[] =>
    nodes.flatMap((n) =>
      n.type === 'column_group' || n.type === 'column'
        ? walk(n.children.filter(isElement))
        : [n],
    );
  return walk(toDoc(doc))
    .filter((n) => /^h[1-6]$/.test(n.type))
    .map((n) => ({
      level: Number(n.type.slice(1)),
      text: plainText(n).trim(),
    }))
    .filter((h) => h.text);
}
