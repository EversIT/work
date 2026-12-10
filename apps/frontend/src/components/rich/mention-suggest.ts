import { Extension } from '@tiptap/core';
import { PluginKey } from '@tiptap/pm/state';
import Suggestion from '@tiptap/suggestion';

export type Person = { id: string; label: string };

/** People offered after `@`; read when typing, so the list is always the current one. */
export type People = () => Person[];

const KEY = new PluginKey('mentionSuggest');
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

/**
 * Typing `@` offers the people of the project; choosing one inserts a mention (the `mention`
 * node). The list is drawn as plain elements with text only, positioned at the caret.
 */
export const MentionSuggest = Extension.create<{ people: People }>({
  name: 'mentionSuggest',
  addOptions() {
    return { people: () => [] };
  },
  addProseMirrorPlugins() {
    const people = this.options.people;
    return [
      Suggestion<Person>({
        editor: this.editor,
        pluginKey: KEY,
        char: '@',
        items: ({ query }) => matchPeople(people(), query),
        command: ({ editor, range, props }) => {
          editor
            .chain()
            .focus()
            .insertContentAt(range, [
              { type: 'mention', attrs: { id: props.id, label: props.label } },
              { type: 'text', text: ' ' },
            ])
            .run();
        },
        render: () => {
          let box: HTMLDivElement | null = null;
          let items: Person[] = [];
          let active = 0;
          let choose: (p: Person) => void = () => undefined;
          const draw = () => {
            if (!box) return;
            box.replaceChildren(
              ...items.map((p, i) => {
                const b = document.createElement('button');
                b.type = 'button';
                // The initials are drawn by CSS, so the option's text stays the bare name.
                const avatar = document.createElement('span');
                avatar.className = 'rich-suggest-avatar';
                avatar.dataset.initials = initials(p.label);
                avatar.setAttribute('aria-hidden', 'true');
                b.append(avatar, p.label);
                b.className = `rich-suggest-item${i === active ? ' is-active' : ''}`;
                b.setAttribute('role', 'option');
                b.setAttribute('aria-selected', String(i === active));
                b.dataset.testid = 'mention-option';
                b.onmousedown = (e) => {
                  e.preventDefault();
                  choose(p);
                };
                return b;
              }),
            );
            box.hidden = items.length === 0;
          };
          const place = (rect: DOMRect | null | undefined) => {
            if (!box || !rect) return;
            box.style.left = `${rect.left + window.scrollX}px`;
            box.style.top = `${rect.bottom + window.scrollY + 4}px`;
          };
          return {
            onStart: (props) => {
              box = document.createElement('div');
              box.className = 'rich-suggest';
              box.setAttribute('role', 'listbox');
              box.dataset.testid = 'mention-list';
              // Above dialogs (an issue opens in a modal), and part of them for react-aria: choosing
              // a person is not a click outside that closes the dialog or steals the focus.
              box.setAttribute('data-react-aria-top-layer', 'true');
              document.body.append(box);
              items = props.items;
              active = 0;
              choose = props.command;
              draw();
              place(props.clientRect?.());
            },
            onUpdate: (props) => {
              items = props.items;
              active = Math.min(active, Math.max(0, items.length - 1));
              choose = props.command;
              draw();
              place(props.clientRect?.());
            },
            onKeyDown: ({ event }) => {
              if (!items.length) return false;
              if (event.key === 'ArrowDown') {
                active = (active + 1) % items.length;
                draw();
                return true;
              }
              if (event.key === 'ArrowUp') {
                active = (active - 1 + items.length) % items.length;
                draw();
                return true;
              }
              if (event.key === 'Enter' || event.key === 'Tab') {
                choose(items[active]);
                return true;
              }
              if (event.key === 'Escape') {
                box?.remove();
                box = null;
                return true;
              }
              return false;
            },
            onExit: () => {
              box?.remove();
              box = null;
            },
          };
        },
      }),
    ];
  },
});

/** Up to two letters for a person's avatar: first and last word of the name. */
export function initials(label: string): string {
  const words = label.trim().split(/\s+/).filter(Boolean);
  const first = words[0]?.[0] ?? '?';
  const last = words.length > 1 ? words[words.length - 1][0] : '';
  return (first + last).toUpperCase();
}

/** The people mentioned in a document, each once (for the notifications of a comment). */
export function mentionedIds(doc: unknown): string[] {
  const out = new Set<string>();
  const walk = (n: unknown) => {
    if (!n || typeof n !== 'object') return;
    const node = n as {
      type?: string;
      attrs?: { id?: unknown };
      content?: unknown[];
    };
    if (node.type === 'mention' && typeof node.attrs?.id === 'string')
      out.add(node.attrs.id);
    node.content?.forEach(walk);
  };
  walk(doc);
  return [...out];
}
