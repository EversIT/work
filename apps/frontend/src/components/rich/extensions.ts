import StarterKit from '@tiptap/starter-kit';
import { Extension, type Extensions } from '@tiptap/core';
import { Markdown } from '@tiptap/markdown';
import { Plugin } from '@tiptap/pm/state';
import { dropUnsafeLinks, looksLikeMarkdown, safeHref } from '../../lib/rich';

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
export function richExtensions(collab = false): Extensions {
  return [
    StarterKit.configure({
      heading: { levels: [1, 2, 3] },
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
    Markdown,
    MarkdownPaste,
  ];
}
