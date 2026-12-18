// The AI assistant in the demo. There is no model: the answers are written from the demo's own
// data, so every button has something to show.
import type { CardOut, ListRow, StageOut } from '../api/generated/model';
import { plainText } from '../lib/rich';
import { now, ok, type Json, type On } from './http';

type Deps = {
  cards: () => CardOut[];
  lists: () => ListRow[];
  stages: () => StageOut[];
};

/** A little Markdown as an editor document: `**bold**` lines, `- ` and `1. ` lists, paragraphs. */
function markdownDoc(text: string) {
  const runs = (line: string) =>
    line
      .split(/(\*\*[^*]+\*\*)/)
      .filter(Boolean)
      .map((part) =>
        part.startsWith('**') && part.endsWith('**')
          ? { text: part.slice(2, -2), bold: true }
          : { text: part },
      );
  return text
    .split('\n')
    .filter((l) => l.trim())
    .map((line) => {
      const bullet = /^\s*[-*] (.*)$/.exec(line);
      const number = /^\s*\d+[.)] (.*)$/.exec(line);
      return bullet || number
        ? {
            type: 'p',
            listStyleType: bullet ? 'disc' : 'decimal',
            indent: 1,
            children: runs((bullet ?? number)![1]),
          }
        : { type: 'p', children: runs(line) };
    });
}
const written = (text: string) => ({ document: markdownDoc(text), text });

export function aiRoutes(on: On, db: Deps) {
  let settings = {
    enabled: true,
    model_name: 'demo-model' as string | null,
    model_url: 'http://model:8081' as string | null,
    max_output_tokens: 1024,
    source: 'settings',
    environment_url: null,
  };
  const card = (id: string) => db.cards().find((c) => c.id === id);
  const inList = (list: string) =>
    db.cards().filter((c) => c.lists.some((l) => l.list_id === list));
  const stageOf = (c: CardOut) =>
    db.stages().find((s) => s.id === c.lists[0]?.list_stage_id);
  const title = (c: CardOut) => String(c.data.title ?? '');
  const points = (c: CardOut) => Number(c.data.story_points ?? 0);
  const brief = (c: CardOut) => ({
    card_id: c.id,
    key: c.key,
    title: title(c),
    points: points(c) || null,
  });
  const open = (cards: CardOut[]) =>
    cards.filter((c) => !stageOf(c)?.is_completed);
  const related = (to: CardOut | undefined) =>
    db
      .cards()
      .filter((c) => c.id !== to?.id)
      .slice(0, 3)
      .map((c, i) => ({
        card_id: c.id,
        key: c.key,
        title: title(c),
        relation: 'similar',
        score: 0.8 - i * 0.1,
        shared: ['reports'],
      }));
  const summaryOf = (text: string) => ({
    ...written(text),
    keywords: ['demo'],
    source: 'model',
  });
  const replies = {
    suggestions: [
      'Thanks, I am looking into it and get back to you today.',
      'Could you tell me the steps to reproduce this?',
    ],
  };

  on('GET', '/ai/status', () =>
    ok({
      enabled: settings.enabled,
      model_name: settings.model_name,
      languages: [
        { code: 'en', name: 'English' },
        { code: 'de', name: 'Deutsch' },
      ],
    }),
  );
  on('GET', '/admin/ai', () => ok(settings));
  // What the model has used so far: a week of made-up numbers.
  on('GET', '/admin/ai/usage', () => {
    const days = [0, 1, 2, 3, 4, 5, 6].map((i) => {
      const day = new Date(Date.now() - i * 86400000)
        .toISOString()
        .slice(0, 10);
      const requests = 18 - i * 2;
      return {
        day,
        requests,
        prompt_tokens: requests * 420,
        completion_tokens: requests * 260,
        avg_ms: 7200 + i * 450,
      };
    });
    const sum = (k: 'requests' | 'prompt_tokens' | 'completion_tokens') =>
      days.reduce((n, d) => n + d[k], 0);
    return ok({
      requests: sum('requests'),
      prompt_tokens: sum('prompt_tokens'),
      completion_tokens: sum('completion_tokens'),
      total_tokens: sum('prompt_tokens') + sum('completion_tokens'),
      since: days[days.length - 1].day,
      avg_ms: 8400,
      slowest_ms: 31200,
      tokens_per_second: 13.4,
      failures: 3,
      success_rate: 97.6,
      kept: 41,
      discarded: 9,
      kept_rate: 82,
      days,
    });
  });
  on('POST', '/ai/verdict', () => ({ status: 204, data: undefined }));
  on('PUT', '/admin/ai', ({ b }) => {
    settings = { ...settings, ...(b as Partial<typeof settings>) };
    settings.enabled = true;
    return ok(settings);
  });
  on('DELETE', '/admin/ai', () => {
    settings = {
      ...settings,
      enabled: false,
      model_url: null,
      source: 'none',
    };
    return ok(settings);
  });
  on('POST', '/admin/ai/test', () =>
    ok({ ok: true, message: 'The demo has no model, this answer is made up.' }),
  );

  const rewritten = (b: Json) => {
    const text = plainText(b.document ?? b.text).trim() || 'A clearer wording.';
    const first = text.split('\n')[0].replace(/[.!?]+$/, '');
    switch (b.action) {
      case 'user_story':
        return written(
          `As a team member, I want ${first.toLowerCase()}, so that I can get my work done faster.\n\n**Acceptance criteria**\n- ${first} works as described\n- Errors show a clear message\n- The change is covered by a test`,
        );
      case 'acceptance':
        return written(
          `**Acceptance criteria**\n- Given a signed-in person, when they use this, then ${first.toLowerCase()}\n- Given a wrong entry, when they save, then a clear message appears`,
        );
      case 'steps':
        return written(
          `1. Look at the current behaviour\n2. ${first}\n3. Check the result and write a test`,
        );
      case 'simplify':
        return written(`In short: ${first}.`);
      default:
        return written(text);
    }
  };
  on('POST', '/ai/draft', ({ b }) =>
    ok(
      written(
        `${String(b.title ?? 'This issue')}\n\nWhat: describe the change.\nWhy: who needs it.\nDone when: list the checks.`,
      ),
    ),
  );
  // `write`: the editor's /ai command. The demo answers from the text around it.
  const wrote = (b: Json) => {
    const about = plainText(b.document ?? b.text)
      .trim()
      .split('\n')[0]
      .slice(0, 90);
    const topic = about || 'this change';
    const t = topic.toLowerCase();
    const templates: Record<string, string> = {
      continue: `Next, ${t} should be checked with the people who use it, and the open questions written down.`,
      summarize: `${topic}.\n\n**Details**\n- What changes for people\n- Why it is needed\n\n**Open questions**\n- Who has to agree?`,
      user_story: `As a team member, I want ${t}, so that I do not have to work around it.\n\n**Acceptance criteria**\n- It works for a signed-in person\n- A wrong entry shows a clear message\n- The change is covered by a test`,
      acceptance: `**Acceptance criteria**\n- Given a signed-in person, when they use this, then ${t}\n- Given a wrong entry, when they save, then a clear message appears\n- Given a viewer, when they open it, then they cannot change it`,
      subtasks: `- Agree on the expected behaviour\n- Implement ${t}\n- Write the tests\n- Update the documentation`,
      edge_cases: `**Edge cases**\n\n**Input**\n- Empty input\n- Very long input\n\n**State**\n- Two people change it at the same time\n\n**Permissions**\n- A viewer tries it`,
      test_cases: `- **Normal case** Steps: 1) open the page 2) ${t}. Expected: it works.\n- **Empty input** Steps: 1) leave the field empty 2) save. Expected: a clear message.`,
      bug_report: `**Summary**\n${topic}.\n\n**Steps to reproduce**\n1. Open the page\n2. [what you did]\n\n**Expected result**\nIt works.\n\n**Actual result**\n[what happens]\n\n**Environment**\n[browser version]`,
      release_notes: `**New**\n- ${topic}.\n\n**Fixed**\n- Cards no longer jump back after a drag.`,
      status_update: `On track, with one open risk.\n\n**Done**\n- ${topic}\n\n**Risks and blockers**\n- Review is still open\n\n**Next**\n- Finish the tests`,
      meeting_actions: `**Decisions**\n- ${topic}\n\n**Action items**\n- Write it down (owner: Sam, due: Friday)`,
      simple: `In short: ${topic}. Today it takes extra steps; after the change it just works.`,
    };
    const hit = templates[String(b.template ?? '')];
    if (hit) return written(hit);
    return written(
      `${topic}.\n\n**Details**\n- What changes for people\n- Why it is needed\n- How to check that it works`,
    );
  };
  // A rule from a sentence: the demo reads a few words and answers with names, like the model does.
  on('POST', '/ai/automation', ({ b }) => {
    const text = String(b.description ?? '').toLowerCase();
    const known = (b.known ?? {}) as { stages?: string[]; people?: string[] };
    const stage = (known.stages ?? []).find((s) =>
      text.includes(s.toLowerCase()),
    );
    const person = (known.people ?? []).find((p) =>
      text.includes(p.split(' ')[0].toLowerCase()),
    );
    const when = stage
      ? { type: 'stage_changed', to: stage }
      : /comment|kommentar/.test(text)
        ? { type: 'comment_created' }
        : { type: 'card_created' };
    const then: Record<string, unknown>[] = [];
    if (/high|urgent|critical/.test(text))
      then.push({
        type: 'condition',
        field: 'Priority',
        operator: 'equals',
        value: 'High',
      });
    if (person) then.push({ type: 'change_assignee', add: person });
    if (/webhook/.test(text))
      then.push({ type: 'send_webhook', url: '', text: 'test' });
    else
      then.push({
        type: 'create_comment',
        content: /thank|danke/.test(text)
          ? 'Thanks, this is handled.'
          : 'We saw this and will take a look.',
      });
    return ok({
      name: stage ? `When moved to ${stage}` : 'Welcome new issues',
      trigger_type: when.type,
      trigger_config: when.type === 'stage_changed' ? { to: when.to } : {},
      steps: then.map((t) => {
        const { type, ...config } = t;
        return { action_type: type, config };
      }),
    });
  });
  // Ideas for a text: the demo has a few that fit the words of the text.
  on('POST', '/ai/prompts', ({ b }) => {
    const text = String(b.text ?? '').toLowerCase();
    const prompts = /slow|lag|performance|cards/.test(text)
      ? [
          'Add the steps to reproduce it',
          'Say how many cards make it slow',
          'List what we measured so far',
          'Suggest a first fix to try',
        ]
      : [
          'List the open questions',
          'Add a short summary at the top',
          'Add what needs to happen next',
          'Name who is affected',
        ];
    return ok({ prompts });
  });
  // A diagram from words: the demo draws one of three fixed flows, picked by words in the text.
  on('POST', '/ai/diagram', ({ b }) => {
    const text = String(b.description ?? '').toLowerCase();
    if (/release|deploy|ship/.test(text))
      return ok({
        direction: 'LR',
        nodes: [
          { id: 'A', label: 'Merge', shape: 'terminal' },
          { id: 'B', label: 'Build', shape: 'process' },
          { id: 'C', label: 'Tests green?', shape: 'decision' },
          { id: 'D', label: 'Deploy', shape: 'process' },
          { id: 'E', label: 'Fix', shape: 'process' },
        ],
        edges: [
          { from: 'A', to: 'B' },
          { from: 'B', to: 'C' },
          { from: 'C', to: 'D', label: 'yes' },
          { from: 'C', to: 'E', label: 'no' },
          { from: 'E', to: 'B' },
        ],
      });
    return ok({
      direction: 'TD',
      nodes: [
        { id: 'A', label: 'Request received', shape: 'terminal' },
        { id: 'B', label: 'Approved?', shape: 'decision' },
        { id: 'C', label: 'Do the work', shape: 'process' },
        { id: 'D', label: 'Send it back', shape: 'process' },
        { id: 'E', label: 'Done', shape: 'terminal' },
      ],
      edges: [
        { from: 'A', to: 'B' },
        { from: 'B', to: 'C', label: 'yes' },
        { from: 'B', to: 'D', label: 'no' },
        { from: 'C', to: 'E' },
        { from: 'D', to: 'E' },
      ],
    });
  });
  on('POST', '/ai/text', ({ b }) =>
    ok(b.action === 'write' ? wrote(b) : rewritten(b)),
  );
  on('POST', '/ai/tone', () =>
    ok({ ok: true, document: null, suggestion: null }),
  );
  // "Answer in words": the demo picks the issues that share the most words with the question.
  on('POST', '/ai/ask', ({ b }) => {
    const words = String(b.question ?? '')
      .toLowerCase()
      .split(/\W+/)
      .filter((w) => w.length > 3);
    const hits = db
      .cards()
      .map((c) => {
        const text =
          `${title(c)} ${plainText(c.data.description)}`.toLowerCase();
        return { c, score: words.filter((w) => text.includes(w)).length };
      })
      .filter((x) => x.score > 0)
      .sort((a, z) => z.score - a.score)
      .slice(0, 3)
      .map((x) => x.c);
    const text = hits.length
      ? `The closest match is ${title(hits[0])} [${hits[0].key}]. ${plainText(hits[0].data.description).slice(0, 160)}${
          hits.length > 1
            ? ` Related: ${hits
                .slice(1)
                .map((c) => `${title(c)} [${c.key}]`)
                .join(', ')}.`
            : ''
        }`
      : 'I did not find any issue in this workspace that matches the question.';
    return ok({
      ...written(text),
      sources: hits
        .map(brief)
        .map((x) => ({ card_id: x.card_id, key: x.key, title: x.title })),
    });
  });
  on('POST', '/ai/similar', () => ok(related(undefined)));
  const fields = () => [
    {
      slug: 'priority',
      name: 'Priority',
      value: 'High',
      confidence: 0.7,
      based_on: 4,
    },
  ];
  on('POST', '/ai/suggest-fields', () => ok(fields()));
  on('POST', '/cards/{id}/ai/suggest', () => ok(fields()));
  on('POST', '/cards/{id}/ai/related', ({ p }) => ok(related(card(p[0]))));
  on('POST', '/cards/{id}/ai/replies', () => ok(replies));
  on('POST', '/cards/{id}/ai/rewrite', ({ p }) =>
    ok(rewritten({ document: card(p[0])?.data.description })),
  );
  on('POST', '/cards/{id}/ai/subtasks', () =>
    ok({
      suggestions: [
        'Agree on the expected behaviour',
        'Write the failing test',
        'Update the documentation',
      ],
    }),
  );
  on('POST', '/cards/{id}/ai/summarize', ({ p }) => {
    const c = card(p[0]);
    return ok(
      summaryOf(
        c ? `${c.key}: ${title(c)}. ${plainText(c.data.description)}` : '',
      ),
    );
  });
  on('POST', '/lists/{id}/ai/board', ({ p }) => {
    const cards = inList(p[0]);
    const stages = db.stages().filter((s) => s.list_id === p[0]);
    return ok({
      total: cards.length,
      done: cards.length - open(cards).length,
      done_week: 1,
      updated_week: cards.length,
      stale: [],
      by_stage: stages.map((s) => ({
        name: s.name,
        completed: s.is_completed,
        count: cards.filter((c) => c.lists[0]?.list_stage_id === s.id).length,
      })),
    });
  });
  on('POST', '/lists/{id}/ai/estimate', ({ p }) =>
    ok(
      open(inList(p[0]))
        .filter((c) => !points(c))
        .slice(0, 5)
        .map((c) => ({
          card_id: c.id,
          key: c.key,
          title: title(c),
          points: 3,
          confidence: 0.6,
          based_on: 5,
        })),
    ),
  );
  on('POST', '/lists/{id}/ai/groups', ({ p }) =>
    ok([
      { keywords: ['demo'], cards: open(inList(p[0])).slice(0, 4).map(brief) },
    ]),
  );
  on('POST', '/lists/{id}/ai/plan', ({ p }) => {
    const picks = open(inList(p[0]))
      .slice(0, 4)
      .map((c) => ({
        card_id: c.id,
        key: c.key,
        title: title(c),
        points: points(c) || 3,
        estimated: !points(c),
        priority: String(c.data.priority ?? '') || null,
      }));
    const total = picks.reduce((sum, x) => sum + x.points, 0);
    return ok({
      picks,
      total,
      capacity: 20,
      velocity: 20,
      sprints_used: 2,
    });
  });
  on('POST', '/sprints/{id}/ai/summary', ({ p }) => {
    const cards = db
      .cards()
      .filter((c) => c.lists.some((l) => l.sprint_id === p[0]));
    const finished = cards.filter((c) => stageOf(c)?.is_completed);
    const rest = open(cards);
    const sum = (list: CardOut[]) => list.reduce((n, c) => n + points(c), 0);
    return ok({
      completed: finished.map(brief),
      open: rest.map(brief),
      points_done: sum(finished),
      points_open: sum(rest),
      slowest: [],
      themes: ['demo'],
    });
  });
  on('GET', '/workspaces/{id}/ai/catch-up', () => {
    const cards = db.cards().slice(0, 3);
    return ok({
      since: now(),
      assigned_open: open(db.cards()).length,
      commented: cards.map((c) => ({ ...brief(c), count: 2 })),
      finished: cards.slice(0, 1).map(brief),
      mentioned: cards.slice(1, 2).map(brief),
    });
  });
}
