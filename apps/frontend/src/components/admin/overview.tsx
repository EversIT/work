'use client';

import { ArrowRight } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import {
  useAdminAuditLog,
  useAdminInsights,
  useAdminOverview,
  useAdminSystem,
} from '../../api/generated/admin/admin';
import type { DayCounts } from '../../api/generated/model';
import { body } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { routes } from '../../lib/routes';
import { Panel } from '../ui/settings';
import { useFrontendVersion } from '../version';
import { DayBars } from './day-bars';
import { bytes, CheckIcon, useChecks } from './system';

const TRENDS = [
  ['active_users', 'activeUsers'],
  ['issues_created', 'issuesCreated'],
  ['comments', 'comments'],
  ['page_edits', 'pageEdits'],
] as const;

/**
 * What the instance looks like today: activity over 30 days, whether its services are healthy,
 * the busiest workspaces and what administrators changed last.
 */
export function Overview() {
  const t = useTranslations('admin');
  const locale = useLocale();
  const o = body(useAdminOverview().data);
  const ins = body(useAdminInsights().data);
  const sys = body(useAdminSystem().data);
  const audit = body(useAdminAuditLog().data) ?? [];
  const checks = useChecks(sys, useFrontendVersion());
  if (!o) return null;
  const c = o.counts;
  const days = ins?.days.map((d) => d.day) ?? [];
  const sum = (k: keyof DayCounts) =>
    ins?.days.reduce((n, d) => n + Number(d[k]), 0) ?? 0;
  const warnings = checks.filter((x) => x.state === 'warn');

  const counts: [string, string | number][] = [
    ['users', c.users],
    ['admins', c.admins],
    ['disabledUsers', c.users_disabled],
    ['usersWithMfa', c.users_with_mfa],
    ['projects', c.projects],
    ['workspaces', c.workspaces],
    ['lists', c.lists],
    ['cards', c.cards],
    ['comments', c.comments],
    ['files', `${c.files} · ${bytes(c.file_bytes)}`],
    ['automations', c.automations_enabled],
    ['sessions', c.active_sessions],
    ['apiTokens', c.api_tokens],
  ];

  return (
    <div className="flex flex-col gap-6">
      {/* Headline: people and how active they are. */}
      <div className="grid gap-3 sm:grid-cols-3">
        <Hero label={t('stat.users')} value={c.users} testId="stat-users" />
        <Hero label={t('insights.active7')} value={ins?.active_7d ?? '…'} />
        <Hero label={t('insights.active30')} value={ins?.active_30d ?? '…'} />
      </div>

      <Panel testId="admin-trends">
        <Panel.Header>
          <div>
            <Panel.Title>{t('insights.title')}</Panel.Title>
            <Panel.Description>{t('insights.help')}</Panel.Description>
          </div>
        </Panel.Header>
        <div className="grid gap-x-8 gap-y-6 px-5 pb-5 pt-2 sm:grid-cols-2">
          {TRENDS.map(([key, label]) => (
            <div key={key} className="flex flex-col gap-2">
              <div className="flex items-baseline justify-between">
                <span className="text-sm font-medium">
                  {t(`insights.${label}`)}
                </span>
                <span className="text-sm tabular-nums text-muted">
                  {t('insights.total', { count: sum(key) })}
                </span>
              </div>
              <DayBars
                label={t(`insights.${label}`)}
                days={days}
                values={ins?.days.map((d) => d[key]) ?? []}
                testId={`trend-${key}`}
              />
            </div>
          ))}
        </div>
      </Panel>

      <div className="grid gap-6 lg:grid-cols-2">
        <Panel testId="admin-health">
          <Panel.Header>
            <div>
              <Panel.Title>{t('health.title')}</Panel.Title>
              <Panel.Description>
                {warnings.length
                  ? t('health.warnings', { count: warnings.length })
                  : t('health.allGood')}
              </Panel.Description>
            </div>
            <MoreLink href={routes.admin('system')} label={t('tab.system')} />
          </Panel.Header>
          <ul className="flex flex-col gap-2 px-5 pb-4">
            {checks.map((x) => (
              <li key={x.id} className="flex items-center gap-2.5 text-sm">
                <CheckIcon state={x.state} />
                {t(`system.check.${x.id}.title`)}
              </li>
            ))}
          </ul>
        </Panel>

        <Panel testId="admin-busiest">
          <Panel.Header>
            <div>
              <Panel.Title>{t('insights.workspaces')}</Panel.Title>
              <Panel.Description>
                {t('insights.workspacesHelp')}
              </Panel.Description>
            </div>
            <MoreLink
              href={routes.admin('projects')}
              label={t('tab.projects')}
            />
          </Panel.Header>
          <ul className="divide-y divide-separator">
            {(ins?.workspaces ?? []).map((w) => (
              <li
                key={w.id}
                className="flex items-center gap-3 px-5 py-2.5 text-sm"
              >
                <code className="w-14 shrink-0 text-xs text-muted">
                  {w.key_prefix}
                </code>
                <span className="min-w-0 flex-1 truncate font-medium">
                  {w.name}
                </span>
                <span className="shrink-0 text-xs tabular-nums text-muted">
                  {t('insights.workspaceLine', {
                    members: w.members,
                    issues: w.issues,
                    recent: w.issues_recent,
                  })}
                </span>
              </li>
            ))}
          </ul>
        </Panel>
      </div>

      <Panel testId="admin-recent-audit">
        <Panel.Header>
          <div>
            <Panel.Title>{t('insights.changes')}</Panel.Title>
            <Panel.Description>{t('insights.changesHelp')}</Panel.Description>
          </div>
          <MoreLink href={routes.admin('audit')} label={t('tab.audit')} />
        </Panel.Header>
        <ul className="divide-y divide-separator">
          {audit.slice(0, 5).map((e) => (
            <li
              key={e.id}
              className="flex items-center gap-3 px-5 py-2.5 text-sm"
            >
              <code className="shrink-0 text-xs">{e.action}</code>
              <span className="min-w-0 flex-1 truncate text-muted">
                {e.actor_email ?? '—'}
              </span>
              <span className="shrink-0 text-xs text-muted">
                {formatDate(e.at, locale, true)}
              </span>
            </li>
          ))}
          {audit.length === 0 && (
            <li className="px-5 py-3 text-sm text-muted">{t('audit.none')}</li>
          )}
        </ul>
      </Panel>

      <Panel testId="admin-stats">
        <Panel.Header>
          <div>
            <Panel.Title>{t('insights.inventory')}</Panel.Title>
            <Panel.Description>{t('insights.inventoryHelp')}</Panel.Description>
          </div>
        </Panel.Header>
        <dl className="grid grid-cols-2 gap-x-8 px-5 pb-4 sm:grid-cols-3 lg:grid-cols-4">
          {counts.map(([key, value]) => (
            <div
              key={key}
              className="flex items-baseline justify-between gap-3 border-b border-separator py-2"
            >
              <dt className="truncate text-sm text-muted">
                {t(`stat.${key}`)}
              </dt>
              <dd
                className="text-sm font-semibold tabular-nums"
                data-testid={key === 'users' ? undefined : `stat-${key}`}
              >
                {value}
              </dd>
            </div>
          ))}
        </dl>
      </Panel>
    </div>
  );
}

function Hero({
  label,
  value,
  testId,
}: {
  label: string;
  value: number | string;
  testId?: string;
}) {
  return (
    <div className="rounded-2xl border border-separator bg-surface p-5 shadow-xs">
      <p className="text-sm text-muted">{label}</p>
      <p
        className="mt-1 text-3xl font-semibold tabular-nums tracking-tight"
        data-testid={testId}
      >
        {value}
      </p>
    </div>
  );
}

function MoreLink({ href, label }: { href: string; label: string }) {
  return (
    <Link
      href={href}
      className="flex shrink-0 items-center gap-1 text-sm text-accent hover:underline"
    >
      {label}
      <ArrowRight size={14} />
    </Link>
  );
}
