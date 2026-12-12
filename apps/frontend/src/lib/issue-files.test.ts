import { describe, expect, it } from 'vitest';
import { collectFiles, isText } from './issue-files';

const img = (fileId: string, alt: string) => ({
  type: 'img',
  fileId,
  alt,
  children: [{ text: '' }],
});

describe('collectFiles', () => {
  it('gathers the description, the attachments and the comments, each file once', () => {
    const description = [
      { type: 'p', children: [{ text: 'see' }] },
      img('a', 'shot.png'),
    ];
    const own = [
      { id: 'a', name: 'shot.png', content_type: 'image/png' },
      { id: 'b', name: 'spec.pdf', content_type: 'application/pdf' },
    ];
    const acts = [
      {
        type: 'comment',
        created_at: '2026-12-02',
        content: {
          content: [{ type: 'p', children: [img('d', 'later.png')] }],
          files: [],
        },
      },
      {
        type: 'comment',
        created_at: '2026-12-01',
        content: {
          content: '',
          files: [{ id: 'c', name: 'log.txt', content_type: 'text/plain' }],
        },
      },
      { type: 'update', content: { files: [{ id: 'x', name: 'no' }] } },
    ];
    const files = collectFiles(own, description, acts);
    expect(files.map((f) => f.id)).toEqual(['a', 'b', 'c', 'd']);
    expect(files.map((f) => f.image)).toEqual([true, false, false, true]);
  });
});

describe('isText', () => {
  it('reads text files by type or name, not pictures or binaries', () => {
    expect(isText({ name: 'log.txt', type: 'text/plain' })).toBe(true);
    expect(isText({ name: 'data.json', type: 'application/json' })).toBe(true);
    expect(isText({ name: 'notes.md' })).toBe(true);
    expect(isText({ name: 'a.png', type: 'image/png', image: true })).toBe(
      false,
    );
    expect(isText({ name: 'spec.pdf', type: 'application/pdf' })).toBe(false);
  });
});
