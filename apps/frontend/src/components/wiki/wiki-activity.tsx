'use client';

import { Button, Spinner } from '@heroui/react';
import { useInfiniteQuery } from '@tanstack/react-query';
import { FileText, MessageSquare, SquarePen } from 'lucide-react';
import Link from 'next/link';
import { useLocale, useTranslations } from 'next-intl';
import { useSyncExternalStore } from 'react';
import { homeActivity } from '../../api/generated/home/home';
import type { HomeActivity } from '../../api/generated/model';
import { body } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { routes } from '../../lib/routes';
import { SpaceAvatar } from './space-avatar';

const PAGE = 15;
const ICON = {
  page_created: FileText,
  page_edited: SquarePen,
  page_comment: MessageSquare,
} as const;

const noSubscription = () => () => {};

/**
 * What happened in the wiki lately, newest first and grouped by day: pages made, edited and
 * commented on, in every space the reader may open.
 */
export function WikiActivity({ spaceId }: { spaceId?: string }) {
  const t = useTranslations('wiki');
  const th = useTranslations('homePage');
  const locale = useLocale();
  // In one space the server narrows the feed down before it counts the page.
  const q = useInfiniteQuery({
    queryKey: ['/api/v1/home/activity', 'wiki', spaceId ?? null],
    initialPageParam: undefined as string | undefined,
    queryFn: async ({ pageParam }) =>
      body(
        await homeActivity({
          before: pageParam,
          limit: PAGE,
          app: 'wiki',
          space_id: spaceId,
        }),
      ) ?? [],
    getNextPageParam: (last) =>
      last.length === PAGE ? last[last.length - 1].at : undefined,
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
    <section
      className="flex flex-col gap-4"
      aria-labelledby="wiki-activity-heading"
      data-testid="wiki-activity"
    >
      <h2
        id="wiki-activity-heading"
        className="text-sm font-semibold uppercase tracking-wider text-muted"
      >
        {t('recentActivity')}
      </h2>
      {q.isLoading ? (
        <Spinner aria-label={t('loading')} className="self-center" />
      ) : entries.length === 0 ? (
        <p className="rounded-2xl border border-dashed border-border p-8 text-center text-muted">
          {t('noActivity')}
        </p>
      ) : (
        <div className="flex flex-col gap-5">
          {[...days].map(([day, list]) => (
            <div key={day}>
              <p className="mb-1.5 px-1 text-xs font-medium text-muted">
                {day === today
                  ? th('today')
                  : day === yesterday
                    ? th('yesterday')
                    : formatDate(list[0].at, locale)}
              </p>
              <ul className="divide-y divide-separator overflow-hidden rounded-2xl border border-separator bg-surface">
                {list.map((e) => {
                  const Icon = ICON[e.kind as keyof typeof ICON] ?? SquarePen;
                  return (
                    <li key={`${e.kind}-${e.at}-${e.page_id}`}>
                      <Link
                        href={routes.wikiPage(
                          e.space_key ?? '',
                          e.page_number ?? e.page_id ?? '',
                          e.title,
                        )}
                        className="flex items-start gap-3 px-4 py-2.5 text-sm transition-colors hover:bg-default/60"
                        data-testid="wiki-activity-entry"
                      >
                        <span className="mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg bg-default text-muted">
                          <Icon size={14} />
                        </span>
                        <span className="flex min-w-0 flex-1 flex-col">
                          <span>
                            {th.rich(`kind.${e.kind}`, {
                              who: e.actor_name ?? th('someone'),
                              title: e.title || th('untitled'),
                              b: (chunks) => (
                                <strong className="font-semibold">
                                  {chunks}
                                </strong>
                              ),
                              count: e.count,
                            })}
                          </span>
                          <span className="flex items-center gap-1.5 truncate text-xs text-muted">
                            {e.space_key && (
                              <SpaceAvatar
                                spaceKey={e.space_key}
                                className="size-4 text-[8px]"
                              />
                            )}
                            <span className="truncate">{e.space_name}</span>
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
              </ul>
            </div>
          ))}
          {q.hasNextPage && (
            <Button
              variant="tertiary"
              className="self-center"
              isPending={q.isFetchingNextPage}
              onPress={() => void q.fetchNextPage()}
              data-testid="wiki-activity-more"
            >
              {th('more')}
            </Button>
          )}
        </div>
      )}
    </section>
  );
}
