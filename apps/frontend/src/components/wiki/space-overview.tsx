'use client';

import { Button, Spinner } from '@heroui/react';
import { FileText, Folder, Lock, Plus, Star } from 'lucide-react';
import Link from 'next/link';
import { useLocale, useTranslations } from 'next-intl';
import {
  useListStarredWikiPages,
  useListWikiPages,
} from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { relativeTime } from '../../lib/format';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { SpaceAvatar } from './space-avatar';
import { useCreatePage } from './create-page';
import { WikiActivity } from './wiki-activity';
import { useWikiSpaces } from './wiki-api';

/**
 * The overview of a space, as in Confluence: what it is, its home page and the pages right below
 * it, the pages the reader starred here, and what happened lately. (The home page itself is the
 * first entry, one click away.)
 */
export function SpaceOverview({ spaceKey }: { spaceKey: string }) {
  const t = useTranslations('wiki');
  const locale = useLocale();
  const ctx = useWorkspaceCtx();
  const { space, loading } = useWikiSpaces(ctx.workspaceId, spaceKey);
  const create = useCreatePage(space?.id ?? '', spaceKey);
  const home = space?.homepage_id ?? undefined;
  // The top level of the space (the home page is a page like the others there), without the home
  // page itself, which has its own button.
  const pages = body(
    useListWikiPages(space?.id ?? '', undefined, {
      query: { enabled: !!space },
    }).data,
  )?.filter((p) => p.id !== home);
  const starred = (
    body(useListStarredWikiPages(ctx.workspaceId).data) ?? []
  ).filter((p) => p.space_key === spaceKey);
  if (loading)
    return (
      <div className="flex justify-center p-12">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  if (!space)
    return (
      <p
        className="p-12 text-center text-muted"
        data-testid="wiki-space-missing"
      >
        {t('spaceMissing')}
      </p>
    );
  return (
    <div
      className="mx-auto flex w-full max-w-4xl flex-col gap-8 px-6 py-8 md:px-10"
      data-testid="wiki-space-overview"
    >
      <header className="flex items-start gap-4">
        <SpaceAvatar spaceKey={space.key} className="size-14 text-lg" />
        <div className="min-w-0 flex-1">
          <h1 className="flex items-center gap-2 text-2xl font-bold tracking-tight">
            {space.name}
            {space.access_type === 'private' && (
              <Lock
                size={16}
                className="text-muted"
                aria-label={t('private')}
              />
            )}
          </h1>
          <p className="mt-1 text-sm text-muted">
            {space.description || t('noDescription')}
          </p>
        </div>
        <div className="flex shrink-0 gap-2">
          {space.homepage_id && (
            <Link
              href={routes.wikiPage(
                space.key,
                space.homepage_number ?? space.homepage_id,
              )}
              className="inline-flex h-8 items-center rounded-lg border border-border px-3 text-sm font-medium hover:bg-default"
              data-testid="wiki-open-home"
            >
              {t('openHomePage')}
            </Link>
          )}
          <Button
            size="sm"
            isPending={create.pending}
            onPress={() => void create.create(null)}
            data-testid="wiki-overview-new-page"
          >
            <Plus size={14} />
            {t('newPage')}
          </Button>
        </div>
      </header>

      <section aria-labelledby="ov-pages" className="flex flex-col gap-3">
        <h2
          id="ov-pages"
          className="text-sm font-semibold uppercase tracking-wider text-muted"
        >
          {t('pagesHeading')}
        </h2>
        {!pages || pages.length === 0 ? (
          <p className="rounded-2xl border border-dashed border-border p-6 text-center text-sm text-muted">
            {t('noPagesYet')}
          </p>
        ) : (
          <ul className="grid gap-2 sm:grid-cols-2">
            {pages.map((p) => {
              const Icon = p.kind === 'folder' ? Folder : FileText;
              return (
                <li key={p.id}>
                  <Link
                    href={routes.wikiPage(space.key, p.number, p.title)}
                    className="flex items-center gap-3 rounded-xl border border-separator bg-surface p-3 transition hover:border-accent/40 hover:shadow-md"
                  >
                    <Icon size={16} className="shrink-0 text-muted" />
                    <span className="flex min-w-0 flex-col">
                      <span className="truncate font-medium">{p.title}</span>
                      <span className="text-xs text-muted">
                        {relativeTime(p.updated_at, locale)}
                      </span>
                    </span>
                  </Link>
                </li>
              );
            })}
          </ul>
        )}
      </section>

      {starred.length > 0 && (
        <section aria-labelledby="ov-starred" className="flex flex-col gap-3">
          <h2
            id="ov-starred"
            className="flex items-center gap-2 text-sm font-semibold uppercase tracking-wider text-muted"
          >
            <Star size={14} className="fill-warning text-warning" />
            {t('starred')}
          </h2>
          <ul className="grid gap-2 sm:grid-cols-2">
            {starred.map((p) => (
              <li key={p.id}>
                <Link
                  href={routes.wikiPage(p.space_key, p.number, p.title)}
                  className="block truncate rounded-xl border border-separator bg-surface p-3 font-medium hover:border-accent/40"
                >
                  {p.title}
                </Link>
              </li>
            ))}
          </ul>
        </section>
      )}

      <WikiActivity spaceId={space.id} />
    </div>
  );
}
