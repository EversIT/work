// Apps and the marketplace in the demo: one repository with three apps, kept in memory. Installing
// follows the real two steps (prepare, then install), but nothing is downloaded or checked.
import { iso, uid } from './seed';

type Json = Record<string, unknown>;
type Result = { status: number; data: unknown };
type On = (
  method: string,
  path: string,
  h: (c: { p: string[]; q: URLSearchParams; b: Json }) => Result,
) => void;

const ok = (data: unknown): Result => ({ status: 200, data });
const done = () => ok({ ok: true });
const notFound = (): Result => ({ status: 404, data: { error: 'not found' } });
const bad = (error: string): Result => ({ status: 400, data: { error } });

const REPO = uid(9000);
const KEY = {
  id: 'example-demo-2026',
  fingerprint:
    'ed0b eab3 ff70 c75d ead2 70a3 3920 0a0d 79b2 d82f e753 4abb c036 e585 d319 2bdd',
};

type Scope = { scope: string; reason: string };
type Release = {
  id: string;
  name: string;
  summary: string;
  version: string;
  author: string;
  license: string;
  runtime: 'ui' | 'http' | 'wasm';
  size: number;
  scopes: Scope[];
  egress: string[];
  categories: string[];
  details: string;
};

const releases: Release[] = [
  {
    id: 'com.example.hello-panel',
    categories: ['Issue view'],
    details:
      'A small panel on every issue.\n\n- Greets whoever opens the issue\n- Remembers the greeting you chose',
    name: 'Hello panel',
    summary: 'Shows a greeting and the issue key on every issue.',
    version: '1.0.0',
    author: 'Example',
    license: 'MIT',
    runtime: 'ui',
    size: 3600,
    scopes: [
      { scope: 'ui:contribute', reason: 'Adds a panel to the issue view.' },
      {
        scope: 'read:issue',
        reason: 'Reads the key of the issue it is shown on.',
      },
      { scope: 'storage:own', reason: 'Remembers the greeting you chose.' },
    ],
    egress: [],
  },
  {
    id: 'com.example.issue-echo',
    categories: ['Integrations'],
    details:
      'Sends issue events to an endpoint of your own.\n\n- Signed requests\n- Only the hosts you agree to',
    name: 'Issue echo',
    summary: 'Receives issue events and posts them to your own endpoint.',
    version: '1.1.0',
    author: 'Example',
    license: 'MIT',
    runtime: 'http',
    size: 5200,
    scopes: [
      { scope: 'events:receive', reason: 'Is told when an issue changes.' },
      { scope: 'read:issue', reason: 'Reads the issue named in an event.' },
      { scope: 'network:egress', reason: 'Posts events to your endpoint.' },
    ],
    egress: ['hooks.example.com'],
  },
  {
    id: 'com.example.stale-bot',
    categories: ['Automation'],
    details:
      'Adds an automation action for issues nobody touched.\n\n- Sets a stale label\n- Runs inside work',
    name: 'Stale bot',
    summary: 'Adds an action to automations that flags issues nobody touched.',
    version: '0.4.0',
    author: 'Example',
    license: 'Apache-2.0',
    runtime: 'wasm',
    size: 48000,
    scopes: [
      {
        scope: 'automation:action',
        reason: 'Offers the "flag as stale" action.',
      },
      { scope: 'read:issue', reason: 'Reads when an issue was last changed.' },
      { scope: 'write:issue', reason: 'Adds the stale label.' },
    ],
    egress: [],
  },
];

type Installed = {
  id: string;
  release: Release;
  version: string;
  enabled: boolean;
  at: string;
};
// Hello panel is installed at 0.9.0, so the demo shows an update as well.
const installed: Installed[] = [
  {
    id: uid(9100),
    release: releases[0],
    version: '0.9.0',
    enabled: true,
    at: iso(-12, 10),
  },
];
let repoEnabled = true;
let repoPresent = true;
const prepared = new Map<string, Release>();

const repository = () => ({
  id: REPO,
  url: 'https://example.com/work-apps/repository.json',
  name: 'Example repository',
  description: 'A repository to copy. The key below is a throwaway demo key.',
  maintainer: { name: 'Example', contact: 'security@example.com' },
  enabled: repoEnabled,
  status: 'ok',
  last_error: null,
  fetched_at: iso(0, 8),
  app_count: releases.length,
  keys: [KEY],
  pending_keys: [],
});

const scopesOut = (r: Release) =>
  r.scopes.map((s) => ({ scope: s.scope, reason: s.reason }));

export function extensionRoutes(on: On) {
  // The pages of apps need the server that serves their files; the demo has none, so it offers none.
  on('GET', '/apps/contributions', () => ok([]));
  on('GET', '/admin/extensions/repositories', () =>
    ok(repoPresent ? [repository()] : []),
  );
  on('POST', '/admin/extensions/repositories/preview', () =>
    ok({
      url: repository().url,
      name: repository().name,
      description: repository().description,
      maintainer: repository().maintainer,
      keys: [KEY],
      apps: releases.map((r) => ({
        id: r.id,
        name: r.name,
        summary: r.summary,
      })),
      already_added: repoPresent,
    }),
  );
  on('POST', '/admin/extensions/repositories', () => {
    repoPresent = true;
    return ok(repository());
  });
  on('DELETE', '/admin/extensions/repositories/{id}', () => {
    repoPresent = false;
    return done();
  });
  on('POST', '/admin/extensions/repositories/{id}/refresh', () =>
    ok(repository()),
  );
  on('POST', '/admin/extensions/repositories/{id}/keys', () =>
    ok(repository()),
  );
  on('PUT', '/admin/extensions/repositories/{id}/enabled', ({ b }) => {
    repoEnabled = b.enabled === true;
    return done();
  });

  on('GET', '/admin/extensions/catalog', () =>
    ok(
      repoPresent
        ? releases.map((r) => {
            const have = installed.find((i) => i.release.id === r.id);
            return {
              id: r.id,
              name: r.name,
              summary: r.summary,
              has_icon: false,
              categories: r.categories,
              repository_id: REPO,
              repository_name: 'Example repository',
              version: r.version,
              installed_version: have?.version ?? null,
              installed_elsewhere: false,
              update_available: !!have && have.version !== r.version,
            };
          })
        : [],
    ),
  );

  on('GET', '/admin/extensions/apps', () =>
    ok(
      installed.map((i) => ({
        id: i.id,
        ext_id: i.release.id,
        name: i.release.name,
        description: i.release.summary,
        version: i.version,
        runtime: i.release.runtime,
        has_settings: i.release.runtime === 'http',
        data_on_uninstall: 'ask',
        stored_entries: 0,
        stored_bytes: 0,
        tells_on_uninstall: false,
        secrets_expired: [],
        secrets_expiring: [],
        has_icon: false,
        status: i.enabled ? 'enabled' : 'disabled',
        scopes: scopesOut(i.release),
        egress: i.release.egress,
        source: 'Example repository',
        repository_id: REPO,
        installed_at: i.at,
      })),
    ),
  );
  on('POST', '/admin/extensions/apps/prepare', ({ b }) => {
    const r = releases.find((x) => x.id === b.ext_id);
    if (!r) return notFound();
    const sha = `demo-${r.id}-${r.version}`;
    prepared.set(sha, r);
    const have = installed.find((i) => i.release.id === r.id);
    const known = new Set(have?.release.scopes.map((s) => s.scope) ?? []);
    return ok({
      sha256: sha,
      ext_id: r.id,
      name: r.name,
      description: r.summary,
      version: r.version,
      installed_version: have?.version ?? null,
      author: { name: r.author },
      license: r.license,
      runtime: r.runtime,
      size_bytes: r.size,
      source: 'Example repository',
      scopes: scopesOut(r),
      egress: r.egress,
      new_scopes: have
        ? []
        : r.scopes.map((s) => s.scope).filter((s) => !known.has(s)),
    });
  });
  on('POST', '/admin/extensions/apps/install', ({ b }) => {
    const r = prepared.get(String(b.sha256));
    if (!r) return bad('prepare the package first');
    const have = installed.find((i) => i.release.id === r.id);
    if (have) have.version = r.version;
    else
      installed.push({
        id: uid(9100 + installed.length + 1),
        release: r,
        version: r.version,
        enabled: true,
        at: iso(0, 9),
      });
    return done();
  });
  on('PUT', '/admin/extensions/apps/{id}/enabled', ({ p, b }) => {
    const a = installed.find((i) => i.id === p[0]);
    if (!a) return notFound();
    a.enabled = b.enabled === true;
    return done();
  });
  const listingOf = (r: Release, version: string | null) => ({
    id: r.id,
    name: r.name,
    summary: r.summary,
    details: r.details,
    categories: r.categories,
    has_icon: false,
    screenshots: [],
    homepage: null,
    support: null,
    privacy: null,
    source: null,
    license: r.license,
    publisher: r.author,
    publisher_url: null,
    version,
    scopes: r.scopes.map((s) => s.scope),
    releases: [],
  });
  on('GET', '/admin/extensions/catalog/{r}/{id}', ({ p }) => {
    const r = releases.find((x) => x.id === p[1]);
    return r ? ok(listingOf(r, r.version)) : notFound();
  });
  on('GET', '/admin/extensions/apps/{id}/listing', ({ p }) => {
    const a = installed.find((i) => i.id === p[0]);
    return a ? ok(listingOf(a.release, a.version)) : notFound();
  });
  on('GET', '/admin/extensions/leftovers', () => ok([]));
  on('DELETE', '/admin/extensions/apps/{id}', ({ p }) => {
    const at = installed.findIndex((i) => i.id === p[0]);
    if (at >= 0) installed.splice(at, 1);
    return done();
  });
}
