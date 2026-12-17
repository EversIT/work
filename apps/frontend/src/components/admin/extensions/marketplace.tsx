'use client';

import { Button, Checkbox, Label, Spinner, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Download, RefreshCw } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useEffect, useState } from 'react';
import {
  getExtensionCatalogQueryKey,
  getListExtensionAppsQueryKey,
  installExtensionApp,
  prepareExtensionApp,
  useExtensionCatalog,
  useListExtensionRepositories,
} from '../../../api/generated/extensions/extensions';
import type { CatalogItem, PreparedOut } from '../../../api/generated/model';
import { body, errorKind, serverMessage } from '../../../lib/api';
import { packageSize, pickText } from '../../../lib/extensions';
import { routes } from '../../../lib/routes';
import { FormDialog } from '../../ui/form-dialog';
import { SearchBox } from '../../ui/inputs';
import { Panel } from '../../ui/settings';
import { runtime } from './apps';
import { CatalogPanel } from './listing-panels';
import { ScopeList } from './scope-list';
import { AppIcon } from './store';
import { getCatalogMediaUrl } from '../../../api/generated/extensions/extensions';

type Filter = 'all' | 'updates' | 'installed';
const FILTERS: Record<Filter, (i: CatalogItem) => boolean> = {
  all: () => true,
  updates: (i) => i.update_available,
  installed: (i) => !!i.installed_version,
};

/** What the repositories offer. Installing asks for consent to exactly what the package asks for. */
export function Marketplace() {
  const t = useTranslations('extensions');
  const catalog = body(useExtensionCatalog().data);
  const repos = body(useListExtensionRepositories().data);
  const [query, setQuery] = useState('');
  const [installing, setInstalling] = useState<CatalogItem | null>(null);
  const [viewing, setViewing] = useState<CatalogItem | null>(null);
  const [filter, setFilter] = useState<Filter>('all');
  const [category, setCategory] = useState<string | null>(null);
  if (!catalog || !repos) return null;

  if (repos.length === 0) {
    return (
      <Panel testId="marketplace-no-repos">
        <div className="flex flex-col items-center gap-3 px-5 py-10 text-center">
          <p className="text-sm text-muted">{t('market.noRepos')}</p>
          <Link
            href={routes.admin('repositories')}
            className="text-sm font-medium text-accent hover:underline"
          >
            {t('market.addRepo')}
          </Link>
        </div>
      </Panel>
    );
  }
  const q = query.trim().toLowerCase();
  const count: Record<Filter, number> = {
    all: catalog.length,
    updates: catalog.filter(FILTERS.updates).length,
    installed: catalog.filter(FILTERS.installed).length,
  };
  const categories = [...new Set(catalog.flatMap((i) => i.categories))].sort();
  const shown = catalog.filter(
    (i) =>
      FILTERS[filter](i) &&
      (!category || i.categories.includes(category)) &&
      (!q ||
        i.name.toLowerCase().includes(q) ||
        i.summary.toLowerCase().includes(q) ||
        i.id.toLowerCase().includes(q)),
  );
  return (
    <div className="flex flex-col gap-5" data-testid="admin-marketplace">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex gap-1 rounded-full bg-default p-1">
          {(Object.keys(FILTERS) as Filter[]).map((k) => (
            <button
              key={k}
              type="button"
              aria-pressed={filter === k}
              onClick={() => setFilter(k)}
              data-testid={`market-filter-${k}`}
              className={`rounded-full px-4 py-1.5 text-sm font-medium transition-colors ${
                filter === k
                  ? 'bg-surface text-foreground shadow-xs'
                  : 'text-muted hover:text-foreground'
              }`}
            >
              {t(`market.filter.${k}`)}{' '}
              <span className="text-muted tabular-nums">{count[k]}</span>
            </button>
          ))}
        </div>
        <SearchBox
          label={t('market.search')}
          value={query}
          onChange={setQuery}
          testId="market-search"
          className="w-64"
        />
      </div>
      {categories.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {categories.map((c) => (
            <button
              key={c}
              type="button"
              aria-pressed={category === c}
              onClick={() => setCategory(category === c ? null : c)}
              className={`rounded-full border px-3 py-1 text-xs font-medium transition-colors ${
                category === c
                  ? 'border-foreground bg-foreground text-background'
                  : 'border-separator text-muted hover:border-foreground hover:text-foreground'
              }`}
            >
              {c}
            </button>
          ))}
        </div>
      )}
      {shown.length === 0 ? (
        <p className="rounded-2xl border border-dashed border-separator px-6 py-10 text-center text-sm text-muted">
          {t('market.none')}
        </p>
      ) : (
        <ul
          className="grid gap-4 sm:grid-cols-2 lg:grid-cols-3"
          data-testid="market-grid"
        >
          {shown.map((i) => (
            <ItemTile
              key={`${i.repository_id}/${i.id}`}
              item={i}
              onView={() => setViewing(i)}
              onInstall={() => setInstalling(i)}
            />
          ))}
        </ul>
      )}
      {viewing && (
        <CatalogPanel
          item={viewing}
          onClose={() => setViewing(null)}
          onInstall={() => {
            setInstalling(viewing);
            setViewing(null);
          }}
        />
      )}
      {installing && (
        <InstallDialog item={installing} onClose={() => setInstalling(null)} />
      )}
    </div>
  );
}

/** One app on offer: a large icon on a quiet stage, what it does, and the one thing to do next. */
function ItemTile({
  item,
  onView,
  onInstall,
}: {
  item: CatalogItem;
  onView: () => void;
  onInstall: () => void;
}) {
  const t = useTranslations('extensions');
  const installed = !!item.installed_version;
  const state = item.installed_elsewhere
    ? { text: t('market.elsewhere'), dot: 'bg-warning' }
    : item.update_available
      ? { text: t('market.updateAvailable'), dot: 'bg-accent' }
      : installed
        ? { text: t('market.installed'), dot: 'bg-success' }
        : null;
  return (
    <li
      data-testid={`market-${item.id}`}
      className="flex flex-col overflow-hidden rounded-3xl border border-separator bg-surface transition-shadow hover:shadow-lg"
    >
      <button
        type="button"
        onClick={onView}
        aria-label={t('store.openDetails', { name: item.name })}
        data-testid={`market-open-${item.id}`}
        className="flex min-w-0 flex-1 flex-col text-left focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
      >
        <span className="flex h-36 w-full items-center justify-center bg-default/50">
          <AppIcon
            url={
              item.has_icon
                ? getCatalogMediaUrl(item.repository_id, item.id, 'icon')
                : null
            }
            name={item.name}
            size={72}
          />
        </span>
        <span className="flex w-full min-w-0 flex-col gap-1 px-5 pt-4">
          <span className="truncate text-base font-semibold text-foreground">
            {item.name}
          </span>
          <span className="line-clamp-2 min-h-10 text-sm text-muted">
            {item.summary}
          </span>
          <span className="truncate text-xs text-muted">
            {[item.version, item.repository_name].filter(Boolean).join(' · ')}
          </span>
        </span>
      </button>
      <div className="flex min-h-16 items-center justify-between gap-3 px-5 py-4">
        <span className="flex min-w-0 items-center gap-2 text-xs text-muted">
          {state && (
            <>
              <span
                aria-hidden
                className={`size-2 shrink-0 rounded-full ${state.dot}`}
              />
              <span className="truncate">{state.text}</span>
            </>
          )}
        </span>
        {item.installed_elsewhere ? null : item.update_available ? (
          <Button
            size="sm"
            onPress={onInstall}
            data-testid={`market-update-${item.id}`}
          >
            <RefreshCw size={14} />
            {t('market.update', { version: item.version ?? '' })}
          </Button>
        ) : installed ? null : item.version ? (
          <Button
            size="sm"
            onPress={onInstall}
            data-testid={`market-install-${item.id}`}
            className="bg-foreground text-background hover:opacity-85"
          >
            <Download size={14} />
            {t('market.install')}
          </Button>
        ) : (
          <span className="text-xs text-muted">{t('market.noRelease')}</span>
        )}
      </div>
    </li>
  );
}

/**
 * Downloads and checks the release first (the server does that when asked to prepare), then asks
 * for consent to what the package asks for. The install request names the package by its hash and
 * the scopes agreed to; the server refuses anything else.
 */
function InstallDialog({
  item,
  onClose,
}: {
  item: CatalogItem;
  onClose: () => void;
}) {
  const t = useTranslations('extensions');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const [prepared, setPrepared] = useState<PreparedOut | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [agreed, setAgreed] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    prepareExtensionApp({ repository_id: item.repository_id, ext_id: item.id })
      .then((r) => {
        if (live && r.status === 200) setPrepared(r.data);
      })
      .catch((e) => {
        if (live) setProblem(serverMessage(e) ?? te(errorKind(e)));
      });
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [item.repository_id, item.id]);

  if (!prepared) {
    return (
      <FormDialog
        isOpen
        onClose={onClose}
        title={t('install.title', { name: item.name })}
        submitLabel={t('install.confirm')}
        error={problem}
        onSubmit={() => undefined}
      >
        {problem ? (
          <p className="text-sm text-muted">{t('install.failed')}</p>
        ) : (
          <div
            className="flex items-center gap-3 text-sm text-muted"
            data-testid="install-checking"
          >
            <Spinner size="sm" />
            {t('install.checking')}
          </div>
        )}
      </FormDialog>
    );
  }
  const update = !!prepared.installed_version;
  const author = (prepared.author as { name?: string }).name;
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={t(update ? 'install.titleUpdate' : 'install.title', {
        name: prepared.name,
      })}
      submitLabel={t(update ? 'install.confirmUpdate' : 'install.confirm')}
      isPending={pending}
      error={error}
      size="lg"
      onSubmit={async () => {
        if (!agreed) return setError(t('install.mustAgree'));
        setError(null);
        setPending(true);
        try {
          await installExtensionApp({
            sha256: prepared.sha256,
            approved_scopes: prepared.scopes.map((s) => s.scope),
            approved_egress: prepared.egress,
          });
          toast.success(t('install.done', { name: prepared.name }));
          await Promise.all([
            qc.invalidateQueries({ queryKey: getListExtensionAppsQueryKey() }),
            qc.invalidateQueries({ queryKey: getExtensionCatalogQueryKey() }),
          ]);
          onClose();
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
          setPending(false);
        }
      }}
    >
      <div className="flex flex-col gap-3" data-testid="install-consent">
        <div>
          <p className="text-sm font-medium text-foreground">
            {prepared.name}{' '}
            <span className="font-normal text-muted">{prepared.version}</span>
            {update && (
              <span className="font-normal text-muted">
                {' '}
                (
                {t('install.from', {
                  version: prepared.installed_version ?? '',
                })}
                )
              </span>
            )}
          </p>
          <p className="text-sm text-muted">
            {pickText(prepared.description, locale)}
          </p>
          <p className="mt-1 text-xs text-muted">
            {author ? `${t('repos.by', { name: author })} · ` : ''}
            {prepared.license} · {t(`runtime.${runtime(prepared.runtime)}`)} ·{' '}
            {packageSize(prepared.size_bytes)}
          </p>
          <p className="text-xs text-muted">
            {t('apps.from', { source: prepared.source })}
          </p>
        </div>
        <p className="rounded-lg bg-warning/10 px-3 py-2 text-sm text-foreground">
          {t('install.notReviewed')}
        </p>
        <div>
          <p className="mb-2 text-sm font-medium text-foreground">
            {t('install.asks')}
          </p>
          <ScopeList
            scopes={prepared.scopes}
            egress={prepared.egress}
            newScopes={update ? prepared.new_scopes : []}
          />
        </div>
        <Checkbox
          isSelected={agreed}
          onChange={setAgreed}
          data-testid="install-agree"
        >
          <Checkbox.Content>
            <Checkbox.Control>
              <Checkbox.Indicator />
            </Checkbox.Control>
            <Label>{t('install.agree')}</Label>
          </Checkbox.Content>
        </Checkbox>
      </div>
    </FormDialog>
  );
}
