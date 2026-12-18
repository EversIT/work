'use client';

import { useListAssetSchemas } from '../../api/generated/assets/assets';
import { Button, Chip, Spinner } from '@heroui/react';
import { useInfiniteQuery, useQueries } from '@tanstack/react-query';
import {
  ArrowRight,
  BookOpen,
  FileText,
  MessageSquare,
  Pencil,
  Plus,
  SquarePen,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useSyncExternalStore } from 'react';
import {
  useListMyIssues,
  getListMyIssuesQueryOptions,
} from '../../api/generated/cards/cards';
import { homeActivity } from '../../api/generated/home/home';
import type { HomeActivity } from '../../api/generated/model';
import { getGetWorkspaceTreeQueryOptions } from '../../api/generated/spaces/spaces';
import { getListWikiSpacesQueryOptions } from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { formatDate, relativeTime } from '../../lib/format';
import {
  useAllWorkspaces,
  useCardTypes,
  useCurrentUser,
} from '../../lib/hooks';
import { issueTitle, issueType } from '../../lib/issue';
import { useVisits } from '../../lib/recent';
import { rememberWorkspace } from '../../lib/current-workspace';
import { routes } from '../../lib/routes';
import { IssueTypeIcon, PriorityIcon } from '../issue/issue-ui';
import { AppMark } from '../shell/app-switcher';
import { useAccess } from '../shell/use-access';
import { ProjectAvatar } from '../shell/project-avatar';
import { EmptyState, GlowPage, ListCard, SectionTitle } from '../ui/page';
import { SpaceAvatar, spaceGradient } from '../wiki/space-avatar';

type Workspace = ReturnType<typeof useAllWorkspaces>['workspaces'][number];

const noSubscription = () => () => {};

/**
 * Home: everything you are part of in one place. The apps with what waits for
 * you there, the places you opened lately, the issues assigned to you, and what happened in your
 * projects and the wiki, each entry leading to where it happened.
 */
export function HomePage({ workspaces }: { workspaces: Workspace[] }) {
  const t = useTranslations('homePage');
  const me = useCurrentUser();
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
    { name: me?.first_name ?? '' },
  );

  // What each workspace holds: its projects and its wiki spaces.
  const trees = useQueries({
    queries: workspaces.map((w) => getGetWorkspaceTreeQueryOptions(w.id)),
  });
  const spaces = useQueries({
    queries: workspaces.map((w) => getListWikiSpacesQueryOptions(w.id)),
  });
  const assigned = useQueries({
    queries: workspaces.map((w) => getListMyIssuesQueryOptions(w.id)),
  });
  const projectCount = trees.reduce(
    (n, q) =>
      n + (body(q.data)?.spaces ?? []).reduce((m, s) => m + s.lists.length, 0),
    0,
  );
  const spaceCount = spaces.reduce(
    (n, q) => n + (body(q.data)?.length ?? 0),
    0,
  );
  const assignedCount = assigned.reduce(
    (n, q) => n + (body(q.data)?.length ?? 0),
    0,
  );
  const access = useAccess();
  const first =
    access.workspaces.find((w) => w.apps.includes('projects')) ?? workspaces[0];
  // Asset schemas belong to the organisation of the first workspace.
  const schemaCount =
    body(
      useListAssetSchemas(workspaces[0]?.project_id ?? '', {
        query: { enabled: !!workspaces[0]?.project_id },
      }).data,
    )?.length ?? 0;

  return (
    <GlowPage>
      <div className="mx-auto flex max-w-6xl flex-col gap-10 px-4 pt-10 pb-16 md:px-10">
        <header>
          <p className="text-sm font-medium text-muted">{greeting}</p>
          <h1
            className="mt-1 text-3xl font-bold tracking-tight text-foreground"
            data-testid="home-title"
          >
            {t('title')}
          </h1>
          <p className="mt-1.5 text-sm text-muted">{t('subtitle')}</p>
        </header>

        <section aria-label={t('apps')}>
          <SectionTitle>{t('apps')}</SectionTitle>
          <ul
            className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3"
            data-testid="home-apps"
          >
            {access.apps.has('projects') && (
              <AppTile
                app="projects"
                href={
                  first ? routes.workspace(first.key_prefix) : routes.home()
                }
                stat={t('projectsStat', {
                  projects: projectCount,
                  assigned: assignedCount,
                })}
                testId="home-app-projects"
              />
            )}
            {access.apps.has('wiki') && (
              <AppTile
                app="wiki"
                href={routes.wiki()}
                stat={t('wikiStat', { spaces: spaceCount })}
                testId="home-app-wiki"
              />
            )}
            {access.apps.has('assets') && (
              <AppTile
                app="assets"
                href={routes.assets()}
                stat={t('assetsStat', { schemas: schemaCount })}
                testId="home-app-assets"
              />
            )}
          </ul>
        </section>

        <RecentlyOpened />

        <div className="grid gap-10 lg:grid-cols-[minmax(0,1fr)_20rem]">
          <div className="flex min-w-0 flex-col gap-10">
            <section aria-label={t('assigned')}>
              <SectionTitle count={assignedCount}>{t('assigned')}</SectionTitle>
              {assignedCount === 0 ? (
                <EmptyState testId="home-no-assigned">
                  {t('noAssigned')}
                </EmptyState>
              ) : (
                <div className="flex flex-col gap-4">
                  {workspaces.map((w) => (
                    <AssignedIn
                      key={w.id}
                      workspace={w}
                      showName={workspaces.length > 1}
                    />
                  ))}
                </div>
              )}
            </section>
            <Feed />
          </div>

          <aside aria-label={t('memberships')} className="flex flex-col gap-4">
            <SectionTitle inline>{t('memberships')}</SectionTitle>
            {workspaces.map((w, i) => (
              <Membership
                key={w.id}
                workspace={w}
                projects={(body(trees[i]?.data)?.spaces ?? []).flatMap(
                  (s) => s.lists,
                )}
                spaces={body(spaces[i]?.data) ?? []}
                guest={!!w.project?.restricted}
              />
            ))}
          </aside>
        </div>
      </div>
    </GlowPage>
  );
}

function AppTile({
  app,
  href,
  stat,
  testId,
}: {
  app: 'projects' | 'wiki' | 'assets';
  href: string;
  stat: string;
  testId: string;
}) {
  const ta = useTranslations('apps');
  return (
    <li>
      <Link
        href={href}
        data-testid={testId}
        className="group flex h-full items-center gap-4 rounded-2xl border border-separator bg-surface p-4 shadow-xs transition duration-200 hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-lg hover:shadow-black/5"
      >
        <AppMark app={app} size="md" />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="font-semibold text-foreground">
            {ta(`${app}.name`)}
          </span>
          <span className="truncate text-xs text-muted">
            {ta(`${app}.description`)}
          </span>
          <span className="mt-1 text-xs font-medium text-foreground/80">
            {stat}
          </span>
        </span>
        <ArrowRight
          size={16}
          className="shrink-0 text-muted transition group-hover:translate-x-0.5 group-hover:text-foreground"
        />
      </Link>
    </li>
  );
}

/** The places opened last in this browser, in any app. */
function RecentlyOpened() {
  const t = useTranslations('homePage');
  const locale = useLocale();
  const visits = useVisits(6);
  if (visits.length === 0) return null;
  return (
    <section aria-label={t('recent')}>
      <SectionTitle>{t('recent')}</SectionTitle>
      <ul
        className="-mx-4 flex snap-x snap-mandatory gap-4 overflow-x-auto px-4 pb-2 md:mx-0 md:grid md:grid-cols-3 md:overflow-visible md:px-0"
        data-testid="home-recent"
      >
        {visits.map((v) => (
          <li key={v.href} className="w-60 shrink-0 snap-start md:w-auto">
            <Link
              href={v.href}
              className="group flex h-full flex-col overflow-hidden rounded-2xl border border-separator bg-surface shadow-xs transition duration-200 hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-lg hover:shadow-black/5"
            >
              <span
                aria-hidden
                className="h-10 opacity-80 transition group-hover:opacity-100"
                style={spaceGradient(v.mark ?? v.title)}
              />
              <span className="flex flex-1 flex-col gap-1 px-4 pb-4">
                <span className="relative z-10 -mt-4 w-fit rounded-md ring-4 ring-surface">
                  <AppMark app={v.app} />
                </span>
                <span className="truncate text-sm font-semibold text-foreground">
                  {v.title}
                </span>
                <span className="truncate text-xs text-muted">
                  {v.caption ? `${v.caption} · ` : ''}
                  {relativeTime(new Date(v.at).toISOString(), locale)}
                </span>
              </span>
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The issues assigned to you in one workspace. */
function AssignedIn({
  workspace,
  showName,
}: {
  workspace: Workspace;
  showName: boolean;
}) {
  const mine = body(useListMyIssues(workspace.id).data) ?? [];
  const types = useCardTypes(workspace.id);
  if (mine.length === 0) return null;
  return (
    <div>
      {showName && (
        <p className="mb-1.5 px-1 text-xs font-medium text-muted">
          {workspace.name}
        </p>
      )}
      <ListCard testId="home-assigned">
        {mine.slice(0, 8).map((c) => {
          const type = issueType(c, types);
          return (
            <li key={c.id}>
              <Link
                href={routes.browse(c.key)}
                className="group flex min-h-11 items-center gap-3 px-4 py-2 text-sm transition-colors hover:bg-default/60"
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
                  {issueTitle(c, types)}
                </span>
                <PriorityIcon value={c.data.priority} />
              </Link>
            </li>
          );
        })}
      </ListCard>
    </div>
  );
}

const KIND_ICON = {
  issue_created: Plus,
  issue_updated: Pencil,
  issue_comment: MessageSquare,
  page_created: FileText,
  page_edited: SquarePen,
  page_comment: MessageSquare,
} as const;

/** Where an entry of the feed leads. */
function entryHref(e: HomeActivity): string {
  if (e.issue_key) return routes.browse(e.issue_key);
  if (e.space_key && e.page_id)
    return routes.wikiPage(e.space_key, e.page_number ?? e.page_id, e.title);
  return routes.home();
}

/** What happened lately, across projects and the wiki, grouped by day. */
function Feed() {
  const t = useTranslations('homePage');
  const locale = useLocale();
  const q = useInfiniteQuery({
    queryKey: ['/api/v1/home/activity', 'feed'],
    initialPageParam: undefined as string | undefined,
    queryFn: async ({ pageParam }) =>
      body(await homeActivity({ before: pageParam, limit: 30 })) ?? [],
    getNextPageParam: (last) =>
      last.length === 30 ? last[last.length - 1].at : undefined,
  });
  const entries = q.data?.pages.flat() ?? [];
  // Grouped by the reader's calendar day.
  const days = new Map<string, HomeActivity[]>();
  for (const e of entries) {
    const day = new Date(e.at).toDateString();
    days.set(day, [...(days.get(day) ?? []), e]);
  }
  // The reader's calendar; none on the server.
  const today = useSyncExternalStore(
    noSubscription,
    () => new Date().toDateString(),
    () => '',
  );
  const yesterday = useSyncExternalStore(
    noSubscription,
    () => new Date(Date.now() - 86_400_000).toDateString(),
    () => '',
  );
  return (
    <section aria-label={t('activity')}>
      <SectionTitle>{t('activity')}</SectionTitle>
      {q.isLoading ? (
        <div className="flex justify-center p-8">
          <Spinner aria-label={t('activity')} />
        </div>
      ) : entries.length === 0 ? (
        <EmptyState testId="home-no-activity">{t('noActivity')}</EmptyState>
      ) : (
        <div className="flex flex-col gap-5" data-testid="home-feed">
          {[...days].map(([day, list]) => (
            <div key={day}>
              <p className="mb-1.5 px-1 text-xs font-medium text-muted">
                {day === today
                  ? t('today')
                  : day === yesterday
                    ? t('yesterday')
                    : formatDate(list[0].at, locale)}
              </p>
              <ListCard testId="home-feed-day">
                {list.map((e) => {
                  const Icon =
                    KIND_ICON[e.kind as keyof typeof KIND_ICON] ?? Pencil;
                  const where = e.issue_key
                    ? `${e.issue_key} · ${e.workspace_name}`
                    : (e.space_name ?? e.workspace_name);
                  return (
                    <li key={`${e.kind}-${e.at}-${e.card_id ?? e.page_id}`}>
                      <Link
                        href={entryHref(e)}
                        className="group flex items-start gap-3 px-4 py-2.5 text-sm transition-colors hover:bg-default/60"
                        data-testid="home-feed-entry"
                      >
                        <span className="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg bg-default text-muted">
                          <Icon size={14} />
                        </span>
                        <span className="flex min-w-0 flex-1 flex-col">
                          <span className="text-foreground">
                            {t.rich(`kind.${e.kind}`, {
                              who: e.actor_name ?? t('someone'),
                              title: e.title || t('untitled'),
                              b: (chunks) => (
                                <strong className="font-semibold">
                                  {chunks}
                                </strong>
                              ),
                              count: e.count,
                            })}
                          </span>
                          <span className="flex items-center gap-1.5 truncate text-xs text-muted">
                            <AppMark
                              app={e.issue_key ? 'projects' : 'wiki'}
                              size="xs"
                            />
                            <span className="truncate">{where}</span>
                            <span aria-hidden>·</span>
                            <span className="shrink-0">
                              {new Date(e.at).toLocaleTimeString(locale, {
                                hour: '2-digit',
                                minute: '2-digit',
                              })}
                            </span>
                          </span>
                        </span>
                      </Link>
                    </li>
                  );
                })}
              </ListCard>
            </div>
          ))}
          {q.hasNextPage && (
            <Button
              variant="tertiary"
              className="self-center"
              isPending={q.isFetchingNextPage}
              onPress={() => void q.fetchNextPage()}
              data-testid="home-feed-more"
            >
              {t('more')}
            </Button>
          )}
        </div>
      )}
    </section>
  );
}

/** One workspace you belong to: its projects and its wiki spaces. */
function Membership({
  workspace,
  projects,
  spaces,
  guest,
}: {
  workspace: Workspace;
  projects: { id: string; name: string; slug: string }[];
  spaces: { id: string; key: string; name: string }[];
  /** Only what was shared with them is theirs here. */
  guest: boolean;
}) {
  const t = useTranslations('homePage');
  return (
    <div
      className="flex flex-col gap-3 rounded-2xl border border-separator bg-surface p-4 shadow-xs"
      data-testid="home-membership"
    >
      <Link
        // A guest of the wiki only has the wiki here.
        href={
          guest && projects.length === 0
            ? routes.wiki()
            : routes.workspace(workspace.key_prefix)
        }
        onClick={() => rememberWorkspace(workspace.id)}
        className="group flex items-center gap-2.5"
      >
        <ProjectAvatar
          name={workspace.name}
          slug={workspace.key_prefix}
          className="size-8 text-xs"
        />
        <span className="min-w-0">
          <span className="flex items-center gap-1.5 truncate text-sm font-semibold group-hover:text-accent">
            {workspace.name}
            {guest && (
              <Chip size="sm" className="h-4 px-1" data-testid="home-guest">
                <Chip.Label className="text-[10px]">{t('guest')}</Chip.Label>
              </Chip>
            )}
          </span>
          <span className="block truncate text-xs text-muted">
            {workspace.project?.name}
          </span>
        </span>
      </Link>
      {projects.length > 0 && (
        <div>
          <p className="mb-1 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted/80">
            <AppMark app="projects" size="xs" />
            {t('projects')}
          </p>
          <ul className="flex flex-col">
            {projects.slice(0, 5).map((p) => (
              <li key={p.id}>
                <Link
                  href={routes.project(workspace.key_prefix, p.slug)}
                  className="flex h-8 items-center gap-2 rounded-lg px-1.5 text-[13px] hover:bg-default/70"
                >
                  <ProjectAvatar
                    name={p.name}
                    slug={p.slug}
                    className="size-5 text-[9px]"
                    workspaceId={workspace.id}
                    listId={p.id}
                  />
                  <span className="truncate">{p.name}</span>
                </Link>
              </li>
            ))}
          </ul>
        </div>
      )}
      {spaces.length > 0 && (
        <div>
          <p className="mb-1 flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wider text-muted/80">
            <AppMark app="wiki" size="xs" />
            {t('spaces')}
          </p>
          <ul className="flex flex-col">
            {spaces.slice(0, 5).map((s) => (
              <li key={s.id}>
                <Link
                  href={routes.wikiSpace(s.key)}
                  onClick={() => rememberWorkspace(workspace.id)}
                  className="flex h-8 items-center gap-2 rounded-lg px-1.5 text-[13px] hover:bg-default/70"
                >
                  <SpaceAvatar spaceKey={s.key} className="size-5 text-[8px]" />
                  <span className="truncate">{s.name}</span>
                </Link>
              </li>
            ))}
          </ul>
        </div>
      )}
      {projects.length === 0 && spaces.length === 0 && (
        <p className="flex items-center gap-2 text-xs text-muted">
          <BookOpen size={12} />
          {t('emptyWorkspace')}
        </p>
      )}
    </div>
  );
}
