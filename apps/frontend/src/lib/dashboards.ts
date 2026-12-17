import type { Widget } from '../api/generated/model';

export const WIDGET_KINDS = ['count', 'breakdown', 'list', 'goals'] as const;
export const GROUPS = [
  'status',
  'type',
  'list',
  'component',
  'release',
] as const;

/** Width of a bar as a share of the largest one, in whole percent (never invisible when > 0). */
export function barShare(count: number, max: number): number {
  if (count <= 0 || max <= 0) return 0;
  return Math.max(3, Math.round((count / max) * 100));
}

/**
 * What a new dashboard starts with: how much is open, where it stands, what it belongs to, what
 * was touched lately, and the goals.
 */
export function starterWidgets(titles: {
  open: string;
  byStatus: string;
  byComponent: string;
  recent: string;
  goals: string;
}): Widget[] {
  return [
    {
      id: '',
      kind: 'count',
      title: titles.open,
      query: 'statusCategory != Done',
      wide: false,
    },
    {
      id: '',
      kind: 'breakdown',
      title: titles.byStatus,
      query: '',
      group_by: 'status',
      wide: false,
    },
    {
      id: '',
      kind: 'breakdown',
      title: titles.byComponent,
      query: '',
      group_by: 'component',
      wide: false,
    },
    {
      id: '',
      kind: 'list',
      title: titles.recent,
      query: 'updated >= -7d ORDER BY updated DESC',
      wide: false,
    },
    { id: '', kind: 'goals', title: titles.goals, query: '', wide: true },
  ];
}
