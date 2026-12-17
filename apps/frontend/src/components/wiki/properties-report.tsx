'use client';

import { Table2 } from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { createContext, useContext } from 'react';
import { useWikiPropertiesReport } from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { routes } from '../../lib/routes';

/** The wiki space a text belongs to, so a report in it knows where to look. */
const WikiSpaceContext = createContext<{
  spaceId: string;
  spaceKey: string;
  /** The page the text belongs to, for what depends on it (the pages below it). */
  pageId?: string;
} | null>(null);

export const WikiSpaceProvider = WikiSpaceContext.Provider;

export function useWikiSpace() {
  return useContext(WikiSpaceContext);
}

/**
 * A page properties report: one row per page with `label`, one column per key
 * of the pages' first two-column table. It is read fresh each time, so it never goes stale.
 * `columns` picks and orders the keys; without it every key found is shown.
 */
export function PropertiesReport({
  label,
  columns,
}: {
  label: string;
  columns?: string[] | null;
}) {
  const t = useTranslations('wiki.report');
  const space = useWikiSpace();
  const q = useWikiPropertiesReport(
    space?.spaceId ?? '',
    { label },
    { query: { enabled: !!space && !!label } },
  );
  const report = body(q.data);
  if (!space) return null;
  const cols = columns?.length ? columns : (report?.columns ?? []);
  return (
    <figure
      className="my-4 overflow-x-auto rounded-lg border border-separator"
      data-testid={`properties-report-${label}`}
    >
      <figcaption className="flex items-center gap-2 border-b border-separator bg-surface-secondary px-3 py-2 text-xs text-muted">
        <Table2 size={13} aria-hidden />
        {t('caption', { label })}
      </figcaption>
      {q.isPending ? (
        <p className="px-3 py-3 text-sm text-muted">{t('loading')}</p>
      ) : !report || report.rows.length === 0 ? (
        <p className="px-3 py-3 text-sm text-muted">{t('empty', { label })}</p>
      ) : (
        <table className="w-full text-left text-sm">
          <thead>
            <tr className="border-b border-separator">
              <th className="px-3 py-2 font-medium">{t('page')}</th>
              {cols.map((c) => (
                <th key={c} className="px-3 py-2 font-medium">
                  {c}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {report.rows.map((r) => {
              const values = new Map(r.properties.map((p) => [p.key, p.value]));
              return (
                <tr
                  key={r.id}
                  className="border-b border-separator last:border-0"
                >
                  <td className="px-3 py-2">
                    <Link
                      href={routes.wikiPage(space.spaceKey, r.number, r.title)}
                      className="text-accent hover:underline"
                    >
                      {r.title}
                    </Link>
                  </td>
                  {cols.map((c) => (
                    <td key={c} className="px-3 py-2">
                      {values.get(c) ?? ''}
                    </td>
                  ))}
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </figure>
  );
}
