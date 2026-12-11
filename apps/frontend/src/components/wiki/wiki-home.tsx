'use client';

import { Button, Spinner } from '@heroui/react';
import { ArrowRight, BookOpen, Lock, Plus, Search } from 'lucide-react';
import Link from 'next/link';
import { useRouter, useSearchParams } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';
import { useSearchWiki } from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { CreateWikiSpaceDialog } from './create-wiki-space-dialog';
import { SpaceAvatar, spaceGradient } from './space-avatar';
import { useWikiSpaces } from './wiki-api';

/** The wiki of a project: its spaces, and a search over all pages one may read. */
export function WikiHome() {
  const t = useTranslations('wiki');
  const ctx = useWorkspaceCtx();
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
    <div className="relative isolate">
      {/* A soft glow behind the header. */}
      <div
        aria-hidden
        className="pointer-events-none absolute inset-x-0 top-0 -z-10 h-80 bg-[radial-gradient(55%_100%_at_50%_0%,color-mix(in_oklab,var(--accent)_16%,transparent),transparent)]"
      />
      <div className="mx-auto flex w-full max-w-5xl flex-col gap-10 px-6 pt-14 pb-16 md:px-10">
        <header className="flex flex-col items-center gap-3 text-center">
          <span className="flex size-12 items-center justify-center rounded-2xl bg-gradient-to-br from-[#36b37e] to-[#00875a] text-white shadow-lg shadow-[#00875a]/25">
            <BookOpen size={22} />
          </span>
          <h1
            className="text-4xl font-bold tracking-tight"
            data-testid="wiki-home-title"
          >
            {t('title')}
          </h1>
          <p className="max-w-lg text-muted">{t('subtitle')}</p>
          <label className="mt-3 flex h-12 w-full max-w-2xl items-center gap-3 rounded-2xl border border-border bg-surface px-4 shadow-sm transition focus-within:border-accent focus-within:ring-4 focus-within:ring-accent/15">
            <Search size={18} className="shrink-0 text-muted" />
            <input
              type="search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t('searchPlaceholder')}
              aria-label={t('search')}
              maxLength={200}
              className="min-w-0 flex-1 bg-transparent outline-none"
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
                href={routes.wiki()}
                className="text-accent hover:underline"
              >
                {t('clearFilter')}
              </Link>
            </p>
          )}
        </header>
        {debounced || label ? (
          <section
            aria-label={t('results')}
            className="mx-auto flex w-full max-w-3xl flex-col gap-3"
            data-testid="wiki-results"
          >
            {!hits ? (
              <Spinner aria-label={t('loading')} className="self-center" />
            ) : hits.length === 0 ? (
              <p className="text-center text-muted">{t('noResults')}</p>
            ) : (
              <ul className="flex flex-col gap-2">
                {hits.map((h) => {
                  const s = spaceOf(h.space_id);
                  return (
                    <li key={h.id}>
                      <Link
                        href={routes.wikiPage(s?.key ?? '', h.number, h.title)}
                        className="flex gap-3 rounded-2xl border border-separator bg-surface p-4 transition hover:border-accent/40 hover:shadow-md"
                        data-testid={`wiki-hit-${h.title}`}
                      >
                        {s && (
                          <SpaceAvatar
                            spaceKey={s.key}
                            className="size-8 text-[10px]"
                          />
                        )}
                        <span className="flex min-w-0 flex-col gap-0.5">
                          <span className="font-semibold">{h.title}</span>
                          <span className="text-xs text-muted">{s?.name}</span>
                          <span className="line-clamp-2 text-sm text-muted">
                            {h.excerpt}
                          </span>
                        </span>
                      </Link>
                    </li>
                  );
                })}
              </ul>
            )}
          </section>
        ) : (
          <section
            className="flex flex-col gap-4"
            aria-labelledby="wiki-spaces-heading"
          >
            <div className="flex items-center gap-3">
              <h2
                id="wiki-spaces-heading"
                className="flex-1 text-sm font-semibold uppercase tracking-wider text-muted"
              >
                {t('spacesHeading')}
                {spaces.length > 0 && (
                  <span className="ml-2 rounded-full bg-default px-2 py-0.5 text-xs font-medium normal-case tracking-normal">
                    {spaces.length}
                  </span>
                )}
              </h2>
              <Button
                size="sm"
                onPress={() => setCreating(true)}
                data-testid="wiki-new-space"
              >
                <Plus size={14} />
                {t('newSpace')}
              </Button>
            </div>
            {loading ? (
              <Spinner aria-label={t('loading')} className="self-center" />
            ) : spaces.length === 0 ? (
              <div className="flex flex-col items-center gap-3 rounded-2xl border border-dashed border-border bg-surface/60 p-12 text-center">
                <BookOpen size={32} className="text-muted" />
                <p className="font-semibold">{t('noSpaces')}</p>
                <p className="max-w-md text-sm text-muted">
                  {t('noSpacesHint')}
                </p>
              </div>
            ) : (
              <ul
                className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3"
                data-testid="wiki-spaces"
              >
                {spaces.map((s) => (
                  <li key={s.id}>
                    <Link
                      href={routes.wikiSpace(s.key)}
                      className="group flex h-full flex-col overflow-hidden rounded-2xl border border-border bg-surface transition duration-200 hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-xl hover:shadow-black/5"
                      data-testid={`wiki-space-${s.key}`}
                    >
                      <span
                        aria-hidden
                        className="h-16 opacity-90 transition group-hover:opacity-100"
                        style={spaceGradient(s.key)}
                      />
                      <span className="flex flex-1 flex-col gap-2 px-5 pb-5">
                        <SpaceAvatar
                          spaceKey={s.key}
                          className="relative z-10 -mt-6 size-12 text-sm ring-4 ring-surface"
                        />
                        <span className="flex items-center gap-2">
                          <span className="min-w-0 flex-1 truncate font-semibold">
                            {s.name}
                          </span>
                          {s.access_type === 'private' && (
                            <Lock
                              size={14}
                              className="shrink-0 text-muted"
                              aria-label={t('private')}
                            />
                          )}
                        </span>
                        {s.description && (
                          <span className="line-clamp-2 text-sm text-muted">
                            {s.description}
                          </span>
                        )}
                        <span className="mt-auto flex items-center gap-1 pt-2 text-xs font-medium text-muted transition group-hover:text-accent">
                          {s.key}
                          <ArrowRight
                            size={12}
                            className="transition group-hover:translate-x-0.5"
                          />
                        </span>
                      </span>
                    </Link>
                  </li>
                ))}
              </ul>
            )}
          </section>
        )}
      </div>
      {creating && (
        <CreateWikiSpaceDialog
          workspaceId={ctx.workspaceId}
          isOpen
          onClose={() => setCreating(false)}
        />
      )}
    </div>
  );
}

/** `/wiki/spaces/ENG/overview` opens the space on its home page. */
export function WikiSpaceRedirect({ spaceKey }: { spaceKey: string }) {
  const t = useTranslations('wiki');
  const ctx = useWorkspaceCtx();
  const router = useRouter();
  const { space, loading } = useWikiSpaces(ctx.workspaceId, spaceKey);
  const workspaceKey = ctx.workspace?.key_prefix ?? '';
  useEffect(() => {
    if (space?.homepage_id)
      router.replace(
        routes.wikiPage(space.key, space.homepage_number ?? space.homepage_id),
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
