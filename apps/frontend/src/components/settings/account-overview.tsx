'use client';

import { Chip } from '@heroui/react';
import { ArrowRight } from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { useListApiTokens } from '../../api/generated/api-tokens/api-tokens';
import {
  useListPasskeys,
  useListSessions,
} from '../../api/generated/auth/auth';
import type { Me } from '../../api/generated/model';
import { body } from '../../lib/api';
import { fullName, initials } from '../../lib/format';
import { routes } from '../../lib/routes';
import { CheckIcon } from '../admin/system';
import { AppMark } from '../shell/app-switcher';
import { useAccess } from '../shell/use-access';
import { Panel } from '../ui/settings';

/**
 * Your account at a glance: who you are, how well it is protected, where you are a member and
 * which keys exist, each with the way to the page that changes it.
 */
export function AccountOverview({ me }: { me: Me }) {
  const t = useTranslations('asettings.overview');
  const passkeys = body(useListPasskeys().data) ?? [];
  const sessions = body(useListSessions().data) ?? [];
  const tokens = body(useListApiTokens().data) ?? [];
  const access = useAccess();

  const checks = [
    {
      id: 'mfa',
      state: me.mfa_enabled ? 'ok' : 'warn',
      href: '/settings/security',
    },
    {
      id: 'passkeys',
      state: passkeys.length ? 'ok' : 'off',
      href: '/settings/security',
      count: passkeys.length,
    },
    {
      id: 'sessions',
      state: 'ok',
      href: '/settings/sessions',
      count: sessions.length,
    },
    {
      id: 'tokens',
      state: tokens.length ? 'ok' : 'off',
      href: '/settings/api-tokens',
      count: tokens.length,
    },
  ] as const;

  return (
    <div className="flex flex-col gap-6" data-testid="account-overview">
      <div className="flex items-center gap-4 rounded-2xl border border-separator bg-surface p-5 shadow-xs">
        <span className="flex size-14 shrink-0 items-center justify-center rounded-2xl bg-gradient-to-br from-accent to-accent/60 text-lg font-semibold text-white">
          {initials(me)}
        </span>
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="truncate text-lg font-semibold">{fullName(me)}</span>
          <span className="truncate text-sm text-muted">{me.email}</span>
        </div>
        {me.is_instance_admin && (
          <Chip size="sm" color="accent">
            <Chip.Label>{t('admin')}</Chip.Label>
          </Chip>
        )}
        <Link
          href="/settings/profile"
          className="flex items-center gap-1 text-sm text-accent hover:underline"
        >
          {t('editProfile')}
          <ArrowRight size={14} />
        </Link>
      </div>

      <Panel testId="account-protection">
        <Panel.Header>
          <div>
            <Panel.Title>{t('protection')}</Panel.Title>
            <Panel.Description>
              {me.mfa_enabled ? t('protectedWell') : t('protectMore')}
            </Panel.Description>
          </div>
        </Panel.Header>
        <ul className="grid divide-y divide-separator sm:grid-cols-2 sm:divide-y-0">
          {checks.map((c) => (
            <li key={c.id}>
              <Link
                href={c.href}
                className="flex items-start gap-3 px-5 py-3 transition-colors hover:bg-surface-secondary"
                data-testid={`account-check-${c.id}`}
              >
                <CheckIcon state={c.state} />
                <span className="flex min-w-0 flex-col">
                  <span className="text-sm font-medium">
                    {t(`check.${c.id}.title`)}
                  </span>
                  <span className="text-xs text-muted">
                    {t(`check.${c.id}.${c.state}`, {
                      count: 'count' in c ? c.count : 0,
                    })}
                  </span>
                </span>
              </Link>
            </li>
          ))}
        </ul>
      </Panel>

      <Panel testId="account-memberships">
        <Panel.Header>
          <div>
            <Panel.Title>{t('memberships')}</Panel.Title>
            <Panel.Description>
              {t('membershipsHelp', { count: access.workspaces.length })}
            </Panel.Description>
          </div>
        </Panel.Header>
        <ul className="divide-y divide-separator">
          {access.workspaces.map((w) => (
            <li key={w.id}>
              <Link
                href={
                  w.apps.includes('projects')
                    ? routes.workspace(w.key_prefix)
                    : routes.wiki()
                }
                className="flex items-center gap-3 px-5 py-3 transition-colors hover:bg-surface-secondary"
              >
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">
                    {w.name}
                  </span>
                  <span className="block truncate text-xs text-muted">
                    {w.project?.name}
                  </span>
                </span>
                {w.guest && (
                  <Chip size="sm">
                    <Chip.Label>{t('guest')}</Chip.Label>
                  </Chip>
                )}
                <span className="flex gap-1">
                  {w.apps.map((a) => (
                    <AppMark key={a} app={a} size="xs" />
                  ))}
                </span>
              </Link>
            </li>
          ))}
          {access.workspaces.length === 0 && (
            <li className="px-5 py-3 text-sm text-muted">
              {t('noMemberships')}
            </li>
          )}
        </ul>
      </Panel>
    </div>
  );
}
