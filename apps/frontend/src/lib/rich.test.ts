import { describe, expect, it } from 'vitest';
import {
  EMPTY_DOC,
  dropUnsafeLinks,
  isEmptyDoc,
  isIsoDate,
  isUuid,
  looksLikeMarkdown,
  plainText,
  safeHref,
  toDoc,
  toHexColor,
} from './rich';

describe('safeHref', () => {
  it('accepts http(s) and mailto only', () => {
    expect(safeHref('https://example.test/a?b=1')).toBe(
      'https://example.test/a?b=1',
    );
    expect(safeHref(' mailto:a@example.test ')).toBe('mailto:a@example.test');
    for (const bad of [
      'javascript:alert(1)',
      'JaVaScRiPt:alert(1)',
      'data:text/html,x',
      'ftp://x',
      '//evil.test',
      'https://x\u0000y',
      '',
      5,
      null,
    ]) {
      expect(safeHref(bad)).toBeNull();
    }
    expect(safeHref(`https://x.test/${'a'.repeat(3000)}`)).toBeNull();
  });
});

describe('toDoc', () => {
  it('turns plain text from before the editor into paragraphs', () => {
    expect(toDoc('one\ntwo')).toEqual({
      type: 'doc',
      content: [
        { type: 'paragraph', content: [{ type: 'text', text: 'one' }] },
        { type: 'paragraph', content: [{ type: 'text', text: 'two' }] },
      ],
    });
    expect(toDoc('a\n\nb').content).toHaveLength(3);
  });

  it('keeps documents and survives anything else', () => {
    const doc = { type: 'doc', content: [{ type: 'paragraph' }] };
    expect(toDoc(doc)).toBe(doc);
    for (const v of [null, undefined, '', 5, [], { type: 'paragraph' }])
      expect(toDoc(v)).toEqual(EMPTY_DOC);
  });
});

describe('plainText / isEmptyDoc', () => {
  it('reads the text of a document', () => {
    expect(plainText(toDoc('hello'))).toBe('hello\n');
    expect(isEmptyDoc(toDoc('  '))).toBe(true);
    expect(isEmptyDoc(null)).toBe(true);
    expect(isEmptyDoc(toDoc('x'))).toBe(false);
  });
});

describe('markdown detection', () => {
  it.each([
    '# Title',
    '- a\n- b',
    '1. one',
    '> quote',
    'some **bold** text',
    'see [docs](https://x.test)',
    '```\ncode\n```',
  ])('recognises %j', (text) => expect(looksLikeMarkdown(text)).toBe(true));
  it.each([
    'plain words',
    'a # b',
    'price is 5 - 3',
    '[x](javascript:alert(1))',
  ])('leaves %j alone', (text) => expect(looksLikeMarkdown(text)).toBe(false));
  it('removes unsafe links but keeps the text', () => {
    const doc = dropUnsafeLinks({
      type: 'text',
      text: 'x',
      marks: [
        { type: 'link', attrs: { href: 'javascript:alert(1)' } },
        { type: 'bold' },
      ],
    });
    expect(doc.marks).toEqual([{ type: 'bold' }]);
  });
});

describe('wiki node helpers', () => {
  it('accepts only #rrggbb colours, converting what browsers report', () => {
    expect(toHexColor('#C0392B')).toBe('#c0392b');
    expect(toHexColor('#abc')).toBe('#aabbcc');
    expect(toHexColor('rgb(192, 57, 43)')).toBe('#c0392b');
    expect(toHexColor('rgba(0,0,0,1)')).toBe('#000000');
    for (const bad of [
      'red',
      'rgb(300,0,0)',
      'rgba(0,0,0,0.5)',
      '#12345',
      'red;background:url(x)',
      'var(--x)',
      null,
      5,
    ])
      expect(toHexColor(bad)).toBeNull();
  });

  it('knows real dates and ids', () => {
    expect(isIsoDate('2026-12-10')).toBe(true);
    expect(isIsoDate('2026-02-30')).toBe(false);
    expect(isIsoDate('10.12.2026')).toBe(false);
    expect(isUuid('0f8fad5b-d9cb-469f-a165-70867728950e')).toBe(true);
    expect(isUuid('../etc/passwd')).toBe(false);
  });

  it('reads the text of tables, tasks, panels and atoms', () => {
    const doc = {
      type: 'doc',
      content: [
        {
          type: 'table',
          content: [
            {
              type: 'tableRow',
              content: ['a', 'b'].map((t) => ({
                type: 'tableCell',
                content: [
                  { type: 'paragraph', content: [{ type: 'text', text: t }] },
                ],
              })),
            },
          ],
        },
        {
          type: 'panel',
          content: [
            {
              type: 'paragraph',
              content: [
                { type: 'mention', attrs: { label: 'Ada' } },
                { type: 'text', text: ' ' },
                { type: 'status', attrs: { text: 'DONE' } },
                { type: 'text', text: ' ' },
                { type: 'date', attrs: { value: '2026-12-10' } },
              ],
            },
          ],
        },
      ],
    };
    expect(plainText(doc)).toBe('a\tb\t\n@Ada [DONE] 2026-12-10\n\n');
  });
});
