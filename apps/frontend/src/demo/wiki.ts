// The wiki of the demo: two spaces with pages that show what a page can hold, and an in-memory
// stand-in for the wiki API (tree, versions, restrictions, trash, search). Nothing is stored.
import type {
  HomeActivity,
  AttachmentOut,
  PageBrief,
  PageOut,
  SearchHit,
  TrashItem,
  VersionBrief,
  WikiSpaceOut,
} from '../api/generated/model';
import { plainText } from '../lib/rich';
import { demoAttachment, seedDemoFile } from './files';
import { ME, WORKSPACE, iso, people, uid } from './seed';

// Small builders for page content, in the stored (Plate) format.
type Node = Record<string, unknown>;
const text = (t: string, marks?: { type: string }[]): Node => ({
  text: t,
  ...Object.fromEntries((marks ?? []).map((m) => [m.type, true])),
});
const p = (...content: (string | Node)[]): Node => ({
  type: 'p',
  children: content.length
    ? content.map((c) => (typeof c === 'string' ? text(c) : c))
    : [text('')],
});
const h = (level: number, t: string): Node => ({
  type: `h${level}`,
  children: [text(t)],
});
const panel = (kind: string, ...content: Node[]): Node => ({
  type: 'callout',
  variant: kind,
  children: content,
});
const tasks = (...items: [boolean, string][]): Node[] =>
  items.map(([checked, t]) => ({
    ...p(t),
    indent: 1,
    listStyleType: 'todo',
    checked,
  }));
const cell = (t: string, header = false): Node => ({
  type: header ? 'th' : 'td',
  children: [p(t)],
});
const table = (head: string[], ...rows: string[][]): Node => ({
  type: 'table',
  children: [
    { type: 'tr', children: head.map((c) => cell(c, true)) },
    ...rows.map((r) => ({ type: 'tr', children: r.map((c) => cell(c)) })),
  ],
});
const bullets = (...items: string[]): Node[] =>
  items.map((t) => ({ ...p(t), indent: 1, listStyleType: 'disc' }));
const doc = (...content: (Node | Node[])[]) => content.flat();

type Page = {
  id: string;
  space_id: string;
  parent_id: string | null;
  position: number;
  title: string;
  body: unknown;
  kind: 'page' | 'blog' | 'folder';
  versions: {
    title: string;
    body: unknown;
    author: string;
    at: string;
    message: string;
  }[];
  created_by: string;
  updated_by: string;
  created_at: string;
  updated_at: string;
  deleted_at: string | null;
  view: string[];
  edit: string[];
  /** Saved by the editor, not published yet. */
  draft?: { body: unknown; at: string } | null;
};

const ENG = uid(9001);
const HB = uid(9002);

const spaceGrants: Record<string, Record<string, string>> = {};

const spaces: WikiSpaceOut[] = [
  {
    id: ENG,
    workspace_id: WORKSPACE,
    key: 'ENG',
    name: 'Engineering',
    description: 'How we build, ship and run the product.',
    access_type: 'public',
    homepage_id: uid(9100),
    created_at: iso(-60),
    updated_at: iso(-2),
    can_admin: true,
  },
  {
    id: HB,
    workspace_id: WORKSPACE,
    key: 'HB',
    name: 'Team handbook',
    description: 'Onboarding, rituals and the way we work together.',
    access_type: 'public',
    homepage_id: uid(9200),
    created_at: iso(-50),
    updated_at: iso(-5),
    can_admin: true,
  },
];

const page = (
  n: number,
  space: string,
  parent: number | null,
  position: number,
  title: string,
  body: unknown,
  who: number,
  daysAgo: number,
): Page => {
  const author = people[who].id;
  return {
    id: uid(n),
    space_id: space,
    parent_id: parent === null ? null : uid(parent),
    position,
    title,
    body,
    kind: 'page',
    versions: [
      { title, body, author, at: iso(-daysAgo - 3), message: '' },
      { title, body, author, at: iso(-daysAgo), message: '' },
    ],
    created_by: author,
    updated_by: author,
    created_at: iso(-daysAgo - 3),
    updated_at: iso(-daysAgo),
    deleted_at: null,
    view: [],
    edit: [],
  };
};

const pages: Page[] = [
  page(
    9100,
    ENG,
    null,
    0,
    'Engineering',
    doc(
      p(
        'Welcome to the engineering space. Start with the ',
        text('architecture', [{ type: 'bold' }]),
        ' overview, then read how we release.',
      ),
      panel(
        'info',
        p(
          'Everyone in the company can read this space. Ask in #engineering if something is missing.',
        ),
      ),
      h(2, 'Teams'),
      table(
        ['Team', 'Owns', 'Lead'],
        ['Platform', 'API, database, hosting', 'Priya Nair'],
        ['Product', 'Web app and mobile', 'Alex Rivera'],
        ['Quality', 'Test automation, releases', 'Jonas Weber'],
      ),
    ),
    2,
    2,
  ),
  page(
    9101,
    ENG,
    null,
    1,
    'Architecture',
    doc(
      p(
        'The product is a Rust backend and a Next.js frontend, shipped as two images plus PostgreSQL.',
      ),
      h(2, 'Backend'),
      bullets(
        'Axum for HTTP, SQLx for the database',
        'Live editing with Yjs over HTTPS and server-sent events',
        'Events and automations in a worker',
      ),
      h(2, 'Frontend'),
      bullets(
        'Next.js with server rendering',
        'HeroUI components',
        'TipTap editor',
      ),
      panel(
        'warning',
        p(
          'Never store secrets in the repository. Use the deployment environment.',
        ),
      ),
    ),
    2,
    6,
  ),
  page(
    9102,
    ENG,
    null,
    2,
    'Release process',
    doc(
      p(
        'We release every second Tuesday. The checklist below is copied into each release ticket.',
      ),
      tasks(
        [true, 'Freeze main on Monday evening'],
        [true, 'Run the end-to-end suite'],
        [false, 'Write the release notes'],
        [false, 'Tag and publish the images'],
      ),
      panel(
        'tip',
        p(
          'A release can be rolled back by deploying the previous tag; the database migrations are additive.',
        ),
      ),
    ),
    3,
    1,
  ),
  page(
    9103,
    ENG,
    9101,
    0,
    'Decision log',
    doc(
      table(
        ['Date', 'Decision', 'Why'],
        [
          'March',
          'PostgreSQL full-text search for the wiki',
          'No extra service to run',
        ],
        ['May', 'Live editing over HTTPS', 'Works through every proxy'],
      ),
    ),
    1,
    9,
  ),
  page(
    9200,
    HB,
    null,
    0,
    'Team handbook',
    doc(
      p(
        'How we work together. New here? Read ',
        text('Onboarding', [{ type: 'bold' }]),
        ' first.',
      ),
      h(2, 'Rituals'),
      bullets(
        'Planning: Monday, 10:00',
        'Demo: every second Friday',
        'Retro: after each sprint',
      ),
    ),
    4,
    5,
  ),
  page(
    9201,
    HB,
    null,
    1,
    'Onboarding',
    doc(
      p('Your first week, step by step.'),
      tasks(
        [false, 'Get your laptop from the service desk'],
        [false, 'Join the team channel'],
        [false, 'Pair with a buddy on your first issue'],
      ),
      panel('success', p('By Friday you have shipped your first change.')),
    ),
    4,
    12,
  ),
  page(
    9202,
    HB,
    9201,
    0,
    'Laptop setup',
    doc(
      p(
        'Install the tools from the self-service portal, then clone the repository.',
      ),
    ),
    0,
    20,
  ),
];

// A table that another page reads: every service has its properties in a table of two columns and
// the label `service`; the catalogue page shows them all with a report, fresh on every visit.
const properties = (...rows: [string, string][]): Node => ({
  type: 'table',
  children: rows.map(([key, value]) => ({
    type: 'tr',
    children: [cell(key, true), cell(value)],
  })),
});
pages.push(
  page(
    9120,
    ENG,
    9100,
    3,
    'Service catalogue',
    doc(
      p(
        'Every page labelled "service" shows up below, with what its table says. Change a table on one of them and this list follows.',
      ),
      {
        type: 'properties_report',
        label: 'service',
        columns: ['Owner', 'Status', 'Tier', 'On call'],
        children: [{ text: '' }],
      },
    ),
    3,
    1,
  ),
  ...(
    [
      [9121, 'Checkout API', 'Alex Rivera', 'Live', '1', 'SRE primary'],
      [9122, 'E-mail worker', 'Priya Nair', 'Degraded', '2', 'SRE secondary'],
      [9123, 'Reporting', 'Jonas Weber', 'In build', '3', 'None yet'],
    ] as const
  ).map(([n, name, owner, status, tier, onCall], i) =>
    page(
      n,
      ENG,
      9120,
      i,
      name,
      doc(
        properties(
          ['Owner', owner],
          ['Status', status],
          ['Tier', tier],
          ['On call', onCall],
        ),
        p(`What ${name} does and how to run it.`),
        ...(n === 9121
          ? [
              p('Open work on this service:'),
              {
                type: 'issue_embed',
                issueKey: 'ACME-4',
                children: [{ text: '' }],
              },
              {
                type: 'issue_embed',
                issueKey: 'ACME-1',
                children: [{ text: '' }],
              },
            ]
          : []),
      ),
      4,
      2 + i,
    ),
  ),
);

type DemoComment = {
  id: string;
  page_id: string;
  parent_id: string | null;
  author_id: string;
  author_name: string | null;
  body: unknown;
  deleted: boolean;
  quote: string | null;
  occurrence: number;
  resolved: boolean;
  resolved_at: string | null;
  created_at: string;
  updated_at: string;
};
// One conversation on a passage of the engineering home page, to show how comments look.
const comments: DemoComment[] = [
  {
    id: uid(9301),
    page_id: uid(9100),
    parent_id: null,
    author_id: uid(4),
    author_name: 'Jonas Weber',
    body: doc(
      p('Should we link the architecture decision records here as well?'),
    ),
    deleted: false,
    quote: 'architecture',
    occurrence: 0,
    resolved: false,
    resolved_at: null,
    created_at: iso(-2),
    updated_at: iso(-2),
  },
  {
    id: uid(9302),
    page_id: uid(9100),
    parent_id: uid(9301),
    author_id: uid(3),
    author_name: 'Priya Nair',
    body: doc(p('Good idea, I will add them this week.')),
    deleted: false,
    quote: null,
    occurrence: 0,
    resolved: false,
    resolved_at: null,
    created_at: iso(-1),
    updated_at: iso(-1),
  },
];
const templates: {
  id: string;
  space_id: string;
  name: string;
  description: string;
  body: unknown;
  created_by: string;
  created_by_name: string | null;
  created_at: string;
}[] = [];
const labels = new Map<string, string[]>([
  [uid(9102), ['process', 'release']],
  [uid(9121), ['service']],
  [uid(9122), ['service']],
  [uid(9123), ['service']],
  [uid(9201), ['onboarding']],
  [uid(9202), ['onboarding', 'how-to']],
]);

const byId = (id: string) => pages.find((x) => x.id === id && !x.deleted_at);
const alive = (x: Page) => !x.deleted_at;
const children = (space: string, parent: string | null) =>
  pages
    .filter((x) => alive(x) && x.space_id === space && x.parent_id === parent)
    .sort((a, b) => a.position - b.position);

const ancestors = (x: Page) => {
  const out: { id: string; number: number; title: string }[] = [];
  let cur = x.parent_id ? byId(x.parent_id) : undefined;
  while (cur) {
    out.unshift({ id: cur.id, number: numberOf(cur), title: cur.title });
    cur = cur.parent_id ? byId(cur.parent_id) : undefined;
  }
  return out;
};

/** As on the server: pages count up per space, in the order they were made. */
const numberOf = (x: Page) =>
  pages.filter((o) => o.space_id === x.space_id).indexOf(x) + 1;
/** A space as the API answers it, with its home page's number. */
const spaceOut = (sp: (typeof spaces)[number]) => {
  const home = sp.homepage_id ? byId(sp.homepage_id) : undefined;
  return { ...sp, homepage_number: home ? numberOf(home) : null };
};

const brief = (x: Page): PageBrief => ({
  id: x.id,
  number: numberOf(x),
  parent_id: x.parent_id,
  title: x.title,
  kind: x.kind,
  position: x.position,
  has_children: children(x.space_id, x.id).length > 0,
  restricted: x.view.length > 0,
  updated_at: x.updated_at,
});

const out = (x: Page): PageOut => ({
  id: x.id,
  number: numberOf(x),
  space_id: x.space_id,
  parent_id: x.parent_id,
  title: x.title,
  body: x.body as PageOut['body'],
  kind: x.kind,
  version: x.versions.length,
  created_by: x.created_by,
  updated_by: x.updated_by,
  created_at: x.created_at,
  updated_at: x.updated_at,
  ancestors: ancestors(x),
  can_edit: true,
  can_admin: true,
  restricted: x.view.length > 0 || x.edit.length > 0,
  draft: x.draft
    ? {
        body: x.draft.body as PageOut['body'],
        updated_by: ME,
        updated_at: x.draft.at,
      }
    : null,
});

const nameOf = (id: string) => {
  const who = people.find((x) => x.id === id);
  return who ? `${who.first} ${who.last}` : null;
};

const subtree = (id: string): Page[] => {
  const root = pages.find((x) => x.id === id);
  if (!root) return [];
  return [
    root,
    ...pages
      .filter((x) => x.parent_id === id && x.deleted_at === root.deleted_at)
      .flatMap((x) => subtree(x.id)),
  ];
};

/** Saves like the server: quick saves of one author are one version. */
const save = (x: Page, title: string, body: unknown, message = '') => {
  const last = x.versions.at(-1);
  const recent =
    last &&
    last.author === ME &&
    !last.message &&
    !message &&
    Date.now() - new Date(last.at).getTime() < 10 * 60_000;
  const v = { title, body, author: ME, at: new Date().toISOString(), message };
  if (recent) x.versions[x.versions.length - 1] = v;
  else x.versions.push(v);
  x.title = title;
  x.body = body;
  x.updated_by = ME;
  x.updated_at = v.at;
  x.draft = null;
};

type Ctx = { p: string[]; q: URLSearchParams; b: Record<string, unknown> };
type Result = { status: number; data: unknown };
type On = (method: string, path: string, h: (c: Ctx) => Result) => void;
const ok = (data: unknown): Result => ({ status: 200, data });
const missing = (): Result => ({ status: 404, data: { error: 'not found' } });
const bad = (error: string): Result => ({ status: 400, data: { error } });

/** As the server reads them: the first table of two columns, a key and a value per row. */
function pageProperties(body: unknown) {
  const top = (Array.isArray(body) ? body : []) as Node[];
  const kids = (n: Node) => (n.children as Node[] | undefined) ?? [];
  const find = (blocks: Node[]): Node | undefined => {
    for (const b of blocks) {
      if (b.type === 'table' && kids(b).some((r) => kids(r).length >= 2))
        return b;
      if (b.type === 'column_group' || b.type === 'column') {
        const inner = find(kids(b));
        if (inner) return inner;
      }
    }
    return undefined;
  };
  const table = find(top);
  const out: { key: string; value: string }[] = [];
  for (const row of table ? kids(table) : []) {
    const [k, v] = kids(row);
    if (!k || !v) continue;
    const key = plainText(k).trim();
    if (key && !out.some((o) => o.key === key))
      out.push({ key, value: plainText(v).trim() });
  }
  return out;
}

/** Files attached to each page, by page id. */
const attachments = new Map<string, AttachmentOut[]>();
// The release page carries a PDF its text does not show: a card below the page.
seedDemoFile(uid(9800), 'Release checklist.pdf');
attachments.set(uid(9102), [demoAttachment(uid(9800)) as AttachmentOut]);

/** Who reacted to a page with what, and the pages the demo user starred. */
const reactions = new Map<
  string,
  { user: string; emoji: string; at: number }[]
>([
  [
    uid(9100),
    [
      { user: people[1].id, emoji: '👍', at: 1 },
      { user: people[2].id, emoji: '👍', at: 2 },
      { user: people[1].id, emoji: '🎉', at: 3 },
    ],
  ],
]);
const starred = new Map<string, number>();
const REACTIONS = ['👍', '👏', '❤️', '🎉', '😄', '😮', '🙏', '🚀', '👀', '✅'];

/** What happened in the demo wiki, for Home's feed: each page's creation and its last edit. */
export function wikiFeed(spaceId?: string | null): HomeActivity[] {
  const name = (id: string | null | undefined) => {
    const p = people.find((x) => x.id === id);
    return p ? `${p.first} ${p.last}` : null;
  };
  return pages
    .filter((p) => !p.deleted_at && (!spaceId || p.space_id === spaceId))
    .flatMap((p) => {
      const space = spaces.find((x) => x.id === p.space_id);
      if (!space) return [];
      const base = {
        workspace_id: WORKSPACE,
        workspace_key: 'ACME',
        workspace_name: 'Acme',
        title: p.title,
        card_id: null,
        issue_key: null,
        page_id: p.id,
        space_key: space.key,
        space_name: space.name,
        count: 1,
      };
      return p.versions.map((v, i) => ({
        ...base,
        kind: i === 0 ? 'page_created' : 'page_edited',
        at: v.at,
        actor_id: v.author,
        actor_name: name(v.author),
      }));
    });
}

type DocLink = { id: string; space_id: string; page_id: string | null };
const docLinks: DocLink[] = [];

export function wikiRoutes(on: On) {
  const docOut = (d: DocLink) => {
    const sp = spaces.find((x) => x.id === d.space_id);
    const page = d.page_id ? byId(d.page_id) : undefined;
    const home = sp?.homepage_id ? byId(sp.homepage_id) : undefined;
    return {
      id: d.id,
      space_id: d.space_id,
      space_key: sp?.key ?? '',
      space_name: sp?.name ?? '',
      page_id: d.page_id,
      page_number: page ? numberOf(page) : home ? numberOf(home) : null,
      page_title: page?.title ?? null,
    };
  };
  on('GET', '/workspaces/{id}/docs', () => ok(docLinks.map(docOut)));
  on('POST', '/workspaces/{id}/docs', ({ b }) => {
    const spaceId = String(b.space_id ?? '');
    const pageId = (b.page_id as string | null | undefined) ?? null;
    if (!spaces.some((x) => x.id === spaceId))
      return { status: 400, data: { error: 'unknown wiki space' } };
    if (docLinks.some((d) => d.space_id === spaceId && d.page_id === pageId))
      return { status: 409, data: { error: 'conflict' } };
    const d = { id: crypto.randomUUID(), space_id: spaceId, page_id: pageId };
    docLinks.push(d);
    return ok(docOut(d));
  });
  on('DELETE', '/docs/{id}', ({ p }) => {
    const i = docLinks.findIndex((d) => d.id === p[0]);
    if (i >= 0) docLinks.splice(i, 1);
    return ok({ ok: true });
  });
  on('GET', '/workspaces/{id}/wiki/spaces', () => ok(spaces.map(spaceOut)));
  on('POST', '/workspaces/{id}/wiki/spaces', ({ b }) => {
    const key = String(b.key ?? '').toUpperCase();
    if (!/^[A-Z][A-Z0-9]{1,9}$/.test(key)) return bad('invalid key');
    if (spaces.some((s) => s.key === key))
      return { status: 409, data: { error: 'conflict' } };
    const id = crypto.randomUUID();
    const home = page(0, id, null, 0, String(b.name), doc(p('')), 0, 0);
    home.id = crypto.randomUUID();
    home.body = doc(p());
    home.versions = [
      {
        title: home.title,
        body: home.body,
        author: ME,
        at: iso(),
        message: '',
      },
    ];
    pages.push(home);
    const space: WikiSpaceOut = {
      id,
      workspace_id: WORKSPACE,
      key,
      name: String(b.name),
      description: String(b.description ?? ''),
      access_type: b.access_type === 'private' ? 'private' : 'public',
      homepage_id: home.id,
      created_at: iso(),
      updated_at: iso(),
      can_admin: true,
    };
    spaces.push(space);
    return ok(spaceOut(space));
  });
  on('GET', '/wiki/spaces/{id}', ({ p: [id] }) => {
    const s = spaces.find((x) => x.id === id);
    return s ? ok(spaceOut(s)) : missing();
  });
  on('GET', '/wiki/spaces/{id}/properties', ({ p: [space], q }) => {
    const label = (q.get('label') ?? '').trim().toLowerCase();
    if (!label) return bad('a label is needed');
    const inSpace = pages.filter((x) => x.space_id === space);
    const columns: string[] = [];
    const rows = inSpace
      .filter((x) => alive(x) && (labels.get(x.id) ?? []).includes(label))
      .sort((a, b) => a.title.localeCompare(b.title))
      .map((x) => {
        const found = pageProperties(x.body);
        for (const { key } of found)
          if (!columns.includes(key)) columns.push(key);
        return {
          id: x.id,
          number: inSpace.indexOf(x) + 1,
          title: x.title,
          updated_at: x.updated_at,
          properties: found,
        };
      });
    return ok({ columns, rows });
  });
  on('POST', '/wiki/spaces/{id}/invites', () =>
    ok({ token: 'demo-guest-invite', expires_at: iso(3) }),
  );
  on('GET', '/wiki/spaces/{id}/pages/by-number/{n}', ({ p: [space, n] }) => {
    const x = pages.filter((o) => o.space_id === space)[Number(n) - 1];
    return x ? ok(out(x)) : missing();
  });
  on('PATCH', '/wiki/spaces/{id}', ({ p: [id], b }) => {
    const s = spaces.find((x) => x.id === id);
    if (!s) return missing();
    if (typeof b.name === 'string' && b.name.trim()) s.name = b.name.trim();
    if (typeof b.description === 'string') s.description = b.description.trim();
    if (b.access_type === 'public' || b.access_type === 'private')
      s.access_type = b.access_type;
    s.updated_at = iso();
    return ok(s);
  });
  on('DELETE', '/wiki/spaces/{id}', ({ p: [id] }) => {
    const i = spaces.findIndex((x) => x.id === id);
    if (i < 0) return missing();
    spaces.splice(i, 1);
    return ok({ ok: true });
  });
  // Who has rights beyond the workspace, per space; the demo's people are its members.
  on('GET', '/wiki/spaces/{id}/grants', ({ p: [id] }) =>
    ok(
      Object.entries(spaceGrants[id] ?? {}).map(([user_id, role]) => ({
        user_id,
        role,
      })),
    ),
  );
  on('PUT', '/wiki/spaces/{id}/grants/{userId}', ({ p: [id, userId], b }) => {
    (spaceGrants[id] ??= {})[userId] = String(b.role ?? 'member');
    return ok({ ok: true });
  });
  on('DELETE', '/wiki/spaces/{id}/grants/{userId}', ({ p: [id, userId] }) => {
    delete spaceGrants[id]?.[userId];
    return ok({ ok: true });
  });
  on('GET', '/wiki/spaces/{id}/pages', ({ p: [id], q }) =>
    ok(children(id, q.get('parent_id')).map(brief)),
  );
  on('POST', '/wiki/spaces/{id}/pages', ({ p: [id], b }) => {
    const parent = (b.parent_id as string | null) ?? null;
    const siblings = children(id, parent);
    const x = page(
      0,
      id,
      null,
      (siblings.at(-1)?.position ?? -1) + 1,
      String(b.title),
      b.body ?? doc(p()),
      0,
      0,
    );
    x.id = crypto.randomUUID();
    x.parent_id = parent;
    if (b.kind === 'folder' || b.kind === 'blog') x.kind = b.kind;
    x.versions = [
      {
        title: x.title,
        body: x.body,
        author: ME,
        at: new Date().toISOString(),
        message: '',
      },
    ];
    x.updated_at = x.created_at = x.versions[0].at;
    pages.push(x);
    return ok(out(x));
  });
  on('GET', '/wiki/spaces/{id}/trash', ({ p: [id] }) =>
    ok(
      pages
        .filter(
          (x) =>
            x.space_id === id &&
            x.deleted_at &&
            !(
              x.parent_id &&
              pages.find((y) => y.id === x.parent_id)?.deleted_at ===
                x.deleted_at
            ),
        )
        .map((x): TrashItem => ({
          id: x.id,
          title: x.title,
          deleted_at: x.deleted_at!,
        })),
    ),
  );
  on('GET', '/pages/{id}', ({ p: [id] }) => {
    const x = byId(id);
    return x ? ok(out(x)) : missing();
  });
  on('PATCH', '/pages/{id}', ({ p: [id], b }) => {
    const x = byId(id);
    if (!x) return missing();
    save(
      x,
      typeof b.title === 'string' ? b.title : x.title,
      b.body ?? x.body,
      typeof b.message === 'string' ? b.message : '',
    );
    return ok(out(x));
  });
  // The editor saves a draft; readers keep the published page until it is published.
  on('PUT', '/pages/{id}/draft', ({ p: [id], b }) => {
    const x = byId(id);
    if (!x) return missing();
    x.draft =
      JSON.stringify(b.body) === JSON.stringify(x.body)
        ? null
        : { body: b.body, at: new Date().toISOString() };
    return ok(out(x));
  });
  on('DELETE', '/pages/{id}/draft', ({ p: [id] }) => {
    const x = byId(id);
    if (!x) return missing();
    x.draft = null;
    return ok(out(x));
  });
  on('POST', '/pages/{id}/publish', ({ p: [id], b }) => {
    const x = byId(id);
    if (!x) return missing();
    if (x.draft)
      save(
        x,
        x.title,
        x.draft.body,
        typeof b.message === 'string' ? b.message : '',
      );
    return ok(out(x));
  });
  on('DELETE', '/pages/{id}', ({ p: [id] }) => {
    if (spaces.some((s) => s.homepage_id === id))
      return bad('the home page of a space cannot be deleted');
    const at = new Date().toISOString();
    for (const x of subtree(id)) x.deleted_at = at;
    return ok({ ok: true });
  });
  on('POST', '/pages/{id}/restore', ({ p: [id] }) => {
    const x = pages.find((y) => y.id === id);
    if (!x) return missing();
    for (const y of subtree(id)) y.deleted_at = null;
    if (x.parent_id && !byId(x.parent_id)) x.parent_id = null;
    return ok({ ok: true });
  });
  on('POST', '/pages/{id}/move', ({ p: [id], b }) => {
    const x = byId(id);
    if (!x) return missing();
    const parent = (b.parent_id as string | null) ?? null;
    for (
      let cur = parent ? byId(parent) : undefined;
      cur;
      cur = cur.parent_id ? byId(cur.parent_id) : undefined
    )
      if (cur.id === id) return bad('a page cannot be moved below itself');
    const siblings = children(x.space_id, parent).filter((y) => y.id !== id);
    const before = siblings.findIndex((y) => y.id === b.before_id);
    if (before < 0) x.position = (siblings.at(-1)?.position ?? -1) + 1;
    else
      x.position =
        ((siblings[before - 1]?.position ?? siblings[before].position - 1) +
          siblings[before].position) /
        2;
    x.parent_id = parent;
    return ok({ ok: true });
  });
  on('GET', '/pages/{id}/versions', ({ p: [id] }) => {
    const x = byId(id);
    if (!x) return missing();
    return ok(
      x.versions
        .map((v, i): VersionBrief => ({
          version: i + 1,
          title: v.title,
          author_id: v.author,
          author_name: nameOf(v.author),
          message: v.message,
          created_at: v.at,
        }))
        .reverse(),
    );
  });
  on('GET', '/pages/{id}/versions/{id}', ({ p: [id, n] }) => {
    const v = byId(id)?.versions[Number(n) - 1];
    return v
      ? ok({
          version: Number(n),
          title: v.title,
          body: v.body,
          author_id: v.author,
          message: v.message,
          created_at: v.at,
        })
      : missing();
  });
  on('POST', '/pages/{id}/versions/{id}/restore', ({ p: [id, n] }) => {
    const x = byId(id);
    const v = x?.versions[Number(n) - 1];
    if (!x || !v) return missing();
    save(x, v.title, v.body, `Restored version ${n}`);
    return ok(out(x));
  });
  on('GET', '/pages/{id}/restrictions', ({ p: [id] }) => {
    const x = byId(id);
    return x ? ok({ view: x.view, edit: x.edit }) : missing();
  });
  on('PUT', '/pages/{id}/restrictions', ({ p: [id], b }) => {
    const x = byId(id);
    if (!x) return missing();
    const withMe = (l: unknown) => {
      const list = Array.isArray(l) ? l.map(String) : [];
      return list.length && !list.includes(ME) ? [...list, ME] : list;
    };
    x.view = withMe(b.view);
    x.edit = withMe(b.edit);
    return ok({ view: x.view, edit: x.edit });
  });
  // Comments, attachments and labels live in memory like the pages.
  on('GET', '/pages/{id}/comments', ({ p: [id] }) =>
    ok(comments.filter((c) => c.page_id === id && !c.deleted)),
  );
  on('POST', '/pages/{id}/comments', ({ p: [id], b }) => {
    const now = new Date().toISOString();
    const c = {
      id: typeof b.id === 'string' ? b.id : crypto.randomUUID(),
      page_id: id,
      parent_id: (b.parent_id as string | null) ?? null,
      author_id: ME,
      author_name: nameOf(ME),
      body: b.body,
      deleted: false,
      quote: !b.parent_id && typeof b.quote === 'string' ? b.quote : null,
      occurrence: typeof b.occurrence === 'number' ? b.occurrence : 0,
      resolved: false,
      resolved_at: null,
      created_at: now,
      updated_at: now,
    };
    comments.push(c);
    return ok(c);
  });
  on('PATCH', '/page-comments/{id}', ({ p: [id], b }) => {
    const c = comments.find((x) => x.id === id);
    if (!c) return missing();
    c.body = b.body;
    c.updated_at = new Date().toISOString();
    return ok(c);
  });
  on('DELETE', '/page-comments/{id}', ({ p: [id] }) => {
    const c = comments.find((x) => x.id === id);
    if (c) c.deleted = true;
    return ok({ ok: true });
  });
  on('POST', '/page-comments/{id}/resolve', ({ p: [id], b }) => {
    const c = comments.find((x) => x.id === id && !x.parent_id);
    if (!c) return missing();
    c.resolved = b.resolved === true;
    c.resolved_at = c.resolved ? new Date().toISOString() : null;
    return ok(c);
  });
  on('GET', '/wiki/spaces/{id}/templates', ({ p: [id] }) =>
    ok(templates.filter((x) => x.space_id === id)),
  );
  on('POST', '/wiki/spaces/{id}/templates', ({ p: [id], b }) => {
    const name = String(b.name ?? '').trim();
    if (!name) return bad('name must have 1 to 120 characters');
    const x = {
      id: typeof b.id === 'string' ? b.id : crypto.randomUUID(),
      space_id: id,
      name,
      description: String(b.description ?? ''),
      body: b.body,
      created_by: ME,
      created_by_name: nameOf(ME),
      created_at: new Date().toISOString(),
    };
    templates.push(x);
    return ok(x);
  });
  on('DELETE', '/page-templates/{id}', ({ p: [id] }) => {
    const i = templates.findIndex((x) => x.id === id);
    if (i >= 0) templates.splice(i, 1);
    return ok({ ok: true });
  });
  on('GET', '/pages/{id}/attachments', ({ p: [id] }) =>
    ok(attachments.get(id) ?? []),
  );
  on('POST', '/pages/{id}/attachments', ({ p: [id], b }) => {
    const a = demoAttachment(String(b.file_id ?? ''));
    if (!a) return { status: 404, data: { error: 'not found' } };
    attachments.set(id, [
      ...(attachments.get(id) ?? []).filter((x) => x.id !== a.id),
      a,
    ]);
    return ok(a);
  });
  on('DELETE', '/pages/{id}/attachments/{fileId}', ({ p: [id, fileId] }) => {
    attachments.set(
      id,
      (attachments.get(id) ?? []).filter((x) => x.id !== fileId),
    );
    return ok({ ok: true });
  });
  const reactionsOf = (id: string) => {
    const all = reactions.get(id) ?? [];
    return [...new Set(all.map((r) => r.emoji))].map((emoji) => {
      const who = all.filter((r) => r.emoji === emoji);
      return {
        emoji,
        count: who.length,
        mine: who.some((r) => r.user === ME),
        names: who
          .slice(0, 10)
          .map((r) => {
            const p = people.find((x) => x.id === r.user);
            return p ? `${p.first} ${p.last}` : '';
          })
          .filter(Boolean),
      };
    });
  };
  on('GET', '/pages/{id}/reactions', ({ p: [id] }) => ok(reactionsOf(id)));
  on('PUT', '/pages/{id}/reactions', ({ p: [id], b }) => {
    const emoji = String(b.emoji);
    if (!REACTIONS.includes(emoji))
      return bad('emoji is not one of the offered');
    const rest = (reactions.get(id) ?? []).filter(
      (r) => !(r.user === ME && r.emoji === emoji),
    );
    reactions.set(
      id,
      b.on ? [...rest, { user: ME, emoji, at: Date.now() }] : rest,
    );
    return ok(reactionsOf(id));
  });
  // Two colleagues have pages open: one reads, one edits (now and then), so the demo shows both.
  on('PUT', '/pages/{id}/viewing', () =>
    ok([
      {
        user_id: people[1].id,
        name: `${people[1].first} ${people[1].last}`,
        editing: Math.floor(Date.now() / 30_000) % 2 === 0,
      },
      {
        user_id: people[2].id,
        name: `${people[2].first} ${people[2].last}`,
        editing: false,
      },
    ]),
  );
  on('DELETE', '/pages/{id}/viewing', () => ok({ ok: true }));
  // In a folder, two colleagues are on the first two entries (one of them editing, now and then).
  on('GET', '/wiki/spaces/{id}/viewing', ({ p: [id], q }) => {
    const items = children(id, q.get('parent_id'));
    return ok(
      [1, 2].flatMap((n) =>
        items[n - 1]
          ? [
              {
                item_id: items[n - 1].id,
                user_id: people[n].id,
                name: `${people[n].first} ${people[n].last}`,
                editing: n === 1 && Math.floor(Date.now() / 30_000) % 2 === 0,
              },
            ]
          : [],
      ),
    );
  });
  on('GET', '/pages/{id}/star', ({ p: [id] }) =>
    ok({ starred: starred.has(id) }),
  );
  on('PUT', '/pages/{id}/star', ({ p: [id], b }) => {
    if (b.starred) starred.set(id, Date.now());
    else starred.delete(id);
    return ok({ starred: !!b.starred });
  });
  on('GET', '/workspaces/{id}/wiki/starred', () =>
    ok(
      [...starred]
        .sort((a, b) => b[1] - a[1])
        .flatMap(([id, at]) => {
          const x = pages.find((p) => p.id === id && alive(p));
          const space = spaces.find((s) => s.id === x?.space_id);
          return x && space
            ? [
                {
                  id: x.id,
                  number: numberOf(x),
                  title: x.title,
                  kind: x.kind,
                  space_id: space.id,
                  space_key: space.key,
                  space_name: space.name,
                  starred_at: new Date(at).toISOString(),
                },
              ]
            : [];
        }),
    ),
  );
  on('GET', '/pages/{id}/markdown', ({ p: [id] }) => {
    const x = byId(id);
    if (!x) return missing();
    const text = (Array.isArray(x.body) ? (x.body as Node[]) : [])
      .map((b) => plainText(b))
      .filter(Boolean)
      .join('\n\n');
    return ok({ title: x.title, markdown: `# ${x.title}\n\n${text}\n` });
  });
  // Public links: the token is made from the page, so a link of the demo works after a reload.
  const shared = new Map<string, string>();
  const tokenOf = (id: string) => `demo-${id.slice(-8)}`;
  const share = (id: string) => ({
    token: shared.get(id) ?? null,
    shared_at: shared.has(id) ? iso() : null,
  });
  on('GET', '/pages/{id}/share', ({ p: [id] }) =>
    byId(id) ? ok(share(id)) : missing(),
  );
  on('PUT', '/pages/{id}/share', ({ p: [id] }) => {
    if (!byId(id)) return missing();
    if (!shared.has(id)) shared.set(id, tokenOf(id));
    return ok(share(id));
  });
  on('DELETE', '/pages/{id}/share', ({ p: [id] }) => {
    shared.delete(id);
    return ok({ ok: true });
  });
  on('GET', '/shared/{token}', ({ p: [token] }) => {
    // A link opens in a new tab, which starts the demo afresh: any link of the demo works.
    const id = pages.find((x) => tokenOf(x.id) === token)?.id;
    const x = id ? byId(id) : undefined;
    return x
      ? ok({ title: x.title, body: x.body, updated_at: x.updated_at })
      : missing();
  });
  on('GET', '/pages/{id}/labels', ({ p: [id] }) =>
    ok({ labels: labels.get(id) ?? [] }),
  );
  on('PUT', '/pages/{id}/labels', ({ p: [id], b }) => {
    const next = [
      ...new Set(
        (Array.isArray(b.labels) ? b.labels : [])
          .map((l) => String(l).trim().toLowerCase().split(/\s+/).join('-'))
          .filter(Boolean),
      ),
    ].sort();
    labels.set(id, next);
    return ok({ labels: next });
  });
  on('GET', '/workspaces/{id}/wiki/search', ({ q }) => {
    const words = (q.get('q') ?? '').toLowerCase().split(/\s+/).filter(Boolean);
    const label = q.get('label')?.trim().toLowerCase();
    const title = q.get('title')?.trim().toLowerCase();
    const space = q.get('space_id');
    const person = q.get('contributor');
    if (!words.length && !label && !title)
      return bad('q must be 1-200 characters');
    const hits: SearchHit[] = pages
      .filter(alive)
      // Folders are found by their title only.
      .filter((x) => title || x.kind !== 'folder')
      .filter((x) => !title || x.title.toLowerCase().includes(title))
      .filter((x) => !space || x.space_id === space)
      .filter(
        (x) => !person || x.created_by === person || x.updated_by === person,
      )
      .map((x) => ({ x, body: plainText(x.body).replace(/\s+/g, ' ') }))
      .filter(({ x, body }) =>
        words.every((w) => `${x.title} ${body}`.toLowerCase().includes(w)),
      )
      .filter(({ x }) => !label || (labels.get(x.id) ?? []).includes(label))
      .slice(0, 20)
      .map(({ x, body }) => {
        const at = words.length
          ? Math.max(0, body.toLowerCase().indexOf(words[0]) - 60)
          : 0;
        return {
          id: x.id,
          number: numberOf(x),
          space_id: x.space_id,
          title: x.title,
          kind: x.kind,
          excerpt: body.slice(at, at + 200),
          updated_at: x.updated_at,
        };
      });
    return ok(hits);
  });
}

/** The pages of the demo wiki, for the static build: one address per page. */
export function demoWikiPages(): {
  id: string;
  spaceKey: string;
  number: number;
  title: string;
}[] {
  return pages.map((x) => ({
    id: x.id,
    spaceKey: spaces.find((sp) => sp.id === x.space_id)?.key ?? '',
    number: numberOf(x),
    title: x.title,
  }));
}

export const demoWikiSpaceKeys = () => spaces.map((sp) => sp.key);
