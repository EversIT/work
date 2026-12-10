'use client';

import { Button, Spinner } from '@heroui/react';
import { BookOpen, Lock, Plus, Search } from 'lucide-react';
import Link from 'next/link';
import { useRouter, useSearchParams } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';
import { useSearchWiki } from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { CreateWikiSpaceDialog } from './create-wiki-space-dialog';
import { useWikiSpaces } from './wiki-api';

/** The wiki of a project: its spaces, and a search over all pages one may read. */
export function WikiHome() {
  const t = useTranslations('wiki');
  const ctx = useWorkspaceCtx();
  const workspaceKey = ctx.workspace?.key_prefix ?? '';
  const { spaces, loading } = useWikiSpaces(ctx.workspaceId);
  const [creating, setCreating] = useState(false);
  const label = useSearchParams().get('label')?.trim() || undefined;
  const [query, setQuery] = useState('');
  const [debounced, setDebounced] = useState('');
  useEffect(() => {
    const id = setTimeout(() => setDebounced(query.trim()), 250);
    return () => clearTimeout(id);
  }, [query]);
  const hits = body(
    useSearchWiki(
      ctx.workspaceId,
      { q: debounced, label },
      { query: { enabled: debounced.length > 0 || !!label } },
    ).data,
  );
  const spaceOf = (id: string) => spaces.find((s) => s.id === id);

  return (
    <div className="mx-auto flex w-full max-w-5xl flex-col gap-6 px-6 py-8 md:px-10">
      <div className="flex flex-wrap items-center gap-3">
        <h1
          className="flex-1 text-2xl font-semibold"
          data-testid="wiki-home-title"
        >
          {t('title')}
        </h1>
        <Button onPress={() => setCreating(true)} data-testid="wiki-new-space">
          <Plus size={14} />
          {t('newSpace')}
        </Button>
      </div>
      <label className="flex h-10 items-center gap-2 rounded-sm border border-field-border bg-surface px-3 focus-within:border-accent">
        <Search size={16} className="text-muted" />
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t('searchPlaceholder')}
          aria-label={t('search')}
          maxLength={200}
          className="min-w-0 flex-1 bg-transparent text-sm outline-none"
          data-testid="wiki-search"
        />
      </label>
      {label && (
        <p
          className="flex items-center gap-2 text-sm"
          data-testid="wiki-label-filter"
        >
          {t('withLabel', { label })}
          <Link
            href={routes.wiki(workspaceKey)}
            className="text-accent hover:underline"
          >
            {t('clearFilter')}
          </Link>
        </p>
      )}
      {debounced || label ? (
        <section aria-label={t('results')} data-testid="wiki-results">
          {!hits ? (
            <Spinner aria-label={t('loading')} />
          ) : hits.length === 0 ? (
            <p className="text-muted">{t('noResults')}</p>
          ) : (
            <ul className="flex flex-col gap-3">
              {hits.map((h) => {
                const s = spaceOf(h.space_id);
                return (
                  <li key={h.id}>
                    <Link
                      href={routes.wikiPage(workspaceKey, s?.key ?? '', h.id)}
                      className="block rounded-sm p-2 hover:bg-default"
                      data-testid={`wiki-hit-${h.title}`}
                    >
                      <p className="font-medium text-accent">{h.title}</p>
                      <p className="text-xs text-muted">{s?.name}</p>
                      <p className="line-clamp-2 text-sm">{h.excerpt}</p>
                    </Link>
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      ) : loading ? (
        <Spinner aria-label={t('loading')} />
      ) : spaces.length === 0 ? (
        <div className="flex flex-col items-center gap-3 rounded-md border border-dashed border-border p-10 text-center">
          <BookOpen size={32} className="text-muted" />
          <p className="font-medium">{t('noSpaces')}</p>
          <p className="max-w-md text-sm text-muted">{t('noSpacesHint')}</p>
        </div>
      ) : (
        <ul
          className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3"
          data-testid="wiki-spaces"
        >
          {spaces.map((s) => (
            <li key={s.id}>
              <Link
                href={routes.wikiSpace(workspaceKey, s.key)}
                className="flex h-full flex-col gap-2 rounded-md border border-border p-4 hover:border-accent hover:bg-surface-secondary"
                data-testid={`wiki-space-${s.key}`}
              >
                <span className="flex items-center gap-2">
                  <span className="flex size-8 items-center justify-center rounded-sm bg-gradient-to-br from-accent-hover to-accent text-xs font-bold text-white">
                    {s.key.slice(0, 3)}
                  </span>
                  <span className="min-w-0 flex-1 truncate font-medium">
                    {s.name}
                  </span>
                  {s.access_type === 'private' && (
                    <Lock
                      size={14}
                      className="text-muted"
                      aria-label={t('private')}
                    />
                  )}
                </span>
                {s.description && (
                  <span className="line-clamp-2 text-sm text-muted">
                    {s.description}
                  </span>
                )}
              </Link>
            </li>
          ))}
        </ul>
      )}
      {creating && (
        <CreateWikiSpaceDialog
          workspaceId={ctx.workspaceId}
          workspaceKey={workspaceKey}
          isOpen
          onClose={() => setCreating(false)}
        />
      )}
    </div>
  );
}

/** `/projects/ACME/wiki/ENG` opens the space on its home page. */
export function WikiSpaceRedirect({ spaceKey }: { spaceKey: string }) {
  const t = useTranslations('wiki');
  const ctx = useWorkspaceCtx();
  const router = useRouter();
  const { space, loading } = useWikiSpaces(ctx.workspaceId, spaceKey);
  const workspaceKey = ctx.workspace?.key_prefix ?? '';
  useEffect(() => {
    if (space?.homepage_id)
      router.replace(
        routes.wikiPage(workspaceKey, space.key, space.homepage_id),
      );
  }, [space, workspaceKey, router]);
  if (!loading && !space)
    return (
      <p
        className="p-12 text-center text-muted"
        data-testid="wiki-space-missing"
      >
        {t('spaceMissing')}
      </p>
    );
  return (
    <div className="flex justify-center p-12">
      <Spinner aria-label={t('loading')} />
    </div>
  );
}
