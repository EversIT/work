import { Editor, type JSONContent } from '@tiptap/core';
import { describe, expect, it } from 'vitest';
import { richExtensions } from './extensions';

const ID = '0f8fad5b-d9cb-469f-a165-70867728950e';
const para = (text: string): JSONContent => ({
  type: 'paragraph',
  content: [{ type: 'text', text }],
});

// The same document the backend accepts in `rich.rs` (accepts_the_wiki_and_import_nodes), in the
// shape the editor writes it. If the editor dropped or changed anything here, an imported page
// would lose content the moment someone opened it.
const DOC: JSONContent = {
  type: 'doc',
  content: [
    {
      type: 'heading',
      attrs: { level: 6 },
      content: [{ type: 'text', text: 'Deep' }],
    },
    {
      type: 'table',
      content: [
        {
          type: 'tableRow',
          content: [
            {
              type: 'tableHeader',
              attrs: { colspan: 1, rowspan: 1, colwidth: [120], align: null },
              content: [para('Key')],
            },
            {
              type: 'tableHeader',
              attrs: { colspan: 1, rowspan: 1, colwidth: null, align: 'right' },
              content: [para('Value')],
            },
          ],
        },
        {
          type: 'tableRow',
          content: [
            {
              type: 'tableCell',
              attrs: {
                colspan: 2,
                rowspan: 1,
                colwidth: [100, 0],
                align: null,
              },
              content: [para('both')],
            },
          ],
        },
      ],
    },
    {
      type: 'taskList',
      content: [
        { type: 'taskItem', attrs: { checked: true }, content: [para('done')] },
        {
          type: 'taskItem',
          attrs: { checked: false },
          content: [para('open')],
        },
      ],
    },
    {
      type: 'image',
      attrs: {
        fileId: ID,
        alt: 'Diagram',
        title: null,
        width: 640,
        align: 'center',
      },
    },
    { type: 'panel', attrs: { kind: 'warning' }, content: [para('Careful')] },
    { type: 'expand', attrs: { title: 'Details' }, content: [para('hidden')] },
    {
      type: 'paragraph',
          content: [
        { type: 'mention', attrs: { id: ID, label: 'Ada' } },
        { type: 'status', attrs: { text: 'IN REVIEW', color: 'blue' } },
        { type: 'date', attrs: { value: '2026-12-10' } },
        {
          type: 'text',
          text: 'marked',
          marks: [
            // In the schema's order, which is how the editor writes marks.
            { type: 'textStyle', attrs: { color: '#c0392b' } },
            { type: 'highlight', attrs: { color: '#fff3b0' } },
            { type: 'superscript' },
          ],
        },
      ],
    },
    {
      type: 'legacyMacro',
      attrs: {
        name: 'drawio',
        format: 'storage',
        params: '{"diagramName":"x"}',
        body: '<ac:structured-macro ac:name="drawio"/>',
      },
    },
  ],
};

describe('editor schema', () => {
  it('keeps every node, mark and attribute the backend accepts', () => {
    const editor = new Editor({
      extensions: richExtensions(true),
      content: DOC,
    });
    expect(editor.getJSON()).toEqual(DOC);
    editor.destroy();
  });

  it('does not take remote images, scripts or arbitrary colours from pasted HTML', () => {
    const editor = new Editor({
      extensions: richExtensions(false),
      content:
        '<p><span style="color: rgb(192, 57, 43)">red</span><span style="color: red; background: url(https://x.test)">named</span></p>' +
        '<img src="https://evil.test/track.png"><script>alert(1)</script>' +
        `<img data-file-id="${ID}" data-alt="ok">` +
        '<div data-panel="<b>">x</div>',
    });
    const json = JSON.stringify(editor.getJSON());
    expect(json).toContain('"color":"#c0392b"');
    expect(json).not.toContain('evil.test');
    expect(json).not.toContain('url(');
    expect(json).not.toContain('script');
    expect(json).toContain(`"fileId":"${ID}"`);
    expect(json).toContain('"kind":"info"');
    editor.destroy();
  });
});
