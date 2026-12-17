import { describe, expect, it } from 'vitest';
import {
  EMPTY_DOC,
  cleanDoc,
  isEmptyDoc,
  isIsoDate,
  isUuid,
  looksLikeMarkdown,
  mentionedIds,
  plainText,
  safeHref,
  sameDoc,
  toDoc,
  toHexColor,
} from './rich';

const UID = '0f8fad5b-d9cb-469f-a165-70867728950e';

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
    expect(toDoc('one\ntwo')).toEqual([
      { type: 'p', children: [{ text: 'one' }] },
      { type: 'p', children: [{ text: 'two' }] },
    ]);
    expect(toDoc('a\n\nb')).toHaveLength(3);
  });

  it('keeps documents and survives anything else', () => {
    const doc = [{ type: 'p', children: [{ text: 'x' }] }];
    expect(toDoc(doc)).toBe(doc);
    for (const v of [
      null,
      undefined,
      '',
      5,
      [],
      { type: 'doc', content: [] },
      [{ type: 'p' }],
    ])
      expect(toDoc(v)).toEqual(EMPTY_DOC);
  });
});

describe('plainText / isEmptyDoc', () => {
  it('reads the text of a document', () => {
    expect(plainText(toDoc('hello'))).toBe('hello\n');
    expect(isEmptyDoc(toDoc('  '))).toBe(true);
    expect(isEmptyDoc(null)).toBe(true);
    expect(isEmptyDoc(toDoc('x'))).toBe(false);
    // A report or an image is content without any text.
    expect(
      isEmptyDoc([
        {
          type: 'properties_report',
          label: 'service',
          children: [{ text: '' }],
        },
      ]),
    ).toBe(false);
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
    const doc = cleanDoc([
      {
        type: 'p',
        children: [
          { text: '' },
          {
            type: 'a',
            url: 'javascript:alert(1)',
            children: [{ text: 'x', bold: true }],
          },
          { text: '' },
          { type: 'a', url: 'https://ok.test', children: [{ text: 'ok' }] },
        ],
      },
    ]);
    expect(doc[0].children).toEqual([
      { text: '' },
      { text: 'x', bold: true },
      { text: '' },
      { type: 'a', url: 'https://ok.test', children: [{ text: 'ok' }] },
    ]);
  });

  it('turns open @ and / menus into their text', () => {
    const doc = cleanDoc([
      {
        type: 'p',
        children: [
          { text: 'hi ' },
          { type: 'mention_input', trigger: '@', children: [{ text: 'ad' }] },
          { text: '' },
        ],
      },
    ]);
    expect(doc[0].children).toEqual([
      { text: 'hi ' },
      { text: '@ad' },
      { text: '' },
    ]);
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

  it('reads the text of tables, callouts and void elements', () => {
    const doc = [
      {
        type: 'table',
        children: [
          {
            type: 'tr',
            children: ['a', 'b'].map((t) => ({
              type: 'td',
              children: [{ type: 'p', children: [{ text: t }] }],
            })),
          },
        ],
      },
      {
        type: 'callout',
        variant: 'info',
        children: [
          {
            type: 'p',
            children: [
              { text: '' },
              {
                type: 'mention',
                userId: UID,
                value: 'Ada',
                children: [{ text: '' }],
              },
              { text: ' ' },
              { type: 'status', label: 'DONE', children: [{ text: '' }] },
              { text: ' ' },
              { type: 'date', date: '2026-12-10', children: [{ text: '' }] },
              { text: '' },
            ],
          },
        ],
      },
    ];
    expect(plainText(doc)).toBe('a\tb\n@Ada [DONE] 2026-12-10\n');
    expect(mentionedIds(doc)).toEqual([UID]);
  });
});

describe('sameDoc', () => {
  const table = {
    type: 'table',
    children: [
      {
        type: 'tr',
        children: [
          { type: 'td', children: [{ type: 'p', children: [{ text: 'x' }] }] },
        ],
      },
    ],
  };
  it('ignores the empty line the editor adds after a closing block', () => {
    expect(
      sameDoc([table], [table, { type: 'p', children: [{ text: '' }] }]),
    ).toBe(true);
  });
  it('ignores block ids, which the editor adds for dragging', () => {
    expect(
      sameDoc(
        [{ type: 'p', children: [{ text: 'a' }] }],
        [{ type: 'p', id: 'x1', children: [{ text: 'a' }] }],
      ),
    ).toBe(true);
  });
  it('sees real edits', () => {
    expect(
      sameDoc([table], [table, { type: 'p', children: [{ text: 'new' }] }]),
    ).toBe(false);
    expect(
      sameDoc(
        [{ type: 'p', children: [{ text: 'a' }] }],
        [{ type: 'p', children: [{ text: 'a', bold: true }] }],
      ),
    ).toBe(false);
  });
});

describe('columns and the blocks that depend on their page', () => {
  it('keeps column groups, their widths and the contents blocks through cleaning', () => {
    const doc = [
      {
        type: 'column_group',
        id: 'g',
        children: [
          {
            type: 'column',
            id: 'a',
            width: '40%',
            junk: 1,
            children: [{ type: 'toc', children: [{ text: '' }] }],
          },
          {
            type: 'column',
            id: 'b',
            width: '60%',
            children: [{ type: 'child_pages', children: [{ text: '' }] }],
          },
        ],
      },
    ];
    const clean = cleanDoc(doc as never) as unknown as {
      children: {
        width: string;
        junk?: number;
        children: { type: string }[];
      }[];
    }[];
    expect(clean[0].children.map((c) => c.width)).toEqual(['40%', '60%']);
    expect(clean[0].children[0].junk).toBeUndefined();
    expect(clean[0].children.map((c) => c.children[0].type)).toEqual([
      'toc',
      'child_pages',
    ]);
  });
});
