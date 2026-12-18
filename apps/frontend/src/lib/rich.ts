// Plain helpers for stored documents. They run on every board card, which must not load the
// editor, so nothing here imports Plate (see `components/editor/editor-kit.tsx` for the editor).

/** A run of text with its marks (`bold`, `color` ...). */
export type RichText = { text: string } & Record<string, unknown>;

/** A block or inline element: its `type`, its own properties and its children. */
export type RichElement = {
  type: string;
  children: RichNode[];
} & Record<string, unknown>;

export type RichNode = RichElement | RichText;

/** A stored document: the blocks of a Plate (Slate) value. */
export type Doc = RichElement[];

export const EMPTY_DOC: Doc = [{ type: 'p', children: [{ text: '' }] }];

/** Links the server accepts in documents: http(s) and mailto, nothing else. */
export function safeHref(href: unknown): string | null {
  if (typeof href !== 'string') return null;
  const h = href.trim();
  return h.length <= 2048 &&
    /^(https?:\/\/|mailto:)/i.test(h) &&
    ![...h].some((c) => c.charCodeAt(0) < 32)
    ? h
    : null;
}

const MARKDOWN_HINT =
  /^(#{1,6} |[-*+] |\d+[.)] |> |```)|\*\*[^*\n]+\*\*|`[^`\n]+`|~~[^~\n]+~~|\[[^\]\n]+\]\(https?:/m;

/** Plain text that is most likely Markdown: headings, lists, quotes, fences, emphasis, links. */
export function looksLikeMarkdown(text: string): boolean {
  return MARKDOWN_HINT.test(text);
}

export function isText(n: unknown): n is RichText {
  return (
    !!n &&
    typeof n === 'object' &&
    typeof (n as RichText).text === 'string' &&
    !('type' in n)
  );
}

export function isElement(n: unknown): n is RichElement {
  return (
    !!n &&
    typeof n === 'object' &&
    typeof (n as RichElement).type === 'string' &&
    Array.isArray((n as RichElement).children)
  );
}

/** Elements that only exist while a menu is open (`@`, `/`): their text stays, they do not. */
const TRANSIENT = new Set(['mention_input', 'slash_input']);

/** Properties of a block (indent lists, alignment...), as the server accepts them. */
const BLOCK_PROPS = [
  'id',
  'indent',
  'listStyleType',
  'listStart',
  'listRestart',
  'listRestartPolite',
  'checked',
  'align',
  'lineHeight',
];

/** Each element type the server knows, with the properties of its own. */
const OWN_PROPS: Record<string, string[]> = {
  p: [],
  h1: [],
  h2: [],
  h3: [],
  h4: [],
  h5: [],
  h6: [],
  blockquote: [],
  toggle: [],
  callout: ['variant', 'icon'],
  code_block: ['lang'],
  code_line: [],
  table: ['colSizes', 'marginLeft'],
  tr: ['size'],
  td: ['colSpan', 'rowSpan', 'background', 'size', 'borders'],
  th: ['colSpan', 'rowSpan', 'background', 'size', 'borders'],
  hr: [],
  img: ['fileId', 'alt', 'width', 'align', 'diagram'],
  file: ['fileId', 'name', 'contentType', 'size'],
  legacy_macro: ['name', 'format', 'params', 'body'],
  a: ['url', 'target'],
  mention: ['userId', 'value'],
  date: ['date'],
  status: ['label', 'color'],
  properties_report: ['label', 'columns'],
  issue_embed: ['issueKey'],
  toc: [],
  child_pages: [],
  // Columns side by side: a group holds columns, each takes a share (`width`, such as "40%").
  column_group: [],
  column: ['width'],
};

const NO_BLOCK_PROPS = new Set(['tr', 'td', 'th', 'code_line']);
const BOOL_MARKS = [
  'bold',
  'italic',
  'underline',
  'strikethrough',
  'code',
  'subscript',
  'superscript',
  'highlight',
  'kbd',
];
const COLOR_MARKS = ['color', 'backgroundColor'];
const VOID = new Set([
  'hr',
  'img',
  'file',
  'legacy_macro',
  'properties_report',
  'issue_embed',
  'toc',
  'child_pages',
  'mention',
  'date',
  'status',
]);

function cleanText(n: RichText): RichText {
  const out: RichText = { text: n.text };
  for (const m of BOOL_MARKS) if (n[m] === true) out[m] = true;
  for (const m of COLOR_MARKS) {
    const c = toHexColor(n[m]);
    if (c) out[m] = c;
  }
  return out;
}

function cleanElement(n: RichElement): RichElement | null {
  const own = OWN_PROPS[n.type];
  if (!own) return null;
  // Pasted from elsewhere: there is no such file here.
  if ((n.type === 'img' || n.type === 'file') && !isUuid(n.fileId)) return null;
  if (n.type === 'mention' && !isUuid(n.userId)) return null;
  const out: RichElement = { type: n.type, children: [] };
  const keys = INLINE.has(n.type)
    ? ['id', ...own]
    : NO_BLOCK_PROPS.has(n.type)
      ? own
      : [...BLOCK_PROPS, ...own];
  for (const k of keys) if (n[k] !== undefined && n[k] !== null) out[k] = n[k];
  if (n.type === 'td' || n.type === 'th') {
    const bg = toHexColor(n.background);
    if (bg) out.background = bg;
    else delete out.background;
  }
  out.children = VOID.has(n.type) ? [{ text: '' }] : cleanNodes(n.children);
  if (out.children.length === 0) out.children = [{ text: '' }];
  return out;
}

function cleanNodes(nodes: RichNode[]): RichNode[] {
  const out: RichNode[] = [];
  const inline = nodes.some(
    (n) => isText(n) || (isElement(n) && INLINE.has(n.type)),
  );
  for (const n of nodes) {
    if (isText(n)) {
      out.push(cleanText(n));
    } else if (!isElement(n)) {
      continue;
    } else if (TRANSIENT.has(n.type)) {
      const typed = plainText(n);
      out.push({
        text: typed ? `${n.type === 'slash_input' ? '/' : '@'}${typed}` : '',
      });
    } else if (n.type === 'a' && safeHref(n.url) === null) {
      // A pasted `[x](javascript:…)` stays as its text.
      out.push(...cleanNodes(n.children).filter(isText));
    } else {
      const clean = cleanElement(n);
      if (clean) out.push(clean);
      else {
        // Something the server does not know (pasted from elsewhere): its text stays.
        const text = plainText(n).replace(/\n+$/, '');
        if (inline) out.push({ text });
        else if (text) out.push({ type: 'p', children: [{ text }] });
      }
    }
  }
  return out;
}

/**
 * A document as the server accepts it: the inputs of open `@` and `/` menus become their text,
 * links the server would refuse and elements it does not know become plain text, properties and
 * marks it does not know are dropped, colours become `#rrggbb`.
 */
export function cleanDoc(doc: Doc): Doc {
  const blocks = cleanNodes(doc).filter(isElement);
  return blocks.length ? blocks : EMPTY_DOC;
}

/** Stored value -> document: plain text from before the editor becomes paragraphs. */
export function toDoc(value: unknown): Doc {
  if (Array.isArray(value) && value.length > 0 && value.every(isElement))
    return value as Doc;
  if (typeof value === 'string' && value.length > 0) {
    return value
      .split(/\r?\n/)
      .map((line) => ({ type: 'p', children: [{ text: line }] }));
  }
  return EMPTY_DOC;
}

/** The six kinds of callout. */
export const PANEL_KINDS = [
  'info',
  'note',
  'tip',
  'success',
  'warning',
  'error',
] as const;
export type PanelKind = (typeof PANEL_KINDS)[number];

export const STATUS_COLORS = [
  'neutral',
  'purple',
  'blue',
  'red',
  'yellow',
  'green',
] as const;
export type StatusColor = (typeof STATUS_COLORS)[number];

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function isUuid(v: unknown): v is string {
  return typeof v === 'string' && UUID.test(v);
}

/** `YYYY-MM-DD` and a real day (no 30 February). */
export function isIsoDate(v: unknown): v is string {
  if (typeof v !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(v)) return false;
  const d = new Date(`${v}T00:00:00Z`);
  return !Number.isNaN(d.getTime()) && d.toISOString().slice(0, 10) === v;
}

/**
 * A colour as `#rrggbb`, the only form the server accepts: `#rgb` and `rgb(r, g, b)` (what the
 * browser reports for pasted styles) are converted, anything else is dropped.
 */
export function toHexColor(v: unknown): string | null {
  if (typeof v !== 'string') return null;
  const s = v.trim().toLowerCase();
  if (/^#[0-9a-f]{6}$/.test(s)) return s;
  const short = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/.exec(s);
  if (short)
    return `#${short[1]}${short[1]}${short[2]}${short[2]}${short[3]}${short[3]}`;
  const rgb =
    /^rgba?\(\s*(\d{1,3})\s*,\s*(\d{1,3})\s*,\s*(\d{1,3})\s*(?:,\s*(?:1|1\.0+)\s*)?\)$/.exec(
      s,
    );
  if (!rgb) return null;
  const parts = rgb.slice(1, 4).map(Number);
  if (parts.some((n) => n > 255)) return null;
  return `#${parts.map((n) => n.toString(16).padStart(2, '0')).join('')}`;
}

/** Elements that stand inside a line of text. */
const INLINE = new Set([
  'a',
  'mention',
  'date',
  'status',
  'mention_input',
  'slash_input',
]);

/** The words of a void element (a mention, status, date, image), which has no text of its own. */
function voidText(n: RichElement): string {
  switch (n.type) {
    case 'mention':
      return `@${typeof n.value === 'string' ? n.value : '?'}`;
    case 'status':
      return `[${typeof n.label === 'string' ? n.label : ''}]`;
    case 'date':
      return typeof n.date === 'string' ? n.date : '';
    case 'img':
      return typeof n.alt === 'string' ? n.alt : '';
    case 'file':
      return typeof n.name === 'string' ? n.name : '';
    default:
      return '';
  }
}

/** The text of a document or node: blocks end with a line break, table cells with a tab. */
export function plainText(node: unknown): string {
  if (typeof node === 'string') return node;
  if (Array.isArray(node)) return node.map(plainText).join('');
  if (isText(node)) return node.text;
  if (!isElement(node)) return '';
  const own = voidText(node);
  const kids = node.children.map(plainText).join('');
  if (INLINE.has(node.type)) return own + kids;
  if (node.type === 'td' || node.type === 'th')
    return kids.replace(/\n+$/, '') + '\t';
  if (node.type === 'tr') return kids.replace(/\t$/, '') + '\n';
  const body = own + kids;
  const container =
    node.type === 'table' ||
    node.type === 'code_block' ||
    node.children.some((c) => isElement(c) && !INLINE.has(c.type));
  if (container) return body;
  return body ? `${body}\n` : '';
}

export function isEmptyDoc(value: unknown): boolean {
  const doc = toDoc(value);
  // An image, a rule or a report is content too, even without a word of text.
  const hasVoid = (nodes: RichNode[]): boolean =>
    nodes.some(
      (n) =>
        (typeof n.type === 'string' && VOID.has(n.type)) ||
        (Array.isArray(n.children) && hasVoid(n.children as RichNode[])),
    );
  return plainText(doc).trim() === '' && !hasVoid(doc);
}

/**
 * Do two stored values hold the same document? Block ids and empty paragraphs at the end do not count: the editor
 * adds one after a closing table or callout, and that alone is no edit worth a new version.
 */
export function sameDoc(a: unknown, b: unknown): boolean {
  const trimmed = (v: unknown) => {
    const doc = cleanDoc(toDoc(v));
    while (doc.length > 0) {
      const last = doc[doc.length - 1];
      if (
        last.type !== 'p' ||
        plainText([last]).trim() !== '' ||
        last.children.some(isElement)
      )
        break;
      doc.pop();
    }
    // Block ids only tell the editor which block is which (dragging); they change no content.
    return JSON.stringify(doc, (k, v) => (k === 'id' ? undefined : v));
  };
  return trimmed(a) === trimmed(b);
}

/** The people tagged with `@` in a document, each once, in order. */
export function mentionedIds(doc: unknown): string[] {
  const ids: string[] = [];
  const walk = (n: unknown) => {
    if (Array.isArray(n)) return n.forEach(walk);
    if (!isElement(n)) return;
    if (n.type === 'mention' && isUuid(n.userId) && !ids.includes(n.userId))
      ids.push(n.userId);
    n.children.forEach(walk);
  };
  walk(toDoc(doc));
  return ids;
}

/** Files shown in the text itself; other files are attachments. */
export const INLINE_IMAGES = new Set([
  'image/png',
  'image/jpeg',
  'image/gif',
  'image/webp',
]);

/** A file name of its own for something that has none: `diagram-20261217-101530-123.png`. */
export function stampedName(kind: 'image' | 'diagram', at = new Date()) {
  const stamp = at.toISOString().replace(/[-:]/g, '').replace(/[T.]/g, '-');
  return `${kind}-${stamp.slice(0, -1)}.png`;
}
