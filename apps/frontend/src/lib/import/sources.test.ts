import { describe, expect, it } from 'vitest';
import { parseCsv } from './csv';
import {
  csvColumns,
  ImportFormatError,
  jiraToMarkdown,
  parseCsvBoard,
  parseJira,
  parseTodo,
  parseTrello,
} from './sources';
import { toDay } from './types';

describe('csv', () => {
  it('reads quotes, line breaks and semicolons', () => {
    expect(parseCsv('a,b\n"x, y","line\nbreak ""q"""\n')).toEqual([
      ['a', 'b'],
      ['x, y', 'line\nbreak "q"'],
    ]);
    expect(parseCsv('Titel;Status\nA;Offen')).toEqual([
      ['Titel', 'Status'],
      ['A', 'Offen'],
    ]);
  });
});

describe('dates', () => {
  it('reads the formats exports use', () => {
    expect(toDay('2026-12-12T10:00:00.000Z')).toBe('2026-12-12');
    expect(toDay('12/Dec/26 10:00 AM')).toBe('2026-12-12');
    expect(toDay('24.12.2026')).toBe('2026-12-24');
    expect(toDay('nonsense')).toBeNull();
  });
});

describe('trello', () => {
  const board = {
    name: 'Aufgaben',
    lists: [
      { id: 'l1', name: 'Offen', pos: 1 },
      { id: 'l2', name: 'In Arbeit', pos: 2 },
      { id: 'l3', name: 'Alt', pos: 3, closed: true },
    ],
    cards: [
      {
        id: '6ace5cfa5fd97cc8ae3c801c',
        name: 'Player',
        desc: '**Idee**',
        idList: 'l2',
        labels: [{ name: 'Web' }, { color: 'red' }],
        due: '2026-12-20T12:00:00.000Z',
        attachments: [
          { name: 'image.png', url: 'https://trello.com/x/image.png' },
        ],
      },
      {
        id: '6ace5cfa5fd97cc8ae3c801d',
        name: 'Erledigt',
        idList: 'l1',
        closed: true,
      },
    ],
    checklists: [
      {
        id: 'c1',
        idCard: '6ace5cfa5fd97cc8ae3c801c',
        name: 'Schritte',
        checkItems: [
          { name: 'b', state: 'incomplete', pos: 2 },
          { name: 'a', state: 'complete', pos: 1 },
        ],
      },
    ],
    actions: [
      {
        type: 'commentCard',
        date: '2026-12-02T00:00:00Z',
        data: { text: 'zweiter', card: { id: '6ace5cfa5fd97cc8ae3c801c' } },
        memberCreator: { fullName: 'Ada' },
      },
      {
        type: 'commentCard',
        date: '2026-12-01T00:00:00Z',
        data: { text: 'erster', card: { id: '6ace5cfa5fd97cc8ae3c801c' } },
      },
    ],
  };

  it('brings lists, cards, checklists and comments over', () => {
    const b = parseTrello(board);
    expect(b.name).toBe('Aufgaben');
    expect(b.statuses).toEqual([
      { name: 'Offen', done: false },
      { name: 'In Arbeit', done: false },
      { name: 'Archived', done: true },
    ]);
    const [player, old] = b.cards;
    expect(player.status).toBe('In Arbeit');
    expect(player.labels).toEqual(['Web', 'red']);
    expect(player.due_date).toBe('2026-12-20');
    expect(player.created_at?.startsWith('2026')).toBe(true);
    expect(player.description).toContain(
      '[image.png](https://trello.com/x/image.png)',
    );
    expect(player.checklists[0].items).toEqual([
      { text: 'a', done: true, due_date: null },
      { text: 'b', done: false, due_date: null },
    ]);
    expect(player.comments.map((c) => c.text)).toEqual(['erster', 'zweiter']);
    expect(old.status).toBe('Archived');
  });

  it('refuses what is not a Trello board', () => {
    expect(() => parseTrello({ foo: 1 })).toThrow(ImportFormatError);
  });
});

describe('jira', () => {
  it('reads the CSV export with repeated columns', () => {
    const csv = [
      'Summary,Issue key,Status,Status Category,Labels,Labels,Description,Created,Comment',
      'Login,WEB-1,Ready for QA,In Progress,auth,web,"h2. Steps\n* *one*",12/Dec/26 10:00 AM,"01/Dec/26 9:00 AM;ada;Looks *good*"',
      'Logout,WEB-2,Shipped,Done,,,,,',
    ].join('\n');
    const b = parseJira(csv);
    expect(b.statuses).toEqual([
      { name: 'Ready for QA', done: false },
      { name: 'Shipped', done: true },
    ]);
    expect(b.cards[0].labels).toEqual(['auth', 'web']);
    expect(b.cards[0].description).toContain('## Steps');
    expect(b.cards[0].description).toContain('- **one**');
    expect(b.cards[0].comments[0]).toMatchObject({
      author: 'ada',
      text: 'Looks **good**',
    });
  });

  it('turns wiki markup into Markdown', () => {
    expect(jiraToMarkdown('see [docs|https://x.test] and {{code}}')).toBe(
      'see [docs](https://x.test) and `code`',
    );
  });
});

describe('microsoft to do', () => {
  it('reads lists from Microsoft Graph', () => {
    const b = parseTodo(
      JSON.stringify({
        lists: [
          {
            displayName: 'Einkauf',
            tasks: [
              {
                title: 'Milch',
                status: 'completed',
                importance: 'high',
                checklistItems: [{ displayName: 'Bio', isChecked: true }],
              },
              {
                title: 'Brot',
                status: 'notStarted',
                dueDateTime: { dateTime: '2026-12-24T00:00:00' },
              },
            ],
          },
        ],
      }),
    );
    expect(b.cards.map((c) => [c.title, c.status, c.due_date])).toEqual([
      ['Milch', 'Done', null],
      ['Brot', 'To do', '2026-12-24'],
    ]);
    expect(b.cards[0].labels).toEqual(['Einkauf', 'important']);
    expect(b.cards[0].checklists[0].items[0]).toEqual({
      text: 'Bio',
      done: true,
    });
  });

  it('reads a CSV export', () => {
    const b = parseTodo(
      'Subject;Due Date;Status;List\nSteuer;31.07.2026;Completed;Privat',
    );
    expect(b.cards[0]).toMatchObject({
      title: 'Steuer',
      status: 'Done',
      due_date: '2026-07-31',
      labels: ['Privat'],
    });
  });
});

describe('any spreadsheet', () => {
  it('guesses the columns and reads by them', () => {
    const csv =
      'Task Name,Section/Column,Notes,Tags,Due Date\nPlan,Doing,Some text,"a, b",2026-12-01';
    const { mapping } = csvColumns(csv);
    expect(mapping).toEqual({
      title: 'Task Name',
      status: 'Section/Column',
      description: 'Notes',
      labels: 'Tags',
      due: 'Due Date',
    });
    const b = parseCsvBoard(csv, mapping);
    expect(b.cards[0]).toMatchObject({
      title: 'Plan',
      status: 'Doing',
      labels: ['a', 'b'],
      due_date: '2026-12-01',
    });
    expect(b.statuses).toEqual([{ name: 'Doing', done: false }]);
  });
});
