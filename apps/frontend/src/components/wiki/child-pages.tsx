'use client';

import { FileText, Folder, ListTree } from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { useListWikiPages } from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useWikiSpace } from './properties-report';

/**
 * The pages directly below the page it is on, as a list that is always current. Outside a wiki page
 * (an issue field) there is nothing to list, so nothing is drawn.
 */
export function ChildPages() {
  const t = useTranslations('wiki.children');
  const space = useWikiSpace();
  const q = useListWikiPages(
    space?.spaceId ?? '',
    space?.pageId ? { parent_id: space.pageId } : undefined,
    { query: { enabled: !!space?.pageId } },
  );
  if (!space?.pageId) return null;
  const pages = body(q.data) ?? [];
  return (
    <figure
      className="my-4 rounded-lg border border-separator"
      data-testid="child-pages"
    >
      <figcaption className="flex items-center gap-2 border-b border-separator bg-surface-secondary px-3 py-2 text-xs text-muted">
        <ListTree size={13} aria-hidden />
        {t('caption')}
      </figcaption>
      {pages.length === 0 ? (
        <p className="px-3 py-3 text-sm text-muted">
          {q.isPending ? t('loading') : t('empty')}
        </p>
      ) : (
        <ul className="flex flex-col py-1">
          {pages.map((p) => {
            const Icon = p.kind === 'folder' ? Folder : FileText;
            return (
              <li key={p.id}>
                <Link
                  href={routes.wikiPage(space.spaceKey, p.number, p.title)}
                  className="flex items-center gap-2 px-3 py-1.5 text-sm text-accent hover:bg-default/60"
                >
                  <Icon size={14} className="shrink-0 text-muted" />
                  <span className="truncate">{p.title}</span>
                </Link>
              </li>
            );
          })}
        </ul>
      )}
    </figure>
  );
}
