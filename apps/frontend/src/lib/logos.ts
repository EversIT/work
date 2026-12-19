'use client';

import { useEffect, useState } from 'react';
import { apiFetchBlob } from '../api/blob';
import { useListAvatars, useListLogos } from '../api/generated/logos/logos';
import { body } from './api';

/** The pictures already fetched, by what they belong to and their version. */
const pictures = new Map<string, string>();
const pending = new Map<string, Promise<string | null>>();

function picture(
  kind: string,
  id: string,
  version: number,
): Promise<string | null> {
  const k = `${kind}/${id}?v=${version}`;
  const known = pictures.get(k);
  if (known) return Promise.resolve(known);
  let p = pending.get(k);
  if (!p) {
    p = apiFetchBlob(`/api/v1/logos/${kind}/${id}?v=${version}`)
      .then((b) => {
        const url = URL.createObjectURL(b);
        pictures.set(k, url);
        return url;
      })
      .catch(() => null)
      .finally(() => pending.delete(k));
    pending.set(k, p);
  }
  return p;
}

/** Which boards, groups and wiki spaces of the workspace have a logo, and its version. */
export function useLogoVersions(workspaceId: string | undefined) {
  const q = useListLogos(workspaceId ?? '', {
    query: { enabled: !!workspaceId, staleTime: 60_000 },
  });
  const map = new Map<string, number>();
  for (const l of body(q.data) ?? []) map.set(`${l.kind}/${l.id}`, l.version);
  return map;
}

/** Who has a profile picture of their own, and its version. */
export function useAvatarVersions(enabled = true) {
  const q = useListAvatars({ query: { enabled, staleTime: 60_000 } });
  const map = new Map<string, number>();
  for (const l of body(q.data) ?? []) map.set(`${l.kind}/${l.id}`, l.version);
  return map;
}

/** The address of a logo to show in an `<img>`, or `null` while there is none. */
export function useLogo(
  workspaceId: string | undefined,
  kind: 'list' | 'space' | 'wiki_space' | 'user',
  id: string | undefined,
): string | null {
  const logos = useLogoVersions(kind === 'user' ? undefined : workspaceId);
  const avatars = useAvatarVersions(kind === 'user' && !!id);
  const version = (kind === 'user' ? avatars : logos).get(`${kind}/${id}`);
  const wanted =
    id && version !== undefined ? `${kind}/${id}?v=${version}` : '';
  const [loaded, setLoaded] = useState<{ key: string; url: string | null }>();
  useEffect(() => {
    let gone = false;
    if (!id || version === undefined) return;
    void picture(kind, id, version).then((url) => {
      if (!gone) setLoaded({ key: `${kind}/${id}?v=${version}`, url });
    });
    return () => {
      gone = true;
    };
  }, [kind, id, version]);
  return loaded && loaded.key === wanted ? loaded.url : null;
}
