'use client';

import { useQueryClient, type QueryClient } from '@tanstack/react-query';
import {
  getListCardActivitiesQueryKey,
  type listCardActivitiesResponse,
} from '../api/generated/activities/activities';
import type { ActivityOut } from '../api/generated/model';
import { useLiveStream } from './events';

type Message =
  | { t: 'created' | 'updated'; activity: ActivityOut }
  | { t: 'deleted'; id: string }
  | { t: 'changed' };

const byTime = (a: ActivityOut, b: ActivityOut) =>
  a.created_at.localeCompare(b.created_at);

/**
 * Changes the cached activity of an issue in place, so a new or edited entry shows without a
 * reload. Entries are matched by id, so the live copy of an entry the user just posted replaces
 * the one shown before the server answered instead of appearing twice.
 */
export function patchActivities(
  qc: QueryClient,
  cardId: string,
  change: (list: ActivityOut[]) => ActivityOut[],
) {
  qc.setQueryData<listCardActivitiesResponse>(
    getListCardActivitiesQueryKey(cardId),
    (old) =>
      old && old.status === 200 ? { ...old, data: change(old.data) } : old,
  );
}

export function upsertActivity(list: ActivityOut[], entry: ActivityOut) {
  const rest = list.filter((a) => a.id !== entry.id);
  return [...rest, entry].sort(byTime);
}

/** Keeps an issue's activity up to date while it is open: other people's comments appear live. */
export function useActivityStream(cardId: string) {
  const qc = useQueryClient();
  const reload = () =>
    void qc.invalidateQueries({
      queryKey: getListCardActivitiesQueryKey(cardId),
    });
  useLiveStream(
    `/api/v1/cards/${cardId}/activities/events`,
    (data) => {
      let msg: Message;
      try {
        msg = JSON.parse(data) as Message;
      } catch {
        return;
      }
      if (msg.t === 'created' || msg.t === 'updated') {
        patchActivities(qc, cardId, (l) => upsertActivity(l, msg.activity));
      } else if (msg.t === 'deleted') {
        patchActivities(qc, cardId, (l) => l.filter((a) => a.id !== msg.id));
      } else {
        reload();
      }
    },
    // Entries written while the stream was down are not replayed.
    reload,
  );
}
