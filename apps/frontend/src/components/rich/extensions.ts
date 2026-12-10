import StarterKit from '@tiptap/starter-kit';
import { Extension, type Extensions } from '@tiptap/core';
import { Markdown } from '@tiptap/markdown';
import { Plugin } from '@tiptap/pm/state';
import { TableKit } from '@tiptap/extension-table';
import { TaskItem, TaskList } from '@tiptap/extension-list';
import { TextStyle } from '@tiptap/extension-text-style';
import Subscript from '@tiptap/extension-subscript';
import Superscript from '@tiptap/extension-superscript';
import { Placeholder } from '@tiptap/extensions';
import { dropUnsafeLinks, looksLikeMarkdown, safeHref } from '../../lib/rich';
import {
  DateNode,
  Expand,
  FileImage,
  HexHighlight,
  HexTextColor,
  LegacyMacro,
  Mention,
  Panel,
  Status,
} from './nodes';
import { MentionSuggest, type People } from './mention-suggest';

/** Pasting Markdown text (no HTML on the clipboard) inserts it as formatted content. */
const MarkdownPaste = Extension.create({
  name: 'markdownPaste',
  addProseMirrorPlugins() {
    const editor = this.editor;
    return [
      new Plugin({
        props: {
          handlePaste(_view, event) {
            const data = event.clipboardData;
            const text = data?.getData('text/plain') ?? '';
            if (!text || data?.getData('text/html')) return false;
            if (editor.isActive('codeBlock') || !looksLikeMarkdown(text))
              return false;
            const doc = dropUnsafeLinks(editor.markdown?.parse(text) ?? {});
            return doc.content
              ? editor.commands.insertContent(doc.content)
              : false;
          },
        },
      }),
    ];
  },
});

/**
 * The editor's schema. It is the single place that decides which nodes and marks exist, and it
 * matches what the backend accepts (`rich.rs`): anything else would be refused on save.
 * `collab` turns off the editor's own undo history, which a shared document must not have.
 */
export function richExtensions(
  collab = false,
  opts: { people?: People; placeholder?: string } = {},
): Extensions {
  return [
    // The hint in an empty editor, and in an empty line while the cursor is in it.
    ...(opts.placeholder
      ? [
          Placeholder.configure({
            placeholder: opts.placeholder,
            showOnlyCurrent: true,
          }),
        ]
      : []),
    ...(opts.people ? [MentionSuggest.configure({ people: opts.people })] : []),
    StarterKit.configure({
      // Imported pages use all six levels; the toolbar offers the first three.
      heading: { levels: [1, 2, 3, 4, 5, 6] },
      link: {
        openOnClick: false,
        autolink: true,
        protocols: [],
        isAllowedUri: (url) => safeHref(url) !== null,
        HTMLAttributes: {
          rel: 'noopener noreferrer nofollow',
          target: '_blank',
        },
      },
      ...(collab ? { undoRedo: false as const } : {}),
    }),
    TableKit.configure({ table: { resizable: false } }),
    TaskList,
    TaskItem.configure({ nested: true }),
    TextStyle,
    HexTextColor,
    HexHighlight,
    Subscript,
    Superscript,
    Panel,
    Expand,
    Status,
    DateNode,
    Mention,
    FileImage,
    LegacyMacro,
    Markdown,
    MarkdownPaste,
  ];
}
