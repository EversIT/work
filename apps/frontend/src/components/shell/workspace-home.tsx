'use client';

import { routes } from '../../lib/routes';
import { SearchBox } from '../ui/inputs';
import { Button, Table } from '@heroui/react';
import { ArrowRight, BellRing, Plus, Settings } from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { useListMyIssues } from '../../api/generated/cards/cards';
import { body } from '../../lib/api';
import { issueTitle, issueType } from '../../lib/issue';
import { useIsPhone } from '../../lib/media';
import { readRecentProjects } from '../../lib/recent';
import { IssueTypeIcon, PriorityIcon } from '../issue/issue-ui';
import { CatchMeUp } from './catch-me-up';
import { ProjectAvatar } from './project-avatar';
import { spaceGradient } from '../wiki/space-avatar';
import { useCreateProject } from './create-project-context';
import { useWorkspaceCtx } from './workspace-context';
import { useQueryClient } from '@tanstack/react-query';
import { EmptyState, GlowPage, SectionTitle } from '../ui/page';
import { prefetchList } from '../../lib/query';

const noSubscription = () => () => {};

/** "Your work": issues assigned to you, and the projects of the workspace. */
export function WorkspaceHome({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('workspace');
  const to = useTranslations('ops');
  const tn = useTranslations('nav');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const mine = body(useListMyIssues(workspaceId).data) ?? [];
  const router = useRouter();
  const createProject = useCreateProject();
  const [query, setQuery] = useState('');
  const phone = useIsPhone();
  const wsKey = ctx.workspace?.key_prefix ?? '';
  // "Recommended spaces": the projects opened last, then the rest.
  const recommended = useMemo(() => {
    const seen = readRecentProjects(workspaceId);
    return [
      ...seen
        .map((slug) => ctx.lists.find((l) => l.slug === slug))
        .filter((l) => !!l),
      ...ctx.lists.filter((l) => !seen.includes(l.slug)),
    ]
      .filter((l, i, all) => all.indexOf(l) === i)
      .slice(0, 6);
  }, [ctx.lists, workspaceId]);
  const shown = ctx.lists.filter((l) =>
    `${l.name} ${l.spaceName}`
      .toLowerCase()
      .includes(query.trim().toLowerCase()),
  );

  useEffect(() => {
    try {
      localStorage.setItem('work.lastWorkspace', workspaceId);
    } catch {
      /* ignore */
    }
  }, [workspaceId]);

  // The browser's hour; the server, which may be in another time zone, says just "Hello".
  const hour = useSyncExternalStore(
    noSubscription,
    () => new Date().getHours(),
    () => null,
  );
  const greeting = t(
    hour === null
      ? 'greetDay'
      : hour < 11
        ? 'greetMorning'
        : hour < 18
          ? 'greetDay'
          : 'greetEvening',
    { name: ctx.me?.first_name ?? '' },
  );

  return (
    <GlowPage>
      <div className="mx-auto flex max-w-5xl flex-col gap-10 px-4 pt-10 pb-16 md:px-10">
        <header>
          <p className="text-sm font-medium text-muted">{greeting}</p>
          <h1
            className="mt-1 text-3xl font-bold tracking-tight text-foreground"
            data-testid="workspace-title"
          >
            {ctx.workspace?.name}
          </h1>
          <p className="mt-1.5 text-sm text-muted">{t('forYou')}</p>
          {/* Operations belong to the workspace: alerts, incidents, who is on call. */}
          <Link
            href={routes.opsAlerts(wsKey)}
            className="mt-3 inline-flex items-center gap-1.5 rounded-lg border border-separator bg-surface px-3 py-1.5 text-sm font-medium text-foreground shadow-xs transition-colors hover:border-accent/40"
            data-testid="open-operations"
          >
            <BellRing size={14} className="text-danger" />
            {to('title')}
          </Link>
          <Link
            href={routes.workspaceSettings(wsKey)}
            className="mt-3 ml-2 inline-flex items-center gap-1.5 rounded-lg border border-separator bg-surface px-3 py-1.5 text-sm font-medium text-foreground shadow-xs transition-colors hover:border-accent/40"
            data-testid="open-workspace-settings"
          >
            <Settings size={14} className="text-muted" />
            {tn('workspaceSettings')}
          </Link>
          <CatchMeUp workspaceId={workspaceId} />
        </header>

        {recommended.length > 0 && (
          <section aria-label={t('recommended')}>
            <SectionTitle>{t('recommended')}</SectionTitle>
            {/* A row you swipe on phones, a grid on wide screens. */}
            <ul
              className="-mx-4 flex snap-x snap-mandatory gap-4 overflow-x-auto px-4 pb-2 md:mx-0 md:grid md:grid-cols-3 md:overflow-visible md:px-0"
              data-testid="recommended-projects"
            >
              {recommended.map((l) => (
                <li key={l.id} className="w-60 shrink-0 snap-start md:w-auto">
                  <Link
                    href={routes.project(wsKey, l.slug)}
                    onMouseEnter={() =>
                      prefetchList(qc, ctx.workspaceId, l.slug)
                    }
                    onFocus={() => prefetchList(qc, ctx.workspaceId, l.slug)}
                    className="group flex h-full flex-col overflow-hidden rounded-2xl border border-separator bg-surface shadow-xs transition duration-200 hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-lg hover:shadow-black/5"
                  >
                    <span
                      aria-hidden
                      className="h-12 opacity-80 transition group-hover:opacity-100"
                      style={spaceGradient(l.slug)}
                    />
                    <span className="flex flex-1 flex-col gap-1.5 px-4 pb-4">
                      <ProjectAvatar
                        name={l.name}
                        slug={l.slug}
                        className="relative z-10 -mt-5 size-10 text-sm ring-4 ring-surface"
                      />
                      <span className="truncate text-sm font-semibold text-foreground">
                        {l.name}
                      </span>
                      <span className="flex items-center gap-1.5 text-xs text-muted">
                        <span className="truncate">{l.spaceName}</span>
                        <span className="rounded-full bg-default px-1.5 py-px text-[11px] font-medium">
                          {l.methodology === 'scrum' ? t('scrum') : t('kanban')}
                        </span>
                      </span>
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          </section>
        )}

        <section aria-label={t('assignedToMe')}>
          <SectionTitle count={mine.length}>{t('assignedToMe')}</SectionTitle>
          {mine.length === 0 ? (
            <EmptyState testId="no-assigned">{t('noAssigned')}</EmptyState>
          ) : (
            <ul
              className="divide-y divide-separator overflow-hidden rounded-2xl border border-separator bg-surface shadow-xs"
              data-testid="assigned-issues"
            >
              {mine.map((c) => {
                const type = issueType(c, ctx.cardTypes);
                return (
                  <li key={c.id}>
                    <Link
                      href={routes.browse(c.key)}
                      className="group flex min-h-12 items-center gap-3 px-4 py-2 text-sm transition-colors hover:bg-default/60"
                    >
                      <IssueTypeIcon
                        icon={type?.icon}
                        color={type?.color}
                        title={type?.name}
                      />
                      <span className="w-16 shrink-0 text-xs font-medium text-muted md:w-20">
                        {c.key}
                      </span>
                      <span className="min-w-0 flex-1 truncate text-foreground group-hover:text-accent">
                        {issueTitle(c, ctx.cardTypes)}
                      </span>
                      <PriorityIcon value={c.data.priority} />
                      <ArrowRight
                        size={14}
                        className="shrink-0 text-muted opacity-0 transition group-hover:translate-x-0.5 group-hover:opacity-100"
                      />
                    </Link>
                  </li>
                );
              })}
            </ul>
          )}
        </section>

        <section aria-label={t('projectsTitle')}>
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <SectionTitle count={ctx.lists.length} inline>
              {t('projectsTitle')}
            </SectionTitle>
            <div className="flex w-full items-center gap-2 sm:w-auto">
              {ctx.lists.length > 0 && (
                <SearchBox
                  label={t('searchProjects')}
                  value={query}
                  onChange={setQuery}
                  testId="project-search"
                />
              )}
              <Button
                size="sm"
                onPress={createProject.open}
                data-testid="create-project"
              >
                <Plus size={14} />
                {t('createProject')}
              </Button>
            </div>
          </div>
          {ctx.lists.length === 0 ? (
            <div
              className="flex flex-col items-center gap-2 rounded-2xl border border-dashed border-separator px-6 py-12 text-center"
              data-testid="no-projects"
            >
              <p className="text-base font-semibold">{t('emptyTitle')}</p>
              <p className="max-w-md text-sm text-muted">{t('emptyText')}</p>
              <Button
                className="mt-2"
                onPress={createProject.open}
                data-testid="create-first-project"
              >
                {t('createProject')}
              </Button>
            </div>
          ) : phone ? (
            <ul
              className="divide-y divide-separator overflow-hidden rounded-2xl border border-separator bg-surface"
              data-testid="project-cards"
            >
              {shown.length === 0 && (
                <li className="p-6 text-center text-muted">{t('noMatch')}</li>
              )}
              {shown.map((l) => (
                <li key={l.id}>
                  <Link
                    href={routes.project(wsKey, l.slug)}
                    onMouseEnter={() =>
                      prefetchList(qc, ctx.workspaceId, l.slug)
                    }
                    onFocus={() => prefetchList(qc, ctx.workspaceId, l.slug)}
                    className="flex min-h-14 items-center gap-3 px-3 py-2 hover:bg-surface-secondary"
                  >
                    <ProjectAvatar
                      name={l.name}
                      slug={l.slug}
                      className="size-8 text-xs"
                    />
                    <span className="flex min-w-0 flex-col">
                      <span className="truncate text-sm font-medium text-accent">
                        {l.name}
                      </span>
                      <span className="truncate text-xs text-muted">
                        {l.spaceName} ·{' '}
                        {l.methodology === 'scrum' ? t('scrum') : t('kanban')} ·{' '}
                        {l.access_type === 'private'
                          ? t('private')
                          : t('public')}
                      </span>
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          ) : (
            <Table>
              <Table.ScrollContainer>
                <Table.Content
                  aria-label={t('projectsTitle')}
                  onRowAction={(key) =>
                    router.push(
                      routes.project(
                        ctx.workspace?.key_prefix ?? '',
                        String(key),
                      ),
                    )
                  }
                  data-testid="project-table"
                >
                  <Table.Header>
                    <Table.Column isRowHeader id="name">
                      {t('colName')}
                    </Table.Column>
                    <Table.Column id="space">{t('colSpace')}</Table.Column>
                    <Table.Column id="type">{t('colType')}</Table.Column>
                    <Table.Column id="access">{t('colAccess')}</Table.Column>
                  </Table.Header>
                  <Table.Body
                    items={shown}
                    renderEmptyState={() => (
                      <div className="p-6 text-center text-muted">
                        {t('noMatch')}
                      </div>
                    )}
                  >
                    {(l) => (
                      <Table.Row id={l.slug}>
                        <Table.Cell>
                          <span className="flex items-center gap-2.5">
                            <ProjectAvatar
                              name={l.name}
                              slug={l.slug}
                              className="size-7 text-xs"
                            />
                            <span className="font-medium text-foreground">
                              {l.name}
                            </span>
                          </span>
                        </Table.Cell>
                        <Table.Cell>{l.spaceName}</Table.Cell>
                        <Table.Cell>
                          {l.methodology === 'scrum' ? t('scrum') : t('kanban')}
                        </Table.Cell>
                        <Table.Cell>
                          {l.access_type === 'private'
                            ? t('private')
                            : t('public')}
                        </Table.Cell>
                      </Table.Row>
                    )}
                  </Table.Body>
                </Table.Content>
              </Table.ScrollContainer>
            </Table>
          )}
        </section>
      </div>
    </GlowPage>
  );
}
