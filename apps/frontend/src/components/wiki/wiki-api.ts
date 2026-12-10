import type { QueryClient } from '@tanstack/react-query';
import {
  syncWikiPage,
  useListWikiSpaces,
  wikiPagePresence,
} from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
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
