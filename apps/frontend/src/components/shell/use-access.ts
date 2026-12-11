'use client';

import { useQueries } from '@tanstack/react-query';
import { getGetWorkspaceTreeQueryOptions } from '../../api/generated/spaces/spaces';
import { getListWikiSpacesQueryOptions } from '../../api/generated/wiki/wiki';
import type { AppId } from '../../lib/apps';
import { body } from '../../lib/api';
import { useAllWorkspaces } from '../../lib/hooks';

type Workspace = ReturnType<typeof useAllWorkspaces>['workspaces'][number];

export type WorkspaceAccess = Workspace & {
  /** Projects of this workspace the person can open. */
  projectCount: number;
  /** Wiki spaces of this workspace the person can open. */
  spaceCount: number;
  /** A guest: only what was shared with them. */
  guest: boolean;
  /** The apps the person has something in, here. */
  apps: AppId[];
};

/**
 * What the signed-in person can reach, workspace by workspace. Not everyone has everything: a
 * guest of the wiki sees one space and no projects, someone else works in several workspaces. A
 * full member sees an app even while it is empty (they can create things there); a guest only
 * when something in it was shared with them.
 */
export function useAccess(): {
  loading: boolean;
  workspaces: WorkspaceAccess[];
  apps: Set<AppId>;
} {
  const { workspaces, loading } = useAllWorkspaces();
  const trees = useQueries({
    queries: workspaces.map((w) => getGetWorkspaceTreeQueryOptions(w.id)),
  });
  const spaces = useQueries({
    queries: workspaces.map((w) => getListWikiSpacesQueryOptions(w.id)),
  });
  const pending =
    loading ||
    trees.some((q) => q.isLoading) ||
    spaces.some((q) => q.isLoading);
  const list = workspaces.map((w, i) => {
    const projectCount = (body(trees[i]?.data)?.spaces ?? []).reduce(
      (n, s) => n + s.lists.length,
      0,
    );
    const spaceCount = body(spaces[i]?.data)?.length ?? 0;
    const guest = !!w.project?.restricted;
    const apps: AppId[] = [];
    if (!guest || projectCount > 0) apps.push('projects');
    if (!guest || spaceCount > 0) apps.push('wiki');
    if (!guest) apps.push('assets');
    return { ...w, projectCount, spaceCount, guest, apps };
  });
  const apps = new Set<AppId>(['home']);
  for (const w of list) w.apps.forEach((a) => apps.add(a));
  // Until it is known, nothing is hidden: no app flickers away and back.
  if (pending && list.length === 0)
    ['projects', 'wiki', 'assets'].forEach((a) => apps.add(a as AppId));
  return { loading: pending, workspaces: list, apps };
}
