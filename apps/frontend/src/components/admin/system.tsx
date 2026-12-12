'use client';

import { Chip } from '@heroui/react';
import { CheckCircle2, CircleDashed, TriangleAlert } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import { useAdminSystem } from '../../api/generated/admin/admin';
import type { DeploymentInfo } from '../../api/generated/model';
import { body } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { versionsDiffer } from '../../lib/version';
import { Panel } from '../ui/settings';
import { UPGRADE_DOCS, useFrontendVersion, useVersionInfo } from '../version';

export const bytes = (n: number) =>
  n < 1024 ** 2
    ? `${(n / 1024).toFixed(0)} KB`
    : n < 1024 ** 3
      ? `${(n / 1024 ** 2).toFixed(1)} MB`
      : `${(n / 1024 ** 3).toFixed(2)} GB`;

export type Check = {
  id: string;
  state: 'ok' | 'off' | 'warn';
  detail?: string;
};

/** The services of the instance as checks: set up, off on purpose, or needing a look. */
export function useChecks(
  sys: DeploymentInfo | undefined,
  frontend: string,
): Check[] {
  if (!sys) return [];
  return [
    {
      id: 'migrations',
      state: sys.migrations.every((m) => m.success) ? 'ok' : 'warn',
      detail: String(sys.migrations_total),
    },
    {
      id: 'versions',
      state: versionsDiffer(frontend, sys.version) ? 'warn' : 'ok',
      detail: sys.version,
    },
    { id: 'email', state: sys.email_enabled ? 'ok' : 'off' },
    {
      id: 'storage',
      state: sys.files_encrypted ? 'ok' : 'warn',
      detail: sys.storage,
    },
    { id: 'scheduler', state: sys.scheduler ? 'ok' : 'off' },
    { id: 'mfa', state: sys.mfa_available ? 'ok' : 'warn' },
    {
      id: 'sso',
      state: sys.sso_providers.length ? 'ok' : 'off',
      detail: sys.sso_providers.join(', '),
    },
    { id: 'ai', state: sys.ai_enabled ? 'ok' : 'off' },
    { id: 'rateLimit', state: sys.shared_rate_limit ? 'ok' : 'off' },
  ];
}

export function CheckIcon({ state }: { state: Check['state'] }) {
  if (state === 'ok')
    return (
      <CheckCircle2 size={16} className="shrink-0 text-success" aria-hidden />
    );
  if (state === 'warn')
    return (
      <TriangleAlert size={16} className="shrink-0 text-warning" aria-hidden />
    );
  return <CircleDashed size={16} className="shrink-0 text-muted" aria-hidden />;
}

/** The running deployment: versions, uptime, database, migrations and services. */
export function System() {
  const t = useTranslations('admin.system');
  const locale = useLocale();
  const sys = body(useAdminSystem().data);
  const frontend = useFrontendVersion();
  const checks = useChecks(sys, frontend);
  // Read once when the page opens: the uptime need not tick.
  const [now] = useState(() => Date.now());
  if (!sys) return null;
  const up = now - new Date(sys.started_at).getTime();
  const hours = Math.floor(up / 3_600_000);
  return (
    <div className="flex flex-col gap-6" data-testid="admin-system">
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <Tile label={t('version')} value={sys.version} testId="admin-version" />
        <Tile
          label={t('uptime')}
          value={
            hours >= 48
              ? t('days', { count: Math.floor(hours / 24) })
              : t('hours', { count: hours })
          }
          hint={formatDate(sys.started_at, locale, true)}
        />
        <Tile
          label={t('database')}
          value={bytes(sys.database_bytes)}
          hint={`PostgreSQL ${sys.database_version}`}
        />
        <Tile
          label={t('connections')}
          value={String(sys.database_connections)}
        />
      </div>

      <Panel testId="admin-checks">
        <Panel.Header>
          <div>
            <Panel.Title>{t('services')}</Panel.Title>
            <Panel.Description>{t('servicesHelp')}</Panel.Description>
          </div>
        </Panel.Header>
        <ul className="grid divide-y divide-separator sm:grid-cols-2 sm:divide-y-0">
          {checks.map((c) => (
            <li
              key={c.id}
              className="flex items-start gap-3 px-5 py-3"
              data-testid={`check-${c.id}`}
            >
              <CheckIcon state={c.state} />
              <span className="flex min-w-0 flex-col">
                <span className="text-sm font-medium">
                  {t(`check.${c.id}.title`)}
                </span>
                <span className="text-xs text-muted">
                  {t(`check.${c.id}.${c.state}`, { detail: c.detail ?? '' })}
                </span>
              </span>
            </li>
          ))}
        </ul>
      </Panel>

      <Panel>
        <Panel.Header>
          <div>
            <Panel.Title>{t('versions')}</Panel.Title>
            <Panel.Description>{t('versionsHelp')}</Panel.Description>
          </div>
        </Panel.Header>
        <Panel.Content>
          <VersionRows backend={sys.version} />
        </Panel.Content>
      </Panel>

      <Panel testId="admin-migrations">
        <Panel.Header>
          <div>
            <Panel.Title>{t('migrations')}</Panel.Title>
            <Panel.Description>
              {t('migrationsHelp', { count: sys.migrations_total })}
            </Panel.Description>
          </div>
        </Panel.Header>
        <ul className="divide-y divide-separator">
          {sys.migrations.map((m) => (
            <li
              key={m.version}
              className="flex items-center gap-3 px-5 py-2.5 text-sm"
            >
              <code className="w-12 shrink-0 text-xs text-muted">
                {String(m.version).padStart(4, '0')}
              </code>
              <span className="min-w-0 flex-1 truncate">{m.description}</span>
              {!m.success && (
                <Chip size="sm" color="danger">
                  <Chip.Label>{t('failed')}</Chip.Label>
                </Chip>
              )}
              <span className="shrink-0 text-xs text-muted">
                {formatDate(m.installed_on, locale, true)} · {m.millis} ms
              </span>
            </li>
          ))}
          {sys.data_migrations.map((m) => (
            <li
              key={m.name}
              className="flex items-center gap-3 px-5 py-2.5 text-sm"
            >
              <code className="w-12 shrink-0 text-xs text-muted">data</code>
              <span className="min-w-0 flex-1 truncate">{m.name}</span>
              <span className="shrink-0 text-xs text-muted">
                {formatDate(m.done_at, locale, true)}
              </span>
            </li>
          ))}
        </ul>
      </Panel>
    </div>
  );
}

function Tile({
  label,
  value,
  hint,
  testId,
}: {
  label: string;
  value: string;
  hint?: string;
  testId?: string;
}) {
  return (
    <div className="rounded-2xl border border-separator bg-surface p-4 shadow-xs">
      <p className="text-xs font-medium text-muted">{label}</p>
      <p className="mt-1 truncate text-xl font-semibold" data-testid={testId}>
        {value}
      </p>
      {hint && <p className="mt-0.5 truncate text-xs text-muted">{hint}</p>}
    </div>
  );
}

function Row({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-4 border-b border-separator py-1.5 last:border-0">
      <dt className="text-muted">{label}</dt>
      <dd className="font-medium">{children}</dd>
    </div>
  );
}

/** Which versions run, whether they match, and whether a newer release exists. */
function VersionRows({ backend }: { backend: string }) {
  const tv = useTranslations('version');
  const t = useTranslations('admin.system');
  const frontend = useFrontendVersion();
  const info = useVersionInfo();
  return (
    <dl className="text-sm">
      <Row label={t('backend')}>{backend}</Row>
      <Row label={tv('frontend')}>
        <span className="flex flex-wrap items-center gap-2">
          {frontend}
          {versionsDiffer(frontend, backend) && (
            <Chip size="sm" color="warning" data-testid="version-mismatch">
              <Chip.Label>{tv('mismatch')}</Chip.Label>
            </Chip>
          )}
        </span>
      </Row>
      <Row label={tv('updates')}>
        {info?.update ? (
          <span
            className="flex flex-wrap items-center gap-2"
            data-testid="update-status"
          >
            <Chip size="sm" color="accent">
              <Chip.Label>
                {tv('newer', { latest: info.update.version })}
              </Chip.Label>
            </Chip>
            <a
              href={info.update.url}
              target="_blank"
              rel="noopener noreferrer"
              className="text-accent underline"
            >
              {tv('releaseNotes')}
            </a>
            <a
              href={UPGRADE_DOCS}
              target="_blank"
              rel="noopener noreferrer"
              className="text-accent underline"
            >
              {tv('howToUpgrade')}
            </a>
          </span>
        ) : (
          <span className="text-muted" data-testid="update-status">
            {info?.update_check === false ? tv('checkOff') : tv('upToDate')}
          </span>
        )}
      </Row>
    </dl>
  );
}
