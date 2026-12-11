import { createPlateEditor } from 'platejs/react';
import { describe, expect, it } from 'vitest';
import { editorPlugins } from './editor-kit';

const editor = () =>
  createPlateEditor({
    plugins: editorPlugins({ document: false, placeholder: '' }),
  });

describe('links in the editor', () => {
  it('turns a link with an address the server refuses into plain text', () => {
    const e = editor();
    e.tf.setValue([{ type: 'p', children: [{ text: 'x' }] }]);
    e.tf.insertNodes(
      [
        { type: 'a', url: 'javascript:alert(1)', children: [{ text: 'bad' }] },
        {
          type: 'a',
          url: 'https://example.test',
          children: [{ text: 'good' }],
        },
      ],
      { at: { path: [0, 0], offset: 1 } },
    );
    const links = JSON.stringify(e.children).match(/"type":"a"/g) ?? [];
    expect(links).toHaveLength(1);
    expect(JSON.stringify(e.children)).toContain('bad');
    expect(JSON.stringify(e.children)).toContain('https://example.test');
  });
});
