import { useMemo, useSyncExternalStore } from 'react';

const KEY = 'work.recentProjects';
const MAX = 8;

type Store = Record<string, string[]>;

function load(): Store {
  try {
    const raw = localStorage.getItem(KEY);
    const parsed = raw ? (JSON.parse(raw) as unknown) : {};
    return parsed && typeof parsed === 'object' ? (parsed as Store) : {};
  } catch {
    return {};
  }
}

/** Slugs of the projects opened last in a workspace, newest first. Stored in this browser only. */
export function readRecentProjects(workspaceId: string): string[] {
  const list = load()[workspaceId];
  return Array.isArray(list) ? list.filter((s) => typeof s === 'string') : [];
}

export function rememberProject(workspaceId: string, slug: string) {
  try {
    const store = load();
    store[workspaceId] = [
      slug,
      ...readRecentProjects(workspaceId).filter((s) => s !== slug),
    ].slice(0, MAX);
    localStorage.setItem(KEY, JSON.stringify(store));
  } catch {
    // storage may be unavailable; the menu then simply lists projects in their own order
  }
}

/** A place opened lately, in any app: shown by the app switcher and on Home. */
export type Visit = {
  app: 'projects' | 'wiki';
  href: string;
  title: string;
  /** Where it lies: the project's space, the page's wiki space. */
  caption?: string;
  /** Letters for its avatar (project slug, space key). */
  mark?: string;
  at: number;
};

const VISITS = 'work.visits';
const MAX_VISITS = 12;

export function readVisits(): Visit[] {
  try {
    const raw = JSON.parse(localStorage.getItem(VISITS) ?? '[]') as unknown;
    return Array.isArray(raw)
      ? raw.filter(
          (v): v is Visit =>
            !!v &&
            typeof v === 'object' &&
            typeof (v as Visit).href === 'string' &&
            typeof (v as Visit).title === 'string',
        )
      : [];
  } catch {
    return [];
  }
}

export function rememberVisit(v: Omit<Visit, 'at'>) {
  try {
    const rest = readVisits().filter((x) => x.href !== v.href);
    localStorage.setItem(
      VISITS,
      JSON.stringify([{ ...v, at: Date.now() }, ...rest].slice(0, MAX_VISITS)),
    );
  } catch {
    // storage may be unavailable; nothing is listed then
  }
}

function rawVisits(): string {
  try {
    return localStorage.getItem(VISITS) ?? '[]';
  } catch {
    return '[]';
  }
}

const noSubscription = () => () => {};

/** The visits, for rendering: nothing on the server, this browser's after hydration. */
export function useVisits(limit: number): Visit[] {
  const raw = useSyncExternalStore(noSubscription, rawVisits, () => '[]');
  // eslint-disable-next-line react-hooks/exhaustive-deps
  return useMemo(
    () => (raw === '[]' ? [] : readVisits().slice(0, limit)),
    [raw, limit],
  );
}
