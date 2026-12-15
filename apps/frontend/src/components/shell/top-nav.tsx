'use client';

import {
  Badge,
  Button,
  Dropdown,
  Tooltip,
  buttonVariants,
  toast,
} from '@heroui/react';
import { routes } from '../../lib/routes';
import { useQueryClient } from '@tanstack/react-query';
import { Bell, ChevronDown, Menu, Plus, Search, Settings } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useParams, usePathname, useRouter } from 'next/navigation';
import { useEffect, useState } from 'react';
import { useLogout } from '../../api/generated/auth/auth';
import { useListNotifications } from '../../api/generated/notifications/notifications';
import { useListAppContributions } from '../../api/generated/extensions/extensions';
import { body } from '../../lib/api';
import { pickText } from '../../lib/extensions';
import { useServerEvents } from '../../lib/events';
import { appPath } from '../../lib/ops-links';
import { fullName } from '../../lib/format';
import { useCurrentUser } from '../../lib/hooks';
import { useCreateIssue } from './create-issue-context';
import { SearchBox } from './search-box';
import { UserAvatar } from './user-avatar';
import { AppSwitcher, AppTitle } from './app-switcher';
import { appOf } from '../../lib/apps';
import { useFrontendVersion, useVersionInfo } from '../version';
import { useCreateProject } from './create-project-context';
import { useOptionalWorkspaceCtx } from './workspace-context';
import { useAccess } from './use-access';
import { readRecentProjects } from '../../lib/recent';
import { prefetchList } from '../../lib/query';

/** The pages that apps contribute for everybody (and for administrators, theirs). */
function AppsMenu({ className }: { className: string }) {
  const t = useTranslations('nav');
  const locale = useLocale();
  const router = useRouter();
  const apps = body(useListAppContributions().data) ?? [];
  const items = apps.flatMap((a) =>
    a.pages
      .filter((p) => p.kind === 'userPage' || p.kind === 'adminPage')
      .map((p) => ({
        // An administration page opens inside the administration, with its sidebar.
        id:
          p.kind === 'adminPage'
            ? routes.adminApp(a.installation_id, p.id)
            : routes.appPage(a.installation_id, 'user', p.id),
        label: pickText(p.title, locale),
        app: a.name,
      })),
  );
  if (!items.length) return null;
  return (
    <Dropdown>
      <Dropdown.Trigger className={className} data-testid="apps-menu">
        {t('apps')}
        <ChevronDown size={14} />
      </Dropdown.Trigger>
      <Dropdown.Popover>
        <Dropdown.Menu
          aria-label={t('apps')}
          onAction={(key) => router.push(String(key))}
        >
          {items.map((i) => (
            <Dropdown.Item key={i.id} id={i.id} textValue={i.label}>
              <span className="flex flex-col">
                <span>{i.label}</span>
                <span className="text-xs text-muted">{i.app}</span>
              </span>
            </Dropdown.Item>
          ))}
        </Dropdown.Menu>
      </Dropdown.Popover>
    </Dropdown>
  );
}

type ListLink = { slug: string; name: string; spaceName: string };

/** Recently opened projects of this workspace first, then the rest, at most six. */
function recent(ctx: { workspaceId: string; lists: ListLink[] }): ListLink[] {
  const seen = readRecentProjects(ctx.workspaceId);
  const byRecency = seen
    .map((slug) => ctx.lists.find((l) => l.slug === slug))
    .filter((l): l is ListLink => !!l);
  return [
    ...byRecency,
    ...ctx.lists.filter((l) => !seen.includes(l.slug)),
  ].slice(0, 6);
}

export function TopNav({
  onMenu,
  showMenu,
}: {
  onMenu: () => void;
  showMenu: boolean;
}) {
  const t = useTranslations('nav');
  const frontend = useFrontendVersion();
  const backend = useVersionInfo()?.version;
  // The backend's version is the one that matters; the frontend's own while it is unknown.
  const shownVersion = backend ?? frontend;
  const router = useRouter();
  const qc = useQueryClient();
  const me = useCurrentUser();
  const ctx = useOptionalWorkspaceCtx();
  const logout = useLogout();
  const create = useCreateIssue();
  const createProject = useCreateProject();
  const access = useAccess();
  const [searchOpen, setSearchOpen] = useState(false);
  const unread =
    body(
      useListNotifications(
        { is_read: false, limit: 50 },
        { query: { refetchInterval: 30_000 } },
      ).data,
    ) ?? [];

  // The projects opened last are likely next: load their settings while nothing else happens.
  const recentSlugs = ctx
    ? recent(ctx)
        .slice(0, 3)
        .map((l) => l.slug)
        .join(',')
    : '';
  const workspaceId = ctx?.workspaceId;
  useEffect(() => {
    if (!workspaceId || !recentSlugs) return;
    const run = () =>
      recentSlugs
        .split(',')
        .forEach((slug) => prefetchList(qc, workspaceId, slug));
    const idle =
      window.requestIdleCallback?.(run) ?? window.setTimeout(run, 1500);
    return () =>
      window.cancelIdleCallback
        ? window.cancelIdleCallback(idle)
        : clearTimeout(idle);
  }, [qc, workspaceId, recentSlugs]);

  const reloadNotifications = () =>
    void qc.invalidateQueries({ queryKey: [`/api/v1/notifications`] });
  useServerEvents((e) => {
    reloadNotifications();
    // `resync`: the stream missed notifications; reload them without a toast.
    if (e.type !== 'notification') return;
    // A page about an alert or incident carries where to look; it stays longer.
    const path = e.url ? appPath(e.url) : null;
    toast(
      e.message,
      path
        ? {
            timeout: 15000,
            actionProps: {
              children: t('open'),
              variant: 'tertiary',
              onPress: () => router.push(path),
            },
          }
        : { timeout: 6000 },
    );
  }, reloadNotifications);

  const wsKey = ctx?.workspace?.key_prefix;
  const home = wsKey ? routes.workspace(wsKey) : '/';
  const pathname = usePathname();
  // The main areas, the one you are in highlighted.
  const navLink = (active: boolean) =>
    `inline-flex h-8 flex-row items-center gap-1 rounded-lg px-3 text-[13px] font-medium transition-colors ${
      active
        ? 'bg-accent-soft text-foreground'
        : 'text-muted hover:bg-default/70 hover:text-foreground'
    }`;
  const app = appOf(pathname);
  const spaceKey = useParams<{ spaceKey?: string }>().spaceKey;
  const place = { workspaceKey: wsKey, spaceKey };
  const ta = useTranslations('apps');
  const settingsLabel =
    app.id === 'projects'
      ? t('workspaceSettings')
      : app.id === 'wiki'
        ? spaceKey
          ? ta('wiki.spaceSettings')
          : ta('wiki.settings')
        : t('settings');
  const iconLink = buttonVariants({
    variant: 'ghost',
    size: 'sm',
    isIconOnly: true,
  });

  return (
    <>
      <header
        className="flex h-13 shrink-0 items-center gap-1 px-3"
        data-testid="top-nav"
      >
        {showMenu && (
          <Button
            isIconOnly
            variant="ghost"
            size="sm"
            className="md:hidden"
            aria-label={t('menu')}
            onPress={onMenu}
          >
            <Menu size={18} />
          </Button>
        )}
        <AppSwitcher
          place={place}
          available={access.apps}
          workspaces={access.workspaces}
          currentWorkspaceId={ctx?.workspaceId}
          canCreate={!!me?.can_create_workspaces}
        />
        <AppTitle
          place={place}
          workspace={
            access.workspaces.length > 1 ? ctx?.workspace?.name : undefined
          }
        />
        <nav
          className={`${app.id === 'projects' ? 'hidden md:flex' : 'hidden'} items-center gap-0.5`}
          aria-label={t('main')}
        >
          <Link href={home} className={navLink(pathname === home)}>
            {t('yourWork')}
          </Link>
          <Link
            href={routes.tasks()}
            className={navLink(pathname === routes.tasks())}
            data-testid="nav-tasks"
          >
            {t('tasks')}
          </Link>
          {wsKey && (
            <Link
              href={routes.issues(wsKey)}
              className={navLink(pathname === routes.issues(wsKey))}
              data-testid="nav-filters"
            >
              {t('filters')}
            </Link>
          )}
          <AppsMenu className={navLink(false)} />
          {ctx && (
            <Dropdown>
              <Dropdown.Trigger
                className={navLink(
                  pathname !== home &&
                    pathname !== routes.tasks() &&
                    !(wsKey && pathname === routes.issues(wsKey)),
                )}
                data-testid="projects-menu"
              >
                {t('projects')}
                <ChevronDown size={14} />
              </Dropdown.Trigger>
              <Dropdown.Popover>
                <Dropdown.Menu
                  aria-label={t('projects')}
                  onAction={(key) => {
                    const k = String(key);
                    if (k === 'create') createProject.open();
                    else
                      router.push(k === 'all' ? home : k.replace(/^go:/, ''));
                  }}
                >
                  <Dropdown.Section aria-label={t('recent')}>
                    {recent(ctx).map((l) => (
                      <Dropdown.Item
                        key={l.slug}
                        id={`go:${routes.project(wsKey ?? '', l.slug)}`}
                        textValue={l.name}
                        onHoverStart={() =>
                          ctx && prefetchList(qc, ctx.workspaceId, l.slug)
                        }
                      >
                        <span className="flex flex-col">
                          <span>{l.name}</span>
                          <span className="text-xs text-muted">
                            {l.spaceName}
                          </span>
                        </span>
                      </Dropdown.Item>
                    ))}
                  </Dropdown.Section>
                  <Dropdown.Item id="all" textValue={t('viewAllProjects')}>
                    {t('viewAllProjects')}
                  </Dropdown.Item>
                  <Dropdown.Item id="create" textValue={t('createProject')}>
                    {t('createProject')}
                  </Dropdown.Item>
                </Dropdown.Menu>
              </Dropdown.Popover>
            </Dropdown>
          )}
        </nav>
        {/* "Create" makes an issue; the wiki creates spaces and pages in place. */}
        {ctx && app.id === 'projects' && (
          <Button
            size="sm"
            className="ml-1 md:ml-2"
            aria-label={t('create')}
            onPress={() => create.open()}
            data-testid="create-button"
            isDisabled={ctx.lists.length === 0}
          >
            <Plus size={14} />
            <span className="hidden sm:inline">{t('create')}</span>
          </Button>
        )}
        <div className="flex-1" />
        {ctx && (
          <div className="hidden w-full max-w-xs md:block">
            <SearchBox />
          </div>
        )}
        {ctx && (
          <Button
            isIconOnly
            variant="ghost"
            size="sm"
            className="md:hidden"
            aria-label={t('search')}
            aria-expanded={searchOpen}
            onPress={() => setSearchOpen((o) => !o)}
          >
            <Search size={18} />
          </Button>
        )}
        <Tooltip>
          <Tooltip.Trigger>
            <Badge.Anchor>
              <Link
                href="/notifications"
                aria-label={t('notifications')}
                className={iconLink}
                data-testid="bell"
              >
                <Bell size={18} />
              </Link>
              {unread.length > 0 && (
                <Badge color="danger" size="sm" data-testid="unread-count">
                  {unread.length > 9 ? '9+' : unread.length}
                </Badge>
              )}
            </Badge.Anchor>
          </Tooltip.Trigger>
          <Tooltip.Content>{t('notifications')}</Tooltip.Content>
        </Tooltip>
        {/* The gear leads to the settings of the app you are in. */}
        <Tooltip>
          <Tooltip.Trigger>
            <Link
              href={app.settings(place)}
              aria-label={settingsLabel}
              className={`${iconLink} hidden md:inline-flex`}
              data-testid={
                app.id === 'projects'
                  ? 'workspace-settings-link'
                  : 'app-settings-link'
              }
            >
              <Settings size={18} />
            </Link>
          </Tooltip.Trigger>
          <Tooltip.Content>{settingsLabel}</Tooltip.Content>
        </Tooltip>
        {me && (
          <Dropdown>
            <Dropdown.Trigger
              className={buttonVariants({
                variant: 'ghost',
                isIconOnly: true,
                size: 'sm',
              })}
              aria-label={t('account')}
              data-testid="user-menu"
            >
              <UserAvatar user={me} />
            </Dropdown.Trigger>
            <Dropdown.Popover>
              <Dropdown.Menu
                aria-label={t('account')}
                onAction={async (key) => {
                  if (key === 'settings') router.push('/settings');
                  if (key === 'portal') router.push(routes.portal());
                  if (key === 'admin') router.push(routes.admin());
                  if (key === 'signout') {
                    await logout.mutateAsync().catch(() => undefined);
                    qc.clear();
                    router.replace('/login');
                  }
                }}
              >
                <Dropdown.Item id="name" textValue={fullName(me)} isDisabled>
                  {fullName(me)}
                </Dropdown.Item>
                <Dropdown.Item id="settings" textValue={t('settings')}>
                  {t('settings')}
                </Dropdown.Item>
                {/* Not an app of its own: the place to ask the service desks for help. */}
                <Dropdown.Item
                  id="portal"
                  textValue={t('servicePortal')}
                  data-testid="service-portal-link"
                >
                  {t('servicePortal')}
                </Dropdown.Item>
                {me.is_instance_admin ? (
                  <Dropdown.Item id="admin" textValue={t('admin')}>
                    {t('admin')}
                  </Dropdown.Item>
                ) : null}
                <Dropdown.Item
                  id="version"
                  textValue={t('version', { version: shownVersion })}
                  isDisabled
                >
                  <span
                    className="text-xs text-muted"
                    data-testid="app-version"
                  >
                    {t('version', { version: shownVersion })}
                  </span>
                </Dropdown.Item>
                <Dropdown.Item
                  id="signout"
                  textValue={t('signOut')}
                  variant="danger"
                >
                  {t('signOut')}
                </Dropdown.Item>
              </Dropdown.Menu>
            </Dropdown.Popover>
          </Dropdown>
        )}
      </header>
      {ctx && searchOpen && (
        <div className="border-b border-border bg-surface p-2 md:hidden">
          <SearchBox className="max-w-none" />
        </div>
      )}
    </>
  );
}
