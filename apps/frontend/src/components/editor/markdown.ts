import { MarkdownPlugin } from '@platejs/markdown';
import { createPlateEditor } from 'platejs/react';
import { editorPlugins } from './editor-kit';

type Doc = { type: string; children: unknown[] }[];

let editor: ReturnType<typeof createPlateEditor> | null = null;

/**
 * Markdown (from Trello, Jira, a spreadsheet) as the rich text the editor holds: headings, bold,
 * lists, links, code and tables become what they are, not characters. Empty text is `null`.
 */
export function markdownToDoc(md: string | null | undefined): Doc | null {
  const text = (md ?? '').trim();
  if (!text) return null;
  editor ??= createPlateEditor({
    plugins: editorPlugins({ document: false, placeholder: '' }),
  });
  try {
    const doc = editor.getApi(MarkdownPlugin).markdown.deserialize(text) as Doc;
    if (Array.isArray(doc) && doc.length) return doc;
  } catch {
    // Text the reader cannot take stays text, line by line.
  }
  return text
    .split(/\r?\n/)
    .map((line) => ({ type: 'p', children: [{ text: line }] }));
}
