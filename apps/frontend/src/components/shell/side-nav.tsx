'use client';

import {
  ArrowLeft,
  Calendar,
  GanttChart,
  KanbanSquare,
  List as ListIcon,
  ListChecks,
  Settings,
  Table2,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { useParams, usePathname, useSearchParams } from 'next/navigation';
import { useGetListBySlug } from '../../api/generated/lists/lists';
import { body } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from './workspace-context';

const VIEW_ICON = {
  board: KanbanSquare,
  list: ListIcon,
  calendar: Calendar,
  gantt: GanttChart,
  table: Table2,
} as const;

function NavItem({
  href,
  active,
  icon: Icon,
  children,
  testId,
}: {
  href: string;
  active: boolean;
  icon: React.ComponentType<{ size?: number }>;
  children: React.ReactNode;
  testId?: string;
}) {
  return (
    <Link
      href={href}
      data-testid={testId}
      aria-current={active ? 'page' : undefined}
      className={`group flex h-8 items-center gap-2.5 rounded-lg px-2.5 text-[13px] transition-colors ${
        active
          ? 'bg-surface font-medium text-foreground shadow-xs ring-1 ring-separator'
          : 'text-muted hover:bg-default hover:text-foreground'
      }`}
    >
      <span className={active ? 'text-accent' : ''}>
        <Icon size={16} />
      </span>
      <span className="truncate">{children}</span>
    </Link>
  );
}

/**
 * The project sidebar, as in Jira Cloud: it only exists inside a project and holds that project's
 * views. Everything above the project (switching workspace, all projects, creating one) lives in
 * the top bar, so no separate "space" step is needed to get started.
 */
export function SideNav({ onNavigate }: { onNavigate?: () => void }) {
  const t = useTranslations('nav');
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
  const wsKey = ctx.workspace?.key_prefix ?? '';
  const base = routes.workspace(wsKey);
  const activeView = search.get('view') ?? list?.views[0]?.id;
  if (!list || !brief || !slug)
    return (
      <div className="h-full" data-testid="side-nav" />
    );

  const board = routes.project(wsKey, slug);
  return (
    <div
      className="flex h-full flex-col gap-3 py-2 pr-3 pl-1"
      data-testid="side-nav"
    >
      <Link
        href={base}
        onClick={onNavigate}
        className="flex h-8 items-center gap-2 rounded-lg px-2.5 text-xs font-medium text-muted transition-colors hover:bg-default hover:text-foreground"
        data-testid="back-to-projects"
      >
        <ArrowLeft size={14} />
        {t('allProjects')}
      </Link>
      <div className="flex items-center gap-2.5 rounded-xl px-1.5 py-1">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-gradient-to-br from-accent-hover to-accent text-sm font-bold text-white shadow-sm">
          {brief.name.slice(0, 2).toUpperCase()}
        </span>
        <div className="min-w-0">
          <p
            className="truncate text-sm font-semibold text-foreground"
            data-testid="side-list-name"
          >
            {brief.name}
          </p>
          <p className="text-xs text-muted">
            {brief.methodology === 'scrum'
              ? t('scrumProject')
              : t('kanbanProject')}
          </p>
        </div>
      </div>
      <nav aria-label={t('project')} className="flex flex-col gap-0.5">
        <p className="px-2.5 pb-1 pt-2 text-[11px] font-semibold uppercase tracking-wider text-muted/80">
          {t('planning')}
        </p>
        {list.views
          .filter((v) => v.type === 'gantt')
          .map((v) => (
            <NavItem
              key={v.id}
              href={`${board}?view=${v.id}`}
              active={
                pathname === board && activeView === v.id
              }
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
                active={
                  pathname === board && activeView === v.id
                }
                icon={Icon}
                testId={`nav-view-${v.name}`}
              >
                {v.name}
              </NavItem>
            );
          })}
      </nav>
      <div className="mx-2.5 my-1 border-t border-separator" />
      <NavItem
        href={routes.projectSettings(wsKey, slug)}
        active={pathname.includes('/settings')}
        icon={Settings}
      >
        {t('projectSettings')}
      </NavItem>
    </div>
  );
}
