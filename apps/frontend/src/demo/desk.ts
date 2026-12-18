// The service desk in the demo: the portal a customer sees and the desk's settings, on top of the
// same issues the agents work on.
import type {
  ActivityOut,
  CardOut,
  DeskSettings,
  ListRow,
  MailboxOut,
  StageOut,
} from '../api/generated/model';
import { plainText } from '../lib/rich';
import { bad, done, notFound, now, ok, type Json, type On } from './http';
import { people, requesters, uid } from './seed';

type Deps = {
  lists: () => ListRow[];
  cards: () => CardOut[];
  stages: () => StageOut[];
  activities: () => ActivityOut[];
  addActivity: (a: ActivityOut) => void;
  createCard: (listId: string, b: Json) => CardOut;
};

export function deskRoutes(on: On, db: Deps) {
  const desks = () => db.lists().filter((l) => l.type === 'service_desk');
  const deskOf = (c: CardOut) =>
    desks().find((d) => c.lists.some((l) => l.list_id === d.id));
  const requests = () => db.cards().filter((c) => deskOf(c));
  const requester = (c: CardOut) =>
    requesters[c.number] ?? {
      name: `${people[0].first} ${people[0].last}`,
      email: people[0].email,
    };

  const settings = new Map<string, DeskSettings>();
  const settingsOf = (list: string): DeskSettings => {
    const found = settings.get(list) ?? {
      list_id: list,
      portal_access: 'customers',
      portal_intro: 'Tell us what you need. We usually answer within a day.',
      email_open: false,
      email_local: 'it',
      email_domain: 'support.acme.example',
      email_address: 'it@support.acme.example',
      mail_enabled: true,
      mailboxes_available: true,
      sla_first_response_minutes: 240,
      sla_resolution_minutes: 960,
    };
    settings.set(list, found);
    return found;
  };

  const summary = (c: CardOut) => {
    const desk = deskOf(c) as ListRow;
    const stage = db
      .stages()
      .find((s) => s.id === c.lists[0]?.list_stage_id) as StageOut;
    return {
      id: c.id,
      key: c.key,
      desk_id: desk.id,
      desk_name: desk.name,
      summary: String(c.data.title ?? ''),
      status: {
        name: stage.name,
        color: stage.color,
        is_completed: stage.is_completed,
      },
      created_at: c.created_at,
      updated_at: c.updated_at,
    };
  };

  /** What the customer may read: their own comments and the replies, never internal notes. */
  const conversation = (c: CardOut) =>
    db
      .activities()
      .filter((a) => a.card_id === c.id && a.type === 'comment')
      .map((a) => ({ a, content: a.content as Json }))
      .filter(({ content }) => content.public === true || !!content.via)
      .sort((x, y) => x.a.created_at.localeCompare(y.a.created_at))
      .map(({ a, content }) => {
        const by = people.find((p) => p.id === a.created_by);
        return {
          id: a.id,
          author: content.via
            ? String((content.author as Json | undefined)?.name ?? '')
            : by
              ? `${by.first} ${by.last}`
              : '',
          from_support: !content.via,
          text: plainText(content.content),
          created_at: a.created_at,
        };
      });

  const detail = (c: CardOut) => ({
    ...summary(c),
    description: plainText(c.data.description),
    reporter_name: requester(c).name,
    reporter_email: requester(c).email,
    comments: conversation(c),
  });
  const find = (ref: string) =>
    requests().find((c) => c.id === ref || c.key === ref);

  const portalDesk = (d: ListRow) => ({
    id: d.id,
    name: d.name,
    intro: settingsOf(d.id).portal_intro,
    email_address: settingsOf(d.id).email_address,
    role: 'agent',
  });
  on('GET', '/portal/desks', () => ok(desks().map(portalDesk)));
  on('GET', '/portal/desks/{id}', ({ p }) => {
    const d = desks().find((x) => x.id === p[0]);
    return d ? ok(portalDesk(d)) : notFound();
  });
  on('GET', '/portal/requests', ({ q }) => {
    const desk = q.get('desk_id') ?? q.get('desk');
    return ok(
      requests()
        .filter((c) => !desk || deskOf(c)?.id === desk)
        .sort((a, b) => b.created_at.localeCompare(a.created_at))
        .map(summary),
    );
  });
  on('GET', '/portal/requests/{id}', ({ p }) => {
    const c = find(p[0]);
    return c ? ok(detail(c)) : notFound();
  });
  on('POST', '/portal/desks/{id}/requests', ({ p, b }) => {
    if (!String(b.summary ?? '').trim()) return bad('summary is required');
    const c = db.createCard(p[0], {
      data: { title: b.summary, description: b.description ?? '' },
    });
    return ok(detail(c));
  });
  on('POST', '/portal/requests/{id}/comments', ({ p, b }) => {
    const c = find(p[0]);
    if (!c) return notFound();
    db.addActivity({
      id: crypto.randomUUID(),
      card_id: c.id,
      type: 'comment',
      content: {
        content: String(b.text ?? ''),
        files: [],
        via: 'portal',
        author: requester(c),
      },
      // A customer is no member: the comment names its author itself.
      created_by: uid(1900),
      created_by_type: 'user',
      created_at: now(),
    });
    return ok(detail(c));
  });
  on('GET', '/cards/{id}/service-request', ({ p }) => {
    const c = find(p[0]);
    if (!c) return ok(null);
    const desk = settingsOf((deskOf(c) as ListRow).id);
    const stage = db.stages().find((s) => s.id === c.lists[0]?.list_stage_id);
    const answered = db
      .activities()
      .filter(
        (a) =>
          a.card_id === c.id &&
          a.type === 'comment' &&
          (a.content as Json).public === true &&
          !(a.content as Json).via,
      )
      .map((a) => a.created_at)
      .sort()[0];
    // The seeded requests are weeks old; for the demo they came in a little while ago, so one
    // target is still running and another is already overdue.
    const index = requests().findIndex((x) => x.id === c.id);
    const created = new Date(Date.now() - [90, 300][index % 2] * 60_000);
    const iso = (min: number) =>
      new Date(created.getTime() + min * 60_000).toISOString();
    const goal = (minutes: number | null | undefined, met: string | null) =>
      minutes
        ? { target_minutes: minutes, due_at: iso(minutes), met_at: met }
        : null;
    return ok({
      list_id: (deskOf(c) as ListRow).id,
      channel: 'portal',
      reporter_id: null,
      reporter_name: requester(c).name,
      reporter_email: requester(c).email,
      created_at: created.toISOString(),
      first_response: goal(
        desk.sla_first_response_minutes,
        answered ? iso(40) : null,
      ),
      resolution: goal(
        desk.sla_resolution_minutes,
        stage?.is_completed ? iso(120) : null,
      ),
    });
  });

  on('GET', '/lists/{id}/service-desk', ({ p }) => ok(settingsOf(p[0])));
  on('PATCH', '/lists/{id}/service-desk', ({ p, b }) => {
    const s = settingsOf(p[0]);
    Object.assign(s, b);
    s.email_address = s.email_local
      ? `${s.email_local}@${s.email_domain}`
      : null;
    return ok(s);
  });
  let customers = Object.values(requesters).map((r) => ({
    user_id: crypto.randomUUID(),
    ...r,
    created_at: now(),
  }));
  on('GET', '/lists/{id}/service-desk/customers', () => ok(customers));
  on('POST', '/lists/{id}/service-desk/customers', ({ b }) => {
    const email = String(b.email ?? '').toLowerCase();
    if (!email) return bad('email is required');
    const made = {
      user_id: crypto.randomUUID(),
      name: String(b.name ?? email),
      email,
      created_at: now(),
    };
    customers.push(made);
    return ok(made);
  });
  on('DELETE', '/lists/{id}/service-desk/customers/{id}', ({ p }) => {
    customers = customers.filter((c) => c.user_id !== p[1]);
    return done();
  });
  let mailboxes: MailboxOut[] = [];
  on('GET', '/lists/{id}/service-desk/mailboxes', () => ok(mailboxes));
  on('POST', '/lists/{id}/service-desk/mailboxes', ({ b }) => {
    const made: MailboxOut = {
      id: crypto.randomUUID(),
      address: String(b.address ?? ''),
      host: String(b.host ?? ''),
      port: Number(b.port ?? 993),
      username: String(b.username ?? ''),
      folder: String(b.folder ?? 'INBOX'),
      tls: b.tls !== false,
      enabled: true,
    };
    mailboxes.push(made);
    return ok(made);
  });
  on('PATCH', '/service-desk/mailboxes/{id}', ({ p, b }) => {
    const m = mailboxes.find((x) => x.id === p[0]);
    if (!m) return notFound();
    Object.assign(m, b);
    return ok(m);
  });
  on('DELETE', '/service-desk/mailboxes/{id}', ({ p }) => {
    mailboxes = mailboxes.filter((m) => m.id !== p[0]);
    return done();
  });
}
