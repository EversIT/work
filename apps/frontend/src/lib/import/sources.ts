import { parseCsv, records } from './csv';
import {
  DONE_NAME,
  type ImportedBoard,
  type ImportedCard,
  statusesOf,
  toDay,
  toTime,
} from './types';

export type SourceId = 'trello' | 'jira' | 'todo' | 'csv';

/** What a file holds is not what the chosen tool exports. */
export class ImportFormatError extends Error {}

// ---- Trello -----------------------------------------------------------------------------------

type TrelloBoard = {
  name?: string;
  lists?: { id: string; name: string; closed?: boolean; pos?: number }[];
  cards?: {
    id: string;
    name: string;
    desc?: string;
    idList: string;
    closed?: boolean;
    due?: string | null;
    dueComplete?: boolean;
    pos?: number;
    labels?: { name?: string; color?: string }[];
    idChecklists?: string[];
    attachments?: { name?: string; url?: string }[];
  }[];
  checklists?: {
    id: string;
    idCard: string;
    name: string;
    pos?: number;
    checkItems?: {
      name: string;
      state: string;
      pos?: number;
      due?: string | null;
    }[];
  }[];
  actions?: {
    type: string;
    date?: string;
    data?: { text?: string; card?: { id?: string } };
    memberCreator?: { fullName?: string };
  }[];
};

/** When a Trello card was made: the first 8 hex digits of its id are seconds since 1970. */
const trelloCreated = (id: string) => {
  const s = parseInt(id.slice(0, 8), 16);
  return Number.isFinite(s) && s > 0 ? new Date(s * 1000).toISOString() : null;
};
const byPos = <T extends { pos?: number }>(a: T, b: T) =>
  (a.pos ?? 0) - (b.pos ?? 0);

/** A board exported from Trello (Menu → Print, export and share → Export as JSON). */
export function parseTrello(json: unknown): ImportedBoard {
  const b = json as TrelloBoard;
  if (!b || !Array.isArray(b.cards) || !Array.isArray(b.lists))
    throw new ImportFormatError('trello');
  const lists = b.lists.filter((l) => !l.closed).sort(byPos);
  const listName = new Map(b.lists.map((l) => [l.id, l.name]));
  const statuses = statusesOf(lists.map((l) => l.name));
  // Archived cards are done: in a done list if there is one, else in "Archived".
  let doneStatus = statuses.find((s) => s.done)?.name;
  if (!doneStatus && b.cards.some((c) => c.closed)) {
    doneStatus = 'Archived';
    statuses.push({ name: doneStatus, done: true });
  }
  const comments = new Map<string, ImportedCard['comments']>();
  for (const a of b.actions ?? []) {
    const id = a.data?.card?.id;
    if (a.type !== 'commentCard' || !id || !a.data?.text) continue;
    comments.set(id, [
      ...(comments.get(id) ?? []),
      {
        author: a.memberCreator?.fullName,
        text: a.data.text,
        created_at: a.date ?? null,
      },
    ]);
  }
  const cards = [...b.cards].sort(byPos).map((c): ImportedCard => {
    const atts = (c.attachments ?? []).filter((x) => x.url);
    const description = [
      c.desc ?? '',
      atts.length
        ? `### Trello attachments\n\n${atts.map((x) => `- [${x.name || x.url}](${x.url})`).join('\n')}`
        : '',
    ]
      .filter(Boolean)
      .join('\n\n');
    return {
      title: c.name,
      description,
      status: c.closed ? doneStatus : listName.get(c.idList),
      labels: (c.labels ?? [])
        .map((l) => l.name || l.color || '')
        .filter(Boolean),
      due_date: toDay(c.due),
      created_at: trelloCreated(c.id),
      checklists: (b.checklists ?? [])
        .filter((l) => l.idCard === c.id)
        .sort(byPos)
        .map((l) => ({
          title: l.name,
          items: [...(l.checkItems ?? [])].sort(byPos).map((i) => ({
            text: i.name,
            done: i.state === 'complete',
            due_date: toDay(i.due),
          })),
        })),
      // Oldest first, as they were written.
      comments: [...(comments.get(c.id) ?? [])].reverse(),
    };
  });
  return { name: b.name, statuses, cards };
}

// ---- Jira -------------------------------------------------------------------------------------

/** Jira's wiki markup (descriptions in CSV exports) as Markdown, for what is common. */
export function jiraToMarkdown(text: string): string {
  return text
    .replace(
      /\{code(?::[^}]*)?\}([\s\S]*?)\{code\}/g,
      (_, c) => `\n\`\`\`\n${c.trim()}\n\`\`\`\n`,
    )
    .replace(
      /\{noformat\}([\s\S]*?)\{noformat\}/g,
      (_, c) => `\n\`\`\`\n${c.trim()}\n\`\`\`\n`,
    )
    .replace(/^h([1-6])\.\s+/gm, (_, n) => `${'#'.repeat(Number(n))} `)
    .replace(/^\s*\*{1}\s+/gm, '- ')
    .replace(/^\s*\*{2}\s+/gm, '  - ')
    .replace(/^\s*#\s+/gm, '1. ')
    .replace(/\[([^|\]]+)\|([^\]]+)\]/g, '[$1]($2)')
    .replace(/(^|[\s(])\*(\S[^*\n]*?)\*(?=[\s).,!?:;]|$)/g, '$1**$2**')
    .replace(/(^|[\s(])_(\S[^_\n]*?)_(?=[\s).,!?:;]|$)/g, '$1*$2*')
    .replace(/\{\{([^}]+)\}\}/g, '`$1`')
    .replace(/^bq\.\s+/gm, '> ');
}

/** Issues exported from Jira (Filters → Export → CSV, all fields). */
export function parseJira(text: string): ImportedBoard {
  const r = records(parseCsv(text));
  if (!r.headers.some((h) => h.toLowerCase() === 'summary'))
    throw new ImportFormatError('jira');
  const category = new Map<string, boolean>();
  for (const row of r.rows) {
    const cat = r.get(row, 'Status Category');
    if (cat)
      category.set(
        r.get(row, 'Status').toLowerCase(),
        /done|erledigt|fertig/i.test(cat),
      );
  }
  const statuses = statusesOf(
    r.rows.map((row) => r.get(row, 'Status')),
    (n) => category.get(n.toLowerCase()) ?? DONE_NAME.test(n),
  );
  const cards = r.rows
    .filter((row) => r.get(row, 'Summary'))
    .map((row): ImportedCard => {
      const key = r.get(row, 'Issue key');
      const description = jiraToMarkdown(r.get(row, 'Description'));
      return {
        title: r.get(row, 'Summary'),
        description: key
          ? `${description}\n\n*Jira: ${key}*`.trim()
          : description,
        status: r.get(row, 'Status') || undefined,
        labels: r.all(row, 'Labels'),
        due_date: toDay(r.get(row, 'Due date') || r.get(row, 'Due Date')),
        created_at: toTime(r.get(row, 'Created')),
        checklists: [],
        // "date;author;text", one column per comment.
        comments: r.all(row, 'Comment').map((c) => {
          const [when, author, ...rest] = c.split(';');
          return rest.length
            ? {
                created_at: toTime(when),
                author,
                text: jiraToMarkdown(rest.join(';')),
              }
            : { text: jiraToMarkdown(c) };
        }),
      };
    });
  return { statuses, cards };
}

// ---- Microsoft To Do --------------------------------------------------------------------------

type GraphTask = {
  title?: string;
  status?: string;
  body?: { content?: string; contentType?: string };
  dueDateTime?: { dateTime?: string } | null;
  createdDateTime?: string;
  importance?: string;
  categories?: string[];
  checklistItems?: { displayName?: string; isChecked?: boolean }[];
};
type GraphList = { displayName?: string; tasks?: GraphTask[] };

const OPEN = 'To do';
const DONE = 'Done';

function todoCard(t: GraphTask, list?: string): ImportedCard {
  const done = t.status === 'completed';
  const body =
    t.body?.contentType === 'html'
      ? (t.body.content ?? '').replace(/<[^>]+>/g, '').trim()
      : (t.body?.content ?? '').trim();
  return {
    title: t.title ?? '',
    description: body,
    status: done ? DONE : OPEN,
    labels: [
      ...(list ? [list] : []),
      ...(t.categories ?? []),
      ...(t.importance === 'high' ? ['important'] : []),
    ],
    due_date: toDay(t.dueDateTime?.dateTime),
    created_at: toTime(t.createdDateTime),
    checklists: t.checklistItems?.length
      ? [
          {
            title: 'Steps',
            items: t.checklistItems.map((i) => ({
              text: i.displayName ?? '',
              done: !!i.isChecked,
            })),
          },
        ]
      : [],
    comments: [],
  };
}

/**
 * Tasks from Microsoft To Do. It has no export button of its own: the lists come as JSON from
 * Microsoft Graph (or tools built on it), or as CSV (exported through Outlook or Power Automate).
 * Each list becomes a label; the steps of a task its checklist.
 */
export function parseTodo(text: string): ImportedBoard {
  const statuses = [
    { name: OPEN, done: false },
    { name: DONE, done: true },
  ];
  const trimmed = text.trim();
  if (trimmed.startsWith('{') || trimmed.startsWith('[')) {
    const json = JSON.parse(trimmed) as unknown;
    const obj = json as { value?: unknown; lists?: unknown };
    const arr = (
      Array.isArray(json) ? json : (obj.lists ?? obj.value)
    ) as unknown[];
    if (!Array.isArray(arr)) throw new ImportFormatError('todo');
    const cards = arr.flatMap((x) => {
      const l = x as GraphList & GraphTask;
      return Array.isArray(l.tasks)
        ? l.tasks.map((t) => todoCard(t, l.displayName))
        : l.title
          ? [todoCard(l)]
          : [];
    });
    return {
      name: 'Microsoft To Do',
      statuses,
      cards: cards.filter((c) => c.title),
    };
  }
  const r = records(parseCsv(text));
  const col = (...names: string[]) =>
    names.find((n) =>
      r.headers.some((h) => h.toLowerCase() === n.toLowerCase()),
    ) ?? '';
  const title = col('Title', 'Subject', 'Betreff', 'Titel', 'Task', 'Aufgabe');
  if (!title) throw new ImportFormatError('todo');
  const due = col('Due Date', 'DueDate', 'Fälligkeitsdatum', 'Fällig');
  const status = col('Status', 'Completed', 'Erledigt', 'Complete');
  const list = col('List', 'Liste', 'Folder', 'Categories', 'Kategorien');
  const notes = col('Notes', 'Body', 'Notizen', 'Description', 'Beschreibung');
  const cards = r.rows
    .filter((row) => r.get(row, title))
    .map((row): ImportedCard => {
      const s = r.get(row, status).toLowerCase();
      const done =
        /^(completed|complete|done|true|yes|ja|erledigt|abgeschlossen|1)$/.test(
          s,
        );
      return {
        title: r.get(row, title),
        description: r.get(row, notes),
        status: done ? DONE : OPEN,
        labels: list && r.get(row, list) ? [r.get(row, list)] : [],
        due_date: toDay(r.get(row, due)),
        checklists: [],
        comments: [],
      };
    });
  return { name: 'Microsoft To Do', statuses, cards };
}

// ---- any spreadsheet --------------------------------------------------------------------------

export type CsvMapping = {
  title: string;
  status?: string;
  description?: string;
  labels?: string;
  due?: string;
};

const GUESS: Record<keyof CsvMapping, RegExp> = {
  title:
    /^(name|title|titel|task( name)?|aufgabe|summary|zusammenfassung|item|subject)$/i,
  status:
    /^(status|section\/column|section|column|spalte|stage|phase|state|liste?|bucket)$/i,
  description: /^(description|beschreibung|notes|notizen|details|body)$/i,
  labels: /^(tags?|labels?|kategorie(n)?|categor(y|ies))$/i,
  due: /^(due( date)?|fällig(keitsdatum)?|deadline|end date|enddatum)$/i,
};

/** The header row of a CSV file and a guess which column holds what. */
export function csvColumns(text: string): {
  headers: string[];
  mapping: CsvMapping;
} {
  const headers = records(parseCsv(text)).headers;
  const pick = (k: keyof CsvMapping) => headers.find((h) => GUESS[k].test(h));
  return {
    headers,
    mapping: {
      title: pick('title') ?? headers[0] ?? '',
      status: pick('status'),
      description: pick('description'),
      labels: pick('labels'),
      due: pick('due'),
    },
  };
}

/** Rows of a spreadsheet (Asana, Monday, ClickUp, Excel …), read by the chosen columns. */
export function parseCsvBoard(text: string, m: CsvMapping): ImportedBoard {
  const r = records(parseCsv(text));
  if (!m.title || !r.headers.includes(m.title))
    throw new ImportFormatError('csv');
  const cards = r.rows
    .filter((row) => r.get(row, m.title))
    .map((row): ImportedCard => ({
      title: r.get(row, m.title),
      description: m.description ? r.get(row, m.description) : undefined,
      status: m.status ? r.get(row, m.status) || undefined : undefined,
      labels: m.labels
        ? r
            .get(row, m.labels)
            .split(/[,;|]/)
            .map((x) => x.trim())
            .filter(Boolean)
        : [],
      due_date: m.due ? toDay(r.get(row, m.due)) : null,
      checklists: [],
      comments: [],
    }));
  return { statuses: statusesOf(cards.map((c) => c.status)), cards };
}
