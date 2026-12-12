import { describe, expect, it } from 'vitest';
import { markdownToDoc } from './markdown';

describe('markdownToDoc', () => {
  it('turns Markdown into formatted text, not characters', () => {
    const doc = markdownToDoc(
      '## Ideen\n\n**Fett** und [Link](https://x.test)\n\n- eins\n- zwei',
    );
    const json = JSON.stringify(doc);
    expect(doc?.[0].type).toBe('h2');
    expect(json).toContain('"bold":true');
    expect(json).not.toContain('**');
    expect(json).toContain('"url":"https://x.test"');
    expect(json).toContain('eins');
  });

  it('is null for nothing', () => {
    expect(markdownToDoc('  ')).toBeNull();
  });
});
