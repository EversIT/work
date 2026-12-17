'use client';

import Link from 'next/link';
import { useTranslations } from 'next-intl';
import { SCOPES, type ScopeId } from '../../lib/settings-scopes';
import { useCurrentUser } from '../../lib/hooks';
import { routes } from '../../lib/routes';
import { useOptionalWorkspaceCtx } from '../shell/workspace-context';

/** The mark of a scope: its icon and name, in the scope's colour. */
export function ScopeChip({
  scope,
  className = '',
}: {
  scope: ScopeId;
  className?: string;
}) {
  const t = useTranslations('settingsScope');
  const def = SCOPES[scope];
  const Icon = def.icon;
  return (
    <span
      className={`inline-flex items-center gap-1.5 rounded-md px-2 py-0.5 text-[11px] font-semibold uppercase tracking-wide ${def.soft} ${className}`}
      data-testid="settings-scope"
      data-scope={scope}
    >
      <Icon size={12} aria-hidden />
      {t(`name.${scope}`)}
    </span>
  );
}

/** One line under the page's identity saying what a change here affects. */
export function ScopeNote({ scope }: { scope: ScopeId }) {
  const t = useTranslations('settingsScope');
  return (
    <p className="px-1 text-xs leading-snug text-muted">
      {t(`applies.${scope}`)}
    </p>
  );
}

/**
 * The other places settings live, one click away from any settings page, so nothing is hidden
 * behind a menu somewhere else. The page you are on is marked, not linked.
 */
export function OtherSettings({ current }: { current: ScopeId }) {
  const t = useTranslations('settingsScope');
  const ctx = useOptionalWorkspaceCtx();
  const me = useCurrentUser();
  const key = ctx?.workspace?.key_prefix;
  const list = ctx?.lists[0];
  const items: { scope: ScopeId; href: string }[] = [
    { scope: 'account', href: '/settings' },
    ...(key
      ? [{ scope: 'workspace' as const, href: routes.workspaceSettings(key) }]
      : []),
    ...(key && list
      ? [
          {
            scope: 'project' as const,
            href: routes.projectSettings(key, list.slug),
          },
        ]
      : []),
    { scope: 'wiki', href: routes.wikiSettings() },
    ...(key
      ? [{ scope: 'ops' as const, href: routes.opsSettings(key, 'teams') }]
      : []),
    ...(me?.is_instance_admin
      ? [{ scope: 'admin' as const, href: routes.admin() }]
      : []),
  ];
  // A wiki space is one level below the wiki: from its settings the wiki's are a link.
  const here = current === 'space' ? null : current;
  return (
    <nav
      aria-label={t('others')}
      className="mt-auto flex flex-col gap-0.5 border-t border-separator pt-3"
      data-testid="settings-scopes"
    >
      <p className="px-2.5 pb-1 text-[11px] font-semibold uppercase tracking-wider text-muted/80">
        {t('others')}
      </p>
      {items.map(({ scope, href }) => {
        const def = SCOPES[scope];
        const Icon = def.icon;
        const active = scope === here;
        const inner = (
          <>
            <span
              className={`flex size-5 items-center justify-center rounded bg-gradient-to-br text-white ${def.tone}`}
            >
              <Icon size={12} aria-hidden />
            </span>
            {t(`name.${scope}`)}
          </>
        );
        return active ? (
          <span
            key={scope}
            aria-current="page"
            className="flex h-8 items-center gap-2 rounded-lg bg-default px-2.5 text-sm font-medium"
          >
            {inner}
          </span>
        ) : (
          <Link
            key={scope}
            href={href}
            className="flex h-8 items-center gap-2 rounded-lg px-2.5 text-sm text-muted transition-colors hover:bg-default hover:text-foreground"
            data-testid={`settings-scope-link-${scope}`}
          >
            {inner}
          </Link>
        );
      })}
    </nav>
  );
}
