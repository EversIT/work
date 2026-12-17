import type { Widget } from '../api/generated/model';

export const WIDGET_KINDS = ['count', 'breakdown', 'list', 'goals'] as const;
export const GROUPS = [
  'status',
  'type',
  'list',
  'component',
  'release',
] as const;

/**
 * A tile's query limited to the dashboard's project, as the search itself covers every project
 * of the organisation. A query that names projects itself is left as it is.
 */
export function scopedQuery(query: string, projectKey: string): string {
  // Quoted text is blanked, so that words inside it are not read as part of the query.
  const bare = query.replace(/"(\\.|[^"\\])*"|'(\\.|[^'\\])*'/g, (s) =>
    '_'.repeat(s.length),
  );
  if (!projectKey || /\bproje[ck]t\b/i.test(bare)) return query;
  const order = /\border\s+by\b/i.exec(bare)?.index ?? query.length;
  const where = query.slice(0, order).trim();
  const scope = `project = "${projectKey}"`;
  return [where ? `${scope} AND (${where})` : scope, query.slice(order)]
    .join(' ')
    .trim();
}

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
