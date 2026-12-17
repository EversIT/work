'use client';

import {
  Calendar,
  Puzzle,
  GanttChart,
  KanbanSquare,
  List as ListIcon,
  ListChecks,
  Rocket,
  Archive,
  BookOpen,
  Boxes,
  ExternalLink,
  Link2,
  Building2,
  LayoutDashboard,
  ClipboardList,
  Target,
  Paperclip,
  ChartNoAxesColumn,
  Settings,
  Table2,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useParams, usePathname, useSearchParams } from 'next/navigation';
import { useGetListBySlug } from '../../api/generated/lists/lists';
import { useListAppContributions } from '../../api/generated/extensions/extensions';
import { body } from '../../lib/api';
import { pickText } from '../../lib/extensions';
import { routes } from '../../lib/routes';
import { useListShortcuts } from '../../api/generated/shortcuts/shortcuts';
import { useWorkspaceCtx } from './workspace-context';
import { ProjectAvatar } from './project-avatar';
import { BackLink, NavItem, NavLabel, SidebarHeader } from '../ui/nav';

const VIEW_ICON = {
  board: KanbanSquare,
  list: ListIcon,
  calendar: Calendar,
  gantt: GanttChart,
  table: Table2,
} as const;

/**
 * The project sidebar: it only exists inside a project and holds that project's
 * views. Everything above the project (switching workspace, all projects, creating one) lives in
 * the top bar, so no separate "space" step is needed to get started.
 */
export function SideNav({ onNavigate }: { onNavigate?: () => void }) {
  const t = useTranslations('nav');
  const locale = useLocale();
  const apps = body(useListAppContributions().data);
  const ctx = useWorkspaceCtx();
  const params = useParams<{ slug?: string }>();
  const pathname = usePathname();
  const search = useSearchParams();
  const slug = params.slug;
  const brief = ctx.lists.find((l) => l.slug === slug);
  const list = body(
    useGetListBySlug(ctx.workspaceId, slug ?? '', {
      query: { enabled: !!slug },
    }).data,
  );
  const shortcuts = body(useListShortcuts(ctx.workspaceId).data) ?? [];
  const wsKey = ctx.workspace?.key_prefix ?? '';
  const base = routes.workspace(wsKey);
  const activeView = search.get('view') ?? list?.views[0]?.id;
  if (!list || !brief || !slug)
    return <div className="h-full" data-testid="side-nav" />;

  const board = routes.project(wsKey, slug);
  return (
    <div
      className="flex h-full flex-col gap-3 px-2 py-2"
      data-testid="side-nav"
    >
      <BackLink href={base} onClick={onNavigate} testId="back-to-projects">
        {t('allProjects')}
      </BackLink>
      <SidebarHeader
        avatar={<ProjectAvatar name={brief.name} slug={slug} />}
        title={brief.name}
        titleTestId="side-list-name"
        caption={
          brief.methodology === 'scrum' ? t('scrumProject') : t('kanbanProject')
        }
      />
      <nav aria-label={t('project')} className="flex flex-col gap-0.5">
        <NavLabel>{t('planning')}</NavLabel>
        {list.views
          .filter((v) => v.type === 'gantt')
          .map((v) => (
            <NavItem
              key={v.id}
              href={`${board}?view=${v.id}`}
              active={pathname === board && activeView === v.id}
              icon={VIEW_ICON.gantt}
              testId={`nav-view-${v.name}`}
            >
              {v.name}
            </NavItem>
          ))}
        {brief.methodology === 'scrum' && (
          <NavItem
            href={routes.backlog(wsKey, slug)}
            active={pathname.endsWith('/backlog')}
            icon={ListChecks}
            testId="nav-backlog"
          >
            {t('backlog')}
          </NavItem>
        )}
        {list.views
          .filter((v) => v.type !== 'gantt')
          .map((v) => {
            const Icon = VIEW_ICON[v.type as keyof typeof VIEW_ICON] ?? Table2;
            return (
              <NavItem
                key={v.id}
                href={`${board}?view=${v.id}`}
                active={pathname === board && activeView === v.id}
                icon={Icon}
                testId={`nav-view-${v.name}`}
              >
                {v.name}
              </NavItem>
            );
          })}
        <NavItem
          href={routes.docs(wsKey, slug)}
          active={pathname.endsWith('/docs')}
          icon={BookOpen}
          testId="nav-docs"
        >
          {t('docs')}
        </NavItem>
        <NavItem
          href={routes.dashboards(wsKey, slug)}
          active={pathname.endsWith('/dashboards')}
          icon={LayoutDashboard}
          testId="nav-dashboards"
        >
          {t('dashboards')}
        </NavItem>
        <NavItem
          href={routes.goals(wsKey, slug)}
          active={pathname.endsWith('/goals')}
          icon={Target}
          testId="nav-goals"
        >
          {t('goals')}
        </NavItem>
        <NavItem
          href={routes.forms(wsKey, slug)}
          active={pathname.endsWith('/forms')}
          icon={ClipboardList}
          testId="nav-forms"
        >
          {t('forms')}
        </NavItem>
        <NavItem
          href={routes.components(wsKey, slug)}
          active={pathname.endsWith('/components')}
          icon={Boxes}
          testId="nav-components"
        >
          {t('components')}
        </NavItem>
        <NavItem
          href={routes.files(wsKey, slug)}
          active={pathname.endsWith('/files')}
          icon={Paperclip}
          testId="nav-files"
        >
          {t('files')}
        </NavItem>
        <NavItem
          href={routes.archive(wsKey, slug)}
          active={pathname.endsWith('/archive')}
          icon={Archive}
          testId="nav-archive"
        >
          {t('archive')}
        </NavItem>
        <NavItem
          href={routes.reports(wsKey, slug)}
          active={pathname.endsWith('/reports')}
          icon={ChartNoAxesColumn}
          testId="nav-reports"
        >
          {t('reports')}
        </NavItem>
        <NavItem
          href={routes.releases(wsKey, slug)}
          active={pathname.endsWith('/releases')}
          icon={Rocket}
          testId="nav-releases"
        >
          {t('releases')}
        </NavItem>
      </nav>
      {shortcuts.length > 0 && (
        <nav
          aria-label={t('shortcuts')}
          className="flex flex-col gap-0.5"
          data-testid="nav-shortcuts"
        >
          <NavLabel>{t('shortcuts')}</NavLabel>
          {shortcuts.map((s) => (
            <NavItem
              key={s.id}
              href={s.url}
              active={false}
              icon={ExternalLink}
              external
            >
              {s.name}
            </NavItem>
          ))}
        </nav>
      )}
      {/* The pages that installed apps add to the project. */}
      {(apps ?? []).some((a) =>
        a.pages.some((p) => p.kind === 'projectPage'),
      ) && (
        <nav aria-label={t('apps')} className="flex flex-col gap-0.5">
          <NavLabel>{t('apps')}</NavLabel>
          {(apps ?? []).flatMap((app) =>
            app.pages
              .filter((p) => p.kind === 'projectPage')
              .map((page) => {
                const href = routes.projectApp(
                  wsKey,
                  app.installation_id,
                  page.id,
                );
                return (
                  <NavItem
                    key={`${app.installation_id}/${page.id}`}
                    href={href}
                    active={
                      pathname.endsWith('/apps') &&
                      search.get('i') === app.installation_id &&
                      search.get('p') === page.id
                    }
                    icon={Puzzle}
                    testId={`nav-app-${app.ext_id}-${page.id}`}
                  >
                    {pickText(page.title, locale)}
                  </NavItem>
                );
              }),
          )}
        </nav>
      )}
      <div className="mx-2.5 my-1 border-t border-separator" />
      <NavItem
        href={routes.shortcuts(wsKey, slug)}
        active={pathname.endsWith('/shortcuts')}
        icon={Link2}
        testId="nav-manage-shortcuts"
      >
        {t('manageShortcuts')}
      </NavItem>
      <NavItem
        href={routes.projectSettings(wsKey, slug)}
        active={pathname.includes('/boards/') && pathname.includes('/settings')}
        icon={Settings}
      >
        {t('projectSettings')}
      </NavItem>
      <NavItem
        href={routes.workspaceSettings(wsKey)}
        active={pathname.startsWith(routes.workspaceSettings(wsKey))}
        icon={Building2}
        testId="nav-workspace-settings"
      >
        {t('workspaceSettings')}
      </NavItem>
    </div>
  );
}
