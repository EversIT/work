'use client';

import type { Query, QueryClient } from '@tanstack/react-query';
import {
  getGetCardChildrenQueryOptions,
  getGetCardQueryOptions,
  type getCardResponse,
} from '../api/generated/cards/cards';
import { getListCardActivitiesQueryOptions } from '../api/generated/activities/activities';
import { getGetListBySlugQueryOptions } from '../api/generated/lists/lists';
import type { CardOut } from '../api/generated/model';

/**
 * Cache helpers. Mutations used to call `invalidateQueries()` without a filter, which refetched
 * every active query (board, tree, members, settings...) after each comment or field edit. These
 * refetch only what a change can affect. Generated query keys are the request URL, so the
 * filters match on its path.
 */

const path = (q: Query) =>
  typeof q.queryKey[0] === 'string' ? q.queryKey[0] : '';

/** Everything derived from issues: boards and lists, issue pages, searches, sprints, activity. */
const CARD_DATA = [
  /^cards$/, // useCards: the issues of a list view
  /^(widget|issue-query)$/, // dashboard tiles and the issue search
  /^\/api\/v1\/cards\//, // an issue, its children, activity, links
  /^\/api\/v1\/issues\//, // an issue by key
  /^\/api\/v1\/workspaces\/[^/]+\/(cards\/|issues\/mine|activities|ai\/catch-up)/,
  /^\/api\/v1\/lists\/[^/]+\/sprints$/, // sprint counters
];

/** After creating, changing, moving or deleting issues. */
export function invalidateCards(qc: QueryClient) {
  return qc.invalidateQueries({
    predicate: (q) => CARD_DATA.some((re) => re.test(path(q))),
  });
}

/** After a comment or task on one issue: its activity and the workspace activity feeds. */
export function invalidateActivities(qc: QueryClient, cardId: string) {
  return qc.invalidateQueries({
    predicate: (q) => {
      const p = path(q);
      return (
        p === `/api/v1/cards/${cardId}/activities` ||
        /^\/api\/v1\/workspaces\/[^/]+\/activities$/.test(p)
      );
    },
  });
}

/** After changing a list's settings or its views. */
export function invalidateList(qc: QueryClient, listId: string) {
  return qc.invalidateQueries({
    predicate: (q) => {
      const p = path(q);
      return (
        p.startsWith(`/api/v1/lists/${listId}`) ||
        /^\/api\/v1\/workspaces\/[^/]+\/lists\/by-slug\//.test(p)
      );
    },
  });
}

/** An issue the cache already holds: from a list view, an issue's children or a lookup by key. */
export function cachedCard(
  qc: QueryClient,
  cardId: string,
): CardOut | undefined {
  for (const [, data] of qc.getQueriesData<{ cards?: CardOut[] }>({
    queryKey: ['cards'],
  })) {
    const hit = data?.cards?.find((c) => c.id === cardId);
    if (hit) return hit;
  }
  // An issue's children, and issues opened by key (`/browse/ACME-12`).
  for (const [, data] of qc.getQueriesData<{ status: number; data: unknown }>({
    predicate: (q) =>
      /^\/api\/v1\/(cards\/[^/]+\/children|issues\/[^/]+)$/.test(path(q)),
  })) {
    if (data?.status !== 200) continue;
    const list = (
      Array.isArray(data.data) ? data.data : [data.data]
    ) as CardOut[];
    const hit = list.find((c) => c?.id === cardId);
    if (hit) return hit;
  }
  return undefined;
}

/** The cached issue in the shape `useGetCard` returns, for `placeholderData`. */
export function cardPlaceholder(
  qc: QueryClient,
  cardId: string,
): getCardResponse | undefined {
  const card = cachedCard(qc, cardId);
  return card && { status: 200, data: card, headers: new Headers() };
}

/**
 * Starts loading what the issue view shows, while the pointer is still on the way to the click.
 * Each query is fetched only if the cache has nothing fresh.
 */
export function prefetchCard(qc: QueryClient, cardId: string) {
  void qc.prefetchQuery(getGetCardQueryOptions(cardId));
  void qc.prefetchQuery(getListCardActivitiesQueryOptions(cardId));
  void qc.prefetchQuery(getGetCardChildrenQueryOptions(cardId));
}

/** Every query whose request path starts with `prefix`, e.g. `/api/v1/watchers`. */
export function invalidatePath(qc: QueryClient, prefix: string) {
  return qc.invalidateQueries({ predicate: (q) => path(q).startsWith(prefix) });
}

/** Loads a project's settings and views ahead, so opening it starts with the issues at once. */
export function prefetchList(
  qc: QueryClient,
  workspaceId: string,
  slug: string,
) {
  void qc.prefetchQuery(getGetListBySlugQueryOptions(workspaceId, slug));
}
