// Operations in the demo: alerts, incidents, on-call schedules and their settings, in memory.
import type {
  AlertLogOut,
  AlertOut,
  EscalationOut,
  IncidentOut,
  IncidentUpdateOut,
  OpsIntegrationOut,
  ScheduleOut,
  Shift,
  StepBody,
  TeamOut,
} from '../api/generated/model';
import { bad, done, notFound, now, ok, type Json, type On } from './http';
import { ME, WORKSPACE, people, uid } from './seed';

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const ago = (hours: number) =>
  new Date(Date.now() - hours * HOUR).toISOString();
const id = () => crypto.randomUUID();
const person = (i: number) => people[i].id;
const str = (v: unknown, fallback = '') =>
  typeof v === 'string' ? v : fallback;
const optional = (v: unknown) => (typeof v === 'string' && v ? v : null);
const PAGE = 50;

function page<T>(rows: T[], q: URLSearchParams) {
  const size = Number(q.get('limit') ?? PAGE);
  const first = (Number(q.get('page') ?? 1) - 1) * size;
  return rows.slice(first, first + size);
}

function remove(rows: { id: string }[], at: string) {
  const i = rows.findIndex((x) => x.id === at);
  if (i >= 0) rows.splice(i, 1);
  return done();
}

type Schedule = Omit<ScheduleOut, 'on_call' | 'next_handover'>;

/** Who is on call from `from` to `to`: the last rotation decides, an override replaces it. */
function shifts(s: Schedule, from: number, to: number): Shift[] {
  const rotation = s.rotations.at(-1);
  const cuts = new Set([from, to]);
  const start = rotation ? Date.parse(rotation.starts_at) : from;
  const length = (rotation?.length_minutes ?? 0) * 60_000;
  if (rotation && length > 0)
    for (let t = start; t < to; t += length) if (t > from) cuts.add(t);
  for (const o of s.overrides)
    for (const t of [Date.parse(o.starts_at), Date.parse(o.ends_at)])
      if (t > from && t < to) cuts.add(t);
  const points = [...cuts].sort((a, b) => a - b);
  return points.slice(0, -1).map((a, i) => {
    const over = s.overrides.find(
      (o) => Date.parse(o.starts_at) <= a && a < Date.parse(o.ends_at),
    );
    const turn = length > 0 ? Math.floor((a - start) / length) : 0;
    const crew = rotation?.participants ?? [];
    const regular = a >= start && crew.length ? [crew[turn % crew.length]] : [];
    return {
      starts_at: new Date(a).toISOString(),
      ends_at: new Date(points[i + 1]).toISOString(),
      overridden: !!over,
      user_ids: over ? [over.user_id] : regular,
    };
  });
}

const scheduleOut = (s: Schedule): ScheduleOut => {
  const [current, next] = shifts(s, Date.now(), Date.now() + 30 * DAY);
  return {
    ...s,
    on_call: current?.user_ids ?? [],
    next_handover: next?.starts_at ?? null,
  };
};

type Incident = IncidentOut & {
  stakeholder_ids: string[];
  updates: IncidentUpdateOut[];
};

export function opsRoutes(on: On) {
  const teams: TeamOut[] = [
    {
      id: uid(7000),
      name: 'SRE',
      member_ids: [ME, person(1), person(3), person(4)],
    },
  ];

  const weekly = (n: number, name: string, who: number[]): Schedule => ({
    id: uid(n),
    name,
    team_id: uid(7000),
    overrides: [],
    rotations: [
      {
        id: id(),
        name: 'Weekly',
        length_minutes: 7 * 24 * 60,
        participants: who.map(person),
        starts_at: ago(72),
        ends_at: null,
      },
    ],
  });
  const schedules: Schedule[] = [
    weekly(7001, 'SRE primary', [3, 4, 1]),
    weekly(7002, 'SRE secondary', [1, 2]),
  ];
  schedules[0].overrides.push({
    id: id(),
    user_id: person(2),
    starts_at: new Date(Date.now() + 3 * DAY).toISOString(),
    ends_at: new Date(Date.now() + 3 * DAY + 14 * HOUR).toISOString(),
  });

  const escalations: EscalationOut[] = [
    {
      id: uid(7100),
      name: 'Page the SRE team',
      repeat_count: 2,
      repeat_after_minutes: 30,
      steps: [
        { delay_minutes: 0, target_type: 'schedule', target_id: uid(7001) },
        { delay_minutes: 10, target_type: 'schedule', target_id: uid(7002) },
        { delay_minutes: 20, target_type: 'team', target_id: uid(7000) },
      ],
    },
  ];

  const integrations: OpsIntegrationOut[] = [
    {
      id: uid(7200),
      name: 'Prometheus',
      enabled: true,
      default_priority: 'P3',
      team_id: uid(7000),
      escalation_id: uid(7100),
      token_prefix: 'wk_demo_pro',
      last_used_at: ago(0.05),
    },
  ];

  const logs = new Map<string, AlertLogOut[]>();
  const log = (alert: string, kind: string, message = '', actor?: string) =>
    logs.set(alert, [
      ...(logs.get(alert) ?? []),
      { id: id(), kind, message, actor_id: actor ?? null, created_at: now() },
    ]);

  const alerts: AlertOut[] = [];
  const addAlert = (a: Partial<AlertOut> & { message: string }): AlertOut => {
    const number = alerts.length + 1;
    const at = a.created_at ?? now();
    const made: AlertOut = {
      id: uid(7300 + number),
      workspace_id: WORKSPACE,
      number,
      alias: `demo-${number}`,
      description: '',
      details: {},
      entity: '',
      source: 'manual',
      priority: 'P3',
      status: 'open',
      tags: [],
      occurrences: 1,
      team_id: uid(7000),
      escalation_id: uid(7100),
      created_at: at,
      updated_at: at,
      last_occurred_at: at,
      ...a,
    };
    alerts.push(made);
    log(made.id, 'created', made.message);
    return made;
  };

  addAlert({
    message: 'Checkout API error rate above 5%',
    source: 'prometheus',
    entity: 'checkout-api',
    priority: 'P1',
    description:
      'More than one in twenty checkout requests failed for 5 minutes.',
    tags: ['checkout', 'production'],
    created_at: ago(0.4),
  });
  addAlert({
    message: 'Disk 92% full on db-2',
    source: 'prometheus',
    entity: 'db-2',
    priority: 'P2',
    occurrences: 5,
    acknowledged_at: ago(0.2),
    acknowledged_by: person(1),
    created_at: ago(1.5),
  });
  addAlert({
    message: 'Certificate for status.acme.example expires in 7 days',
    source: 'blackbox',
    entity: 'status.acme.example',
    created_at: ago(3),
  });
  addAlert({
    message: 'Queue backlog growing: email-worker',
    source: 'prometheus',
    entity: 'email-worker',
    created_at: ago(5),
  });
  addAlert({
    message: 'Nightly report job took 2h 14m',
    source: 'grafana',
    entity: 'reports',
    priority: 'P4',
    snoozed_until: new Date(Date.now() + 4 * HOUR).toISOString(),
    created_at: ago(9),
  });

  const incidents: Incident[] = [];
  const note = (
    i: Incident,
    kind: string,
    message: string,
    author = ME,
    at = now(),
  ) => {
    i.updates.push({
      id: id(),
      kind,
      message,
      author_id: author,
      created_at: at,
    });
    i.updated_at = at;
  };
  const openIncident = (b: Json, author = ME): Incident => {
    const number = incidents.length + 1;
    const made: Incident = {
      id: uid(7500 + number),
      workspace_id: WORKSPACE,
      number,
      title: str(b.title, 'Incident'),
      description: str(b.description),
      priority: str(b.priority, 'P2'),
      status: 'open',
      commander_id: optional(b.commander_id) ?? author,
      created_by: author,
      created_at: now(),
      updated_at: now(),
      alert_count: 0,
      stakeholder_ids: [],
      updates: [],
    };
    incidents.push(made);
    note(made, 'created', made.title, author);
    return made;
  };
  const link = (i: Incident, a: AlertOut) => {
    a.incident_id = i.id;
    note(i, 'alert', `Alert #${a.number}: ${a.message}`);
    log(a.id, 'incident', `#${i.number}`, ME);
  };

  const first = openIncident(
    {
      title: 'Checkout failing for some card payments',
      description:
        'About 8% of card payments fail at checkout since this morning.',
      priority: 'P1',
    },
    person(1),
  );
  first.stakeholder_ids = [ME, person(2)];
  link(first, alerts[0]);
  note(
    first,
    'update',
    'The payment provider times out; failing over to the second provider.',
    person(1),
  );
  // It started a while ago, not the moment the demo was opened.
  first.created_at = ago(0.35);
  first.updates.forEach((u, i) => (u.created_at = ago(0.35 - i * 0.1)));

  const incidentOut = (i: Incident): IncidentOut => ({
    ...i,
    alert_count: alerts.filter((a) => a.incident_id === i.id).length,
  });
  const incidentDetail = (i: Incident) => ({
    ...i,
    ...incidentOut(i),
    alerts: alerts.filter((a) => a.incident_id === i.id),
  });
  const alertDetail = (a: AlertOut) => ({
    ...a,
    incident_number:
      incidents.find((i) => i.id === a.incident_id)?.number ?? null,
    log: logs.get(a.id) ?? [],
  });

  const base = '/workspaces/{id}/ops';
  on('GET', `${base}/alerts`, ({ q }) => {
    const status = q.get('status') ?? 'open';
    const priorities = q.get('priority')?.split(',');
    const text = (q.get('q') ?? '').toLowerCase();
    const team = q.get('team');
    const found = alerts
      .filter((a) =>
        status === 'all'
          ? true
          : status === 'unacknowledged'
            ? a.status === 'open' && !a.acknowledged_at
            : a.status === status,
      )
      .filter((a) => !priorities || priorities.includes(a.priority))
      .filter((a) => !team || a.team_id === team)
      .filter((a) =>
        `${a.message} ${a.entity} ${a.source}`.toLowerCase().includes(text),
      )
      .sort(
        (a, b) =>
          a.priority.localeCompare(b.priority) ||
          b.created_at.localeCompare(a.created_at),
      );
    return ok({ alerts: page(found, q), total: found.length });
  });
  on('POST', `${base}/alerts`, ({ b }) => {
    if (!str(b.message).trim()) return bad('message is required');
    return ok(
      addAlert({
        message: str(b.message),
        description: str(b.description),
        priority: str(b.priority, 'P3'),
        team_id: optional(b.team_id),
        escalation_id: optional(b.escalation_id),
      }),
    );
  });
  const oneAlert = (a: AlertOut | undefined) =>
    a ? ok(alertDetail(a)) : notFound();
  on('GET', `${base}/alerts/by-number/{n}`, ({ p }) =>
    oneAlert(alerts.find((x) => x.number === Number(p[1]))),
  );
  on('GET', '/ops/alerts/{id}', ({ p }) =>
    oneAlert(alerts.find((x) => x.id === p[0])),
  );
  /** A change to one alert, noted in its log. */
  const change = (
    method: string,
    path: string,
    apply: (a: AlertOut, b: Json) => void,
  ) =>
    on(method, path, ({ p, b }) => {
      const a = alerts.find((x) => x.id === p[0]);
      if (a) {
        apply(a, b);
        a.updated_at = now();
      }
      return oneAlert(a);
    });
  change('PATCH', '/ops/alerts/{id}', (a, b) => {
    if (typeof b.priority === 'string') {
      a.priority = b.priority;
      log(a.id, 'priority', b.priority, ME);
    }
    if ('owner_id' in b) {
      a.owner_id = optional(b.owner_id);
      log(a.id, 'assigned', '', ME);
    }
    if ('team_id' in b) a.team_id = optional(b.team_id);
  });
  change('POST', '/ops/alerts/{id}/acknowledge', (a) => {
    a.acknowledged_at = now();
    a.acknowledged_by = ME;
    log(a.id, 'acknowledged', '', ME);
  });
  change('POST', '/ops/alerts/{id}/unacknowledge', (a) => {
    a.acknowledged_at = null;
    a.acknowledged_by = null;
    log(a.id, 'unacknowledged', '', ME);
  });
  change('POST', '/ops/alerts/{id}/close', (a) => {
    a.status = 'closed';
    a.closed_at = now();
    a.closed_by = ME;
    log(a.id, 'closed', '', ME);
  });
  change('POST', '/ops/alerts/{id}/snooze', (a, b) => {
    a.snoozed_until = str(
      b.until,
      new Date(Date.now() + Number(b.minutes ?? 60) * 60_000).toISOString(),
    );
    log(a.id, 'snoozed', '', ME);
  });
  change('POST', '/ops/alerts/{id}/notes', (a, b) =>
    log(a.id, 'note', str(b.text ?? b.message), ME),
  );
  on('POST', '/ops/alerts/{id}/incident', ({ p }) => {
    const a = alerts.find((x) => x.id === p[0]);
    if (!a) return notFound();
    const i = openIncident({ title: a.message, priority: a.priority });
    link(i, a);
    return ok(incidentDetail(i));
  });

  on('GET', `${base}/incidents`, ({ q }) => {
    const status = q.get('status');
    const found = incidents
      .filter((i) => !status || status === 'all' || i.status === status)
      .sort((a, b) => b.number - a.number);
    return ok(page(found, q).map(incidentOut));
  });
  on('POST', `${base}/incidents`, ({ b }) =>
    str(b.title).trim()
      ? ok(incidentDetail(openIncident(b)))
      : bad('title is required'),
  );
  on('GET', `${base}/incidents/by-number/{n}`, ({ p }) => {
    const i = incidents.find((x) => x.number === Number(p[1]));
    return i ? ok(incidentDetail(i)) : notFound();
  });
  const incident = (
    method: string,
    path: string,
    apply: (i: Incident, b: Json) => void,
  ) =>
    on(method, path, ({ p, b }) => {
      const i = incidents.find((x) => x.id === p[0]);
      if (!i) return notFound();
      apply(i, b);
      return ok(incidentDetail(i));
    });
  incident('GET', '/ops/incidents/{id}', () => {});
  incident('PATCH', '/ops/incidents/{id}', (i, b) => {
    for (const key of ['title', 'description', 'priority'] as const) {
      const value = b[key];
      if (typeof value === 'string') i[key] = value;
    }
    if ('commander_id' in b) i.commander_id = optional(b.commander_id);
    if ('card_id' in b) i.card_id = optional(b.card_id);
    if (typeof b.status === 'string') {
      i.status = b.status;
      i.resolved_at = b.status === 'open' ? null : now();
      note(i, 'status', b.status);
    }
  });
  incident('POST', '/ops/incidents/{id}/updates', (i, b) =>
    note(i, 'update', str(b.text ?? b.message)),
  );
  incident('PUT', '/ops/incidents/{id}/stakeholders', (i, b) => {
    i.stakeholder_ids = (b.user_ids as string[] | undefined) ?? [];
  });
  incident('POST', '/ops/incidents/{id}/alerts', (i, b) => {
    const a = alerts.find((x) => x.id === b.alert_id);
    if (a) link(i, a);
  });
  incident('POST', '/ops/incidents/{id}/postmortem', (i) =>
    note(i, 'postmortem', 'Post-incident review'),
  );

  on('GET', `${base}/teams`, () => ok(teams));
  on('POST', `${base}/teams`, ({ b }) => {
    const t = { id: id(), name: str(b.name), member_ids: [] };
    teams.push(t);
    return ok(t);
  });
  on('PATCH', '/ops/teams/{id}', ({ p, b }) => {
    const t = teams.find((x) => x.id === p[0]);
    if (t && typeof b.name === 'string') t.name = b.name;
    return done();
  });
  on('PUT', '/ops/teams/{id}/members', ({ p, b }) => {
    const t = teams.find((x) => x.id === p[0]);
    if (t) t.member_ids = (b.user_ids as string[] | undefined) ?? [];
    return done();
  });
  on('DELETE', '/ops/teams/{id}', ({ p }) => remove(teams, p[0]));

  /** A change to one schedule, answered with its current state. */
  const schedule = (
    method: string,
    path: string,
    apply: (s: Schedule, b: Json) => void,
  ) =>
    on(method, path, ({ p, b }) => {
      const s = schedules.find((x) => x.id === p[0]);
      if (!s) return notFound();
      apply(s, b);
      return ok(scheduleOut(s));
    });
  on('GET', `${base}/schedules`, () => ok(schedules.map(scheduleOut)));
  on('POST', `${base}/schedules`, ({ b }) => {
    const s: Schedule = {
      id: id(),
      name: str(b.name),
      team_id: optional(b.team_id),
      rotations: [],
      overrides: [],
    };
    schedules.push(s);
    return ok(scheduleOut(s));
  });
  schedule('GET', '/ops/schedules/{id}', () => {});
  schedule('PATCH', '/ops/schedules/{id}', (s, b) => {
    if (typeof b.name === 'string') s.name = b.name;
    if ('team_id' in b) s.team_id = optional(b.team_id);
  });
  on('DELETE', '/ops/schedules/{id}', ({ p }) => remove(schedules, p[0]));
  on('GET', '/ops/schedules/{id}/timeline', ({ p, q }) => {
    const s = schedules.find((x) => x.id === p[0]);
    if (!s) return notFound();
    const from = Date.parse(q.get('from') ?? now());
    const to = Date.parse(q.get('to') ?? '') || from + 14 * DAY;
    return ok(shifts(s, from, to));
  });
  schedule('POST', '/ops/schedules/{id}/overrides', (s, b) =>
    s.overrides.push({
      id: id(),
      user_id: str(b.user_id, ME),
      starts_at: str(b.starts_at, now()),
      ends_at: str(b.ends_at, now()),
    }),
  );
  on('DELETE', '/ops/overrides/{id}', ({ p }) => {
    for (const s of schedules)
      s.overrides = s.overrides.filter((o) => o.id !== p[0]);
    return done();
  });
  const rotationOf = (b: Json, at: string) => ({
    id: at,
    name: str(b.name, 'Rotation'),
    length_minutes: Number(b.length_minutes ?? 7 * 24 * 60),
    participants: (b.participants as string[] | undefined) ?? [],
    starts_at: str(b.starts_at, now()),
    ends_at: optional(b.ends_at),
  });
  schedule('POST', '/ops/schedules/{id}/rotations', (s, b) =>
    s.rotations.push(rotationOf(b, id())),
  );
  on('PUT', '/ops/rotations/{id}', ({ p, b }) => {
    for (const s of schedules)
      s.rotations = s.rotations.map((r) =>
        r.id === p[0] ? rotationOf(b, r.id) : r,
      );
    return done();
  });
  on('DELETE', '/ops/rotations/{id}', ({ p }) => {
    for (const s of schedules)
      s.rotations = s.rotations.filter((r) => r.id !== p[0]);
    return done();
  });
  on('GET', `${base}/on-call`, () =>
    ok(
      schedules.map((s) => ({
        schedule_id: s.id,
        schedule_name: s.name,
        user_ids: scheduleOut(s).on_call,
      })),
    ),
  );

  const escalationOf = (b: Json, at: string): EscalationOut => ({
    id: at,
    name: str(b.name),
    repeat_count: Number(b.repeat_count ?? 0),
    repeat_after_minutes: (b.repeat_after_minutes as number | null) ?? null,
    steps: (b.steps as StepBody[] | undefined) ?? [],
  });
  on('GET', `${base}/escalations`, () => ok(escalations));
  on('POST', `${base}/escalations`, ({ b }) => {
    const e = escalationOf(b, id());
    escalations.push(e);
    return ok(e);
  });
  on('PUT', '/ops/escalations/{id}', ({ p, b }) => {
    const i = escalations.findIndex((x) => x.id === p[0]);
    if (i < 0) return notFound();
    escalations[i] = escalationOf(b, p[0]);
    return ok(escalations[i]);
  });
  on('DELETE', '/ops/escalations/{id}', ({ p }) => remove(escalations, p[0]));

  /** A made-up key, shown once like the real one. */
  const key = () => `wk_demo_${id().replaceAll('-', '')}`;
  on('GET', `${base}/integrations`, () => ok(integrations));
  on('POST', `${base}/integrations`, ({ b }) => {
    const api_key = key();
    const made: OpsIntegrationOut = {
      id: id(),
      name: str(b.name),
      enabled: true,
      default_priority: str(b.default_priority, 'P3'),
      team_id: optional(b.team_id),
      escalation_id: optional(b.escalation_id),
      token_prefix: api_key.slice(0, 11),
    };
    integrations.push(made);
    return ok({ ...made, api_key });
  });
  on('PUT', '/ops/integrations/{id}', ({ p, b }) => {
    const i = integrations.find((x) => x.id === p[0]);
    if (!i) return notFound();
    Object.assign(i, b);
    return ok(i);
  });
  on('POST', '/ops/integrations/{id}/key', ({ p }) => {
    const i = integrations.find((x) => x.id === p[0]);
    return i ? ok({ ...i, api_key: key() }) : notFound();
  });
  on('DELETE', '/ops/integrations/{id}', ({ p }) => remove(integrations, p[0]));
}
