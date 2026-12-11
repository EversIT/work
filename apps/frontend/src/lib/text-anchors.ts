/**
 * Anchors of inline comments: a comment remembers the text it was written on (`quote`) and which
 * match of that text it is (`occurrence`, 0 for the first), counted over the text of the rendered
 * page. The page itself is never changed by commenting. When the passage is edited, the comment
 * finds the same words again; when they are gone, it is shown as detached.
 */

/** Where the `occurrence`-th match of `quote` starts; the last match if there are fewer; -1 if none. */
export function findAnchor(
  text: string,
  quote: string,
  occurrence: number,
): number {
  if (!quote) return -1;
  let at = -1;
  let found = -1;
  for (let i = 0; i <= occurrence; i++) {
    const next = text.indexOf(quote, at + 1);
    if (next === -1) break;
    at = next;
    found = next;
  }
  return found;
}

/** How many matches of `quote` start before `start` (the occurrence of the match at `start`). */
export function occurrenceAt(
  text: string,
  quote: string,
  start: number,
): number {
  if (!quote) return 0;
  let n = 0;
  let at = text.indexOf(quote);
  while (at !== -1 && at < start) {
    n++;
    at = text.indexOf(quote, at + 1);
  }
  return n;
}

/** The text nodes below `root`, in document order. */
function textNodes(root: Node): Text[] {
  const out: Text[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) out.push(n as Text);
  return out;
}

/** The text of `root` as anchors count it (the text of all its text nodes). */
export function anchorText(root: Node): string {
  return textNodes(root)
    .map((t) => t.data)
    .join('');
}

/** The offset in `anchorText(root)` of a DOM position inside `root`. */
export function offsetOf(root: Node, node: Node, offset: number): number {
  const range = document.createRange();
  range.setStart(root, 0);
  range.setEnd(node, offset);
  return range.toString().length;
}

/** A DOM range over `anchorText(root)` from `start` to `end`, or null if out of bounds. */
export function rangeAt(root: Node, start: number, end: number): Range | null {
  let pos = 0;
  let range: Range | null = null;
  for (const t of textNodes(root)) {
    const len = t.data.length;
    if (!range && start <= pos + len && start >= pos) {
      // Not at the very end of a node when a next one exists: start in the next instead.
      if (start === pos + len && len > 0) {
        pos += len;
        continue;
      }
      range = document.createRange();
      range.setStart(t, start - pos);
    }
    if (range && end <= pos + len) {
      range.setEnd(t, end - pos);
      return range;
    }
    pos += len;
  }
  return null;
}
