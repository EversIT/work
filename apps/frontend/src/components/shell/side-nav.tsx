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
import { DashboardNav, QueryNav } from './side-nav-sections';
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
  const pathname = usePathname().replace(/\/$/, '');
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
  const views = list?.views ?? [];
  const activeView = search.get('view') ?? views[0]?.id;
  // What the board list already knows is drawn at once; only its views wait for the details.
  if (!brief || !slug)
    return (
      <div className="h-full px-2 py-2" data-testid="side-nav">
        <BackLink href={base} onClick={onNavigate} testId="back-to-projects">
          {t('allProjects')}
        </BackLink>
      </div>
    );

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
        {views
          .filter((v) => v.type === 'gantt')
          .map((v) => (
            <NavItem
              onClick={onNavigate}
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
            onClick={onNavigate}
            href={routes.backlog(wsKey, slug)}
            active={pathname === routes.backlog(wsKey, slug)}
            icon={ListChecks}
            testId="nav-backlog"
          >
            {t('backlog')}
          </NavItem>
        )}
        {views
          .filter((v) => v.type !== 'gantt')
          .map((v) => {
            const Icon = VIEW_ICON[v.type as keyof typeof VIEW_ICON] ?? Table2;
            return (
              <NavItem
                onClick={onNavigate}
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
      </nav>
      <DashboardNav slug={slug} onNavigate={onNavigate} />
      <QueryNav slug={slug} onNavigate={onNavigate} />
      <nav aria-label={t('tools')} className="flex flex-col gap-0.5">
        <NavLabel>{t('tools')}</NavLabel>
        <NavItem
          onClick={onNavigate}
          href={routes.docs(wsKey, slug)}
          active={pathname === routes.docs(wsKey, slug)}
          icon={BookOpen}
          testId="nav-docs"
        >
          {t('docs')}
        </NavItem>
        <NavItem
          onClick={onNavigate}
          href={routes.goals(wsKey, slug)}
          active={pathname === routes.goals(wsKey, slug)}
          icon={Target}
          testId="nav-goals"
        >
          {t('goals')}
        </NavItem>
        <NavItem
          onClick={onNavigate}
          href={routes.forms(wsKey, slug)}
          active={pathname === routes.forms(wsKey, slug)}
          icon={ClipboardList}
          testId="nav-forms"
        >
          {t('forms')}
        </NavItem>
        <NavItem
          onClick={onNavigate}
          href={routes.components(wsKey, slug)}
          active={pathname === routes.components(wsKey, slug)}
          icon={Boxes}
          testId="nav-components"
        >
          {t('components')}
        </NavItem>
        <NavItem
          onClick={onNavigate}
          href={routes.files(wsKey, slug)}
          active={pathname === routes.files(wsKey, slug)}
          icon={Paperclip}
          testId="nav-files"
        >
          {t('files')}
        </NavItem>
        <NavItem
          onClick={onNavigate}
          href={routes.archive(wsKey, slug)}
          active={pathname === routes.archive(wsKey, slug)}
          icon={Archive}
          testId="nav-archive"
        >
          {t('archive')}
        </NavItem>
        <NavItem
          onClick={onNavigate}
          href={routes.reports(wsKey, slug)}
          active={pathname === routes.reports(wsKey, slug)}
          icon={ChartNoAxesColumn}
          testId="nav-reports"
        >
          {t('reports')}
        </NavItem>
        <NavItem
          onClick={onNavigate}
          href={routes.releases(wsKey, slug)}
          active={pathname === routes.releases(wsKey, slug)}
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
              onClick={onNavigate}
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
                  slug,
                  app.installation_id,
                  page.id,
                );
                return (
                  <NavItem
                    onClick={onNavigate}
                    key={`${app.installation_id}/${page.id}`}
                    href={href}
                    active={
                      pathname === `${board}/apps` &&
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
        onClick={onNavigate}
        href={routes.shortcuts(wsKey, slug)}
        active={pathname === routes.shortcuts(wsKey, slug)}
        icon={Link2}
        testId="nav-manage-shortcuts"
      >
        {t('manageShortcuts')}
      </NavItem>
      <NavItem
        onClick={onNavigate}
        href={routes.projectSettings(wsKey, slug)}
        active={pathname.startsWith(routes.projectSettings(wsKey, slug))}
        icon={Settings}
      >
        {t('projectSettings')}
      </NavItem>
      <NavItem
        onClick={onNavigate}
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
