'use client';

import { Button, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { ArrowLeft, RotateCcw } from 'lucide-react';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  restoreWikiPageVersion,
  useGetWikiPageVersion,
  useListWikiPageVersions,
} from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { routes } from '../../lib/routes';
import { diffBlocks, diffStats } from '../../lib/wiki';
import { NameAvatar } from './page-extras';
import { RichView } from '../rich/rich-view';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { refreshWiki, usePageAt, useWikiSpaces } from './wiki-api';
import { pageText } from './wiki-page';

/**
 * The versions of a page. Choosing one shows what changed against the version before it (or
 * against any other), block by block; an older version can be made the current one again.
 */
export function PageHistory({
  spaceKey,
  pageRef,
}: {
  spaceKey: string;
  /** The page's number in the space (or its id, in old links). */
  pageRef: string;
}) {
  const t = useTranslations('wiki');
  const locale = useLocale();
  const qc = useQueryClient();
  const router = useRouter();
  const ctx = useWorkspaceCtx();
  const { space } = useWikiSpaces(ctx.workspaceId, spaceKey);
  const { page, id } = usePageAt(space?.id, pageRef);
  const pageId = id ?? '';
  const versions = body(
    useListWikiPageVersions(pageId, { query: { enabled: !!id } }).data,
  );
  const [selected, setSelected] = useState<number | null>(null);
  const [against, setAgainst] = useState<number | null>(null);
  const [restoring, setRestoring] = useState(false);
  const shown = selected ?? versions?.[0]?.version ?? null;
  const base =
    against ??
    versions?.find((v) => shown !== null && v.version < shown)?.version ??
    null;
  const a = body(
    useGetWikiPageVersion(pageId, base ?? 0, {
      query: { enabled: !!id && base !== null },
    }).data,
  );
  const b = body(
    useGetWikiPageVersion(pageId, shown ?? 0, {
      query: { enabled: !!id && shown !== null },
    }).data,
  );
  if (!page || !versions)
    return (
      <div className="flex justify-center p-12">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  const changes = b ? diffBlocks(base === null ? null : a?.body, b.body) : [];
  const stats = diffStats(changes);
  const latest = versions[0]?.version;

  return (
    <div className="mx-auto flex w-full max-w-6xl flex-col gap-4 px-6 py-6 md:px-10">
      <Link
        href={routes.wikiPage(spaceKey, page.number, page.title)}
        className="flex w-fit items-center gap-1 text-xs text-muted hover:underline"
      >
        <ArrowLeft size={14} />
        {page.title}
      </Link>
      <h1 className="text-2xl font-bold text-foreground">
        {t('historyOf', { title: page.title })}
      </h1>
      <div className="flex flex-col gap-6 lg:flex-row">
        <ol
          className="flex w-full shrink-0 flex-col gap-1 lg:w-72"
          aria-label={t('versions')}
          data-testid="wiki-versions"
        >
          {versions.map((v) => (
            <li key={v.version}>
              <button
                type="button"
                onClick={() => {
                  setSelected(v.version);
                  setAgainst(null);
                }}
                className={`flex w-full items-start gap-2.5 rounded-lg px-3 py-2 text-left text-sm ${
                  v.version === shown
                    ? 'bg-accent-soft text-accent'
                    : 'hover:bg-default'
                }`}
                aria-current={v.version === shown ? 'true' : undefined}
                data-testid={`wiki-version-${v.version}`}
              >
                <NameAvatar name={v.author_name} />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="flex items-center gap-2 font-medium">
                    {t('versionN', { n: v.version })}
                    {v.version === latest && (
                      <span className="rounded-full bg-success-soft px-2 py-0.5 text-[11px] font-medium text-success">
                        {t('current')}
                      </span>
                    )}
                  </span>
                  <span className="text-xs text-muted">
                    {v.author_name ?? '—'} ·{' '}
                    {formatDate(v.created_at, locale, true)}
                  </span>
                  {v.message && (
                    <span className="text-xs text-muted">{v.message}</span>
                  )}
                </span>
              </button>
            </li>
          ))}
        </ol>
        <section className="min-w-0 flex-1" aria-live="polite">
          <div className="mb-3 flex flex-wrap items-center gap-3 text-sm">
            {base !== null ? (
              <label className="flex items-center gap-2 text-muted">
                {t('comparedWith')}
                <select
                  value={base}
                  onChange={(e) => setAgainst(Number(e.target.value))}
                  className="h-8 rounded-sm border border-border bg-surface px-2 text-foreground"
                  data-testid="wiki-compare"
                >
                  {versions
                    .filter((v) => v.version !== shown)
                    .map((v) => (
                      <option key={v.version} value={v.version}>
                        {t('versionN', { n: v.version })}
                      </option>
                    ))}
                </select>
              </label>
            ) : (
              <span className="text-muted">{t('firstVersion')}</span>
            )}
            <span className="text-success" data-testid="wiki-diff-added">
              +{stats.added}
            </span>
            <span className="text-danger" data-testid="wiki-diff-removed">
              −{stats.removed}
            </span>
            {shown !== null && shown !== latest && base !== latest && (
              <button
                type="button"
                onClick={() => setAgainst(latest ?? null)}
                className="text-accent hover:underline"
                data-testid="wiki-compare-current"
              >
                {t('compareWithCurrent')}
              </button>
            )}
            <span className="flex-1" />
            {page.can_edit && shown !== null && shown !== latest && (
              <Button
                size="sm"
                variant="secondary"
                isPending={restoring}
                data-testid="wiki-restore-version"
                onPress={async () => {
                  setRestoring(true);
                  try {
                    await restoreWikiPageVersion(pageId, shown);
                    await refreshWiki(qc, page.space_id);
                    router.push(
                      routes.wikiPage(spaceKey, page.number, page.title),
                    );
                  } finally {
                    setRestoring(false);
                  }
                }}
              >
                <RotateCcw size={14} />
                {t('restoreVersion')}
              </Button>
            )}
          </div>
          {b && b.title !== a?.title && a && (
            <p className="mb-3 text-sm">
              {t('titleChanged', { from: a.title, to: b.title })}
            </p>
          )}
          <div className="flex flex-col gap-1" data-testid="wiki-diff">
            {changes.map((c, i) => (
              <div
                key={i}
                data-change={c.op}
                className={`rounded-sm border-l-4 px-3 py-1 ${
                  c.op === 'added'
                    ? 'border-success bg-success-soft'
                    : c.op === 'removed'
                      ? 'border-danger bg-danger-soft line-through opacity-80'
                      : 'border-transparent'
                }`}
              >
                <RichView value={[c.node]} className={pageText} />
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
