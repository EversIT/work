import { Extension, mergeAttributes, Node } from '@tiptap/core';
import Highlight from '@tiptap/extension-highlight';
import { apiFetchBlob } from '../../api/blob';
import { isDemo } from '../../demo';
import {
  PANEL_KINDS,
  STATUS_COLORS,
  isIsoDate,
  isUuid,
  toHexColor,
  type PanelKind,
  type StatusColor,
} from '../../lib/rich';

// The nodes below exist beyond StarterKit. Each matches a rule in the backend's `rich.rs`; a node or
// attribute the server does not know would make the whole document fail to save. Content pasted
// from elsewhere only becomes one of these nodes through its own `data-*` markup, so pasting a web
// page never brings in remote images or arbitrary styles.

declare module '@tiptap/core' {
  interface Commands<ReturnType> {
    panel: { setPanel: (kind: PanelKind) => ReturnType };
    expand: { setExpand: (title?: string) => ReturnType };
    status: {
      insertStatus: (text: string, color?: StatusColor) => ReturnType;
    };
    dateNode: { insertDate: (value: string) => ReturnType };
  }
}

/** An info, note, tip, success, warning or error box, as in Confluence. */
export const Panel = Node.create({
  name: 'panel',
  group: 'block',
  content: 'block+',
  defining: true,
  addAttributes() {
    return {
      kind: {
        default: 'info',
        parseHTML: (el) => {
          const k = el.getAttribute('data-panel');
          return PANEL_KINDS.includes(k as PanelKind) ? k : 'info';
        },
        renderHTML: (a) => ({ 'data-panel': a.kind }),
      },
    };
  },
  parseHTML: () => [{ tag: 'div[data-panel]' }],
  renderHTML: ({ HTMLAttributes }) => [
    'div',
    mergeAttributes(HTMLAttributes, { class: 'rich-panel' }),
    0,
  ],
  addCommands() {
    return {
      setPanel:
        (kind) =>
        ({ commands }) =>
          commands.wrapIn(this.name, { kind }),
    };
  },
});

/** A section that is closed until it is opened ("expand" in Confluence). */
export const Expand = Node.create({
  name: 'expand',
  group: 'block',
  content: 'block+',
  defining: true,
  addAttributes() {
    return {
      title: {
        default: null,
        parseHTML: (el) => el.getAttribute('data-title'),
        renderHTML: (a) => (a.title ? { 'data-title': a.title } : {}),
      },
    };
  },
  parseHTML: () => [{ tag: 'div[data-expand]' }],
  renderHTML: ({ HTMLAttributes }) => [
    'div',
    mergeAttributes(HTMLAttributes, {
      'data-expand': '',
      class: 'rich-expand',
    }),
    0,
  ],
  addCommands() {
    return {
      setExpand:
        (title) =>
        ({ commands }) =>
          commands.wrapIn(this.name, { title: title ?? null }),
    };
  },
});

/** A coloured label such as IN REVIEW. */
export const Status = Node.create({
  name: 'status',
  group: 'inline',
  inline: true,
  atom: true,
  selectable: true,
  addAttributes() {
    return {
      text: {
        default: '',
        parseHTML: (el) => (el.getAttribute('data-status') ?? '').slice(0, 100),
        renderHTML: (a) => ({ 'data-status': a.text }),
      },
      color: {
        default: 'neutral',
        parseHTML: (el) => {
          const c = el.getAttribute('data-color');
          return STATUS_COLORS.includes(c as StatusColor) ? c : 'neutral';
        },
        renderHTML: (a) => ({ 'data-color': a.color }),
      },
    };
  },
  parseHTML: () => [{ tag: 'span[data-status]' }],
  renderHTML: ({ node, HTMLAttributes }) => [
    'span',
    mergeAttributes(HTMLAttributes, { class: 'rich-status' }),
    String(node.attrs.text).toUpperCase(),
  ],
  renderText: ({ node }) => `[${node.attrs.text}]`,
  addCommands() {
    return {
      insertStatus:
        (text, color = 'neutral') =>
        ({ commands }) =>
          commands.insertContent({
            type: this.name,
            attrs: { text: text.slice(0, 100), color },
          }),
    };
  },
});

/** A calendar date (no time, no time zone). */
export const DateNode = Node.create({
  name: 'date',
  group: 'inline',
  inline: true,
  atom: true,
  selectable: true,
  addAttributes() {
    return {
      value: {
        default: null,
        parseHTML: (el) => {
          const v = el.getAttribute('data-date');
          return v && isIsoDate(v) ? v : null;
        },
        renderHTML: (a) => ({ 'data-date': a.value }),
      },
    };
  },
  parseHTML: () => [
    {
      tag: 'time[data-date]',
      getAttrs: (el) => (isIsoDate(el.getAttribute('data-date')) ? {} : false),
    },
  ],
  renderHTML: ({ node, HTMLAttributes }) => [
    'time',
    mergeAttributes(HTMLAttributes, { class: 'rich-date' }),
    String(node.attrs.value ?? ''),
  ],
  renderText: ({ node }) => String(node.attrs.value ?? ''),
  addCommands() {
    return {
      insertDate:
        (value) =>
        ({ commands }) =>
          isIsoDate(value)
            ? commands.insertContent({ type: this.name, attrs: { value } })
            : false,
    };
  },
});

/** A person, by account id. The picker that inserts these comes with the wiki. */
export const Mention = Node.create({
  name: 'mention',
  group: 'inline',
  inline: true,
  atom: true,
  selectable: true,
  addAttributes() {
    return {
      id: {
        default: null,
        parseHTML: (el) => {
          const id = el.getAttribute('data-mention');
          return isUuid(id) ? id : null;
        },
        renderHTML: (a) => ({ 'data-mention': a.id }),
      },
      label: {
        default: null,
        parseHTML: (el) => el.getAttribute('data-label')?.slice(0, 200) ?? null,
        renderHTML: (a) => (a.label ? { 'data-label': a.label } : {}),
      },
    };
  },
  parseHTML: () => [
    {
      tag: 'span[data-mention]',
      getAttrs: (el) => (isUuid(el.getAttribute('data-mention')) ? {} : false),
    },
  ],
  renderHTML: ({ node, HTMLAttributes }) => [
    'span',
    mergeAttributes(HTMLAttributes, { class: 'rich-mention' }),
    `@${node.attrs.label ?? '?'}`,
  ],
  renderText: ({ node }) => `@${node.attrs.label ?? '?'}`,
});

/**
 * An image stored as a file of the project. Files need the bearer token, so the editor fetches
 * the bytes itself; an `<img src>` from elsewhere is never created.
 */
export const FileImage = Node.create({
  name: 'image',
  group: 'block',
  atom: true,
  draggable: true,
  addAttributes() {
    const attr = (name: string, parse: (v: string | null) => unknown) => ({
      default: null,
      parseHTML: (el: HTMLElement) => parse(el.getAttribute(`data-${name}`)),
      renderHTML: (a: Record<string, unknown>) =>
        a[name] == null ? {} : { [`data-${name}`]: a[name] },
    });
    return {
      fileId: attr('file-id', (v) => (isUuid(v) ? v : null)),
      alt: attr('alt', (v) => v?.slice(0, 1000) ?? null),
      title: attr('title', (v) => v?.slice(0, 1000) ?? null),
      width: attr('width', (v) => {
        const n = Number(v);
        return Number.isInteger(n) && n >= 1 && n <= 10_000 ? n : null;
      }),
      align: attr('align', (v) =>
        v === 'left' || v === 'center' || v === 'right' ? v : null,
      ),
    };
  },
  parseHTML: () => [
    {
      tag: 'img[data-file-id]',
      getAttrs: (el) => (isUuid(el.getAttribute('data-file-id')) ? {} : false),
    },
  ],
  renderHTML: ({ HTMLAttributes }) => ['img', HTMLAttributes],
  addNodeView() {
    return ({ node }) => {
      const img = document.createElement('img');
      img.className = 'rich-image';
      img.alt = String(node.attrs.alt ?? '');
      if (node.attrs.width) img.width = Number(node.attrs.width);
      let url: string | null = null;
      let gone = false;
      if (!isDemo() && isUuid(node.attrs.fileId)) {
        apiFetchBlob(`/api/v1/files/${node.attrs.fileId}`)
          .then((blob) => {
            if (gone) return;
            url = URL.createObjectURL(blob);
            img.src = url;
          })
          .catch(() => img.classList.add('rich-image-missing'));
      }
      return {
        dom: img,
        destroy: () => {
          gone = true;
          if (url) URL.revokeObjectURL(url);
        },
      };
    };
  },
});

/**
 * Content from Confluence or Jira that has no equivalent here (a third-party macro, say). It is
 * kept word for word so nothing is lost, shown as a box and can be moved or deleted, not edited.
 */
export const LegacyMacro = Node.create({
  name: 'legacyMacro',
  group: 'block',
  atom: true,
  draggable: true,
  addAttributes() {
    return {
      name: { default: 'macro' },
      format: { default: null },
      params: { default: null },
      body: { default: null },
    };
  },
  // Only ever comes from the server (an import): it is never created by pasting.
  parseHTML: () => [],
  renderHTML: ({ node }) => [
    'div',
    { class: 'rich-macro', 'data-macro': node.attrs.name },
    `{${node.attrs.name}}`,
  ],
  renderText: ({ node }) => `{${node.attrs.name}}`,
});

/** Highlight colour, always stored as `#rrggbb` (what the server accepts). */
export const HexHighlight = Highlight.extend({
  addAttributes() {
    return {
      color: {
        default: null,
        parseHTML: (el) =>
          toHexColor(el.getAttribute('data-color') ?? el.style.backgroundColor),
        renderHTML: (a) => {
          const color = toHexColor(a.color);
          return color
            ? { 'data-color': color, style: `background-color: ${color}` }
            : {};
        },
      },
    };
  },
}).configure({ multicolor: true });

/** Text colour on the `textStyle` mark, always stored as `#rrggbb`. */
export const HexTextColor = Extension.create({
  name: 'hexTextColor',
  addGlobalAttributes() {
    return [
      {
        types: ['textStyle'],
        attributes: {
          color: {
            default: null,
            parseHTML: (el) => toHexColor(el.style.color),
            renderHTML: (a) => {
              const color = toHexColor(a.color);
              return color ? { style: `color: ${color}` } : {};
            },
          },
        },
      },
    ];
  },
});
