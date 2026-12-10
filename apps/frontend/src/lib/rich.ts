// Types only: these helpers run on every board card, which must not load the editor (see
// `components/rich/extensions.ts` for its schema).
import type { JSONContent } from '@tiptap/core';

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

/** Drops link marks whose address the server would refuse, so a pasted `[x](javascript:…)` is text. */
export function dropUnsafeLinks(node: JSONContent): JSONContent {
  return {
    ...node,
    ...(node.marks && {
      marks: node.marks.filter(
        (m) => m.type !== 'link' || safeHref(m.attrs?.href) !== null,
      ),
    }),
    ...(node.content && { content: node.content.map(dropUnsafeLinks) }),
  };
}

export type Doc = JSONContent & { type: 'doc' };

export const EMPTY_DOC: Doc = { type: 'doc', content: [{ type: 'paragraph' }] };

/** Stored value -> document: plain text from before the editor becomes paragraphs. */
export function toDoc(value: unknown): Doc {
  if (
    value &&
    typeof value === 'object' &&
    (value as { type?: unknown }).type === 'doc'
  )
    return value as Doc;
  if (typeof value === 'string' && value.length > 0) {
    return {
      type: 'doc',
      content: value
        .split(/\r?\n/)
        .map((line) =>
          line
            ? { type: 'paragraph', content: [{ type: 'text', text: line }] }
            : { type: 'paragraph' },
        ),
    };
  }
  return EMPTY_DOC;
}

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

const BLOCKS = new Set([
  'paragraph',
  'heading',
  'listItem',
  'taskItem',
  'blockquote',
  'codeBlock',
  'tableRow',
  'panel',
  'expand',
  'image',
  'legacyMacro',
]);

/** The words of an atom (a mention, status or date), which has no text node of its own. */
function atomText(n: JSONContent): string {
  switch (n.type) {
    case 'mention':
      return `@${n.attrs?.label ?? '?'}`;
    case 'status':
      return `[${n.attrs?.text ?? ''}]`;
    case 'date':
      return String(n.attrs?.value ?? '');
    case 'image':
      return String(n.attrs?.alt ?? '');
    case 'expand':
      return n.attrs?.title ? `${n.attrs.title}\n` : '';
    default:
      return '';
  }
}

export function plainText(node: unknown): string {
  if (typeof node === 'string') return node;
  if (!node || typeof node !== 'object') return '';
  const n = node as JSONContent;
  const own = (typeof n.text === 'string' ? n.text : '') + atomText(n);
  const kids = (n.content ?? []).map(plainText);
  const cell = n.type === 'tableCell' || n.type === 'tableHeader';
  const block = BLOCKS.has(n.type ?? '');
  const body = cell ? kids.join('').replace(/\n+$/, '') + '\t' : kids.join('');
  return own + body + (block && (kids.length || own) ? '\n' : '');
}

export function isEmptyDoc(value: unknown): boolean {
  return plainText(toDoc(value)).trim() === '';
}
