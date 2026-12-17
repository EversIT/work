import type { Doc } from './rich';

/**
 * The templates every wiki offers for a new page, in the stored (Plate) format. Spaces add their
 * own (`/wiki/spaces/{id}/templates`). The text is written in the reader's language.
 */
export type BuiltInTemplate = {
  id: string;
  icon:
    'notes' | 'decision' | 'howto' | 'retro' | 'requirements' | 'architecture';
  name: string;
  description: string;
  body: Doc;
};

type Node = Record<string, unknown>;
const p = (text = ''): Node => ({ type: 'p', children: [{ text }] });
const h = (level: number, text: string): Node => ({
  type: `h${level}`,
  children: [{ text }],
});
const bullets = (...items: string[]): Node[] =>
  items.map((t) => ({ ...p(t), indent: 1, listStyleType: 'disc' }));
const numbered = (...items: string[]): Node[] =>
  items.map((t, i) => ({
    ...p(t),
    indent: 1,
    listStyleType: 'decimal',
    ...(i > 0 && { listStart: i + 1 }),
  }));
const todos = (...items: string[]): Node[] =>
  items.map((t) => ({
    ...p(t),
    indent: 1,
    listStyleType: 'todo',
    checked: false,
  }));
const callout = (variant: string, text: string): Node => ({
  type: 'callout',
  variant,
  children: [p(text)],
});
const table = (head: string[], ...rows: string[][]): Node => {
  const cell = (t: string, th = false): Node => ({
    type: th ? 'th' : 'td',
    children: [p(t)],
  });
  return {
    type: 'table',
    children: [
      { type: 'tr', children: head.map((c) => cell(c, true)) },
      ...rows.map((r) => ({ type: 'tr', children: r.map((c) => cell(c)) })),
    ],
  };
};
const status = (label: string, color: string): Node => ({
  type: 'status',
  label,
  color,
  children: [{ text: '' }],
});
const toc = (): Node => ({ type: 'toc', children: [{ text: '' }] });
/** Blocks side by side; the widths are shares of the row, in percent. */
const columns = (...cols: [number, Node[]][]): Node => ({
  type: 'column_group',
  children: cols.map(([width, kids]) => ({
    type: 'column',
    width: `${width}%`,
    children: kids,
  })),
});
/** A two-column table of properties (name, value): the page's properties for a report. */
const properties = (...rows: [string, Node | string][]): Node => ({
  type: 'table',
  children: rows.map(([k, v]) => ({
    type: 'tr',
    children: [
      { type: 'th', children: [p(k)] },
      {
        type: 'td',
        children: [
          typeof v === 'string'
            ? p(v)
            : { type: 'p', children: [{ text: '' }, v, { text: '' }] },
        ],
      },
    ],
  })),
});
const doc = (...parts: (Node | Node[])[]): Doc =>
  parts.flat() as unknown as Doc;

const TEXT = {
  de: {
    architecture: {
      name: 'Architekturdokumentation',
      description:
        'Eigenschaften, Ziele, Randbedingungen, Lösungsstrategie und Ablauf (nach arc42)',
      body: doc(
        columns(
          [40, [toc()]],
          [
            60,
            [
              properties(
                ['Status', status('Plan', 'neutral')],
                ['Owner', '@Name (SDM / Squadlead)'],
                ['Datum der letzten Prüfung', ''],
                ['Beschreibung', ''],
                ['Mandatsfähig / wiederverwendbar', ''],
                ['Repository', 'https://'],
                ['Kundenintegration / -deployments', ''],
              ),
            ],
          ],
        ),
        h(1, 'Einführung und Ziele'),
        h(2, 'Aufgabenstellung'),
        p(),
        h(2, 'Qualitätsziele'),
        p(),
        h(2, 'Stakeholder'),
        p(),
        h(1, 'Randbedingungen'),
        h(2, 'Technische Randbedingungen'),
        p(),
        h(2, 'Organisatorische Randbedingungen'),
        p(),
        h(2, 'Konventionen'),
        p(),
        h(1, 'Lösungsstrategie'),
        p(),
        h(1, 'Beschreibung der Infrastruktur'),
        callout(
          'tip',
          'Ein draw.io-Diagramm einfügen (/Diagramm) oder mit Text beschreiben.',
        ),
        h(1, 'Ablauf der Automation'),
        p('Beschreiben Sie hier den Ablauf Schritt für Schritt.'),
      ),
    },
    notes: {
      name: 'Besprechungsnotizen',
      description: 'Teilnehmende, Agenda, Notizen und Aufgaben',
      body: doc(
        callout('info', 'Datum, Uhrzeit und Ort der Besprechung'),
        h(2, 'Teilnehmende'),
        bullets('@Name'),
        h(2, 'Agenda'),
        numbered('Thema', 'Thema'),
        h(2, 'Notizen'),
        p(),
        h(2, 'Aufgaben'),
        todos('Aufgabe – wer, bis wann'),
      ),
    },
    decision: {
      name: 'Entscheidung',
      description: 'Ausgangslage, Optionen und das Ergebnis festhalten',
      body: doc(
        table(
          ['Status', 'Verantwortlich', 'Entschieden am'],
          ['Offen', '@Name', 'TT.MM.JJJJ'],
        ),
        h(2, 'Ausgangslage'),
        p('Worum geht es, und warum muss jetzt entschieden werden?'),
        h(2, 'Optionen'),
        table(
          ['Option', 'Vorteile', 'Nachteile'],
          ['A', '', ''],
          ['B', '', ''],
        ),
        h(2, 'Entscheidung'),
        callout('success', 'Was wurde entschieden, und warum?'),
        h(2, 'Folgen'),
        bullets('Was ändert sich dadurch?'),
      ),
    },
    howto: {
      name: 'Anleitung',
      description: 'Schritt für Schritt erklären, wie etwas geht',
      body: doc(
        p('Kurz: wofür diese Anleitung ist und für wen.'),
        h(2, 'Voraussetzungen'),
        bullets('Was man vorher braucht'),
        h(2, 'Schritte'),
        numbered('Erster Schritt', 'Zweiter Schritt', 'Dritter Schritt'),
        callout('tip', 'Ein Tipp, der Zeit spart.'),
        h(2, 'Wenn etwas nicht klappt'),
        bullets('Häufiges Problem – Lösung'),
      ),
    },
    retro: {
      name: 'Retrospektive',
      description: 'Was lief gut, was nicht, was ändern wir?',
      body: doc(
        callout('info', 'Sprint oder Zeitraum, Teilnehmende'),
        h(2, 'Was lief gut'),
        bullets(''),
        h(2, 'Was lief nicht gut'),
        bullets(''),
        h(2, 'Was wir ausprobieren'),
        todos('Maßnahme – wer'),
      ),
    },
    requirements: {
      name: 'Anforderungen',
      description: 'Ziel, Nutzerstorys und offene Fragen eines Vorhabens',
      body: doc(
        table(
          ['Verantwortlich', 'Status', 'Ziel-Release'],
          ['@Name', 'Entwurf', ''],
        ),
        h(2, 'Ziel'),
        p(
          'Welches Problem lösen wir, für wen, und woran merken wir den Erfolg?',
        ),
        h(2, 'Anforderungen'),
        table(
          ['#', 'Nutzerstory', 'Wichtigkeit', 'Notizen'],
          ['1', 'Als … möchte ich …, damit …', 'Muss', ''],
        ),
        h(2, 'Nicht Teil davon'),
        bullets(''),
        h(2, 'Offene Fragen'),
        todos('Frage'),
      ),
    },
  },
  en: {
    architecture: {
      name: 'Architecture documentation',
      description:
        'Properties, goals, constraints, solution strategy and flow (after arc42)',
      body: doc(
        columns(
          [40, [toc()]],
          [
            60,
            [
              properties(
                ['Status', status('Plan', 'neutral')],
                ['Owner', '@Name (team lead)'],
                ['Last reviewed', ''],
                ['Description', ''],
                ['Reusable across clients', ''],
                ['Repository', 'https://'],
                ['Customer integrations / deployments', ''],
              ),
            ],
          ],
        ),
        h(1, 'Introduction and goals'),
        h(2, 'Task'),
        p(),
        h(2, 'Quality goals'),
        p(),
        h(2, 'Stakeholders'),
        p(),
        h(1, 'Constraints'),
        h(2, 'Technical constraints'),
        p(),
        h(2, 'Organisational constraints'),
        p(),
        h(2, 'Conventions'),
        p(),
        h(1, 'Solution strategy'),
        p(),
        h(1, 'Infrastructure'),
        callout(
          'tip',
          'Insert a draw.io diagram (/Diagram) or describe it in text.',
        ),
        h(1, 'Flow of the automation'),
        p('Describe the flow here, step by step.'),
      ),
    },
    notes: {
      name: 'Meeting notes',
      description: 'Attendees, agenda, notes and action items',
      body: doc(
        callout('info', 'Date, time and place of the meeting'),
        h(2, 'Attendees'),
        bullets('@Name'),
        h(2, 'Agenda'),
        numbered('Topic', 'Topic'),
        h(2, 'Notes'),
        p(),
        h(2, 'Action items'),
        todos('Task – who, by when'),
      ),
    },
    decision: {
      name: 'Decision',
      description: 'Record the context, the options and the outcome',
      body: doc(
        table(
          ['Status', 'Owner', 'Decided on'],
          ['Open', '@Name', 'YYYY-MM-DD'],
        ),
        h(2, 'Context'),
        p('What is this about, and why decide now?'),
        h(2, 'Options'),
        table(['Option', 'Pros', 'Cons'], ['A', '', ''], ['B', '', '']),
        h(2, 'Decision'),
        callout('success', 'What was decided, and why?'),
        h(2, 'Consequences'),
        bullets('What changes because of it?'),
      ),
    },
    howto: {
      name: 'How-to',
      description: 'Explain step by step how something is done',
      body: doc(
        p('In short: what this guide is for and who it is for.'),
        h(2, 'Before you start'),
        bullets('What you need first'),
        h(2, 'Steps'),
        numbered('First step', 'Second step', 'Third step'),
        callout('tip', 'A tip that saves time.'),
        h(2, 'If something goes wrong'),
        bullets('Common problem – solution'),
      ),
    },
    retro: {
      name: 'Retrospective',
      description: 'What went well, what did not, what do we change?',
      body: doc(
        callout('info', 'Sprint or period, attendees'),
        h(2, 'What went well'),
        bullets(''),
        h(2, 'What did not go well'),
        bullets(''),
        h(2, 'What we will try'),
        todos('Action – who'),
      ),
    },
    requirements: {
      name: 'Requirements',
      description: 'Goal, user stories and open questions of a piece of work',
      body: doc(
        table(['Owner', 'Status', 'Target release'], ['@Name', 'Draft', '']),
        h(2, 'Goal'),
        p('Which problem do we solve, for whom, and how do we know it worked?'),
        h(2, 'Requirements'),
        table(
          ['#', 'User story', 'Importance', 'Notes'],
          ['1', 'As a … I want … so that …', 'Must have', ''],
        ),
        h(2, 'Not in scope'),
        bullets(''),
        h(2, 'Open questions'),
        todos('Question'),
      ),
    },
  },
} as const;

const ORDER = [
  'notes',
  'decision',
  'howto',
  'retro',
  'requirements',
  'architecture',
] as const;

export function builtInTemplates(locale: string): BuiltInTemplate[] {
  const text = locale.startsWith('de') ? TEXT.de : TEXT.en;
  return ORDER.map((id) => ({ id, icon: id, ...text[id] }));
}
