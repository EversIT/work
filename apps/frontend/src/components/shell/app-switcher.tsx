'use client';

import { Chip, Dropdown } from '@heroui/react';
import { Check, Grip, Plus, Search } from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { usePathname, useRouter } from 'next/navigation';
import { useEffect, useState } from 'react';
import {
  APPS,
  appById,
  appOf,
  type AppDef,
  type AppId,
  type AppPlace,
} from '../../lib/apps';
import { rememberWorkspace } from '../../lib/current-workspace';
import { readVisits, type Visit } from '../../lib/recent';
import { routes } from '../../lib/routes';
import { Brand } from '../brand';
import type { WorkspaceAccess } from './use-access';

/** The app the page belongs to. */
export function useCurrentApp(): AppDef {
  return appOf(usePathname());
}

/** The app's mark: a small coloured tile with its icon. */
export function AppMark({
  app,
  size = 'sm',
}: {
  app: AppId;
  size?: 'xs' | 'sm' | 'md';
}) {
  const { icon: Icon, tone } = appById(app);
  const box = {
    xs: 'size-5 rounded',
    sm: 'size-6 rounded-md',
    md: 'size-9 rounded-lg',
  }[size];
  return (
    <span
      aria-hidden
      className={`flex shrink-0 items-center justify-center bg-gradient-to-br text-white shadow-sm ${tone} ${box}`}
    >
      <Icon size={size === 'md' ? 18 : size === 'sm' ? 14 : 12} />
    </span>
  );
}

/**
 * The app you are in, at the left of the top bar: its mark and name lead to its start page. With
 * several workspaces it also says which one you are in.
 */
export function AppTitle({
  place,
  workspace,
}: {
  place: AppPlace;
  workspace?: string;
}) {
  const t = useTranslations('apps');
  const app = useCurrentApp();
  return (
    <Link
      href={app.href(place)}
      className="mr-1 flex min-w-0 items-center gap-2 rounded-lg px-1.5 py-1 text-sm font-semibold text-foreground transition-colors hover:bg-default"
      data-testid={app.id === 'wiki' ? 'wiki-home' : 'app-title'}
    >
      <AppMark app={app.id} />
      <span className="hidden sm:inline">{t(`${app.id}.name`)}</span>
      {workspace && app.id !== 'home' && (
        <span
          className="hidden max-w-36 truncate font-normal text-muted md:inline"
          data-testid="current-workspace"
        >
          · {workspace}
        </span>
      )}
    </Link>
  );
}

/** Where an app of a workspace opens. */
function appHome(app: AppId, w: WorkspaceAccess): string {
  if (app === 'assets') return routes.assets();
  return app === 'wiki' ? routes.wiki() : routes.workspace(w.key_prefix);
}

/**
 * Switches between the apps of the instance, as Atlassian's app switcher does: Home, then each
 * app, and when you are in several workspaces each app once per workspace ("Projects · test-1",
 * "Projects · test-2"), so the way into another workspace is the same as into another app. Only
 * what the person has something in is offered: a guest of one wiki space sees Home and that wiki.
 * Below, the places opened lately and the way to a new workspace. Alt+Shift+W opens it from
 * anywhere.
 */
export function AppSwitcher({
  place,
  available,
  workspaces,
  currentWorkspaceId,
  canCreate = false,
}: {
  place: AppPlace;
  /** The apps the person has something in; the others are not offered. */
  available: Set<AppId>;
  workspaces: WorkspaceAccess[];
  currentWorkspaceId?: string;
  /** Instance administrators (by default the only ones) may start workspaces. */
  canCreate?: boolean;
}) {
  const t = useTranslations('apps');
  const router = useRouter();
  const current = useCurrentApp();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  // Read when the menu opens: places opened since then belong in it.
  const [visits, setVisits] = useState<Visit[]>([]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (
        e.altKey &&
        e.shiftKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        e.code === 'KeyW'
      ) {
        e.preventDefault();
        setVisits(readVisits().slice(0, 5));
        setOpen((o) => !o);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const several = workspaces.length > 1;
  const q = query.trim().toLowerCase();
  const matches = (...parts: (string | undefined)[]) =>
    !q || parts.join(' ').toLowerCase().includes(q);

  /** The entries of one app: one, or one per workspace that has it. */
  const entries = (app: AppDef) => {
    const name = t(`${app.id}.name`);
    if (app.id === 'home' || !several) {
      if (!matches(name)) return [];
      return [
        <Dropdown.Item
          key={app.id}
          id={app.id}
          textValue={name}
          data-testid={app.testId}
          className="gap-3 py-2"
        >
          <AppMark app={app.id} size="md" />
          <span className="flex min-w-0 flex-1 flex-col">
            <span className="font-medium text-foreground">{name}</span>
            <span className="text-xs text-muted">
              {t(`${app.id}.description`)}
            </span>
          </span>
          {current.id === app.id && <Check size={16} className="text-accent" />}
        </Dropdown.Item>,
      ];
    }
    const own = workspaces.filter((w) => w.apps.includes(app.id));
    // The entry of the workspace you are in keeps the app's own test id.
    const mainId = (own.find((w) => w.id === currentWorkspaceId) ?? own[0])?.id;
    return own
      .filter((w) => matches(name, w.name, w.key_prefix, w.project?.name))
      .map((w) => {
        const here = current.id === app.id && w.id === currentWorkspaceId;
        return (
          <Dropdown.Item
            key={`${app.id}:${w.id}`}
            id={`${app.id}:${w.id}`}
            textValue={`${name} ${w.name}`}
            data-testid={
              w.id === mainId ? app.testId : `app-${app.id}-${w.key_prefix}`
            }
            className="gap-3 py-1.5"
          >
            <AppMark app={app.id} size="md" />
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="font-medium text-foreground">{name}</span>
              <span className="flex items-center gap-1.5 truncate text-xs text-muted">
                <span className="truncate">{w.name}</span>
                {w.guest && (
                  <Chip size="sm" className="h-4 px-1">
                    <Chip.Label className="text-[10px]">
                      {t('guest')}
                    </Chip.Label>
                  </Chip>
                )}
              </span>
            </span>
            {here && <Check size={16} className="text-accent" />}
          </Dropdown.Item>
        );
      });
  };

  const items = APPS.filter((app) => available.has(app.id)).flatMap(entries);

  return (
    <Dropdown
      isOpen={open}
      onOpenChange={(o) => {
        if (o) setVisits(readVisits().slice(0, 5));
        else setQuery('');
        setOpen(o);
      }}
    >
      <Dropdown.Trigger
        aria-label={t('switch')}
        data-testid="app-switcher"
        className="inline-flex size-8 items-center justify-center rounded-lg text-muted transition-colors hover:bg-default hover:text-foreground"
      >
        <Grip size={18} />
      </Dropdown.Trigger>
      <Dropdown.Popover placement="bottom start" className="w-80">
        <div className="flex items-center gap-2 border-b border-separator px-3 py-2.5 text-sm font-semibold">
          <Brand />
        </div>
        {workspaces.length > 3 && (
          <label className="flex items-center gap-2 border-b border-separator px-3 py-2">
            <Search size={14} className="text-muted" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              // Letters go into the field, not to the menu's type-ahead.
              onKeyDown={(e) => e.stopPropagation()}
              placeholder={t('search')}
              aria-label={t('search')}
              className="min-w-0 flex-1 bg-transparent text-sm outline-none"
              data-testid="app-switcher-search"
            />
          </label>
        )}
        <Dropdown.Menu
          aria-label={t('switch')}
          className="max-h-[70vh] overflow-y-auto"
          onAction={(key) => {
            const k = String(key);
            if (k === 'create') return router.push('/?create=workspace');
            if (k.startsWith('go:')) return router.push(k.slice(3));
            const [app, wsId] = k.split(':') as [AppId, string | undefined];
            const w = wsId ? workspaces.find((x) => x.id === wsId) : undefined;
            if (w) {
              rememberWorkspace(w.id);
              return router.push(appHome(app, w));
            }
            router.push(appById(app).href(place));
          }}
        >
          <Dropdown.Section aria-label={t('title')}>{items}</Dropdown.Section>
          {visits.length > 0 && !q ? (
            <Dropdown.Section
              aria-label={t('recent')}
              className="border-t border-separator pt-1"
            >
              <Dropdown.Item
                id="recent-label"
                textValue={t('recent')}
                isDisabled
                className="py-1"
              >
                <span className="text-[11px] font-semibold uppercase tracking-wider text-muted">
                  {t('recent')}
                </span>
              </Dropdown.Item>
              <>
                {visits.map((v) => (
                  <Dropdown.Item
                    key={v.href}
                    id={`go:${v.href}`}
                    textValue={v.title}
                    className="gap-2.5"
                    data-testid="recent-visit"
                  >
                    <AppMark app={v.app} size="xs" />
                    <span className="flex min-w-0 flex-col">
                      <span className="truncate text-sm">{v.title}</span>
                      {v.caption && (
                        <span className="truncate text-xs text-muted">
                          {v.caption}
                        </span>
                      )}
                    </span>
                  </Dropdown.Item>
                ))}
              </>
            </Dropdown.Section>
          ) : null}
          {canCreate ? (
            <Dropdown.Section
              aria-label={t('createWorkspace')}
              className="border-t border-separator pt-1"
            >
              <Dropdown.Item
                id="create"
                textValue={t('createWorkspace')}
                data-testid="workspace-create"
              >
                <Plus size={15} className="text-muted" />
                {t('createWorkspace')}
              </Dropdown.Item>
            </Dropdown.Section>
          ) : null}
        </Dropdown.Menu>
        <p className="border-t border-separator px-3 py-1.5 text-[11px] text-muted">
          {t('shortcut')}{' '}
          <kbd className="rounded border border-separator bg-default px-1 font-sans">
            Alt
          </kbd>
          +
          <kbd className="rounded border border-separator bg-default px-1 font-sans">
            Shift
          </kbd>
          +
          <kbd className="rounded border border-separator bg-default px-1 font-sans">
            W
          </kbd>
        </p>
      </Dropdown.Popover>
    </Dropdown>
  );
}
