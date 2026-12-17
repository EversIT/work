import { describe, expect, it } from 'vitest';
import { fileKind, filterFiles, formatSize } from './board-files';

describe('board files', () => {
  it('sorts files into pictures, documents and the rest', () => {
    expect(fileKind('image/png')).toBe('image');
    expect(fileKind('application/pdf')).toBe('document');
    expect(fileKind('text/plain')).toBe('document');
    expect(
      fileKind(
        'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
      ),
    ).toBe('document');
    expect(fileKind('application/zip')).toBe('other');
  });

  it('writes sizes with a step of 1000', () => {
    expect(formatSize(512)).toBe('512 B');
    expect(formatSize(1500)).toBe('1.5 KB');
    expect(formatSize(12_000)).toBe('12 KB');
    expect(formatSize(2_500_000)).toBe('2.5 MB');
  });

  it('filters by kind and by name, issue key or title', () => {
    const f = [
      {
        name: 'logo.png',
        content_type: 'image/png',
        key: 'A-1',
        title: 'Brand',
      },
      {
        name: 'spec.pdf',
        content_type: 'application/pdf',
        key: 'A-2',
        title: 'API',
      },
      {
        name: 'data.zip',
        content_type: 'application/zip',
        key: 'A-3',
        title: 'Export',
      },
    ];
    expect(filterFiles(f, 'all', '')).toHaveLength(3);
    expect(filterFiles(f, 'image', '').map((x) => x.name)).toEqual([
      'logo.png',
    ]);
    expect(filterFiles(f, 'all', 'a-2').map((x) => x.name)).toEqual([
      'spec.pdf',
    ]);
    expect(filterFiles(f, 'all', 'export').map((x) => x.name)).toEqual([
      'data.zip',
    ]);
    expect(filterFiles(f, 'document', 'logo')).toEqual([]);
  });
});
