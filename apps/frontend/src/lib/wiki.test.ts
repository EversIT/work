import { describe, expect, it } from 'vitest';
import {
  diffBlocks,
  diffStats,
  headings,
  isSpaceKey,
  suggestKey,
} from './wiki';

const p = (text: string) => ({ type: 'p', children: [{ text }] });
const doc = (...texts: string[]) => texts.map(p);
const ops = (before: unknown, after: unknown) =>
  diffBlocks(before, after).map(
    (c) => `${c.op[0]}:${(c.node.children[0] as { text?: string }).text ?? ''}`,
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
    const bold = [{ type: 'p', children: [{ text: 'a', bold: true }] }];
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
      headings([
        { type: 'h2', children: [{ text: 'Setup' }] },
        p('text'),
        { type: 'h3', children: [{ text: '' }] },
      ]),
    ).toEqual([{ level: 2, text: 'Setup' }]);
  });
});

describe('headings in columns', () => {
  it('lists the headings of columns in reading order, and none from a table or callout', () => {
    const h = (level: number, text: string) => ({
      type: `h${level}`,
      children: [{ text }],
    });
    const col = (...children: unknown[]) => ({ type: 'column', children });
    const doc = [
      h(1, 'First'),
      {
        type: 'column_group',
        children: [col(h(2, 'Left')), col(h(2, 'Right'), p('text'))],
      },
      { type: 'callout', children: [h(2, 'Not listed')] },
      h(1, 'Last'),
    ];
    expect(headings(doc).map((x) => x.text)).toEqual([
      'First',
      'Left',
      'Right',
      'Last',
    ]);
  });
});
