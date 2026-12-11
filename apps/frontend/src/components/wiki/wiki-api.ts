import { useQueries, type QueryClient } from '@tanstack/react-query';
import {
  getListWikiSpacesQueryOptions,
  syncWikiPage,
  useGetWikiPage,
  useGetWikiPageByNumber,
  useListWikiSpaces,
  wikiPagePresence,
} from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { useAllWorkspaces } from '../../lib/hooks';
import { invalidatePath } from '../../lib/query';
import type { CollabEndpoints } from '../rich/collab-client';

/** Live editing of a page: the same protocol as issue fields, at the page's own address. */
export function pageEndpoints(pageId: string): CollabEndpoints {
  return {
    sync: (b, init) => syncWikiPage(pageId, b, init),
    presence: (b, init) => wikiPagePresence(pageId, b, init),
    events: `/api/v1/pages/${pageId}/collab/events`,
  };
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/**
 * The page an address names: by its number in the space (`/pages/12/…`), or by its id in links
 * from before pages had numbers. The number is looked up once; from then on the page is read and
 * updated under its id, as everywhere else.
 */
export function usePageAt(
  spaceId: string | undefined,
  ref: string | undefined,
) {
  const byId = !!ref && UUID.test(ref);
  const n = Number(ref);
  const lookup = useGetWikiPageByNumber(spaceId ?? '', n, {
    query: { enabled: !byId && !!spaceId && Number.isInteger(n) && n > 0 },
  });
  const found = body(lookup.data);
  const id = byId ? ref : found?.id;
  const q = useGetWikiPage(id ?? '', { query: { enabled: !!id } });
  const page = body(q.data) ?? found;
  const failed = id
    ? q.isError
    : lookup.isError || (!byId && !!ref && !(n > 0));
  return { page, id, isError: failed, error: id ? q.error : lookup.error };
}

/** The wiki spaces of the workspace, and the one with `key` among them. */
export function useWikiSpaces(workspaceId: string, key?: string) {
  const q = useListWikiSpaces(workspaceId);
  const spaces = body(q.data) ?? [];
  return {
    spaces,
    space: key ? spaces.find((s) => s.key === key.toUpperCase()) : undefined,
    loading: q.isPending,
  };
}

/** After a change to the tree: every listing of the space and the pages themselves. */
export async function refreshWiki(qc: QueryClient, spaceId?: string) {
  await Promise.all([
    invalidatePath(
      qc,
      spaceId ? `/api/v1/wiki/spaces/${spaceId}` : '/api/v1/wiki/spaces',
    ),
    invalidatePath(qc, '/api/v1/pages/'),
    invalidatePath(qc, '/api/v1/workspaces/'),
  ]);
}

/**
 * The workspace a wiki space belongs to, found from the space key alone: wiki addresses are
 * Confluence-like (`/wiki/spaces/ENG/...`) and do not name the workspace. A key is unique within
 * a workspace only, so the one the user was last in wins a tie.
 */
export function useSpaceWorkspace(
  spaceKey: string | undefined,
  preferred?: string,
) {
  const { workspaces, loading } = useAllWorkspaces();
  const key = spaceKey?.toUpperCase();
  const results = useQueries({
    queries: key
      ? workspaces.map((w) => getListWikiSpacesQueryOptions(w.id))
      : [],
  });
  const holders = workspaces.filter((w, i) =>
    (body(results[i]?.data) ?? []).some((s) => s.key === key),
  );
  const pending = loading || results.some((r) => r.isPending);
  const found = holders.find((w) => w.id === preferred) ?? holders[0];
  return {
    workspace: found,
    loading: !!key && !found && pending,
    failed: !!key && !found && !pending,
  };
}
