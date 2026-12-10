'use client';

import {
  useQueries,
  useQuery,
  type UseQueryResult,
} from '@tanstack/react-query';
import { useCallback, useMemo } from 'react';
import {
  getListWorkspacesQueryOptions,
  type listWorkspacesResponse,
} from '../api/generated/workspaces/workspaces';
import { useListProjects } from '../api/generated/projects/projects';
import { useMe } from '../api/generated/auth/auth';
import { useListCardTypes } from '../api/generated/card-types/card-types';
import { useListProjectMembers } from '../api/generated/projects/projects';
import {
  getWorkspace,
  useGetWorkspaceByKey,
} from '../api/generated/workspaces/workspaces';
import { body } from './api';

export function useCurrentUser() {
  return body(useMe().data);
}

export function useProjects() {
  return body(useListProjects().data) ?? [];
}

/** All workspaces the user can reach, each with the project it belongs to. */
export function useAllWorkspaces() {
  const projectsQuery = useListProjects();
  const projects = useMemo(
    () => body(projectsQuery.data) ?? [],
    [projectsQuery.data],
  );
  // `combine` runs only when a result changes, so `workspaces` keeps its identity between
  // renders. The generated key means a targeted invalidation reaches these queries too.
  const combine = useCallback(
    (results: UseQueryResult<listWorkspacesResponse, void>[]) => ({
      // Not loading until every workspace list has arrived, otherwise UIs that depend on
      // "no workspaces yet" flash and discard user input.
      loading: results.some((r) => r.isLoading),
      workspaces: results.flatMap((r, i) => {
        const list = r.data && r.data.status === 200 ? r.data.data : [];
        return list.map((w) => ({ ...w, project: projects[i] }));
      }),
    }),
    [projects],
  );
  const { workspaces, loading: listsLoading } = useQueries({
    queries: projects.map((p) => getListWorkspacesQueryOptions(p.id)),
    combine,
  });
  const loading = projectsQuery.isLoading || listsLoading;
  return { workspaces, projects, loading };
}

/** The workspace behind a key from the address (`/software/projects/ACME/...`), with the states a page must handle. */
export function useWorkspaceByKey(key: string | undefined) {
  const q = useGetWorkspaceByKey(key ?? '', {
    query: { enabled: !!key, retry: false },
  });
  return {
    workspace: body(q.data),
    failed: q.isError,
    loading: !!key && q.isLoading,
  };
}

export function useWorkspace(workspaceId: string) {
  return body(
    useQuery({
      queryKey: ['workspace', workspaceId],
      queryFn: () => getWorkspace(workspaceId),
    }).data,
  );
}

export function useCardTypes(workspaceId: string) {
  return body(useListCardTypes(workspaceId).data) ?? [];
}

export function useMembers(projectId: string | undefined) {
  return (
    body(
      useListProjectMembers(projectId ?? '', {
        query: { enabled: !!projectId, refetchInterval: 30_000 },
      }).data,
    ) ?? []
  );
}
