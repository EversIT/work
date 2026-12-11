'use client';

import { useQueries } from '@tanstack/react-query';
import {
  getListAssetTypesQueryOptions,
  queryAssetObjects,
  useListAssetSchemas,
} from '../../api/generated/assets/assets';
import { getCard } from '../../api/generated/cards/cards';
import { queryIssues } from '../../api/generated/query/query';
import { body } from '../../lib/api';
import { useOptionalWorkspaceCtx } from '../shell/workspace-context';
import type { PickItem } from '../ui/async-picker';

/** The organisation assets belong to: the project of the workspace you are in. */
export function useAssetProject(): string | undefined {
  return useOptionalWorkspaceCtx()?.workspace?.project_id;
}

/** Text as a quoted query value. */
export const quoted = (s: string) =>
  `"${s.replace(/\\/g, '\\\\').replace(/"/g, '\\"')}"`;

/** Objects whose name contains `text`, optionally of a type (and its subtypes). */
export async function searchObjects(
  projectId: string,
  text: string,
  typeId?: string | null,
): Promise<PickItem[]> {
  const res = body(
    await queryAssetObjects(projectId, {
      query: text ? `name ~ ${quoted(text)} ORDER BY name` : 'ORDER BY name',
      object_type_id: typeId ?? undefined,
      limit: 20,
    }),
  );
  return (res?.objects ?? []).map((o) => ({
    id: o.id,
    label: o.name,
    detail: o.key,
  }));
}

export async function resolveObjects(
  projectId: string,
  ids: string[],
): Promise<PickItem[]> {
  if (!ids.length) return [];
  const res = body(
    await queryAssetObjects(projectId, { query: '', ids, limit: 200 }),
  );
  return (res?.objects ?? []).map((o) => ({
    id: o.id,
    label: `${o.key} ${o.name}`,
    detail: o.key,
  }));
}

const title = (data: Record<string, unknown>) =>
  typeof data.title === 'string' ? data.title : '';

/** Issues by key or by words in their text. */
export async function searchIssues(
  projectId: string,
  text: string,
): Promise<PickItem[]> {
  const key = /^[A-Za-z][A-Za-z0-9]*-\d+$/.test(text.trim());
  const query = !text.trim()
    ? 'ORDER BY updated DESC'
    : key
      ? `key = ${text.trim()}`
      : `text ~ ${quoted(text)} ORDER BY updated DESC`;
  try {
    const res = body(await queryIssues(projectId, { query, limit: 20 }));
    return (res?.issues ?? []).map((c) => ({
      id: c.id,
      label: title(c.data as Record<string, unknown>) || c.key,
      detail: c.key,
    }));
  } catch {
    return [];
  }
}

export async function resolveIssues(ids: string[]): Promise<PickItem[]> {
  const cards = await Promise.all(
    ids.map(async (id) => {
      try {
        return body(await getCard(id));
      } catch {
        return undefined;
      }
    }),
  );
  return cards
    .filter((c) => !!c)
    .map((c) => ({
      id: c.id,
      label: `${c.key} ${title(c.data as Record<string, unknown>)}`.trim(),
      detail: c.key,
    }));
}

/** Every object type of the schemas the caller can read, as `IT · Server`. */
export function useAllObjectTypes(
  projectId: string | undefined,
): { id: string; label: string }[] {
  const schemas =
    body(
      useListAssetSchemas(projectId ?? '', { query: { enabled: !!projectId } })
        .data,
    ) ?? [];
  const types = useQueries({
    queries: schemas.map((s) => getListAssetTypesQueryOptions(s.id)),
  });
  return schemas.flatMap((s, i) =>
    (body(types[i]?.data) ?? []).map((t) => ({
      id: t.id,
      label: `${s.key} · ${t.name}`,
    })),
  );
}
