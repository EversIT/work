// Backups and imports of the administration in the demo. Nothing is archived or fetched.
import type {
  BackupRunOut,
  BackupsOut,
  ImportOut,
  TargetOut,
} from '../api/generated/model';
import { bad, done, notFound, now, ok, type Json, type On } from './http';
import { PROJECT } from './seed';

const DAY = 86_400_000;
const stamp = () => now().slice(0, 19).replaceAll(/\D/g, '');

export function adminRoutes(on: On) {
  const run = (target: TargetOut, kind = 'manual'): BackupRunOut => ({
    id: crypto.randomUUID(),
    kind,
    status: 'completed',
    target_id: target.id,
    target_name: target.name,
    object_key: `work-backup-${stamp()}.workbackup`,
    size_bytes: 2_480_000,
    tables: 83,
    files: 12,
    started_at: now(),
    finished_at: now(),
  });
  const server: TargetOut = {
    id: crypto.randomUUID(),
    name: 'Server',
    kind: 'local',
    config: { path: 'default' },
    has_secret: false,
    keep: 7,
    scheduled: true,
  };
  const state: Omit<BackupsOut, 'next_run_at'> = {
    enabled: true,
    at_minute: 60,
    backup_dir: '/data/backups',
    encrypted: true,
    scheduler: true,
    secrets_available: true,
    targets: [server],
    runs: [run(server, 'scheduled')],
  };
  const backups = (): BackupsOut => {
    const next = new Date(Date.now() + DAY);
    next.setUTCHours(0, state.at_minute, 0, 0);
    return {
      ...state,
      next_run_at: state.enabled ? next.toISOString() : null,
    };
  };
  const targetOf = (b: Json, id: string): TargetOut => ({
    id,
    name: String(b.name ?? 'Target'),
    kind: String(b.kind ?? 'local'),
    config: (b.config as TargetOut['config']) ?? {},
    has_secret: !!b.secret,
    keep: Number(b.keep ?? 7),
    scheduled: b.scheduled !== false,
  });
  const change = (
    method: string,
    path: string,
    apply: (p: string[], b: Json) => void,
  ) =>
    on(method, path, ({ p, b }) => {
      apply(p, b);
      return ok(backups());
    });

  on('GET', '/admin/backups', () => ok(backups()));
  change('PUT', '/admin/backups/schedule', (_p, b) => {
    state.enabled = b.enabled === true;
    state.at_minute = Number(b.at_minute ?? state.at_minute);
  });
  change('POST', '/admin/backups/run', (_p, b) => {
    const ids = b.target_ids as string[] | undefined;
    const chosen = state.targets.filter((t) =>
      ids ? ids.includes(t.id) : t.scheduled,
    );
    state.runs.unshift(...chosen.map((t) => run(t)));
  });
  change('POST', '/admin/backups/targets', (_p, b) => {
    state.targets.push(targetOf(b, crypto.randomUUID()));
  });
  change('PUT', '/admin/backups/targets/{id}', ([id], b) => {
    state.targets = state.targets.map((t) =>
      t.id === id ? targetOf({ ...t, ...b }, id) : t,
    );
  });
  change('DELETE', '/admin/backups/targets/{id}', ([id]) => {
    state.targets = state.targets.filter((t) => t.id !== id);
  });
  on('GET', '/admin/backups/targets/{id}/stored', ({ p }) =>
    ok(
      state.runs
        .filter((r) => r.target_id === p[0])
        .map((r) => ({
          name: r.object_key,
          size: r.size_bytes,
          modified: r.started_at,
        })),
    ),
  );
  on('GET', '/admin/backups/targets/{id}/stored/{name}', () =>
    bad('The demo keeps no archives to download.'),
  );
  on('DELETE', '/admin/backups/targets/{id}/stored/{name}', ({ p }) => {
    state.runs = state.runs.filter((r) => r.object_key !== p[1]);
    return done();
  });
  const restored = () => {
    state.runs.unshift({ ...run(server), kind: 'restore' });
  };
  change('POST', '/admin/backups/restore', restored);
  change('POST', '/admin/backups/restore-upload/{name}', restored);

  const imports: ImportOut[] = [];
  const found = (id: string) => imports.find((i) => i.id === id);
  const one = (i: ImportOut | undefined) => (i ? ok(i) : notFound());
  const update = (
    method: string,
    path: string,
    apply: (i: ImportOut, b: Json) => void,
  ) =>
    on(method, path, ({ p, b }) => {
      const i = found(p[0]);
      if (i) {
        apply(i, b);
        i.updated_at = now();
      }
      return one(i);
    });
  on('GET', '/admin/imports', () => ok(imports));
  on('POST', '/admin/imports', ({ b }) => {
    const made: ImportOut = {
      id: crypto.randomUUID(),
      source: String(b.source ?? 'jira'),
      site: String(b.site ?? 'https://acme.example.atlassian.net'),
      flavor: 'cloud',
      auth_kind: 'token',
      credential_hint: '…demo',
      has_credentials: true,
      target_project_id: String(b.target_project_id ?? PROJECT),
      options: (b.options as ImportOut['options']) ?? {},
      status: 'draft',
      phase: 'setup',
      dry_run: false,
      counts: {},
      created_at: now(),
      updated_at: now(),
    };
    imports.unshift(made);
    return ok(made);
  });
  on('GET', '/admin/imports/{id}', ({ p }) => one(found(p[0])));
  update('PATCH', '/admin/imports/{id}', (i, b) => {
    if (b.options) i.options = b.options as ImportOut['options'];
  });
  update('POST', '/admin/imports/{id}/start', (i, b) => {
    i.dry_run = b.dry_run === true;
    i.status = 'done';
    i.phase = 'done';
    i.started_at = now();
    i.finished_at = now();
    i.counts = { projects: 1, issues: 128, comments: 342 };
  });
  update('POST', '/admin/imports/{id}/pause', (i) => {
    i.status = 'paused';
  });
  update('POST', '/admin/imports/{id}/resume', (i) => {
    i.status = 'running';
  });
  update('POST', '/admin/imports/{id}/cancel', (i) => {
    i.status = 'cancelled';
  });
  on('DELETE', '/admin/imports/{id}', ({ p }) => {
    const at = imports.findIndex((i) => i.id === p[0]);
    if (at >= 0) imports.splice(at, 1);
    return done();
  });
  on('GET', '/admin/imports/{id}/problems', () => ok([]));
  on('GET', '/admin/imports/{id}/sources', () =>
    ok([{ id: '1', key: 'OPS', name: 'Operations', count: 128 }]),
  );
  on('POST', '/admin/imports/{id}/test', () =>
    ok({ name: 'Demo account', email: 'demo@example.com' }),
  );
}
