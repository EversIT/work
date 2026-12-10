import { describe, expect, it } from 'vitest';
import {
  diffBlocks,
  diffStats,
  headings,
  isSpaceKey,
  suggestKey,
} from './wiki';

const p = (text: string) => ({
  type: 'paragraph',
  content: [{ type: 'text', text }],
});
const doc = (...texts: string[]) => ({ type: 'doc', content: texts.map(p) });
const ops = (before: unknown, after: unknown) =>
  diffBlocks(before, after).map(
    (c) => `${c.op[0]}:${c.node.content?.[0]?.text ?? ''}`,
  );

describe('diffBlocks', () => {
  it('keeps what stayed and marks what came and went, in order', () => {
    expect(ops(doc('a', 'b', 'c'), doc('a', 'x', 'c', 'd'))).toEqual([
      's:a',
      'r:b',
      'a:x',
      's:c',
      'a:d',
    ]);
    expect(ops(doc('a'), doc('a'))).toEqual(['s:a']);
    expect(ops(null, doc('new'))).toEqual(['r:', 'a:new']); // an empty page has one empty paragraph
    expect(ops(doc('old'), '')).toEqual(['r:old', 'a:']);
  });

  it('stays cheap for a small change in a very long page', () => {
    const long = Array.from({ length: 20_000 }, (_, i) => `line ${i}`);
    const changed = [...long];
    changed[10_000] = 'edited';
    const started = performance.now();
    const result = diffBlocks(doc(...long), doc(...changed));
    expect(performance.now() - started).toBeLessThan(1000);
    expect(diffStats(result)).toEqual({ added: 1, removed: 1 });
  });

  it('notices formatting changes too', () => {
    const bold = {
      type: 'doc',
      content: [
        {
          type: 'paragraph',
          content: [{ type: 'text', text: 'a', marks: [{ type: 'bold' }] }],
        },
      ],
    };
    expect(diffStats(diffBlocks(doc('a'), bold))).toEqual({
      added: 1,
      removed: 1,
    });
  });
});

describe('space keys', () => {
  it('accepts what the server accepts', () => {
    expect(isSpaceKey('ENG')).toBe(true);
    expect(isSpaceKey('E')).toBe(false);
    expect(isSpaceKey('eng')).toBe(false);
    expect(isSpaceKey('2EN')).toBe(false);
  });

  it('suggests a valid key from a name', () => {
    expect(suggestKey('Engineering Docs')).toBe('ED');
    expect(suggestKey('Marketing')).toBe('MAR');
    expect(suggestKey('Ü')).toBe('UW');
    expect(suggestKey('2024 Plans')).toBe('PW');
    for (const n of ['', '!!!', '42', 'Über uns', 'a b c d e f g h i j k l'])
      expect(isSpaceKey(suggestKey(n))).toBe(true);
  });
});

describe('headings', () => {
  it('lists the headings of a page for its outline', () => {
    expect(
      headings({
        type: 'doc',
        content: [
          {
            type: 'heading',
            attrs: { level: 2 },
            content: [{ type: 'text', text: 'Setup' }],
          },
          p('text'),
          { type: 'heading', attrs: { level: 3 } },
        ],
      }),
    ).toEqual([{ level: 2, text: 'Setup' }]);
  });
});
