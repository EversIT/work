'use client';

import { BellRing, CalendarClock, Flame, Settings } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { usePathname } from 'next/navigation';
import { useListOpsAlerts } from '../../api/generated/operations/operations';
import { body } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import {
  BackLink,
  InitialsAvatar,
  NavItem,
  NavLabel,
  SidebarHeader,
} from '../ui/nav';
import { useOpsRole } from './ops-ui';

/**
 * The sidebar of a workspace's operations: alerts, incidents, who is on call, and (for admins) the
 * set-up. Operations is part of the workspace, not an app of its own.
 */
export function OpsSideNav({ onNavigate }: { onNavigate?: () => void }) {
  const t = useTranslations('ops');
  const tn = useTranslations('nav');
  const ctx = useWorkspaceCtx();
  const pathname = usePathname();
  const role = useOpsRole();
  const key = ctx.workspace?.key_prefix ?? '';
  // Alerts nobody has taken yet: the number on the entry.
  const waiting =
    body(
      useListOpsAlerts(
        ctx.workspaceId,
        { status: 'unacknowledged', limit: 1 },
        { query: { enabled: !role.restricted, refetchInterval: 60_000 } },
      ).data,
    )?.total ?? 0;
  const item = (
    href: string,
    icon: typeof BellRing,
    label: string,
    testId: string,
    trailing?: React.ReactNode,
  ) => (
    <NavItem
      href={href}
      active={pathname.startsWith(href)}
      icon={icon}
      testId={testId}
      onClick={onNavigate}
      trailing={trailing}
    >
      {label}
    </NavItem>
  );
  return (
    <div className="flex h-full flex-col gap-3 px-2 py-2" data-testid="ops-nav">
      <BackLink
        href={routes.workspace(key)}
        onClick={onNavigate}
        testId="back-to-workspace"
      >
        {tn('allProjects')}
      </BackLink>
      <SidebarHeader
        avatar={<InitialsAvatar initials={key.slice(0, 2)} />}
        title={t('title')}
        caption={ctx.workspace?.name}
      />
      {role.restricted ? (
        <p className="px-2.5 text-xs text-muted">{t('noAccess')}</p>
      ) : (
        <nav aria-label={t('title')} className="flex flex-col gap-0.5">
          <NavLabel>{t('respond')}</NavLabel>
          {item(
            routes.opsAlerts(key),
            BellRing,
            t('alerts'),
            'ops-nav-alerts',
            waiting > 0 ? (
              <span
                className="rounded-full bg-danger px-1.5 text-[11px] font-semibold text-danger-foreground"
                data-testid="ops-unacked-count"
              >
                {waiting}
              </span>
            ) : undefined,
          )}
          {item(
            routes.opsIncidents(key),
            Flame,
            t('incidents'),
            'ops-nav-incidents',
          )}
          {item(
            routes.opsOnCall(key),
            CalendarClock,
            t('onCall'),
            'ops-nav-on-call',
          )}
          {role.isAdmin && (
            <>
              <div className="mx-2.5 my-1 border-t border-separator" />
              {item(
                routes.opsSettings(key),
                Settings,
                t('settingsLink'),
                'ops-nav-settings',
              )}
            </>
          )}
        </nav>
      )}
    </div>
  );
}
