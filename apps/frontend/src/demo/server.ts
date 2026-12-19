import * as Y from 'yjs';
import type {
  ActivityOut,
  ChecklistItemOut,
  ChecklistOut,
  AttachmentOut,
  AutomationOut,
  FieldOut,
  CardOut,
  CardTypeOut,
  ListDetail,
  ListRow,
  Me,
  MemberOut,
  SpaceOut,
  SprintOut,
  StageOut,
  TaskOut,
  ViewOut,
  WorklogOut,
} from '../api/generated/model';
import {
  ME,
  PROJECT,
  WORKSPACE,
  cardTypes,
  fields,
  iso,
  lists as seedLists,
  members,
  people,
  project,
  seedActivities,
  seedCards,
  seedNotifications,
  spaces as seedSpaces,
  sprints as seedSprints,
  stages as seedStages,
  uid,
  workspace,
} from './seed';
import { demoAttachment, demoStoreFile } from './files';
import {
  demoAddLibrary,
  demoDeleteLibrary,
  demoDeleteLogo,
  demoLibraries,
  demoListLogos,
  demoPutLogo,
  seedDemoLogo,
} from './logos';
import { wikiFeed, wikiRoutes } from './wiki';
import { assetRoutes, demoObjectNames } from './assets';
import { extensionRoutes } from './extensions';
import { adminRoutes } from './admin';
import { aiRoutes } from './ai';
import { deskRoutes } from './desk';
import { moreRoutes } from './more';
import { opsRoutes } from './ops';
import { starterWidgets } from '../lib/dashboards';
import { parseDemo, runDemo, unknownField, type Getter } from './query';
import type { QueryCatalogOut, SavedFilterOut } from '../api/generated/model';

type Json = Record<string, unknown>;
type Result = { status: number; data: unknown };
type Ctx = { p: string[]; q: URLSearchParams; b: Json };

const ok = (data: unknown): Result => ({ status: 200, data });
const done = () => ok({ ok: true });
const notFound = (): Result => ({ status: 404, data: { error: 'not found' } });
const bad = (error: string): Result => ({ status: 400, data: { error } });
const conflict = (): Result => ({ status: 409, data: { error: 'conflict' } });

// ---- the in-memory "database" -------------------------------------------------------------

/** Board, list, calendar and timeline: the views every project starts with. */
const defaultViews = (listId: string): ViewOut[] =>
  (
    [
      ['Board', 'board', { hideChildren: true }],
      ['List', 'list', {}],
      ['Calendar', 'calendar', {}],
      ['Timeline', 'gantt', {}],
    ] as const
  ).map(([name, type, options], i) => ({
    id: crypto.randomUUID(),
    list_id: listId,
    name,
    type,
    options,
    filters: null,
    created_at: iso(-58, 9 + i),
    updated_at: iso(-58, 9 + i),
  }));

const db = {
  me: {
    id: ME,
    email: 'demo@example.com',
    first_name: 'Demo',
    last_name: 'User',
    mfa_enabled: false,
    is_instance_admin: true,
    auth_method: 'session',
    can_create_workspaces: true,
  } as Me,
  projects: [project],
  members: members.map((m): MemberOut => ({ ...m })),
  grants: [] as { list_id: string; user_id: string; role: string }[],
  workspaces: [workspace],
  spaces: [...seedSpaces],
  lists: [...seedLists],
  stages: [...seedStages],
  sprints: [...seedSprints],
  views: seedLists.flatMap((l) => defaultViews(l.id)),
  cards: seedCards(),
  activities: seedActivities(),
  links: [
    {
      id: uid(9001),
      source_card_id: uid(1002),
      target_card_id: uid(1003),
      link_type: 'blocks',
    },
    {
      id: uid(9002),
      source_card_id: uid(1001),
      target_card_id: uid(1004),
      link_type: 'relates',
    },
  ] as {
    id: string;
    source_card_id: string;
    target_card_id: string;
    link_type: string;
  }[],
  notifications: seedNotifications(),
  listFields: {} as Record<string, string[]>,
  preferences: [] as { channel: string; enabled: boolean; config: unknown }[],
  branding: {
    accent: '#0b66e4',
    title: 'work',
    description: 'Demo instance',
    has_favicon: false,
    version: 1,
  },
  automations: [
    {
      id: uid(7000),
      workspace_id: WORKSPACE,
      name: 'Welcome new issues',
      trigger_type: 'card_created',
      trigger_config: {},
      is_enabled: true,
      has_webhook: false,
      created_by: ME,
      created_at: iso(-20),
      updated_at: iso(-20),
      locations: [{ location_type: 'list', location_id: uid(40) }],
      steps: [
        {
          action_type: 'create_comment',
          config: {
            content: 'Thanks for reporting! We will triage this soon.',
          },
        },
        {
          action_type: 'change_assignee',
          config: { add: [uid(2)], remove: [] },
        },
      ],
    },
    {
      id: uid(7001),
      workspace_id: WORKSPACE,
      name: 'Notify on done',
      trigger_type: 'stage_changed',
      trigger_config: {},
      is_enabled: false,
      has_webhook: false,
      created_by: ME,
      created_at: iso(-12),
      updated_at: iso(-12),
      locations: [],
      steps: [
        {
          action_type: 'send_email',
          config: {
            to: uid(2),
            subject: 'An issue is done',
            body: 'Nice work.',
          },
        },
      ],
    },
    {
      id: uid(7002),
      workspace_id: WORKSPACE,
      name: 'Triage by priority',
      trigger_type: 'card_created',
      trigger_config: {},
      is_enabled: true,
      has_webhook: false,
      created_by: ME,
      created_at: iso(-3),
      updated_at: iso(-3),
      locations: [{ location_type: 'list', location_id: uid(40) }],
      steps: [
        {
          action_type: 'condition',
          config: {
            field: 'priority',
            operator: 'one_of',
            value: ['Highest', 'High'],
            match: 'any',
          },
        },
        {
          action_type: 'condition',
          config: { field: '$initiator', operator: 'equals', value: uid(2) },
        },
        { action_type: 'change_assignee', config: { add: ['$initiator'] } },
        { action_type: 'else_branch', config: {} },
        {
          action_type: 'condition',
          config: { field: 'priority', operator: 'equals', value: 'Low' },
        },
        {
          action_type: 'create_comment',
          config: { content: 'Added to the backlog.' },
        },
        { action_type: 'else_branch', config: {} },
        {
          action_type: 'send_email',
          config: {
            to: '$reporter',
            subject: 'We got your issue',
            body: 'Thanks.',
          },
        },
        { action_type: 'manage_watchers', config: { add: ['$reporter'] } },
        { action_type: 'log_work', config: { minutes: 30, comment: 'Triage' } },
      ],
    },
  ] as AutomationOut[],
  nextCard: 100,
};

const user = (id: string | null | undefined) => {
  const p = people.find((x) => x.id === id);
  return p
    ? { id: p.id, email: p.email, first_name: p.first, last_name: p.last }
    : undefined;
};

const listCards = (listId: string) =>
  db.cards.filter((c) => c.lists.some((l) => l.list_id === listId));

const stageOf = (c: CardOut, listId: string) =>
  db.stages.find(
    (s) => s.id === c.lists.find((l) => l.list_id === listId)?.list_stage_id,
  );

function sprintOut(s: SprintOut): SprintOut {
  const cs = listCards(s.list_id).filter((c) =>
    c.lists.some((l) => l.list_id === s.list_id && l.sprint_id === s.id),
  );
  return {
    ...s,
    issue_count: cs.length,
    done_count: cs.filter((c) => stageOf(c, s.list_id)?.is_completed).length,
    points: cs.reduce((n, c) => n + (Number(c.data.story_points) || 0), 0),
  };
}

function listDetail(l: ListRow): ListDetail {
  return {
    ...l,
    role: 'owner',
    field_ids: db.listFields[l.id] ?? fields.map((f) => f.id),
    stages: db.stages
      .filter((s) => s.list_id === l.id)
      .sort((a, b) => a.sort_order - b.sort_order),
    views: db.views.filter((v) => v.list_id === l.id),
  };
}

const slugify = (s: string) =>
  s
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '') || 'list';

const typeOut = (): CardTypeOut[] =>
  cardTypes.map((t) => ({
    ...t,
    fields: fields.filter(
      (f) => f.card_type_id === null || f.card_type_id === t.id,
    ),
  }));

function createList(spaceId: string, b: Json): ListRow {
  const id = crypto.randomUUID();
  const l: ListRow = {
    id,
    workspace_id: WORKSPACE,
    space_id: spaceId,
    name: String(b.name ?? 'New list'),
    slug: slugify(String(b.name ?? 'list')),
    methodology: String(b.methodology ?? 'kanban'),
    type: String(b.type ?? 'default_list'),
    icon: String(b.icon ?? 'list'),
    icon_color: String(b.icon_color ?? 'blue'),
    access_type: String(b.access_type ?? 'public'),
    default_card_type_id: uid(30),
    created_at: new Date().toISOString(),
  };
  db.lists.push(l);
  db.views.push(...defaultViews(id));
  (
    [
      ['To do', 'grey', false],
      ['In progress', 'blue', false],
      ['Done', 'green', true],
    ] as const
  ).forEach(([name, color, completed], i) =>
    db.stages.push({
      id: crypto.randomUUID(),
      list_id: id,
      next: [],
      name,
      color,
      is_completed: completed,
      sort_order: (i + 1) * 100,
    }),
  );
  if (l.methodology === 'scrum')
    db.sprints.push({
      id: crypto.randomUUID(),
      list_id: id,
      name: 'Sprint 1',
      goal: null,
      state: 'future',
      starts_at: null,
      ends_at: null,
      completed_at: null,
      created_at: new Date().toISOString(),
      issue_count: 0,
      done_count: 0,
      points: 0,
    });
  return l;
}

function createCard(listId: string, b: Json): CardOut {
  const stage =
    db.stages.find((s) => s.id === b.stage_id) ??
    db.stages
      .filter((s) => s.list_id === listId)
      .sort((a, b2) => a.sort_order - b2.sort_order)[0];
  const number = ++db.nextCard;
  const c: CardOut = {
    id: crypto.randomUUID(),
    workspace_id: WORKSPACE,
    card_type_id: String(b.card_type_id ?? uid(30)),
    parent_id: (b.parent_id as string | null | undefined) ?? null,
    number,
    key: `ACME-${number}`,
    data: { ...(b.data as Json) },
    children_count: 0,
    checklist_total: 0,
    checklist_done: 0,
    created_by: ME,
    created_by_type: 'user',
    created_at: new Date().toISOString(),
    updated_at: new Date().toISOString(),
    lists: [
      {
        id: crypto.randomUUID(),
        list_id: listId,
        list_stage_id: stage?.id ?? '',
        sort_order: number * 100,
        sprint_id: null,
      },
    ],
  };
  db.cards.push(c);
  return c;
}

// ---- filters: the same tree the real backend compiles to SQL, evaluated in memory ----

const asList = (v: unknown): unknown[] =>
  Array.isArray(v) ? v : v === null || v === undefined || v === '' ? [] : [v];

function fieldValue(c: CardOut, listId: string, field: string): unknown {
  if (field === 'stage') return stageOf(c, listId)?.id;
  if (field === 'component') return cardComponents.get(c.id) ?? [];
  if (field === 'release') return cardReleases.get(c.id) ?? [];
  const f = field.replace(/^card\./, '');
  if (f.startsWith('data.')) return c.data[f.slice(5)];
  return (c as unknown as Record<string, unknown>)[f];
}

function matchLeaf(c: CardOut, listId: string, leaf: Json): boolean {
  const val = fieldValue(c, listId, String(leaf.field));
  const want = leaf.value;
  const has = (a: unknown, b: unknown) => String(a) === String(b);
  const empty = asList(val).length === 0;
  switch (leaf.operator) {
    case 'isNull':
      return empty;
    case 'isNotNull':
      return !empty;
    case 'eq':
      return asList(val).some((x) => has(x, want));
    case 'ne':
      return !asList(val).some((x) => has(x, want));
    case 'in':
      return asList(val).some((x) => asList(want).some((w) => has(x, w)));
    case 'nin':
      return !asList(val).some((x) => asList(want).some((w) => has(x, w)));
    case 'like':
      return String(val ?? '')
        .toLowerCase()
        .includes(
          String(want ?? '')
            .replace(/%/g, '')
            .toLowerCase(),
        );
    case 'gt':
    case 'gte':
    case 'lt':
    case 'lte': {
      if (val === null || val === undefined) return false;
      const num = typeof want === 'number' && Number.isFinite(Number(val));
      const a = num ? Number(val) : String(val);
      const b = num ? Number(want) : String(want);
      if (leaf.operator === 'gt') return a > b;
      if (leaf.operator === 'gte') return a >= b;
      if (leaf.operator === 'lt') return a < b;
      return a <= b;
    }
    default:
      return true;
  }
}

function matchNode(c: CardOut, listId: string, node: Json): boolean {
  if ('field' in node) return matchLeaf(c, listId, node);
  const and = (node.and as Json[] | undefined) ?? [];
  const or = (node.or as Json[] | undefined) ?? [];
  return (
    and.every((n) => matchNode(c, listId, n)) &&
    (or.length === 0 || or.some((n) => matchNode(c, listId, n)))
  );
}

function searchCards(listId: string, b: Json) {
  let cs = listCards(listId);
  const kw = String(b.keyword ?? '')
    .trim()
    .toLowerCase();
  if (kw)
    cs = cs.filter(
      (c) =>
        c.key.toLowerCase().includes(kw) ||
        String(c.data.title ?? '')
          .toLowerCase()
          .includes(kw),
    );
  if (b.hide_completed)
    cs = cs.filter((c) => !stageOf(c, listId)?.is_completed);
  if (b.hide_children) cs = cs.filter((c) => !c.parent_id);
  if (b.filters) cs = cs.filter((c) => matchNode(c, listId, b.filters as Json));
  const sprint = b.sprint as string | null | undefined;
  const sprintOf = (c: CardOut) =>
    c.lists.find((l) => l.list_id === listId)?.sprint_id ?? null;
  if (sprint === 'backlog') cs = cs.filter((c) => sprintOf(c) === null);
  else if (sprint === 'active') {
    const a = db.sprints.find(
      (s) => s.list_id === listId && s.state === 'active',
    );
    cs = a ? cs.filter((c) => sprintOf(c) === a.id) : [];
  } else if (sprint) cs = cs.filter((c) => sprintOf(c) === sprint);
  const order = (c: CardOut) =>
    c.lists.find((l) => l.list_id === listId)?.sort_order ?? 0;
  const key = String(b.sort_by ?? 'order');
  const dir = b.sort_order === 'desc' ? -1 : 1;
  cs = [...cs].sort((x, y) => {
    if (key === 'order') return order(x) - order(y);
    const a =
      key === 'created_at' || key === 'updated_at' ? x[key] : x.data[key];
    const c =
      key === 'created_at' || key === 'updated_at' ? y[key] : y.data[key];
    return (a === c ? 0 : (a ?? '') > (c ?? '') ? 1 : -1) * dir;
  });
  const limit = Number(b.limit ?? 50);
  const page = Number(b.page ?? 1);
  return {
    cards: cs.slice((page - 1) * limit, page * limit),
    total: cs.length,
  };
}

const card = (id: string) => db.cards.find((c) => c.id === id);
const sprintById = (id: string) => db.sprints.find((s) => s.id === id);

// ---- routes -------------------------------------------------------------------------------

type Handler = (c: Ctx) => Result;
const routes: [string, RegExp, Handler][] = [];
const on = (method: string, path: string, h: Handler) =>
  routes.push([
    method,
    new RegExp(`^${path.replace(/\{[^}]+\}/g, '([^/]+)')}$`),
    h,
  ]);

// session
on('POST', '/auth/login', () =>
  ok({
    access_token: 'demo',
    expires_in: 3600,
    mfa_required: false,
    verification_required: false,
  }),
);
on('POST', '/auth/register', () =>
  ok({
    access_token: 'demo',
    expires_in: 3600,
    mfa_required: false,
    verification_required: false,
  }),
);
on('POST', '/auth/refresh', () =>
  ok({ access_token: 'demo', expires_in: 3600 }),
);
on('POST', '/auth/logout', done);
on('GET', '/me', () => ok(db.me));
// The demo's own made-up account, in the shape of the real export.
on('GET', '/me/export', () =>
  ok({ exported_at: new Date().toISOString(), account: db.me }),
);
on('PATCH', '/me', ({ b }) => {
  if (typeof b.first_name === 'string') db.me.first_name = b.first_name;
  if (typeof b.last_name === 'string') db.me.last_name = b.last_name;
  return ok(user(ME));
});
on('GET', '/system/info', () =>
  ok({
    email_verification_required: false,
    mail_enabled: false,
    mfa_available: true,
    passkeys_available: true,
    registration_enabled: true,
    slack_enabled: false,
    sso_oidc_name: null,
    sso_providers: [],
  }),
);
on('GET', '/branding', () => ok(db.branding));
on('PATCH', '/admin/branding', ({ b }) => {
  Object.assign(db.branding, b, { version: db.branding.version + 1 });
  return ok(db.branding);
});

// account settings
on('GET', '/me/api-tokens', () => ok([]));
on('POST', '/me/api-tokens', ({ b }) =>
  ok({
    id: crypto.randomUUID(),
    name: b.name,
    scope: b.scope,
    token_prefix: 'wrk_demo',
    token: 'wrk_demo_this_is_not_a_real_token',
    expires_at: null,
    last_used_at: null,
    created_at: new Date().toISOString(),
  }),
);
on('GET', '/me/passkeys', () => ok([]));
on('GET', '/me/sso', () => ok([]));
on('GET', '/me/sessions', () =>
  ok([
    {
      id: uid(9000),
      current: true,
      user_agent: typeof navigator === 'undefined' ? null : navigator.userAgent,
      ip: '127.0.0.1',
      created_at: iso(0, 8),
      last_active_at: new Date().toISOString(),
      expires_at: iso(30),
    },
  ]),
);
on('GET', '/notification-preferences', () => ok(db.preferences));
on('PUT', '/notification-preferences/{channel}', ({ p, b }) => {
  const preference = { channel: p[0], enabled: !!b.enabled, config: b.config };
  db.preferences = [
    ...db.preferences.filter((x) => x.channel !== p[0]),
    preference,
  ];
  return ok(preference);
});
on('GET', '/integrations', () => ok({ connected: [], enabled: [] }));
on('GET', '/automations/catalog', () => ok({ actions: [], triggers: [] }));
on('GET', '/workspaces/{id}/automations', () => ok(db.automations));
on('GET', '/automations/{id}', ({ p }) => {
  const a = db.automations.find((x) => x.id === p[0]);
  return a ? ok(a) : notFound();
});
on('POST', '/workspaces/{id}/automations', ({ p, b }) => {
  const a = {
    id: crypto.randomUUID(),
    workspace_id: p[0],
    name: String(b.name ?? 'Rule'),
    trigger_type: String(b.trigger_type ?? 'card_created'),
    trigger_config: (b.trigger_config as Json) ?? {},
    is_enabled: b.is_enabled !== false,
    has_webhook: false,
    created_by: ME,
    created_at: new Date().toISOString(),
    updated_at: new Date().toISOString(),
    locations: (b.locations as AutomationOut['locations']) ?? [],
    steps: (b.steps as AutomationOut['steps']) ?? [],
  } satisfies AutomationOut;
  db.automations.push(a);
  return ok(a);
});
on('PATCH', '/automations/{id}', ({ p, b }) => {
  const a = db.automations.find((x) => x.id === p[0]);
  if (!a) return notFound();
  Object.assign(a, b, { updated_at: new Date().toISOString() });
  return ok(a);
});
on('DELETE', '/automations/{id}', ({ p }) => {
  db.automations = db.automations.filter((a) => a.id !== p[0]);
  return done();
});
on('GET', '/automations/{id}/runs', () => ok([]));
// A rule a person starts by hand from the issue menu.
on('GET', '/cards/{id}/manual-rules', () =>
  ok([{ id: uid(7100), name: 'Escalate to the lead' }]),
);
on('POST', '/automations/{id}/run', () => ok({ run_id: uid(7101) }));

// projects and workspaces
on('GET', '/projects', () => ok(db.projects));
on('POST', '/projects', ({ b }) => {
  const p = {
    id: crypto.randomUUID(),
    name: String(b.name ?? 'New project'),
    role: 'owner',
    restricted: false,
    created_at: new Date().toISOString(),
  };
  db.projects.push(p);
  return ok(p);
});
on('GET', '/projects/{id}', ({ p }) => {
  const x = db.projects.find((r) => r.id === p[0]);
  return x ? ok(x) : notFound();
});
on('GET', '/projects/{id}/members', () => ok(db.members));
on('POST', '/projects/{id}/members', ({ b }) => {
  const email = String(b.email ?? '').toLowerCase();
  if (db.members.some((m) => m.email === email)) return conflict();
  const known: Record<string, [string, string]> = {
    'robin@example.com': ['Robin', 'Keller'],
  };
  const name = known[email];
  if (!name) return notFound();
  const m = {
    user_id: `demo-${email}`,
    first_name: name[0],
    last_name: name[1],
    email,
    role: String(b.role ?? 'member'),
    restricted: false,
  };
  db.members.push(m);
  return ok(m);
});
on('PATCH', '/projects/{id}/members/{id}', ({ p, b }) => {
  const m = db.members.find((x) => x.user_id === p[1]);
  if (!m) return notFound();
  if (typeof b.role === 'string') {
    m.role = b.role;
    if (b.role !== 'viewer') m.restricted = false;
  }
  if (typeof b.restricted === 'boolean') m.restricted = b.restricted;
  return done();
});
on('DELETE', '/projects/{id}/members/{id}', ({ p }) => {
  db.members = db.members.filter((x) => x.user_id !== p[1]);
  return done();
});
on('POST', '/projects/{id}/invites', () =>
  ok({ token: 'demo-invite-token', expires_at: iso(7) }),
);
on('GET', '/projects/{id}/workspaces', ({ p }) =>
  ok(db.workspaces.filter((w) => w.project_id === p[0])),
);
on('POST', '/projects/{id}/workspaces', ({ p, b }) => {
  const w = {
    id: crypto.randomUUID(),
    project_id: p[0],
    name: String(b.name ?? 'Workspace'),
    key_prefix: String(b.key_prefix ?? 'WRK').toUpperCase(),
    created_at: new Date().toISOString(),
  };
  db.workspaces.push(w);
  return ok(w);
});
on('GET', '/workspaces/by-key/{key}', ({ p }) => {
  const w = db.workspaces.find(
    (x) => x.key_prefix.toUpperCase() === p[0].toUpperCase(),
  );
  return w ? ok(w) : notFound();
});
on('GET', '/issues/{key}', ({ p }) => {
  const c = db.cards.find((x) => x.key.toUpperCase() === p[0].toUpperCase());
  return c ? ok(c) : notFound();
});
on('GET', '/workspaces/{id}', ({ p }) => {
  const w = db.workspaces.find((r) => r.id === p[0]);
  return w ? ok(w) : notFound();
});
on('GET', '/workspaces/{id}/logos', () => {
  // The first board has one from the start.
  if (db.lists[0]) seedDemoLogo('list', db.lists[0].id);
  return ok(demoListLogos());
});
on('GET', '/avatars', () => ok(demoListLogos(true)));
on('GET', '/shape-libraries', () => ok(demoLibraries()));
on('DELETE', '/admin/shape-libraries/{id}', ({ p }) => {
  demoDeleteLibrary(p[0]);
  return ok({ ok: true });
});
on('DELETE', '/logos/{kind}/{id}', ({ p }) => {
  demoDeleteLogo(p[0], p[1]);
  return ok({ ok: true });
});
on('GET', '/workspaces/{id}/tree', ({ p }) =>
  ok({
    spaces: db.spaces
      .filter((s) => s.workspace_id === p[0])
      .map((s) => ({
        ...s,
        lists: db.lists
          .filter((l) => l.space_id === s.id)
          .map(
            ({
              workspace_id: _w,
              created_at: _c,
              default_card_type_id: _d,
              ...brief
            }) => brief,
          ),
      })),
  }),
);
on('GET', '/workspaces/{id}/card-types', () => ok(typeOut()));
on('POST', '/workspaces/{id}/card-types', ({ p, b }) => {
  const t = {
    id: crypto.randomUUID(),
    workspace_id: p[0],
    name: String(b.name ?? 'Type'),
    icon: String(b.icon ?? 'task'),
    color: String(b.color ?? 'blue'),
    has_children: Boolean(b.has_children),
    layout: String(b.layout ?? 'default'),
    title_template: null,
    created_at: new Date().toISOString(),
  };
  cardTypes.push(t);
  return ok(t);
});
on('DELETE', '/card-types/{id}', ({ p }) => {
  const i = cardTypes.findIndex((x) => x.id === p[0]);
  if (i >= 0) cardTypes.splice(i, 1);
  return done();
});
on('GET', '/workspaces/{id}/fields', () => ok(fields));
on('PATCH', '/fields/{id}', ({ p, b }) => {
  const f = fields.find((x) => x.id === p[0]);
  if (!f) return notFound();
  Object.assign(f, b);
  return ok(f);
});
on('POST', '/workspaces/{id}/fields', ({ p, b }) => {
  const name = String(b.name ?? 'Field');
  const f: FieldOut = {
    id: crypto.randomUUID(),
    workspace_id: p[0],
    card_type_id: (b.card_type_id as string | null | undefined) ?? null,
    name,
    slug: slugify(name).replace(/-/g, '_'),
    type: String(b.type ?? 'text'),
    icon: 'text',
    multiple: Boolean(b.multiple),
    required: Boolean(b.required),
    is_title: false,
    is_description: false,
    is_assignee: false,
    is_photo: false,
    is_pinned: false,
    created_by_type: 'user',
    items: (b.items as FieldOut['items']) ?? null,
  };
  fields.push(f);
  return ok(f);
});
on('DELETE', '/fields/{id}', ({ p }) => {
  const i = fields.findIndex((x) => x.id === p[0]);
  if (i >= 0) fields.splice(i, 1);
  return done();
});
on('GET', '/workspaces/{id}/activities', () =>
  ok(db.activities.slice(-10).reverse()),
);
on('GET', '/workspaces/{id}/cards/search', ({ q }) => {
  const kw = (q.get('keyword') ?? '').toLowerCase();
  const t = q.get('card_type_id');
  return ok(
    db.cards
      .filter(
        (c) =>
          (!t || c.card_type_id === t) &&
          (c.key.toLowerCase().includes(kw) ||
            String(c.data.title ?? '')
              .toLowerCase()
              .includes(kw)),
      )
      .slice(0, 20),
  );
});
on('GET', '/workspaces/{id}/cards/by-key/{key}', ({ p }) => {
  const c = db.cards.find((x) => x.key.toLowerCase() === p[1].toLowerCase());
  return c ? ok(c) : notFound();
});
// Home's feed: issues created and commented on, and the wiki's pages, newest first.
on('GET', '/home/activity', ({ q }) => {
  const name = (id: string | null | undefined) => {
    const p = people.find((x) => x.id === id);
    return p ? `${p.first} ${p.last}` : null;
  };
  const issue = (cardId: string) => db.cards.find((c) => c.id === cardId);
  const base = (cardId: string) => {
    const c = issue(cardId);
    return {
      workspace_id: workspace.id,
      workspace_key: workspace.key_prefix,
      workspace_name: workspace.name,
      title: String(c?.data.title ?? ''),
      card_id: cardId,
      issue_key: c?.key ?? null,
      page_id: null,
      space_key: null,
      space_name: null,
      count: 1,
    };
  };
  const before = q.get('before');
  const app = q.get('app');
  const limit = Number(q.get('limit') ?? 30);
  const spaceId = q.get('space_id');
  const feed = [
    ...(spaceId ? [] : db.cards).map((c) => ({
      ...base(c.id),
      kind: 'issue_created',
      at: c.created_at,
      actor_id: c.created_by ?? null,
      actor_name: name(c.created_by),
    })),
    ...(spaceId ? [] : db.activities)
      .filter((a) => a.type === 'comment' && issue(a.card_id))
      .map((a) => ({
        ...base(a.card_id),
        kind: 'issue_comment',
        at: a.created_at,
        actor_id: a.created_by ?? null,
        actor_name: name(a.created_by),
      })),
    ...wikiFeed(spaceId),
  ]
    .filter(
      (e) => !app || e.kind.startsWith(app === 'wiki' ? 'page_' : 'issue_'),
    )
    .filter((e) => !before || e.at < before)
    .sort((a, b) => b.at.localeCompare(a.at));
  return ok(feed.slice(0, limit));
});
on('GET', '/workspaces/{id}/issues/mine', ({ q }) =>
  ok(
    db.cards.filter((c) => {
      const mine = ([] as unknown[]).concat(c.data.assignee ?? []).includes(ME);
      const finished = c.lists.some((l) => stageOf(c, l.list_id)?.is_completed);
      return mine && (q.get('include_done') === 'true' || !finished);
    }),
  ),
);
on('GET', '/workspaces/{id}/lists/by-slug/{slug}', ({ p }) => {
  const l = db.lists.find((x) => x.slug === p[1]);
  return l ? ok(listDetail(l)) : notFound();
});
on('POST', '/workspaces/{id}/spaces', ({ p, b }) => {
  const s: SpaceOut = {
    id: crypto.randomUUID(),
    workspace_id: p[0],
    name: String(b.name ?? 'Space'),
    icon: String(b.icon ?? 'folder'),
    icon_color: String(b.icon_color ?? 'blue'),
    access_type: String(b.access_type ?? 'public'),
    created_at: new Date().toISOString(),
  };
  db.spaces.push(s);
  return ok(s);
});

// spaces and lists
on('GET', '/spaces/{id}', ({ p }) => {
  const s = db.spaces.find((x) => x.id === p[0]);
  return s ? ok(s) : notFound();
});
on('PATCH', '/spaces/{id}', ({ p, b }) => {
  const s = db.spaces.find((x) => x.id === p[0]);
  if (!s) return notFound();
  Object.assign(s, b);
  return ok(s);
});
on('GET', '/spaces/{id}/grants', () => ok([]));
on('POST', '/spaces/{id}/lists', ({ p, b }) =>
  ok(listDetail(createList(p[0], b))),
);
on('GET', '/lists/{id}', ({ p }) => {
  const l = db.lists.find((x) => x.id === p[0]);
  return l ? ok(listDetail(l)) : notFound();
});
on('PATCH', '/lists/{id}', ({ p, b }) => {
  const l = db.lists.find((x) => x.id === p[0]);
  if (!l) return notFound();
  Object.assign(l, b);
  return ok(listDetail(l));
});
on('POST', '/lists/{id}/cards/search', ({ p, b }) => ok(searchCards(p[0], b)));
on('POST', '/lists/{id}/cards', ({ p, b }) => ok(createCard(p[0], b)));
// releases
type ReleaseRow = {
  id: string;
  workspace_id: string;
  name: string;
  description: string;
  starts_on: string | null;
  due_on: string | null;
  released_at: string | null;
  created_at: string;
};
const day = (n: number) => iso(n).slice(0, 10);
const releaseRows: ReleaseRow[] = [
  {
    id: uid(7001),
    workspace_id: WORKSPACE,
    name: '1.0',
    description: 'First public release.',
    starts_on: day(-40),
    due_on: day(-12),
    released_at: iso(-11),
    created_at: iso(-45),
  },
  {
    id: uid(7002),
    workspace_id: WORKSPACE,
    name: '1.1',
    description: 'Mobile app and reporting.',
    starts_on: day(-10),
    due_on: day(12),
    released_at: null,
    created_at: iso(-12),
  },
  {
    id: uid(7003),
    workspace_id: WORKSPACE,
    name: '1.2',
    description: '',
    starts_on: day(14),
    due_on: day(45),
    released_at: null,
    created_at: iso(-5),
  },
];
/** Which issues are in which release (card id -> release ids). */
const cardReleases = new Map<string, string[]>();
const stageDone = (c: CardOut) =>
  c.lists.some(
    (l) => db.stages.find((s) => s.id === l.list_stage_id)?.is_completed,
  );
const releaseOut = (r: ReleaseRow) => {
  const cards = db.cards.filter((c) => cardReleases.get(c.id)?.includes(r.id));
  return {
    ...r,
    issue_count: cards.length,
    done_count: cards.filter(stageDone).length,
  };
};
// A few issues start out in releases, so the page has something to show.
for (const [i, c] of db.cards.entries()) {
  const done = stageDone(c);
  if (done) cardReleases.set(c.id, [releaseRows[i % 2 === 0 ? 0 : 1].id]);
  else if (i % 3 === 0) cardReleases.set(c.id, [releaseRows[1].id]);
  else if (i % 7 === 0) cardReleases.set(c.id, [releaseRows[2].id]);
}
on('GET', '/workspaces/{id}/releases', () =>
  ok(
    [...releaseRows]
      .sort(
        (a, b) =>
          Number(!!a.released_at) - Number(!!b.released_at) ||
          (a.due_on ?? '9').localeCompare(b.due_on ?? '9'),
      )
      .map(releaseOut),
  ),
);
on('POST', '/workspaces/{id}/releases', ({ p, b }) => {
  const name = String(b.name ?? '').trim();
  if (!name) return bad('name is required');
  if (releaseRows.some((r) => r.name.toLowerCase() === name.toLowerCase()))
    return conflict();
  const r: ReleaseRow = {
    id: crypto.randomUUID(),
    workspace_id: p[0],
    name,
    description: String(b.description ?? ''),
    starts_on: (b.starts_on as string | null) ?? null,
    due_on: (b.due_on as string | null) ?? null,
    released_at: null,
    created_at: new Date().toISOString(),
  };
  releaseRows.push(r);
  return ok(releaseOut(r));
});
on('PATCH', '/releases/{id}', ({ p, b }) => {
  const r = releaseRows.find((x) => x.id === p[0]);
  if (!r) return notFound();
  if (b.name !== undefined) r.name = String(b.name).trim();
  if (b.description !== undefined) r.description = String(b.description);
  r.starts_on = b.clear_starts_on
    ? null
    : ((b.starts_on as string) ?? r.starts_on);
  r.due_on = b.clear_due_on ? null : ((b.due_on as string) ?? r.due_on);
  return ok(releaseOut(r));
});
on('DELETE', '/releases/{id}', ({ p }) => {
  const i = releaseRows.findIndex((x) => x.id === p[0]);
  if (i >= 0) releaseRows.splice(i, 1);
  for (const [k, v] of cardReleases)
    cardReleases.set(
      k,
      v.filter((x) => x !== p[0]),
    );
  return done();
});
on('GET', '/releases/{id}/issues', ({ p }) => {
  const issues = db.cards.filter((c) => cardReleases.get(c.id)?.includes(p[0]));
  return ok({ issues, done: issues.filter(stageDone).map((c) => c.id) });
});
on('POST', '/releases/{id}/ship', ({ p, b }) => {
  const r = releaseRows.find((x) => x.id === p[0]);
  if (!r) return notFound();
  if (b.shipped === false) r.released_at = null;
  else {
    const to = b.carry_over_to as string | null | undefined;
    if (to) {
      for (const c of db.cards) {
        const ids = cardReleases.get(c.id);
        if (!ids?.includes(r.id) || stageDone(c)) continue;
        cardReleases.set(c.id, [...ids.filter((x) => x !== r.id), to]);
      }
    }
    r.released_at ??= new Date().toISOString();
  }
  return ok(releaseOut(r));
});
on('GET', '/cards/{id}/releases', ({ p }) =>
  ok({ release_ids: cardReleases.get(p[0]) ?? [] }),
);
on('PUT', '/cards/{id}/releases', ({ p, b }) => {
  cardReleases.set(p[0], (b.release_ids as string[]) ?? []);
  return ok({ release_ids: cardReleases.get(p[0]) });
});
type ShortcutRow = { id: string; name: string; url: string };
const shortcutRows: ShortcutRow[] = [
  { id: uid(7401), name: 'CI pipeline', url: 'https://ci.example.com/acme' },
];
const webUrl = (u: unknown) =>
  /^https?:\/\/[^\s/]+/i.test(String(u ?? '').trim());
on('GET', '/workspaces/{id}/shortcuts', () => ok(shortcutRows));
on('POST', '/workspaces/{id}/shortcuts', ({ b }) => {
  const name = String(b.name ?? '').trim();
  if (!name) return bad('name is required');
  if (!webUrl(b.url)) return bad('only http and https addresses can be linked');
  const s = { id: crypto.randomUUID(), name, url: String(b.url).trim() };
  shortcutRows.push(s);
  return ok(s);
});
on('PATCH', '/shortcuts/{id}', ({ p, b }) => {
  const s = shortcutRows.find((x) => x.id === p[0]);
  if (!s) return notFound();
  if (b.url !== undefined && !webUrl(b.url))
    return bad('only http and https addresses can be linked');
  if (typeof b.name === 'string' && b.name.trim()) s.name = b.name.trim();
  if (typeof b.url === 'string') s.url = b.url.trim();
  return ok(s);
});
on('DELETE', '/shortcuts/{id}', ({ p }) => {
  const i = shortcutRows.findIndex((x) => x.id === p[0]);
  if (i >= 0) shortcutRows.splice(i, 1);
  return done();
});
type DashRow = {
  id: string;
  workspace_id: string;
  name: string;
  owner_id: string | null;
  widgets: Json[];
  created_at: string;
  updated_at: string;
};
const dashRows: DashRow[] = [
  {
    id: uid(9700),
    workspace_id: WORKSPACE,
    name: 'Sprint health',
    owner_id: ME,
    widgets: starterWidgets({
      open: 'Open issues',
      byStatus: 'By status',
      byComponent: 'By component',
      recent: 'Updated lately',
      goals: 'Goals',
    }).map((w, i) => ({ ...w, id: uid(9710 + i) })),
    created_at: iso(-20),
    updated_at: iso(-2),
  },
];
const withIds = (ws: unknown): Json[] =>
  ((ws as Json[]) ?? []).map((w) => ({
    ...w,
    id: w.id || crypto.randomUUID(),
  }));
on('GET', '/workspaces/{id}/dashboards', () => ok(dashRows));
on('POST', '/workspaces/{id}/dashboards', ({ p, b }) => {
  const name = String(b.name ?? '').trim();
  if (!name) return bad('name is required');
  const now = new Date().toISOString();
  const d: DashRow = {
    id: crypto.randomUUID(),
    workspace_id: p[0],
    name,
    owner_id: null,
    widgets: withIds(b.widgets),
    created_at: now,
    updated_at: now,
  };
  dashRows.push(d);
  return ok(d);
});
on('PATCH', '/dashboards/{id}', ({ p, b }) => {
  const d = dashRows.find((x) => x.id === p[0]);
  if (!d) return notFound();
  if (typeof b.name === 'string' && b.name.trim()) d.name = b.name.trim();
  if (Array.isArray(b.widgets)) d.widgets = withIds(b.widgets);
  return ok(d);
});
on('DELETE', '/dashboards/{id}', ({ p }) => {
  const i = dashRows.findIndex((x) => x.id === p[0]);
  if (i >= 0) dashRows.splice(i, 1);
  return done();
});
on('POST', '/projects/{id}/issues/stats', ({ b }) => {
  const found = issueQuery(String(b.query ?? ''));
  if (!Array.isArray(found)) return found;
  const counts = new Map<string, number>();
  const label = (c: CardOut): (string | null)[] => {
    switch (b.group_by) {
      case 'type':
        return [cardTypes.find((t) => t.id === c.card_type_id)?.name ?? null];
      case 'list':
        return c.lists.map(
          (l) => db.lists.find((x) => x.id === l.list_id)?.name ?? null,
        );
      case 'component':
      case 'release': {
        const ids =
          (b.group_by === 'component' ? cardComponents : cardReleases).get(
            c.id,
          ) ?? [];
        const rows = b.group_by === 'component' ? componentRows : releaseRows;
        const names = ids.map(
          (i) => rows.find((r) => r.id === i)?.name ?? null,
        );
        return names.length ? names : [null];
      }
      default:
        return c.lists.map(
          (l) => db.stages.find((s) => s.id === l.list_stage_id)?.name ?? null,
        );
    }
  };
  for (const c of found)
    for (const l of label(c))
      counts.set(l ?? '', (counts.get(l ?? '') ?? 0) + 1);
  const buckets = [...counts]
    .map(([l, count]) => ({ label: l || null, count }))
    .sort((a, b2) => b2.count - a.count)
    .slice(0, 20);
  return ok({ buckets, total: found.length });
});
type GoalRow = {
  id: string;
  workspace_id: string;
  name: string;
  description: string;
  owner_id: string | null;
  due_date: string | null;
  status: string;
  created_at: string;
  updated_at: string;
};
const goalRows: GoalRow[] = [
  {
    id: uid(7301),
    workspace_id: WORKSPACE,
    name: 'Launch 1.0',
    description: 'Everything customers need on day one.',
    owner_id: uid(2),
    due_date: iso(30).slice(0, 10),
    status: 'on_track',
    created_at: iso(-30),
    updated_at: iso(-2),
  },
  {
    id: uid(7302),
    workspace_id: WORKSPACE,
    name: 'Halve the crash rate',
    description: '',
    owner_id: uid(3),
    due_date: iso(-5).slice(0, 10),
    status: 'at_risk',
    created_at: iso(-60),
    updated_at: iso(-3),
  },
];
const goalCards = new Map<string, string[]>(
  goalRows.map((g, i) => [
    g.id,
    db.cards
      .filter((_, n) => n % 2 === i)
      .slice(0, 6)
      .map((c) => c.id),
  ]),
);
const goalOut = (g: GoalRow) => {
  const cards = db.cards.filter((c) => goalCards.get(g.id)?.includes(c.id));
  const owner = db.members.find((m) => m.user_id === g.owner_id);
  return {
    ...g,
    owner_name: owner ? `${owner.first_name} ${owner.last_name}` : null,
    issue_count: cards.length,
    done_count: cards.filter(stageDone).length,
  };
};
on('GET', '/workspaces/{id}/goals', () => ok(goalRows.map(goalOut)));
on('POST', '/workspaces/{id}/goals', ({ p, b }) => {
  const name = String(b.name ?? '').trim();
  if (!name) return bad('name is required');
  const now = new Date().toISOString();
  const g: GoalRow = {
    id: crypto.randomUUID(),
    workspace_id: p[0],
    name,
    description: String(b.description ?? ''),
    owner_id: (b.owner_id as string | null) ?? null,
    due_date: (b.due_date as string | null) ?? null,
    status: String(b.status ?? 'on_track'),
    created_at: now,
    updated_at: now,
  };
  goalRows.push(g);
  goalCards.set(g.id, []);
  return ok(goalOut(g));
});
on('PATCH', '/goals/{id}', ({ p, b }) => {
  const g = goalRows.find((x) => x.id === p[0]);
  if (!g) return notFound();
  if (typeof b.name === 'string' && b.name.trim()) g.name = b.name.trim();
  if (typeof b.description === 'string') g.description = b.description;
  if (typeof b.status === 'string') g.status = b.status;
  if (b.clear_owner) g.owner_id = null;
  else if (typeof b.owner_id === 'string') g.owner_id = b.owner_id;
  if (b.clear_due_date) g.due_date = null;
  else if (typeof b.due_date === 'string') g.due_date = b.due_date;
  return ok(goalOut(g));
});
on('DELETE', '/goals/{id}', ({ p }) => {
  const i = goalRows.findIndex((x) => x.id === p[0]);
  if (i >= 0) goalRows.splice(i, 1);
  return done();
});
on('GET', '/goals/{id}/issues', ({ p }) => {
  const issues = db.cards.filter((c) => goalCards.get(p[0])?.includes(c.id));
  return ok({ issues, done: issues.filter(stageDone).map((c) => c.id) });
});
on('PUT', '/goals/{id}/issues', ({ p, b }) => {
  goalCards.set(p[0], (b.card_ids as string[]) ?? []);
  return done();
});
type FormRow = {
  id: string;
  list_id: string;
  name: string;
  intro: string;
  card_type_id: string | null;
  questions: {
    slug: string;
    required?: boolean;
    label?: string | null;
    help?: string | null;
  }[];
  enabled: boolean;
  submissions: number;
  created_at: string;
};
const formRows: FormRow[] = [
  {
    id: uid(7201),
    list_id: uid(40),
    name: 'Request something',
    intro: 'Tell us what you need and the team picks it up.',
    card_type_id: null,
    questions: [
      {
        slug: 'description',
        required: false,
        help: 'What should happen, and why?',
      },
    ],
    enabled: true,
    submissions: 3,
    created_at: iso(-20),
  },
];
on('GET', '/lists/{id}/forms', ({ p }) =>
  ok(formRows.filter((f) => f.list_id === p[0])),
);
on('POST', '/lists/{id}/forms', ({ p, b }) => {
  const name = String(b.name ?? '').trim();
  if (!name) return bad('name is required');
  const f: FormRow = {
    id: crypto.randomUUID(),
    list_id: p[0],
    name,
    intro: String(b.intro ?? ''),
    card_type_id: (b.card_type_id as string | null) ?? null,
    questions: (b.questions as FormRow['questions']) ?? [],
    enabled: true,
    submissions: 0,
    created_at: new Date().toISOString(),
  };
  formRows.push(f);
  return ok(f);
});
on('PATCH', '/forms/{id}', ({ p, b }) => {
  const f = formRows.find((x) => x.id === p[0]);
  if (!f) return notFound();
  if (typeof b.name === 'string' && b.name.trim()) f.name = b.name.trim();
  if (typeof b.intro === 'string') f.intro = b.intro;
  if (typeof b.enabled === 'boolean') f.enabled = b.enabled;
  if (Array.isArray(b.questions))
    f.questions = b.questions as FormRow['questions'];
  if (typeof b.card_type_id === 'string') f.card_type_id = b.card_type_id;
  return ok(f);
});
on('DELETE', '/forms/{id}', ({ p }) => {
  const i = formRows.findIndex((x) => x.id === p[0]);
  if (i >= 0) formRows.splice(i, 1);
  return done();
});
on('GET', '/forms/{id}', ({ p }) => {
  const f = formRows.find((x) => x.id === p[0]);
  if (!f) return notFound();
  const typeFields = fields.filter(
    (x) =>
      x.card_type_id === null ||
      x.card_type_id === (f.card_type_id ?? x.card_type_id),
  );
  const title = typeFields.find((x) => x.is_title);
  const asked = f.questions
    .map((q) => ({ q, field: typeFields.find((x) => x.slug === q.slug) }))
    .filter((x) => x.field);
  return ok({
    id: f.id,
    name: f.name,
    intro: f.intro,
    enabled: f.enabled,
    list_name: 'Platform',
    questions: [
      ...(title && !f.questions.some((q) => q.slug === title.slug)
        ? [{ field: title, required: true, label: title.name, help: null }]
        : []),
      ...asked.map(({ q, field }) => ({
        field,
        required: !!q.required || !!field?.is_title,
        label: q.label || field?.name,
        help: q.help ?? null,
      })),
    ],
  });
});
on('POST', '/forms/{id}/submissions', ({ p, b }) => {
  const f = formRows.find((x) => x.id === p[0]);
  if (!f) return notFound();
  const answers = (b.answers ?? {}) as Record<string, unknown>;
  const title = fields.find((x) => x.is_title);
  const summary = title ? answers[title.slug] : null;
  if (!summary) return bad('the summary is required');
  f.submissions += 1;
  const n = db.cards.length + 100;
  return ok({ card_id: crypto.randomUUID(), key: `ACME-${n}` });
});
type ComponentRow = {
  id: string;
  workspace_id: string;
  name: string;
  description: string;
  lead_id: string | null;
  created_at: string;
};
const componentRows: ComponentRow[] = [
  {
    id: uid(7101),
    workspace_id: WORKSPACE,
    name: 'API',
    description: 'Public and internal endpoints',
    lead_id: uid(2),
    created_at: iso(-50),
  },
  {
    id: uid(7102),
    workspace_id: WORKSPACE,
    name: 'Mobile app',
    description: 'iOS and Android clients',
    lead_id: uid(3),
    created_at: iso(-50),
  },
  {
    id: uid(7103),
    workspace_id: WORKSPACE,
    name: 'Website',
    description: '',
    lead_id: null,
    created_at: iso(-40),
  },
];
const cardComponents = new Map<string, string[]>();
for (const [i, c] of db.cards.entries())
  cardComponents.set(c.id, [componentRows[i % 3].id]);
const componentOut = (r: ComponentRow) => {
  const cards = db.cards.filter((c) =>
    cardComponents.get(c.id)?.includes(r.id),
  );
  const lead = db.members.find((m) => m.user_id === r.lead_id);
  return {
    ...r,
    lead_name: lead ? `${lead.first_name} ${lead.last_name}` : null,
    issue_count: cards.length,
    done_count: cards.filter(stageDone).length,
  };
};
on('GET', '/workspaces/{id}/components', () =>
  ok(
    [...componentRows]
      .sort((a, b) => a.name.localeCompare(b.name))
      .map(componentOut),
  ),
);
on('POST', '/workspaces/{id}/components', ({ p, b }) => {
  const name = String(b.name ?? '').trim();
  if (!name) return bad('name is required');
  if (componentRows.some((r) => r.name.toLowerCase() === name.toLowerCase()))
    return conflict();
  const r: ComponentRow = {
    id: crypto.randomUUID(),
    workspace_id: p[0],
    name,
    description: String(b.description ?? ''),
    lead_id: (b.lead_id as string | null) ?? null,
    created_at: new Date().toISOString(),
  };
  componentRows.push(r);
  return ok(componentOut(r));
});
on('PATCH', '/components/{id}', ({ p, b }) => {
  const r = componentRows.find((x) => x.id === p[0]);
  if (!r) return notFound();
  if (typeof b.name === 'string' && b.name.trim()) r.name = b.name.trim();
  if (typeof b.description === 'string') r.description = b.description;
  if (b.clear_lead) r.lead_id = null;
  else if (typeof b.lead_id === 'string') r.lead_id = b.lead_id;
  return ok(componentOut(r));
});
on('DELETE', '/components/{id}', ({ p }) => {
  const i = componentRows.findIndex((x) => x.id === p[0]);
  if (i >= 0) componentRows.splice(i, 1);
  return done();
});
on('GET', '/components/{id}/issues', ({ p }) => {
  const issues = db.cards.filter((c) =>
    cardComponents.get(c.id)?.includes(p[0]),
  );
  return ok({ issues, done: issues.filter(stageDone).map((c) => c.id) });
});
on('GET', '/cards/{id}/components', ({ p }) =>
  ok({ component_ids: cardComponents.get(p[0]) ?? [] }),
);
on('PUT', '/cards/{id}/components', ({ p, b }) => {
  cardComponents.set(p[0], (b.component_ids as string[]) ?? []);
  return ok({ component_ids: cardComponents.get(p[0]) });
});
/** Flow figures for the reports page: a plausible, steady board, made from the day numbers. */
on('GET', '/lists/{id}/metrics', ({ q }) => {
  const days = Math.min(365, Math.max(14, Number(q.get('days') ?? 90) || 90));
  const day = (off: number) => iso(off).slice(0, 10);
  const monday = (off: number) => {
    const d = new Date(`${day(off)}T00:00:00Z`);
    return new Date(d.getTime() - ((d.getUTCDay() + 6) % 7) * 86_400_000)
      .toISOString()
      .slice(0, 10);
  };
  let open = 6;
  const flow = Array.from({ length: days }, (_, i) => {
    const off = i - days + 1;
    const created = (i * 7) % 5 === 0 ? 2 : i % 3 === 0 ? 1 : 0;
    const done = i % 4 === 0 ? 1 : i % 9 === 0 ? 2 : 0;
    open = Math.max(0, open + created - done);
    return { date: day(off), created, done, open };
  });
  const weeks: { week_start: string; done: number; points: number }[] = [];
  for (const f of flow) {
    const w = monday(
      Math.round((Date.parse(f.date) - Date.parse(day(0))) / 86_400_000),
    );
    const last = weeks[weeks.length - 1];
    if (last?.week_start === w) {
      last.done += f.done;
      last.points += f.done * 3;
    } else weeks.push({ week_start: w, done: f.done, points: f.done * 3 });
  }
  const finished = flow
    .filter((f) => f.done > 0)
    .flatMap((f, i) =>
      Array.from({ length: f.done }, (_, k) => ({
        card_id: `demo-${f.date}-${k}`,
        key: `ACME-${100 + i * 2 + k}`,
        title: `Finished issue ${i * 2 + k + 1}`,
        done_on: f.date,
        lead_days: 2 + ((i * 5 + k * 3) % 17),
        cycle_days: 1 + ((i * 3 + k) % 9),
      })),
    )
    .reverse();
  const spread = (v: number[]) => {
    const s = [...v].sort((a, b) => a - b);
    const at = (r: number) =>
      s[Math.min(s.length - 1, Math.ceil(s.length * r) - 1)];
    return s.length
      ? {
          count: s.length,
          median: s[Math.floor(s.length / 2)],
          p85: at(0.85),
          average:
            Math.round((s.reduce((a, b) => a + b, 0) / s.length) * 10) / 10,
        }
      : { count: 0, median: null, p85: null, average: null };
  };
  // Where the open issues stand, layer by layer: the finished ones add up.
  let finishedTotal = 12;
  const cfd = flow.map((f) => {
    finishedTotal += f.done;
    const review = Math.round(f.open * 0.25);
    const doing = Math.round(f.open * 0.35);
    return {
      date: f.date,
      counts: [f.open - review - doing, doing, review, finishedTotal],
    };
  });
  const total = 28;
  const span = 14;
  return ok({
    days,
    statuses: ['To Do', 'In Progress', 'In Review', 'Done'],
    cfd,
    flow,
    weeks,
    lead: spread(finished.map((f) => f.lead_days)),
    cycle: spread(finished.map((f) => f.cycle_days)),
    finished: finished.slice(0, 300),
    sprints: [
      {
        id: 's0',
        name: 'Sprint 1',
        state: 'completed',
        committed: 24,
        done: 21,
        issues: 9,
        issues_done: 8,
      },
      {
        id: 's1',
        name: 'Sprint 2',
        state: 'active',
        committed: total,
        done: 12,
        issues: 8,
        issues_done: 3,
      },
    ],
    burndown: {
      sprint_id: 's1',
      name: 'Sprint 2',
      total,
      days: Array.from({ length: span + 1 }, (_, i) => ({
        date: day(i - 7),
        ideal: Math.round(total * (1 - i / span) * 10) / 10,
        remaining: i <= 7 ? total - Math.round((i / 7) * 16) : null,
      })),
    },
  });
});
on('GET', '/lists/{id}/sprints', ({ p }) =>
  ok(db.sprints.filter((s) => s.list_id === p[0]).map(sprintOut)),
);
on('POST', '/lists/{id}/sprints', ({ p, b }) => {
  const n = db.sprints.filter((s) => s.list_id === p[0]).length + 1;
  const s: SprintOut = {
    id: crypto.randomUUID(),
    list_id: p[0],
    name: String(b.name ?? `Sprint ${n}`),
    goal: (b.goal as string | null) ?? null,
    state: 'future',
    starts_at: null,
    ends_at: null,
    completed_at: null,
    created_at: new Date().toISOString(),
    issue_count: 0,
    done_count: 0,
    points: 0,
  };
  db.sprints.push(s);
  return ok(sprintOut(s));
});
on('GET', '/lists/{id}/views', ({ p }) =>
  ok(db.views.filter((v) => v.list_id === p[0])),
);
on('PATCH', '/views/{id}', ({ p, b }) => {
  const view = db.views.find((v) => v.id === p[0]);
  return view ? ok(Object.assign(view, b, { updated_at: iso(0) })) : notFound();
});
on('PUT', '/lists/{id}/fields', ({ p, b }) => {
  const list = db.lists.find((l) => l.id === p[0]);
  if (!list) return notFound();
  db.listFields[list.id] = b.field_ids as string[];
  return ok(listDetail(list));
});
on('POST', '/lists/{id}/views', ({ p, b }) => {
  const v: ViewOut = {
    id: crypto.randomUUID(),
    list_id: p[0],
    name: String(b.name ?? 'View'),
    type: String(b.type ?? 'board'),
    filters: (b.filters as Json | null) ?? null,
    options: (b.options as Json | null) ?? {},
    created_at: new Date().toISOString(),
    updated_at: new Date().toISOString(),
  };
  db.views.push(v);
  return ok(v);
});
on('GET', '/lists/{id}/groups', () => ok([]));
on('GET', '/lists/{id}/grants', ({ p }) =>
  ok(db.grants.filter((g) => g.list_id === p[0])),
);
on('PUT', '/lists/{id}/grants/{id}', ({ p, b }) => {
  const g = db.grants.find((x) => x.list_id === p[0] && x.user_id === p[1]);
  if (g) g.role = String(b.role);
  else db.grants.push({ list_id: p[0], user_id: p[1], role: String(b.role) });
  return done();
});
on('DELETE', '/lists/{id}/grants/{id}', ({ p }) => {
  db.grants = db.grants.filter(
    (g) => !(g.list_id === p[0] && g.user_id === p[1]),
  );
  return done();
});
on('POST', '/lists/{id}/invites', () =>
  ok({ token: 'demo-invite-token', expires_at: iso(3) }),
);
on('DELETE', '/lists/{id}', ({ p }) => {
  db.lists = db.lists.filter((l) => l.id !== p[0]);
  return done();
});
on('POST', '/lists/{id}/stages', ({ p, b }) => {
  const max = Math.max(
    0,
    ...db.stages.filter((s) => s.list_id === p[0]).map((s) => s.sort_order),
  );
  const s: StageOut = {
    id: crypto.randomUUID(),
    list_id: p[0],
    next: [],
    name: String(b.name ?? 'Stage'),
    color: String(b.color ?? 'grey'),
    is_completed: Boolean(b.is_completed),
    sort_order: max + 100,
  };
  db.stages.push(s);
  return ok(s);
});
on('PUT', '/lists/{id}/stages/order', ({ b }) => {
  (b.ids as string[] | undefined)?.forEach((id, i) => {
    const s = db.stages.find((x) => x.id === id);
    if (s) s.sort_order = (i + 1) * 100;
  });
  return done();
});
on('PUT', '/stages/{id}/transitions', ({ p, b }) => {
  const s = db.stages.find((x) => x.id === p[0]);
  if (!s) return notFound();
  s.next = ((b as { to?: string[] }).to ?? []).filter((x) => x !== s.id);
  return ok(s);
});
on('PATCH', '/stages/{id}', ({ p, b }) => {
  const s = db.stages.find((x) => x.id === p[0]);
  if (!s) return notFound();
  const { wip_limit: limit, ...rest } = b;
  Object.assign(s, rest);
  if (typeof limit === 'number') s.wip_limit = limit > 0 ? limit : null;
  return ok(s);
});
on('DELETE', '/stages/{id}', ({ p }) => {
  db.stages = db.stages.filter((s) => s.id !== p[0]);
  return done();
});

// sprints
on('PATCH', '/sprints/{id}', ({ p, b }) => {
  const s = sprintById(p[0]);
  if (!s) return notFound();
  Object.assign(s, b);
  return ok(sprintOut(s));
});
on('POST', '/sprints/{id}/start', ({ p, b }) => {
  const s = sprintById(p[0]);
  if (!s) return notFound();
  s.state = 'active';
  s.starts_at = (b.starts_at as string | undefined) ?? iso(0);
  s.ends_at = (b.ends_at as string | undefined) ?? iso(14);
  return ok(sprintOut(s));
});
on('POST', '/sprints/{id}/complete', ({ p, b }) => {
  const s = sprintById(p[0]);
  if (!s) return notFound();
  const target = (b.move_to as string | null | undefined) ?? null;
  for (const c of db.cards)
    for (const l of c.lists)
      if (l.sprint_id === s.id && !stageOf(c, l.list_id)?.is_completed)
        l.sprint_id = target;
  s.state = 'completed';
  s.completed_at = new Date().toISOString();
  return ok(sprintOut(s));
});
on('DELETE', '/sprints/{id}', ({ p }) => {
  db.sprints = db.sprints.filter((s) => s.id !== p[0]);
  return done();
});

// cards
on('GET', '/cards/{id}', ({ p }) => {
  const c = card(p[0]);
  return c ? ok(c) : notFound();
});
on('PATCH', '/cards/{id}', ({ p, b }) => {
  const c = card(p[0]);
  if (!c) return notFound();
  if (b.data) c.data = { ...c.data, ...(b.data as Json) };
  if ('parent_id' in b) c.parent_id = (b.parent_id as string | null) ?? null;
  c.updated_at = new Date().toISOString();
  return ok(c);
});
on('GET', '/lists/{id}/files', ({ p }) =>
  ok(
    db.cards
      .filter((c) => c.lists.some((l) => l.list_id === p[0]))
      .slice(0, 4)
      .flatMap((c, i) => [
        {
          id: `demo-file-${i}-a`,
          name: i % 2 ? 'screenshot.png' : 'spec.pdf',
          content_type: i % 2 ? 'image/png' : 'application/pdf',
          size: 180_000 + i * 52_000,
          added_at: iso(-i - 1),
          added_by: 'Alex Rivera',
          card_id: c.id,
          key: c.key,
          title: String((c.data as Record<string, unknown>).title ?? ''),
        },
      ]),
  ),
);
const archived = new Map<
  string,
  { at: string; card: (typeof db.cards)[number] }
>();
on('POST', '/cards/{id}/archive', ({ p }) => {
  const c = db.cards.find((x) => x.id === p[0]);
  if (!c) return notFound();
  archived.set(c.id, { at: new Date().toISOString(), card: c });
  db.cards = db.cards.filter((x) => x.id !== c.id);
  return done();
});
on('POST', '/cards/{id}/restore', ({ p }) => {
  const a = archived.get(p[0]);
  if (!a) return notFound();
  db.cards.push(a.card);
  archived.delete(p[0]);
  return done();
});
on('GET', '/lists/{id}/archived', ({ p }) =>
  ok(
    [...archived.values()]
      .filter((a) => a.card.lists.some((l) => l.list_id === p[0]))
      .map((a) => ({
        card_id: a.card.id,
        key: a.card.key,
        title: String((a.card.data as Record<string, unknown>).title ?? ''),
        stage: 'Done',
        archived_at: a.at,
        archived_by: 'Demo User',
      })),
  ),
);
on('DELETE', '/cards/{id}', ({ p }) => {
  db.cards = db.cards.filter((c) => c.id !== p[0]);
  return done();
});
on('GET', '/cards/{id}/children', ({ p }) =>
  ok(db.cards.filter((c) => c.parent_id === p[0])),
);
const LINK_TYPES = ['blocks', 'duplicates', 'relates', 'clones'];
const linkOut = (l: (typeof db.links)[number], id: string) => {
  const outward = l.source_card_id === id;
  const other = card(outward ? l.target_card_id : l.source_card_id);
  return (
    other && {
      id: l.id,
      link_type: l.link_type,
      direction: outward || l.link_type === 'relates' ? 'outward' : 'inward',
      card: other,
    }
  );
};
on('GET', '/cards/{id}/links', ({ p }) =>
  ok(
    db.links
      .filter((l) => l.source_card_id === p[0] || l.target_card_id === p[0])
      .map((l) => linkOut(l, p[0]))
      .filter(Boolean),
  ),
);
on('POST', '/cards/{id}/links', ({ p, b }) => {
  const type = String(b.link_type);
  const target = String(b.target_id);
  const bad = (error: string): Result => ({ status: 400, data: { error } });
  if (!LINK_TYPES.includes(type)) return bad('unknown link type');
  if (target === p[0]) return bad('an issue cannot be linked to itself');
  if (!card(p[0]) || !card(target)) return notFound();
  const inward = b.direction === 'inward';
  const [source, to] = inward ? [target, p[0]] : [p[0], target];
  const taken = db.links.some(
    (l) =>
      l.link_type === type &&
      ((l.source_card_id === source && l.target_card_id === to) ||
        (l.source_card_id === to && l.target_card_id === source)),
  );
  if (taken) return conflict();
  const l = {
    id: crypto.randomUUID(),
    source_card_id: source,
    target_card_id: to,
    link_type: type,
  };
  db.links.push(l);
  return ok(linkOut(l, p[0]));
});
on('DELETE', '/cards/{id}/links/{linkId}', ({ p }) => {
  const before = db.links.length;
  db.links = db.links.filter(
    (l) =>
      !(
        l.id === p[1] &&
        (l.source_card_id === p[0] || l.target_card_id === p[0])
      ),
  );
  return db.links.length === before ? notFound() : done();
});
on('GET', '/cards/{id}/activities', ({ p }) =>
  ok(
    db.activities
      .filter((a) => a.card_id === p[0])
      .sort((a, b2) => (a.created_at > b2.created_at ? 1 : -1)),
  ),
);
on('POST', '/cards/{id}/activities', ({ p, b }) => {
  const a: ActivityOut = {
    // Like the server: the client may choose the id (it shows the comment before the answer).
    id: typeof b.id === 'string' ? b.id : crypto.randomUUID(),
    card_id: p[0],
    type: String(b.type ?? 'comment'),
    content: (b.content as Json) ?? {},
    created_by: ME,
    created_by_type: 'user',
    created_at: new Date().toISOString(),
  };
  db.activities.push(a);
  return ok(a);
});
on('PATCH', '/activities/{id}', ({ p, b }) => {
  const a = db.activities.find((x) => x.id === p[0]);
  if (!a) return notFound();
  if (b.content) a.content = b.content as Json;
  return ok(a);
});
on('DELETE', '/activities/{id}', ({ p }) => {
  db.activities = db.activities.filter((a) => a.id !== p[0]);
  return done();
});
on('PUT', '/cards/{id}/lists/{id}', ({ p, b }) => {
  const c = card(p[0]);
  if (!c) return notFound();
  // As the server does: dropped at a position, the issues from there move down one place;
  // otherwise the issue goes to the end of the status.
  const stage = String(b.stage_id);
  const others = db.cards
    .filter((x) => x.id !== c.id)
    .flatMap((x) => x.lists)
    .filter((l) => l.list_id === p[1] && l.list_stage_id === stage);
  let at: number;
  if (typeof b.order === 'number') {
    at = b.order;
    for (const l of others) if (l.sort_order >= at) l.sort_order += 1;
  } else at = Math.max(0, ...others.map((l) => l.sort_order)) + 100;
  const link = c.lists.find((l) => l.list_id === p[1]);
  // The move shows in the issue's history, as on the server.
  if (link?.list_stage_id !== stage) {
    const name = (id?: string) =>
      db.stages.find((s) => s.id === id)?.name ?? null;
    db.activities.push({
      id: crypto.randomUUID(),
      card_id: c.id,
      type: 'update',
      content: {
        changes: [
          {
            field: 'status',
            system: true,
            from: name(link?.list_stage_id),
            to: name(stage),
          },
        ],
      },
      created_by: ME,
      created_by_type: 'user',
      created_at: new Date().toISOString(),
    });
  }
  if (link) {
    if (link.list_stage_id !== stage)
      link.stage_since = new Date().toISOString();
    link.list_stage_id = stage;
    link.sort_order = at;
  } else {
    c.lists.push({
      id: crypto.randomUUID(),
      list_id: p[1],
      list_stage_id: stage,
      sort_order: at,
      sprint_id: null,
    });
  }
  return ok(c);
});
// Bringing a board over: statuses that are missing are added, issues land in theirs.
on('POST', '/lists/{id}/import', ({ p, b }) => {
  const listId = p[0];
  const statuses = (b.statuses as { name: string; done?: boolean }[]) ?? [];
  const names = statuses.map((x) => x.name.toLowerCase());
  const fresh =
    !!b.replace_statuses &&
    names.length > 0 &&
    !db.cards.some((c) => c.lists.some((l) => l.list_id === listId));
  if (fresh)
    db.stages = db.stages.filter(
      (x) => x.list_id !== listId || names.includes(x.name.toLowerCase()),
    );
  let added = 0;
  for (const st of statuses) {
    const has = db.stages.some(
      (x) =>
        x.list_id === listId && x.name.toLowerCase() === st.name.toLowerCase(),
    );
    if (has) continue;
    const max = Math.max(
      0,
      ...db.stages.filter((x) => x.list_id === listId).map((x) => x.sort_order),
    );
    db.stages.push({
      id: crypto.randomUUID(),
      list_id: listId,
      next: [],
      name: st.name,
      color: 'grey',
      is_completed: !!st.done,
      sort_order: max + 100,
    });
    added++;
  }
  if (fresh)
    statuses.forEach((st, n) => {
      const x = db.stages.find(
        (y) =>
          y.list_id === listId &&
          y.name.toLowerCase() === st.name.toLowerCase(),
      );
      if (x) {
        x.sort_order = (n + 1) * 100;
        x.is_completed = !!st.done;
      }
    });
  const cards =
    (b.cards as {
      title: string;
      status?: string | null;
      description?: unknown;
    }[]) ?? [];
  for (const c of cards) {
    const stage = db.stages.find(
      (x) =>
        x.list_id === listId &&
        x.name.toLowerCase() === (c.status ?? '').toLowerCase(),
    );
    demoRequest(`/api/v1/lists/${listId}/cards`, {
      method: 'POST',
      body: JSON.stringify({
        data: {
          title: c.title,
          ...(c.description ? { description: c.description } : {}),
        },
        stage_id: stage?.id,
      }),
    });
  }
  return ok({
    cards: cards.length,
    statuses_added: added,
    checklists: 0,
    comments: 0,
  });
});

// Time tracking: an estimate and worklogs per issue; the first issues start with some.
type DemoTime = {
  original: number | null;
  remaining: number | null;
  logs: WorklogOut[];
};
const times = new Map<string, DemoTime>();
const timeOf = (id: string): DemoTime => {
  let t = times.get(id);
  if (!t) times.set(id, (t = { original: null, remaining: null, logs: [] }));
  return t;
};
const timeOut = (id: string) => {
  const t = timeOf(id);
  const logs = [...t.logs].sort((a, b) =>
    b.started_on.localeCompare(a.started_on),
  );
  return {
    original_minutes: t.original,
    remaining_minutes: t.remaining,
    spent_minutes: logs.reduce((n, w) => n + w.minutes, 0),
    worklogs: logs,
  };
};
const demoWorklog = (
  who: number,
  minutes: number,
  ago: number,
  comment: string,
) => {
  const person = people[who];
  return {
    id: crypto.randomUUID(),
    author_id: person.id,
    author_name: `${person.first} ${person.last}`,
    minutes,
    started_on: iso(-ago).slice(0, 10),
    comment,
    created_at: iso(-ago),
  } satisfies WorklogOut;
};
[
  [
    0,
    16 * 60,
    5 * 60,
    [
      [1, 180, 3, 'Reproduced and found the cause'],
      [0, 120, 1, 'Fix and tests'],
    ],
  ],
  [1, 8 * 60, 6 * 60, [[2, 90, 2, 'First draft']]],
  [2, 3 * 8 * 60, 3 * 8 * 60, []],
].forEach(([i, original, remaining, logs]) => {
  const c = db.cards[i as number];
  if (!c) return;
  const t = timeOf(c.id);
  t.original = original as number;
  t.remaining = remaining as number;
  t.logs = (logs as [number, number, number, string][]).map((l) =>
    demoWorklog(...l),
  );
});
on('GET', '/cards/{id}/time', ({ p }) => ok(timeOut(p[0])));
on('PUT', '/cards/{id}/time', ({ p, b }) => {
  const t = timeOf(p[0]);
  t.original =
    typeof b.original_minutes === 'number' ? b.original_minutes : null;
  t.remaining =
    typeof b.remaining_minutes === 'number' ? b.remaining_minutes : null;
  return ok(timeOut(p[0]));
});
on('POST', '/cards/{id}/worklogs', ({ p, b }) => {
  const t = timeOf(p[0]);
  const minutes = Number(b.minutes);
  if (!(minutes >= 1))
    return bad('minutes must be between 1 minute and a week');
  t.logs.push({
    ...demoWorklog(0, minutes, 0, String(b.comment ?? '')),
    author_id: ME,
    started_on:
      typeof b.started_on === 'string' ? b.started_on : iso(0).slice(0, 10),
  });
  if (typeof b.remaining_minutes === 'number')
    t.remaining = b.remaining_minutes;
  else if (t.remaining !== null)
    t.remaining = Math.max(0, t.remaining - minutes);
  return ok(timeOut(p[0]));
});
on('DELETE', '/worklogs/{id}', ({ p }) => {
  for (const [id, t] of times) {
    const w = t.logs.find((x) => x.id === p[0]);
    if (!w) continue;
    t.logs = t.logs.filter((x) => x !== w);
    if (t.remaining !== null) t.remaining += w.minutes;
    return ok(timeOut(id));
  }
  return notFound();
});

// Approvals on service desk requests: who was asked, and what they said.
type Approval = {
  id: string;
  card_id: string;
  approver_id: string;
  requested_by: string | null;
  status: 'pending' | 'approved' | 'declined';
  comment: string;
  created_at: string;
  decided_at: string | null;
};
const approvals: Approval[] = [];
const personName = (id: string | null) => {
  const p = people.find((x) => x.id === id);
  return p ? `${p.first} ${p.last}` : null;
};
const approvalsOut = (cardId: string) =>
  approvals
    .filter((a) => a.card_id === cardId)
    .map((a) => ({
      id: a.id,
      approver_id: a.approver_id,
      approver_name: personName(a.approver_id) ?? '',
      requested_by_name: personName(a.requested_by),
      status: a.status,
      comment: a.comment,
      created_at: a.created_at,
      decided_at: a.decided_at,
    }));
{
  const ask = (
    key: string,
    who: number,
    by: number,
    status: Approval['status'],
    comment = '',
  ) => {
    const c = db.cards.find((x) => x.key === key);
    if (!c) return;
    approvals.push({
      id: crypto.randomUUID(),
      card_id: c.id,
      approver_id: people[who].id,
      requested_by: people[by].id,
      status,
      comment,
      created_at: iso(-2),
      decided_at: status === 'pending' ? null : iso(-1),
    });
  };
  ask('ACME-29', 0, 1, 'pending');
  ask('ACME-29', 2, 1, 'approved', 'Fits the budget for this quarter.');
  ask('ACME-28', 3, 1, 'declined', 'Please try the VPN update first.');
}
on('GET', '/cards/{id}/approvals', ({ p }) => ok(approvalsOut(p[0])));
on('POST', '/cards/{id}/approvals', ({ p, b }) => {
  const who = String(b.approver_id ?? '');
  if (approvals.some((a) => a.card_id === p[0] && a.approver_id === who))
    return conflict();
  approvals.push({
    id: crypto.randomUUID(),
    card_id: p[0],
    approver_id: who,
    requested_by: ME,
    status: 'pending',
    comment: '',
    created_at: iso(0),
    decided_at: null,
  });
  return ok(approvalsOut(p[0]));
});
on('POST', '/approvals/{id}/decision', ({ p, b }) => {
  const a = approvals.find((x) => x.id === p[0]);
  if (!a) return notFound();
  if (a.status !== 'pending') return conflict();
  a.status = b.approved ? 'approved' : 'declined';
  a.comment = String(b.comment ?? '').trim();
  a.decided_at = iso(0);
  return ok(approvalsOut(a.card_id));
});
on('DELETE', '/approvals/{id}', ({ p }) => {
  const a = approvals.find((x) => x.id === p[0]);
  if (!a) return notFound();
  approvals.splice(approvals.indexOf(a), 1);
  return ok(approvalsOut(a.card_id));
});

// Checklists: on issues and one's own, with the counts on the issue kept up to date.
const checklists: ChecklistOut[] = [];
const checklistCounts = (cardId: string | null | undefined) => {
  const c = cardId ? card(cardId) : undefined;
  if (!c) return;
  const items = checklists
    .filter((l) => l.card_id === cardId)
    .flatMap((l) => l.items);
  c.checklist_total = items.length;
  c.checklist_done = items.filter((i) => i.done).length;
};
const listOfItem = (id: string) =>
  checklists.find((l) => l.items.some((i) => i.id === id));
const newChecklist = (cardId: string | null, title: string): ChecklistOut => {
  const l: ChecklistOut = {
    id: crypto.randomUUID(),
    card_id: cardId,
    title,
    sort_order: (checklists.length + 1) * 100,
    items: [],
  };
  checklists.push(l);
  return l;
};
on('GET', '/cards/{id}/checklists', ({ p }) =>
  ok(checklists.filter((l) => l.card_id === p[0])),
);
on('POST', '/cards/{id}/checklists', ({ p, b }) =>
  ok(newChecklist(p[0], String(b.title ?? 'Checklist'))),
);
on('GET', '/me/checklists', () => ok(checklists.filter((l) => !l.card_id)));
on('POST', '/me/checklists', ({ b }) =>
  ok(newChecklist(null, String(b.title ?? 'Tasks'))),
);
on('PATCH', '/checklists/{id}', ({ p, b }) => {
  const l = checklists.find((x) => x.id === p[0]);
  if (!l) return notFound();
  if (typeof b.title === 'string') l.title = b.title;
  return ok(l);
});
on('DELETE', '/checklists/{id}', ({ p }) => {
  const i = checklists.findIndex((x) => x.id === p[0]);
  if (i >= 0) {
    const [gone] = checklists.splice(i, 1);
    checklistCounts(gone.card_id);
  }
  return done();
});
on('POST', '/checklists/{id}/items', ({ p, b }) => {
  const l = checklists.find((x) => x.id === p[0]);
  if (!l) return notFound();
  const item: ChecklistItemOut = {
    id: crypto.randomUUID(),
    checklist_id: l.id,
    text: String(b.text ?? ''),
    done: false,
    done_at: null,
    due_date: (b.due_date as string | null) ?? null,
    assignee_id: (b.assignee_id as string | null) ?? null,
    sort_order: (l.items.length + 1) * 100,
  };
  l.items.push(item);
  checklistCounts(l.card_id);
  return ok(item);
});
on('PUT', '/checklists/{id}/items/order', ({ p, b }) => {
  const l = checklists.find((x) => x.id === p[0]);
  if (!l) return notFound();
  const ids = (b.ids as string[] | undefined) ?? [];
  l.items = ids
    .map((id) => l.items.find((i) => i.id === id))
    .filter((i): i is ChecklistItemOut => !!i)
    .map((i, n) => ({ ...i, sort_order: (n + 1) * 100 }));
  return ok(l);
});
on('PATCH', '/checklist-items/{id}', ({ p, b }) => {
  const l = listOfItem(p[0]);
  const item = l?.items.find((i) => i.id === p[0]);
  if (!l || !item) return notFound();
  if (typeof b.text === 'string') item.text = b.text;
  if (typeof b.done === 'boolean') {
    item.done = b.done;
    item.done_at = b.done ? new Date().toISOString() : null;
  }
  if ('due_date' in b) item.due_date = (b.due_date as string | null) ?? null;
  if ('assignee_id' in b)
    item.assignee_id = (b.assignee_id as string | null) ?? null;
  checklistCounts(l.card_id);
  return ok(item);
});
on('DELETE', '/checklist-items/{id}', ({ p }) => {
  const l = listOfItem(p[0]);
  if (l) {
    l.items = l.items.filter((i) => i.id !== p[0]);
    checklistCounts(l.card_id);
  }
  return done();
});
on('GET', '/me/tasks', ({ q }) => {
  const withDone = q.get('include_done') === 'true';
  const tasks: TaskOut[] = checklists.flatMap((l) => {
    const c = l.card_id ? card(l.card_id) : undefined;
    return l.items
      .filter((i) => (l.card_id ? i.assignee_id === ME : true))
      .filter((i) => withDone || !i.done)
      .map((i) => ({
        ...i,
        checklist_title: l.title,
        card_id: c?.id ?? null,
        card_key: c?.key ?? null,
        card_title: c ? String(c.data.title ?? '') : null,
      }));
  });
  return ok(tasks);
});

// Files on issues, kept per issue like the wiki's.
const cardAttachments = new Map<string, AttachmentOut[]>();
on('GET', '/cards/{id}/attachments', ({ p }) =>
  ok(cardAttachments.get(p[0]) ?? []),
);
on('POST', '/cards/{id}/attachments', ({ p, b }) => {
  const a = demoAttachment(String(b.file_id ?? ''));
  if (!a) return notFound();
  cardAttachments.set(p[0], [
    ...(cardAttachments.get(p[0]) ?? []).filter((x) => x.id !== a.id),
    a,
  ]);
  return ok(a);
});
on('DELETE', '/cards/{id}/attachments/{id}', ({ p }) => {
  cardAttachments.set(
    p[0],
    (cardAttachments.get(p[0]) ?? []).filter((x) => x.id !== p[1]),
  );
  return done();
});
on('DELETE', '/cards/{id}/lists/{id}', ({ p }) => {
  const c = card(p[0]);
  if (c) c.lists = c.lists.filter((l) => l.list_id !== p[1]);
  return done();
});
on('PUT', '/cards/{id}/sprint', ({ p, b }) => {
  const c = card(p[0]);
  const l = c?.lists.find((x) => x.list_id === b.list_id);
  if (!c || !l) return notFound();
  l.sprint_id = (b.sprint_id as string | null | undefined) ?? null;
  return ok(c);
});
// Live editing: the server holds one shared document per field. Here there is nobody to share it
// with, but the editor still starts from it and hands its edits to it.
const b64 = (bytes: Uint8Array) => {
  let s = '';
  for (let i = 0; i < bytes.length; i += 0x8000)
    s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
};
const unb64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
const collabDocs = new Map<string, Y.Doc>();
const collabSync = (key: string, b: Json): Result => {
  let doc = collabDocs.get(key);
  if (!doc && typeof b.seed === 'string') {
    doc = new Y.Doc();
    Y.applyUpdate(doc, unb64(b.seed));
    collabDocs.set(key, doc);
  }
  if (!doc) return ok({ empty: true, state_vector: '', update: '' });
  if (typeof b.update === 'string' && b.update)
    Y.applyUpdate(doc, unb64(b.update));
  const known =
    typeof b.state_vector === 'string' && b.state_vector
      ? unb64(b.state_vector)
      : undefined;
  return ok({
    empty: false,
    state_vector: b64(Y.encodeStateVector(doc)),
    update: b64(Y.encodeStateAsUpdate(doc, known)),
  });
};
on('POST', '/cards/{id}/collab/{id}/sync', ({ p, b }) =>
  collabSync(`${p[0]}/${p[1]}`, b),
);
on('POST', '/pages/{id}/collab/sync', ({ p, b }) =>
  collabSync(`page/${p[0]}`, b),
);
wikiRoutes(on);
extensionRoutes(on);
opsRoutes(on);
adminRoutes(on);
deskRoutes(on, {
  lists: () => db.lists,
  cards: () => db.cards,
  stages: () => db.stages,
  activities: () => db.activities,
  addActivity: (a) => db.activities.push(a),
  createCard,
});
moreRoutes(on, {
  views: () => db.views,
  removeView: (id) => {
    db.views = db.views.filter((v) => v.id !== id);
  },
  cardTypes: () => cardTypes,
});
aiRoutes(on, {
  cards: () => db.cards,
  lists: () => db.lists,
  stages: () => db.stages,
});

// ---- queries, saved filters and assets ----------------------------------------------------

// Two issues already name the services they affect (objects IT-7 and IT-8 of `assets.ts`).
db.cards[0].data.affected_service = [uid(8107)];
db.cards[2].data.affected_service = [uid(8108)];

const nameOf = (id: string) => {
  const p = people.find((x) => x.id === id);
  return p ? [id, `${p.first} ${p.last}`, p.email] : [id];
};
const vals = (v: unknown): string[] =>
  Array.isArray(v)
    ? v.map(String)
    : v === undefined || v === null || v === ''
      ? []
      : [String(v)];

/** An issue's values for a query field, as the demo understands them. */
const issueField: Getter<CardOut> = (c, field) => {
  const f = field.toLowerCase().replace(/\s+/g, ' ');
  const stagesOf = () =>
    c.lists
      .map((l) => db.stages.find((s) => s.id === l.list_stage_id))
      .filter((s) => !!s);
  switch (f) {
    case 'project':
      return [workspace.key_prefix, workspace.name];
    case 'key':
    case 'issue':
      return [c.key];
    case 'type':
    case 'issuetype':
      return [cardTypes.find((t) => t.id === c.card_type_id)?.name ?? ''];
    case 'status':
      return stagesOf().map((s) => s.name);
    case 'statuscategory':
      return stagesOf().map((s) =>
        s.is_completed ? 'done' : s.sort_order <= 100 ? 'to do' : 'in progress',
      );
    case 'list':
    case 'board':
      return c.lists.map(
        (l) => db.lists.find((x) => x.id === l.list_id)?.name ?? '',
      );
    case 'sprint':
      return c.lists
        .map((l) => db.sprints.find((s) => s.id === l.sprint_id)?.name ?? '')
        .filter(Boolean);
    case 'parent':
      return c.parent_id
        ? [db.cards.find((x) => x.id === c.parent_id)?.key ?? '']
        : [];
    case 'created':
      return [c.created_at];
    case 'updated':
      return [c.updated_at];
    case 'creator':
      return c.created_by ? nameOf(c.created_by) : [];
    case 'summary':
    case 'title':
      return vals(c.data.title);
    case 'text':
      return [
        String(c.data.title ?? ''),
        JSON.stringify(c.data.description ?? ''),
      ];
    case 'comment':
      return db.activities
        .filter((a) => a.card_id === c.id && a.type === 'comment')
        .map((a) => JSON.stringify(a.content));
  }
  const fl = fields.find(
    (x) =>
      x.slug === f ||
      x.name.toLowerCase() === f ||
      (f === 'due' && x.slug === 'due_at'),
  );
  if (!fl) return undefined;
  const v = vals(c.data[fl.slug]);
  if (fl.type === 'user') return v.flatMap(nameOf);
  if (fl.type === 'asset')
    return v.flatMap((id) => [id, ...demoObjectNames(id)]);
  return v;
};

function issueQuery(src: string): CardOut[] | Result {
  const p = parseDemo(src, ME);
  if ('message' in p)
    return { status: 400, data: { error: `invalid query: ${p.message}` } };
  const u = unknownField(p, db.cards[0], issueField);
  if (u) return { status: 400, data: { error: `invalid query: ${u.message}` } };
  if (!p.order.length) p.order.push({ field: 'created', desc: true });
  return runDemo(
    db.cards.filter((c) => !c.parent_id || true),
    p,
    issueField,
  );
}

on('POST', '/projects/{id}/issues/query', ({ b }) => {
  const found = issueQuery(String(b.query ?? ''));
  if (!Array.isArray(found)) return found;
  const start = Number(b.start_at ?? 0);
  const limit = Number(b.limit ?? 50);
  return ok({
    issues: found.slice(start, start + limit),
    total: found.length,
    start_at: start,
    limit,
  });
});
on('POST', '/projects/{id}/issues/query/validate', ({ b }) => {
  const p = parseDemo(String(b.query ?? ''), ME);
  const e = 'message' in p ? p : unknownField(p, db.cards[0], issueField);
  return ok({ valid: !e, errors: e ? [e] : [] });
});
on('GET', '/projects/{id}/issues/query/catalog', () => {
  const sys = (
    name: string,
    type: string,
    operators: string[],
    values: string[] = [],
    history = false,
  ) => ({
    name,
    aliases: [],
    source: 'system',
    type,
    operators,
    history,
    sortable: true,
    values,
  });
  const set = ['=', '!=', 'in', 'not in', 'is', 'is not'];
  const ord = ['=', '!=', '<', '<=', '>', '>=', 'in', 'not in'];
  const catalog: QueryCatalogOut = {
    fields: [
      sys(
        'project',
        'project',
        ['=', '!=', 'in', 'not in'],
        [workspace.key_prefix],
      ),
      sys('key', 'key', ord),
      sys(
        'type',
        'type',
        ['=', '!=', 'in', 'not in'],
        cardTypes.map((t) => t.name),
      ),
      sys(
        'status',
        'status',
        set,
        [...new Set(db.stages.map((s) => s.name))],
        true,
      ),
      sys('statusCategory', 'status_category', set, [
        'To Do',
        'In Progress',
        'Done',
      ]),
      sys(
        'list',
        'list',
        set,
        db.lists.map((l) => l.name),
      ),
      sys(
        'sprint',
        'sprint',
        set,
        db.sprints.map((s) => s.name),
        true,
      ),
      sys('created', 'datetime', ord),
      sys('updated', 'datetime', ord),
      sys('text', 'text', ['~', '!~']),
      ...fields.map((f) => ({
        name: f.name,
        aliases: [f.slug],
        source: 'custom',
        type: f.type,
        operators:
          f.type === 'rich'
            ? ['~', '!~']
            : f.type === 'number' || f.type === 'date'
              ? [...ord, 'is', 'is not']
              : ['=', '!=', '~', '!~', 'in', 'not in', 'is', 'is not'],
        history: f.type !== 'rich',
        sortable: f.type !== 'rich',
        values: Array.isArray(f.items)
          ? (f.items as { item: string }[]).map((i) => i.item)
          : [],
      })),
    ],
    statuses: db.stages.map((s) => ({
      id: s.id,
      name: s.name,
      color: s.color,
      is_completed: s.is_completed,
      first: s.sort_order <= 100,
    })),
    issue_types: cardTypes.map((t) => ({
      id: t.id,
      name: t.name,
      icon: t.icon,
      color: t.color,
      title_field: 'title',
      assignee_field: 'assignee',
    })),
    users: people.map((p) => ({
      id: p.id,
      name: `${p.first} ${p.last}`,
      email: p.email,
    })),
    functions: [
      { name: 'currentUser', kind: 'user', signature: 'currentUser()' },
      { name: 'now', kind: 'date', signature: 'now()' },
      { name: 'startOfWeek', kind: 'date', signature: 'startOfWeek([offset])' },
      { name: 'openSprints', kind: 'sprint', signature: 'openSprints()' },
      { name: 'aql', kind: 'asset', signature: 'aql("objectType = Service")' },
    ],
    keywords: [
      'AND',
      'OR',
      'NOT',
      'IN',
      'IS',
      'EMPTY',
      'ORDER BY',
      'ASC',
      'DESC',
      'WAS',
      'CHANGED',
    ],
  };
  return ok(catalog);
});

const savedFilters: SavedFilterOut[] = [
  {
    id: uid(9500),
    project_id: PROJECT,
    name: 'My open issues',
    description: 'Assigned to me and not done, most important first.',
    query:
      'assignee = currentUser() AND statusCategory != Done ORDER BY priority DESC',
    shared: true,
    owner_id: ME,
    owner_name: 'Demo User',
    mine: true,
    favourite: true,
    created_at: iso(-10),
    updated_at: iso(-10),
  },
  {
    id: uid(9501),
    project_id: PROJECT,
    name: 'Bugs this month',
    description: null,
    query: 'type = Bug AND created >= -30d ORDER BY created DESC',
    shared: true,
    owner_id: people[1].id,
    owner_name: `${people[1].first} ${people[1].last}`,
    mine: false,
    favourite: false,
    created_at: iso(-8),
    updated_at: iso(-8),
  },
];
on('GET', '/projects/{id}/filters', () => ok(savedFilters));
on('POST', '/projects/{id}/filters', ({ b }) => {
  const f: SavedFilterOut = {
    id: crypto.randomUUID(),
    project_id: PROJECT,
    name: String(b.name ?? 'Filter'),
    description: (b.description as string) || null,
    query: String(b.query ?? ''),
    shared: !!b.shared,
    owner_id: ME,
    owner_name: 'Demo User',
    mine: true,
    favourite: false,
    created_at: new Date().toISOString(),
    updated_at: new Date().toISOString(),
  };
  savedFilters.push(f);
  return ok(f);
});
const filterById = (id: string) => savedFilters.find((f) => f.id === id);
on('PATCH', '/filters/{id}', ({ p, b }) => {
  const f = filterById(p[0]);
  if (!f) return notFound();
  for (const k of ['name', 'description', 'query', 'shared'] as const)
    if (b[k] !== undefined) (f as unknown as Record<string, unknown>)[k] = b[k];
  return ok(f);
});
on('DELETE', '/filters/{id}', ({ p }) => {
  const i = savedFilters.findIndex((f) => f.id === p[0]);
  if (i >= 0) savedFilters.splice(i, 1);
  return done();
});
on('PUT', '/filters/{id}/favourite', ({ p }) => {
  const f = filterById(p[0]);
  if (f) f.favourite = true;
  return f ? ok(f) : notFound();
});
on('DELETE', '/filters/{id}/favourite', ({ p }) => {
  const f = filterById(p[0]);
  if (f) f.favourite = false;
  return f ? ok(f) : notFound();
});

assetRoutes(on, (objectId) =>
  db.cards
    .filter((c) => vals(c.data.affected_service).includes(objectId))
    .map((c) => ({
      id: c.id,
      key: c.key,
      title: String(c.data.title ?? ''),
      field_name: 'Affected service',
    })),
);
on('GET', '/version', () => ok({ version: 'demo', update: null }));
on('GET', '/watchers', () => ok([]));
on('GET', '/watchers/is-watching', () => ok({ watching: false }));

// notifications
on('GET', '/notifications', ({ q }) => {
  const read = q.get('is_read');
  const limit = Number(q.get('limit') ?? 50);
  const from = (Number(q.get('page') ?? 1) - 1) * limit;
  return ok(
    db.notifications
      .filter((n) => read === null || n.is_read === (read === 'true'))
      .sort((a, b2) => (a.created_at < b2.created_at ? 1 : -1))
      .slice(from, from + limit),
  );
});
on('POST', '/notifications/read-all', () => {
  db.notifications.forEach((n) => (n.is_read = true));
  return done();
});
on('POST', '/notifications/{id}/read', ({ p }) => {
  const n = db.notifications.find((x) => x.id === p[0]);
  if (n) n.is_read = true;
  return done();
});

// administration
on('GET', '/admin/overview', () =>
  ok({
    config: {
      email_enabled: false,
      email_verification_required: false,
      mfa_available: true,
      registration_enabled: true,
      scheduler: true,
      shared_rate_limit: false,
      sso_providers: [],
      storage: 'local',
      version: 'demo',
    },
    counts: {
      active_sessions: 1,
      admins: 1,
      api_tokens: 0,
      automations_enabled: 0,
      cards: db.cards.length,
      comments: db.activities.length,
      file_bytes: 0,
      files: 0,
      lists: db.lists.length,
      projects: db.projects.length,
      users: people.length,
      users_disabled: 0,
      users_with_mfa: 0,
      users_with_passkeys: 0,
      workspaces: db.workspaces.length,
    },
  }),
);
on('GET', '/admin/users', () =>
  ok({
    total: people.length,
    users: people.map((p, i) => ({
      id: p.id,
      email: p.email,
      first_name: p.first,
      last_name: p.last,
      created_at: iso(-60 + i),
      last_active_at: iso(-i),
      disabled: false,
      locked: false,
      has_password: true,
      is_instance_admin: i === 0,
      can_create_workspaces: false,
      mfa_enabled: false,
      passkeys: 0,
      projects: 1,
      sso: [],
    })),
  }),
);
// Made-up but steady numbers for the admin overview: a working week shape over 30 days.
const demoDays = () =>
  Array.from({ length: 30 }, (_, i) => {
    const d = new Date(Date.now() - (29 - i) * 86_400_000);
    const weekend = d.getUTCDay() === 0 || d.getUTCDay() === 6;
    const k = weekend ? 0.2 : 1;
    return {
      day: d.toISOString().slice(0, 10),
      signups: i % 9 === 0 ? 1 : 0,
      active_users: Math.round((3 + (i % 4)) * k),
      issues_created: Math.round((2 + ((i * 7) % 5)) * k),
      comments: Math.round((4 + ((i * 5) % 7)) * k),
      page_edits: Math.round((1 + ((i * 3) % 6)) * k),
    };
  });
on('GET', '/admin/insights', () =>
  ok({
    days: demoDays(),
    active_7d: people.length,
    active_30d: people.length,
    workspaces: [
      {
        id: uid(1),
        name: 'Acme',
        key_prefix: 'ACME',
        members: people.length,
        issues: 24,
        issues_recent: 9,
      },
    ],
  }),
);
on('GET', '/admin/system', () =>
  ok({
    version: 'demo',
    started_at: iso(-1),
    database_version: '17.2',
    database_bytes: 48 * 1024 ** 2,
    database_connections: 6,
    migrations: [
      {
        version: 31,
        description: 'stage transitions',
        installed_on: iso(-1),
        success: true,
        millis: 12,
      },
      {
        version: 30,
        description: 'page numbers',
        installed_on: iso(-1),
        success: true,
        millis: 18,
      },
      {
        version: 29,
        description: 'workspace creation',
        installed_on: iso(-1),
        success: true,
        millis: 9,
      },
    ],
    migrations_total: 30,
    data_migrations: [],
    email_enabled: false,
    storage: 'local',
    scheduler: true,
    shared_rate_limit: false,
    mfa_available: true,
    sso_providers: [],
    ai_enabled: false,
    registration_enabled: true,
  }),
);
on('GET', '/admin/users/{id}', () =>
  ok({
    memberships: [
      {
        project_id: uid(1),
        project_name: 'Acme',
        role: 'member',
        restricted: false,
        workspaces: ['Acme'],
      },
    ],
    sessions: [
      {
        id: uid(2),
        created_at: iso(-1),
        expires_at: iso(29),
        user_agent: 'Firefox on Linux',
      },
    ],
    api_tokens: 0,
    issues_created: 7,
    comments: 12,
    page_edits: 3,
  }),
);
on('DELETE', '/admin/users/{id}/sessions', () => done());
let workspaceCreation: string | null = null;
const policy = () =>
  ok({
    workspace_creation: workspaceCreation ?? 'admins',
    workspace_creation_default: 'admins',
    workspace_creation_set: workspaceCreation !== null,
  });
on('GET', '/admin/policy', policy);
on('PUT', '/admin/policy', ({ b }) => {
  workspaceCreation = (b as { workspace_creation: string | null })
    .workspace_creation;
  return policy();
});
on('GET', '/admin/projects', () =>
  ok([
    {
      id: PROJECT,
      name: project.name,
      owner_email: 'demo@example.com',
      created_at: project.created_at,
      members: members.length,
      workspaces: db.workspaces.length,
      cards: db.cards.length,
      file_bytes: 0,
    },
  ]),
);
on('GET', '/admin/audit', () =>
  ok([
    {
      id: 3,
      at: iso(-1, 10),
      action: 'user.sign_in',
      actor_email: 'demo@example.com',
      target: null,
      detail: {},
    },
    {
      id: 2,
      at: iso(-3, 16),
      action: 'branding.update',
      actor_email: 'demo@example.com',
      target: null,
      detail: {},
    },
    {
      id: 1,
      at: iso(-60, 9),
      action: 'user.create',
      actor_email: null,
      target: 'demo@example.com',
      detail: {},
    },
  ]),
);

// ---- entry point --------------------------------------------------------------------------

/** Has the demo an answer of its own for this call? Ids in `path` may be anything. */
export const demoAnswers = (method: string, path: string) =>
  routes.some(([m, re]) => m === method && re.test(path));

/** Answers an API request from the in-memory data. Unknown writes succeed without effect. */
export function demoRequest(
  url: string,
  options: RequestInit = {},
): Result | Promise<Result> {
  const [rawPath, query = ''] = url.split('?');
  const path = rawPath.replace(/^\/api\/v1/, '');
  const method = (options.method ?? 'GET').toUpperCase();
  // An upload: the file stays in memory, so it shows up like a stored one.
  const upload = /^\/projects\/([^/]+)\/files$/.exec(path);
  if (method === 'POST' && upload && options.body instanceof FormData) {
    const file = options.body.get('file');
    if (!(file instanceof File))
      return { status: 400, data: { error: 'no file' } };
    return ok(demoStoreFile(upload[1], file));
  }
  // A logo: the picture stays in memory.
  const logo = /^\/logos\/([^/]+)\/([^/]+)$/.exec(path);
  if (method === 'PUT' && logo && options.body instanceof Blob)
    return ok(demoPutLogo(logo[1], logo[2], options.body));
  // A shape library of the diagram editor is added from a file.
  if (
    method === 'POST' &&
    path === '/admin/shape-libraries' &&
    options.body instanceof Blob
  ) {
    const name = new URLSearchParams(query).get('name') ?? 'Shapes';
    const body = options.body;
    return demoAddLibrary(name, body).then((lib): Result =>
      lib ? ok(lib) : { status: 400, data: { error: 'not a library' } },
    );
  }
  let b: Json = {};
  if (typeof options.body === 'string') {
    try {
      b = JSON.parse(options.body) as Json;
    } catch {
      b = {};
    }
  }
  for (const [m, re, handler] of routes) {
    if (m !== method) continue;
    const hit = re.exec(path);
    if (hit)
      return handler({ p: hit.slice(1), q: new URLSearchParams(query), b });
  }
  if (method === 'GET') return notFound();
  return done();
}
