import { describe, expect, it } from 'vitest';
import {
  applySuggestion,
  quote,
  roles,
  suggest,
  tokenize,
  type Catalog,
} from './query-lang';

const cat: Catalog = {
  fields: [
    {
      name: 'project',
      aliases: [],
      source: 'system',
      type: 'project',
      operators: ['=', '!=', 'in', 'not in'],
      history: false,
      sortable: true,
      values: ['WEB', 'OPS'],
    },
    {
      name: 'status',
      aliases: [],
      source: 'system',
      type: 'status',
      operators: ['=', '!=', 'in', 'not in', 'is', 'is not'],
      history: true,
      sortable: true,
      values: ['To Do', 'In Progress', 'Done'],
    },
    {
      name: 'created',
      aliases: [],
      source: 'system',
      type: 'datetime',
      operators: ['=', '<', '>'],
      history: false,
      sortable: true,
      values: [],
    },
    {
      name: 'creator',
      aliases: [],
      source: 'system',
      type: 'user',
      operators: ['=', 'in'],
      history: false,
      sortable: true,
      values: [],
    },
    {
      name: 'text',
      aliases: [],
      source: 'system',
      type: 'text',
      operators: ['~', '!~'],
      history: false,
      sortable: false,
      values: [],
    },
    {
      name: 'Assignee',
      aliases: ['assignee'],
      source: 'custom',
      type: 'user',
      operators: ['=', '!=', 'in', 'not in', 'is', 'is not'],
      history: true,
      sortable: true,
      values: [],
    },
    {
      name: 'Story points',
      aliases: ['story_points'],
      source: 'custom',
      type: 'number',
      operators: ['=', '<', '>'],
      history: true,
      sortable: true,
      values: [],
    },
  ],
  users: [{ id: '1', name: 'Ada Lovelace', email: 'ada@example.org' }],
  functions: [
    { name: 'currentUser', kind: 'user', signature: 'currentUser()' },
    { name: 'startOfWeek', kind: 'date', signature: 'startOfWeek([offset])' },
  ],
};

const labels = (src: string, cursor = Array.from(src).length) =>
  suggest(src, cursor, cat).items.map((i) => i.label);

describe('tokenize', () => {
  it('splits words, strings, operators and punctuation with character offsets', () => {
    const t = tokenize(
      '"Story points" >= 5 AND status in (Done, \'In Review\')',
    );
    expect(t.map((x) => [x.kind, x.value])).toEqual([
      ['string', 'Story points'],
      ['op', '>='],
      ['word', '5'],
      ['word', 'AND'],
      ['word', 'status'],
      ['word', 'in'],
      ['lparen', '('],
      ['word', 'Done'],
      ['comma', ','],
      ['string', 'In Review'],
      ['rparen', ')'],
    ]);
    expect(tokenize('summary ~ äöü x')[3]).toMatchObject({
      start: 14,
      end: 15,
    });
    expect(tokenize('key = WEB-12')[2].value).toBe('WEB-12');
    expect(tokenize('a = "open')[2].kind).toBe('error');
    expect(tokenize('a = "say \\"hi\\""')[2].value).toBe('say "hi"');
  });
});

describe('quote', () => {
  it('quotes only what would not read back as one word', () => {
    expect(quote('Done')).toBe('Done');
    expect(quote('In Progress')).toBe('"In Progress"');
    expect(quote('order')).toBe('"order"');
    expect(quote('say "hi"')).toBe('"say \\"hi\\""');
  });
});

describe('roles', () => {
  it('colours fields, operators, values, keywords and functions', () => {
    const src =
      'project = WEB AND status was not in (Done) by currentUser() ORDER BY created DESC';
    expect(roles(tokenize(src))).toEqual([
      'field',
      'operator',
      'value',
      'keyword',
      'field',
      'operator',
      'operator',
      'operator',
      'punct',
      'value',
      'punct',
      'keyword',
      'function',
      'punct',
      'punct',
      'keyword',
      'keyword',
      'field',
      'keyword',
    ]);
  });
});

describe('suggest', () => {
  it('offers fields at the start and after AND/OR', () => {
    expect(labels('')).toContain('project');
    expect(labels('sta')).toEqual(['status']);
    expect(labels('project = WEB AND poi')).toEqual(['Story points']);
    expect(labels('project = WEB OR (sto')).toEqual(['Story points']);
  });

  it('offers the operators of the field, history ones too', () => {
    expect(labels('status ')).toEqual([
      '=',
      '!=',
      'IN',
      'NOT IN',
      'IS',
      'IS NOT',
      'WAS',
      'WAS NOT',
      'WAS IN',
      'CHANGED',
    ]);
    expect(labels('text ')).toEqual(['~', '!~']);
    expect(labels('status not ')).toEqual(['IN']);
  });

  it('offers the values of the field, people and functions', () => {
    expect(labels('status = ')).toEqual([
      'To Do',
      'In Progress',
      'Done',
      'EMPTY',
    ]);
    expect(labels('status = pro')).toEqual(['In Progress']);
    expect(labels('status in (Done, ')).toEqual([
      'To Do',
      'In Progress',
      'Done',
      'EMPTY',
    ]);
    expect(labels('assignee = ')).toEqual([
      'Ada Lovelace',
      'currentUser()',
      'EMPTY',
    ]);
    expect(labels('created > start')).toEqual(['startOfWeek([offset])']);
    expect(suggest('assignee = lov', 14, cat).items[0].insert).toBe(
      'ada@example.org',
    );
  });

  it('offers keywords after a condition, ORDER BY fields and directions', () => {
    expect(labels('status = Done ')).toEqual(['AND', 'OR', 'ORDER BY']);
    expect(labels('status changed ')).toContain('DURING');
    expect(labels('status was Done by ')).toEqual([
      'Ada Lovelace',
      'currentUser()',
    ]);
    expect(labels('status = Done ORDER ')).toEqual(['BY']);
    expect(labels('ORDER BY ')).not.toContain('text');
    expect(labels('ORDER BY created ')).toEqual(['ASC', 'DESC']);
    expect(labels('status in (Done')).toEqual(['Done']);
    expect(labels('status in (Done)')).toEqual(['AND', 'OR', 'ORDER BY']);
  });

  it('replaces the word at the cursor', () => {
    const s = suggest('stat = Done', 2, cat);
    expect([s.from, s.to]).toEqual([0, 4]);
  });
});

describe('applySuggestion', () => {
  it('inserts with a space, or into the parentheses of a function', () => {
    expect(applySuggestion('sta', { from: 0, to: 3 }, 'status')).toEqual({
      text: 'status ',
      cursor: 7,
    });
    expect(
      applySuggestion('created > st', { from: 10, to: 12 }, 'startOfWeek()'),
    ).toEqual({ text: 'created > startOfWeek()', cursor: 22 });
    expect(applySuggestion('a = x)', { from: 4, to: 5 }, 'Done')).toEqual({
      text: 'a = Done)',
      cursor: 8,
    });
  });
});
