import type { Doc } from './rich';

/**
 * The templates every wiki offers for a new page, in the stored (Plate) format. Spaces add their
 * own (`/wiki/spaces/{id}/templates`). The text is written in the reader's language.
 */
export type BuiltInTemplate = {
  id: string;
  icon: 'notes' | 'decision' | 'howto' | 'retro' | 'requirements';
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
const doc = (...parts: (Node | Node[])[]): Doc =>
  parts.flat() as unknown as Doc;

const TEXT = {
  de: {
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

const ORDER = ['notes', 'decision', 'howto', 'retro', 'requirements'] as const;

export function builtInTemplates(locale: string): BuiltInTemplate[] {
  const text = locale.startsWith('de') ? TEXT.de : TEXT.en;
  return ORDER.map((id) => ({ id, icon: id, ...text[id] }));
}
