import type { CardOut, StageOut } from '../api/generated/model';

/**
 * Issues that came into a done or canceled column longer ago than this (a week and a half) fold
 * away under "Load older" in that column.
 */
export const OLD_AFTER_DAYS = 10.5;
const DAY = 24 * 60 * 60 * 1000;

/**
 * The issues of a column, split into those to show and the old ones folded away: in a done
 * column, issues that are in it for longer than `OLD_AFTER_DAYS`. Other columns fold nothing.
 */
export function splitOld(
  cards: CardOut[],
  listId: string,
  isDoneColumn: boolean,
  now: number,
): { recent: CardOut[]; old: CardOut[] } {
  if (!isDoneColumn) return { recent: cards, old: [] };
  const cutoff = now - OLD_AFTER_DAYS * DAY;
  const recent: CardOut[] = [];
  const old: CardOut[] = [];
  for (const c of cards) {
    const place = c.lists.find((l) => l.list_id === listId);
    const since = new Date(place?.stage_since ?? c.updated_at).getTime();
    (since < cutoff ? old : recent).push(c);
  }
  return { recent, old };
}

/**
 * The column order after adding `added`: in front of the done columns (a "Review" or "Blocked"
 * column belongs before "Done"), or at the end when there is no done column.
 */
export function orderWithNew(stages: StageOut[], added: string): string[] {
  const ids = stages.map((s) => s.id).filter((id) => id !== added);
  const firstDone = stages
    .filter((s) => s.id !== added)
    .findIndex((s) => s.is_completed);
  ids.splice(firstDone < 0 ? ids.length : firstDone, 0, added);
  return ids;
}

/** The column order with column `id` moved one place left (`-1`) or right (`1`). */
export function moveColumn(
  stages: StageOut[],
  id: string,
  by: -1 | 1,
): string[] {
  const ids = stages.map((s) => s.id);
  const i = ids.indexOf(id);
  const j = i + by;
  if (i < 0 || j < 0 || j >= ids.length) return ids;
  [ids[i], ids[j]] = [ids[j], ids[i]];
  return ids;
}

const placeIn = (c: CardOut, listId: string) =>
  c.lists.find((l) => l.list_id === listId);

/**
 * The issues as they look right after a move, before the server answers: the issue goes to
 * `stageId`, at `order` (the issues there and after it move down one place) or at the end.
 * Mirrors what the server does.
 */
export function moveInPage(
  cards: CardOut[],
  listId: string,
  cardId: string,
  stageId: string,
  order?: number,
): CardOut[] {
  const inStage = (c: CardOut) =>
    c.id !== cardId && placeIn(c, listId)?.list_stage_id === stageId;
  const end =
    Math.max(
      0,
      ...cards.filter(inStage).map((c) => placeIn(c, listId)!.sort_order),
    ) + 100;
  const at = order ?? end;
  const moved = cards.map((c) => {
    const place = placeIn(c, listId);
    if (!place) return c;
    const sort_order =
      c.id === cardId
        ? at
        : order !== undefined && inStage(c) && place.sort_order >= order
          ? place.sort_order + 1
          : place.sort_order;
    const list_stage_id = c.id === cardId ? stageId : place.list_stage_id;
    return {
      ...c,
      lists: c.lists.map((l) =>
        l.list_id === listId ? { ...l, list_stage_id, sort_order } : l,
      ),
    };
  });
  if (order === undefined) return moved;
  return [...moved].sort(
    (a, b) =>
      (placeIn(a, listId)?.sort_order ?? 0) -
      (placeIn(b, listId)?.sort_order ?? 0),
  );
}

/**
 * The search that lists what the board folds away in a done column (as Jira's "See older work
 * items" does): the issues of that list in that status that have not changed for longer than the
 * board waits. Quotes are dropped from names, so they cannot end the quoted text early.
 */
export function olderQuery(list: string, status: string): string {
  const q = (s: string) => `"${s.replace(/["\\]/g, '')}"`;
  const hours = Math.floor(OLD_AFTER_DAYS * 24);
  return `list = ${q(list)} AND status = ${q(status)} AND updated < -${hours}h ORDER BY updated DESC`;
}
