// Assets in the demo: one schema of IT assets with hardware, servers, laptops and services, and an
// in-memory stand-in for the assets API (objects, types, attributes, AQL search). Nothing is stored.
import type {
  AttributeOut,
  HistoryOut,
  ObjectOut,
  ObjectTypeOut,
  QueryCatalogOut,
  SchemaOut,
} from '../api/generated/model';
import { parseDemo, runDemo, unknownField, type Getter } from './query';
import { ME, PROJECT, iso, people, uid } from './seed';

type Json = Record<string, unknown>;
type Result = { status: number; data: unknown };
type On = (
  method: string,
  path: string,
  h: (c: { p: string[]; q: URLSearchParams; b: Json }) => Result,
) => void;

const ok = (data: unknown): Result => ({ status: 200, data });
const notFound = (): Result => ({ status: 404, data: { error: 'not found' } });
const bad = (error: string): Result => ({ status: 400, data: { error } });

const SCHEMA = uid(8000);
const T = {
  hardware: uid(8010),
  server: uid(8011),
  laptop: uid(8012),
  service: uid(8013),
};
const A = {
  status: uid(8020),
  owner: uid(8021),
  os: uid(8022),
  cpus: uid(8023),
  ip: uid(8024),
  model: uid(8025),
  runsOn: uid(8026),
  svcStatus: uid(8027),
  tier: uid(8028),
};

const schema: SchemaOut = {
  id: SCHEMA,
  project_id: PROJECT,
  key: 'IT',
  name: 'IT assets',
  description: 'Servers, laptops and the services that run on them.',
  access_type: 'public',
  type_count: 4,
  object_count: 0,
  created_at: iso(-40),
  role: 'admin',
};
const schemas: SchemaOut[] = [schema];

const types: ObjectTypeOut[] = [
  ['Hardware', T.hardware, null],
  ['Server', T.server, T.hardware],
  ['Laptop', T.laptop, T.hardware],
  ['Service', T.service, null],
].map(([name, id, parent], i) => ({
  id: id as string,
  schema_id: SCHEMA,
  parent_id: parent as string | null,
  name: name as string,
  description: '',
  icon: 'box',
  position: i,
  object_count: 0,
}));

const attr = (
  id: string,
  type_id: string,
  name: string,
  type: string,
  extra: Partial<AttributeOut> = {},
): AttributeOut => ({
  id,
  object_type_id: type_id,
  name,
  type,
  description: '',
  required: false,
  multiple: false,
  options: [],
  reference_type_id: null,
  position: 0,
  ...extra,
});
const attributes: AttributeOut[] = [
  attr(A.status, T.hardware, 'Status', 'status', {
    options: ['Active', 'In repair', 'Retired'],
  }),
  attr(A.owner, T.hardware, 'Owner', 'user'),
  attr(A.os, T.server, 'Operating system', 'select', {
    options: ['Linux', 'Windows'],
    required: true,
  }),
  attr(A.cpus, T.server, 'CPUs', 'number'),
  attr(A.ip, T.server, 'IP address', 'ipaddress'),
  attr(A.model, T.laptop, 'Model', 'text'),
  attr(A.runsOn, T.service, 'Runs on', 'reference', {
    reference_type_id: T.hardware,
    multiple: true,
  }),
  attr(A.svcStatus, T.service, 'Status', 'status', {
    options: ['Operational', 'Degraded', 'Down'],
  }),
  attr(A.tier, T.service, 'Tier', 'select', { options: ['1', '2', '3'] }),
];

type Obj = ObjectOut & { history: HistoryOut[] };
let next = 1;
const objects: Obj[] = [];
const make = (type: string, name: string, data: Json, daysAgo: number): Obj => {
  const at = iso(-daysAgo, 10);
  const o: Obj = {
    id: uid(8100 + next),
    schema_id: SCHEMA,
    object_type_id: type,
    key: `IT-${next}`,
    number: next,
    name,
    data,
    created_by: ME,
    created_at: at,
    updated_at: at,
    history: [
      {
        id: crypto.randomUUID(),
        attribute_id: null,
        field: 'created',
        from_value: null,
        to_value: name as unknown as HistoryOut['to_value'],
        changed_by: ME,
        changed_by_name: 'Demo User',
        changed_at: at,
      },
    ],
  };
  next++;
  objects.push(o);
  return o;
};
const web1 = make(
  T.server,
  'web-01',
  {
    [A.status]: 'Active',
    [A.os]: 'Linux',
    [A.cpus]: 8,
    [A.ip]: '10.0.1.11',
    [A.owner]: people[1].id,
  },
  30,
);
const web2 = make(
  T.server,
  'web-02',
  {
    [A.status]: 'Active',
    [A.os]: 'Linux',
    [A.cpus]: 8,
    [A.ip]: '10.0.1.12',
    [A.owner]: people[1].id,
  },
  30,
);
const db1 = make(
  T.server,
  'db-01',
  {
    [A.status]: 'Active',
    [A.os]: 'Linux',
    [A.cpus]: 32,
    [A.ip]: '10.0.2.21',
    [A.owner]: ME,
  },
  28,
);
const build = make(
  T.server,
  'build-win',
  {
    [A.status]: 'In repair',
    [A.os]: 'Windows',
    [A.cpus]: 16,
    [A.ip]: '10.0.3.5',
  },
  20,
);
make(
  T.laptop,
  'Laptop Priya',
  { [A.status]: 'Active', [A.model]: 'ThinkPad X1', [A.owner]: people[2].id },
  15,
);
make(
  T.laptop,
  'Laptop Demo',
  { [A.status]: 'Active', [A.model]: 'MacBook Air', [A.owner]: ME },
  12,
);
make(
  T.service,
  'Web shop',
  {
    [A.runsOn]: [web1.id, web2.id, db1.id],
    [A.svcStatus]: 'Operational',
    [A.tier]: '1',
  },
  25,
);
make(
  T.service,
  'CI pipeline',
  { [A.runsOn]: [build.id], [A.svcStatus]: 'Degraded', [A.tier]: '2' },
  18,
);

/** An object's key and name, for issue queries over asset fields. */
export function demoObjectNames(id: string): string[] {
  const o = objects.find((x) => x.id === id);
  return o ? [o.key, o.name] : [];
}

/** Keys of the demo's schemas and objects, for the static build. */
export function demoAssetKeys(): { schemas: string[]; objects: string[] } {
  return {
    schemas: schemas.map((s) => s.key),
    objects: objects.map((o) => o.key),
  };
}

const subtypes = (id: string): string[] => [
  id,
  ...types.filter((t) => t.parent_id === id).flatMap((t) => subtypes(t.id)),
];
/** A type's attributes: its parents' first. */
const attrsOf = (typeId: string): AttributeOut[] => {
  const t = types.find((x) => x.id === typeId);
  if (!t) return [];
  return [
    ...(t.parent_id ? attrsOf(t.parent_id) : []),
    ...attributes.filter((a) => a.object_type_id === typeId),
  ];
};
const personName = (id: string) => {
  const p = people.find((x) => x.id === id);
  return p ? `${p.first} ${p.last}` : '';
};
const list = (v: unknown): string[] =>
  Array.isArray(v)
    ? v.map(String)
    : v === undefined || v === null || v === ''
      ? []
      : [String(v)];

const get: Getter<Obj> = (o, field) => {
  const f = field.toLowerCase();
  if (f === 'name' || f === 'label') return [o.name];
  if (f === 'key') return [o.key];
  if (f === 'objecttype' || f === 'type')
    return [types.find((t) => t.id === o.object_type_id)?.name ?? ''];
  if (f === 'objectschema' || f === 'schema') return [schema.key];
  if (f === 'created') return [o.created_at];
  if (f === 'updated') return [o.updated_at];
  if (f === 'text') return [o.name, ...Object.values(o.data).flatMap(list)];
  const a = attributes.filter((x) => x.name.toLowerCase() === f);
  if (!a.length) return undefined;
  return a.flatMap((x) => {
    const v = list(o.data[x.id]);
    if (x.type === 'user') return v.flatMap((id) => [id, personName(id)]);
    if (x.type === 'reference')
      return v.flatMap((id) => {
        const t = objects.find((y) => y.id === id);
        return t ? [t.key, t.name] : [];
      });
    return v;
  });
};

const counted = (): void => {
  schema.object_count = objects.length;
  schema.type_count = types.length;
  for (const t of types)
    t.object_count = objects.filter((o) => o.object_type_id === t.id).length;
};

const plain = (o: Obj): ObjectOut => {
  const { history: _history, ...rest } = o;
  void _history;
  return rest;
};

function aql(src: string): Obj[] | Result {
  const p = parseDemo(src, ME);
  if ('message' in p) return bad(`invalid query: ${p.message}`);
  const u = unknownField(p, objects[0], get);
  if (u) return bad(`invalid query: ${u.message}`);
  if (!p.order.length) p.order.push({ field: 'name', desc: false });
  return runDemo(objects, p, get);
}

const refs = (o: Obj) => {
  const out = attrsOf(o.object_type_id)
    .filter((a) => a.type === 'reference')
    .flatMap((a) =>
      list(o.data[a.id]).flatMap((id) => {
        const t = objects.find((x) => x.id === id);
        return t
          ? [
              {
                attribute_id: a.id,
                attribute_name: a.name,
                id: t.id,
                key: t.key,
                name: t.name,
                object_type_id: t.object_type_id,
              },
            ]
          : [];
      }),
    );
  const inbound = objects.flatMap((x) =>
    attributes
      .filter(
        (a) => a.type === 'reference' && list(x.data[a.id]).includes(o.id),
      )
      .map((a) => ({
        attribute_id: a.id,
        attribute_name: a.name,
        id: x.id,
        key: x.key,
        name: x.name,
        object_type_id: x.object_type_id,
      })),
  );
  return { outbound: out, inbound };
};

const detail = (
  o: Obj,
  issues: { id: string; key: string; title: string; field_name: string }[],
) => ({
  object: plain(o),
  schema,
  object_type: types.find((t) => t.id === o.object_type_id)?.name ?? '',
  attributes: attrsOf(o.object_type_id),
  ...refs(o),
  issues,
});

export function aqlCatalog(): QueryCatalogOut {
  const sys = (
    name: string,
    type: string,
    operators: string[],
    values: string[] = [],
  ) => ({
    name,
    aliases: [],
    source: 'system',
    type,
    operators,
    history: false,
    sortable: name !== 'text',
    values,
  });
  const set = ['=', '!=', 'in', 'not in'];
  const seen = new Set<string>();
  return {
    fields: [
      sys(
        'objectType',
        'object_type',
        set,
        types.map((t) => t.name),
      ),
      sys('key', 'object_key', set),
      sys('name', 'text', ['=', '!=', '~', '!~', 'in', 'not in']),
      sys('objectSchema', 'object_schema', set, [schema.key]),
      sys('created', 'datetime', ['=', '<', '<=', '>', '>=']),
      sys('updated', 'datetime', ['=', '<', '<=', '>', '>=']),
      sys('text', 'text', ['~', '!~']),
      ...attributes
        .filter(
          (a) =>
            !seen.has(a.name.toLowerCase()) && seen.add(a.name.toLowerCase()),
        )
        .map((a) => ({
          name: a.name,
          aliases: [],
          source: 'attribute',
          type:
            a.type === 'date' || a.type === 'datetime' ? 'datetime' : a.type,
          operators: [
            '=',
            '!=',
            '~',
            '!~',
            'in',
            'not in',
            'is',
            'is not',
            ...(a.type === 'number' ? ['<', '<=', '>', '>='] : []),
          ],
          history: false,
          sortable: a.type !== 'reference',
          values: [
            ...new Set(
              attributes
                .filter((x) => x.name === a.name)
                .flatMap((x) => x.options),
            ),
          ],
        })),
    ],
    statuses: [],
    issue_types: [],
    users: people.map((p) => ({
      id: p.id,
      name: `${p.first} ${p.last}`,
      email: p.email,
    })),
    functions: [
      { name: 'currentUser', kind: 'user', signature: 'currentUser()' },
      { name: 'now', kind: 'date', signature: 'now()' },
      { name: 'startOfWeek', kind: 'date', signature: 'startOfWeek([offset])' },
      {
        name: 'objectTypeAndChildren',
        kind: 'object_type',
        signature: 'objectTypeAndChildren(type)',
      },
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
    ],
  };
}

/** The asset routes. `issuesHolding` names the issues whose asset fields hold an object. */
export function assetRoutes(
  on: On,
  issuesHolding: (
    objectId: string,
  ) => { id: string; key: string; title: string; field_name: string }[],
) {
  on('GET', '/projects/{id}/assets/schemas', () => {
    counted();
    return ok(schemas);
  });
  on('GET', '/projects/{id}/assets/schemas/by-key/{key}', ({ p }) => {
    counted();
    const s = schemas.find((x) => x.key === p[1].toUpperCase());
    return s ? ok(s) : notFound();
  });
  on('GET', '/assets/schemas/{id}', ({ p }) => {
    counted();
    const s = schemas.find((x) => x.id === p[0]);
    return s ? ok(s) : notFound();
  });
  on('PATCH', '/assets/schemas/{id}', ({ b }) => {
    Object.assign(schema, b);
    return ok(schema);
  });
  on('GET', '/assets/schemas/{id}/grants', () =>
    ok([
      {
        user_id: ME,
        name: 'Demo User',
        email: 'demo@example.com',
        role: 'admin',
      },
    ]),
  );
  on('GET', '/assets/schemas/{id}/types', () => {
    counted();
    return ok(types);
  });
  on('POST', '/assets/schemas/{id}/types', ({ b }) => {
    types.push({
      id: crypto.randomUUID(),
      schema_id: SCHEMA,
      parent_id: (b.parent_id as string) ?? null,
      name: String(b.name ?? 'Type'),
      description: String(b.description ?? ''),
      icon: 'box',
      position: types.length,
      object_count: 0,
    });
    return ok(types);
  });
  on('DELETE', '/assets/types/{id}', ({ p }) => {
    const gone = new Set(subtypes(p[0]));
    for (let i = types.length - 1; i >= 0; i--)
      if (gone.has(types[i].id)) types.splice(i, 1);
    for (let i = objects.length - 1; i >= 0; i--)
      if (gone.has(objects[i].object_type_id)) objects.splice(i, 1);
    return ok({ ok: true });
  });
  on('GET', '/assets/types/{id}/attributes', ({ p }) => ok(attrsOf(p[0])));
  on('POST', '/assets/types/{id}/attributes', ({ p, b }) => {
    attributes.push(
      attr(
        crypto.randomUUID(),
        p[0],
        String(b.name ?? 'Attribute'),
        String(b.type ?? 'text'),
        {
          required: !!b.required,
          multiple: !!b.multiple,
          options: (b.options as string[]) ?? [],
          reference_type_id: (b.reference_type_id as string) ?? null,
        },
      ),
    );
    return ok(attrsOf(p[0]));
  });
  on('DELETE', '/assets/attributes/{id}', ({ p }) => {
    const i = attributes.findIndex((a) => a.id === p[0]);
    if (i >= 0) attributes.splice(i, 1);
    for (const o of objects) delete o.data[p[0]];
    return ok({ ok: true });
  });
  on('POST', '/assets/types/{id}/objects', ({ p, b }) => {
    if (!String(b.name ?? '').trim())
      return bad('name must be 1-255 characters');
    const o = make(
      p[0],
      String(b.name).trim(),
      Object.fromEntries(
        Object.entries((b.data as Json) ?? {}).filter(
          ([, v]) => v !== null && v !== '',
        ),
      ),
      0,
    );
    return ok(plain(o));
  });
  on('GET', '/assets/objects/{id}', ({ p }) => {
    const o = objects.find((x) => x.id === p[0]);
    return o ? ok(detail(o, issuesHolding(o.id))) : notFound();
  });
  on('GET', '/projects/{id}/assets/objects/by-key/{key}', ({ p }) => {
    const o = objects.find((x) => x.key === p[1].toUpperCase());
    return o ? ok(detail(o, issuesHolding(o.id))) : notFound();
  });
  on('PATCH', '/assets/objects/{id}', ({ p, b }) => {
    const o = objects.find((x) => x.id === p[0]);
    if (!o) return notFound();
    const at = new Date().toISOString();
    const note = (
      field: string,
      from: unknown,
      to: unknown,
      attribute_id: string | null,
    ) =>
      o.history.unshift({
        id: crypto.randomUUID(),
        attribute_id,
        field,
        from_value: (from ?? null) as HistoryOut['from_value'],
        to_value: (to ?? null) as HistoryOut['to_value'],
        changed_by: ME,
        changed_by_name: 'Demo User',
        changed_at: at,
      });
    if (typeof b.name === 'string' && b.name !== o.name) {
      note('name', o.name, b.name, null);
      o.name = b.name;
    }
    for (const [k, v] of Object.entries((b.data as Json) ?? {})) {
      const a = attributes.find((x) => x.id === k);
      if (JSON.stringify(o.data[k] ?? null) === JSON.stringify(v ?? null))
        continue;
      note(a?.name ?? k, o.data[k], v, k);
      if (v === null || v === '' || (Array.isArray(v) && !v.length))
        delete o.data[k];
      else o.data[k] = v;
    }
    o.updated_at = at;
    return ok(plain(o));
  });
  on('DELETE', '/assets/objects/{id}', ({ p }) => {
    const i = objects.findIndex((x) => x.id === p[0]);
    if (i >= 0) objects.splice(i, 1);
    return ok({ ok: true });
  });
  on('GET', '/assets/objects/{id}/history', ({ p }) =>
    ok(objects.find((x) => x.id === p[0])?.history ?? []),
  );
  on('POST', '/projects/{id}/assets/objects/query', ({ b }) => {
    const found = aql(String(b.query ?? ''));
    if (!Array.isArray(found)) return found;
    let rows = found;
    if (b.object_type_id) {
      const wanted = new Set(subtypes(String(b.object_type_id)));
      rows = rows.filter((o) => wanted.has(o.object_type_id));
    }
    if (Array.isArray(b.ids))
      rows = rows.filter((o) => (b.ids as string[]).includes(o.id));
    const start = Number(b.start_at ?? 0);
    const limit = Number(b.limit ?? 50);
    return ok({
      objects: rows.slice(start, start + limit).map(plain),
      total: rows.length,
      start_at: start,
      limit,
    });
  });
  on('POST', '/projects/{id}/assets/query/validate', ({ b }) => {
    const p = parseDemo(String(b.query ?? ''), ME);
    const e = 'message' in p ? p : unknownField(p, objects[0], get);
    return ok({ valid: !e, errors: e ? [e] : [] });
  });
  on('GET', '/projects/{id}/assets/query/catalog', () => ok(aqlCatalog()));
}
