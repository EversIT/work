'use client';

import { Dropdown } from '@heroui/react';
import { BookOpen, Check, KanbanSquare, LayoutGrid } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { usePathname, useRouter } from 'next/navigation';
import { routes } from '../../lib/routes';

export type AppKind = 'projects' | 'wiki';

/** Which of the two apps the page belongs to. */
export function useCurrentApp(): AppKind {
  return usePathname().startsWith('/wiki') ? 'wiki' : 'projects';
}

const APPS = {
  projects: { icon: KanbanSquare, tone: 'from-[#2684ff] to-[#0052cc]' },
  wiki: { icon: BookOpen, tone: 'from-[#36b37e] to-[#00875a]' },
} as const;

/** The app's mark: a small coloured tile with its icon. */
export function AppMark({ app, size = 'sm' }: { app: AppKind; size?: 'sm' | 'md' }) {
  const { icon: Icon, tone } = APPS[app];
  return (
    <span
      aria-hidden
      className={`flex shrink-0 items-center justify-center rounded-lg bg-gradient-to-br text-white shadow-sm ${tone} ${
        size === 'md' ? 'size-9' : 'size-6 rounded-md'
      }`}
    >
      <Icon size={size === 'md' ? 18 : 14} />
    </span>
  );
}

/**
 * Switches between the apps of the instance, as Atlassian's app switcher does: projects (boards,
 * backlogs, issues) and the wiki. It sits at the top right; the app you are in is ticked.
 */
export function AppSwitcher({ home }: { home: string }) {
  const t = useTranslations('nav');
  const router = useRouter();
  const current = useCurrentApp();
  return (
    <Dropdown>
      <Dropdown.Trigger
        aria-label={t('switchApp')}
        data-testid="app-switcher"
        className="inline-flex h-8 items-center gap-2 rounded-lg px-2 text-[13px] font-medium text-muted transition-colors hover:bg-default hover:text-foreground"
      >
        <LayoutGrid size={16} />
        <span className="hidden lg:inline">
          {current === 'wiki' ? t('appWiki') : t('appProjects')}
        </span>
      </Dropdown.Trigger>
      <Dropdown.Popover placement="bottom end" className="min-w-72">
        <Dropdown.Menu
          aria-label={t('switchApp')}
          onAction={(key) => router.push(key === 'wiki' ? routes.wiki() : home)}
        >
          <Dropdown.Section aria-label={t('apps')}>
            {(['projects', 'wiki'] as const).map((app) => (
              <Dropdown.Item
                key={app}
                id={app}
                textValue={app === 'wiki' ? t('appWiki') : t('appProjects')}
                data-testid={app === 'wiki' ? 'wiki-link' : 'projects-app'}
                className="gap-3 py-2"
              >
                <AppMark app={app} size="md" />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="font-medium text-foreground">
                    {app === 'wiki' ? t('appWiki') : t('appProjects')}
                  </span>
                  <span className="text-xs text-muted">
                    {app === 'wiki' ? t('appWikiDesc') : t('appProjectsDesc')}
                  </span>
                </span>
                {current === app && <Check size={16} className="text-accent" />}
              </Dropdown.Item>
            ))}
          </Dropdown.Section>
        </Dropdown.Menu>
      </Dropdown.Popover>
    </Dropdown>
  );
}
