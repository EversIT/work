'use client';

import { Button, Checkbox, Chip, Label, Spinner, toast } from '@heroui/react';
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

/** What the repositories offer. Installing asks for consent to exactly what the package asks for. */
export function Marketplace() {
  const t = useTranslations('extensions');
  const catalog = body(useExtensionCatalog().data);
  const repos = body(useListExtensionRepositories().data);
  const [query, setQuery] = useState('');
  const [installing, setInstalling] = useState<CatalogItem | null>(null);
  const [viewing, setViewing] = useState<CatalogItem | null>(null);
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
  const shown = catalog.filter(
    (i) =>
      !q ||
      i.name.toLowerCase().includes(q) ||
      i.summary.toLowerCase().includes(q) ||
      i.id.toLowerCase().includes(q),
  );
  return (
    <div className="flex flex-col gap-4" data-testid="admin-marketplace">
      <SearchBox
        label={t('market.search')}
        value={query}
        onChange={setQuery}
        testId="market-search"
        className="w-72"
      />
      <Panel>
        {shown.length === 0 ? (
          <p className="px-5 py-4 text-sm text-muted">{t('market.none')}</p>
        ) : (
          <ul
            className="grid gap-px bg-separator sm:grid-cols-2 xl:grid-cols-3"
            data-testid="market-grid"
          >
            {shown.map((i) => (
              <ItemRow
                key={`${i.repository_id}/${i.id}`}
                item={i}
                onView={() => setViewing(i)}
                onInstall={() => setInstalling(i)}
              />
            ))}
          </ul>
        )}
      </Panel>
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

function ItemRow({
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
  return (
    <li
      data-testid={`market-${item.id}`}
      className="flex flex-col gap-3 bg-surface p-4"
    >
      <button
        type="button"
        onClick={onView}
        aria-label={t('store.openDetails', { name: item.name })}
        data-testid={`market-open-${item.id}`}
        className="flex min-w-0 flex-1 items-start gap-3 rounded-lg text-left focus-visible:outline-2 focus-visible:outline-accent"
      >
        <AppIcon
          url={
            item.has_icon
              ? getCatalogMediaUrl(item.repository_id, item.id, 'icon')
              : null
          }
          name={item.name}
        />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm font-semibold text-foreground">
            {item.name}{' '}
            {item.version && (
              <span className="font-normal text-muted">{item.version}</span>
            )}
          </span>
          <span className="line-clamp-2 text-sm text-muted">
            {item.summary}
          </span>
          <span className="mt-1 block truncate text-xs text-muted">
            {[...item.categories.slice(0, 2), item.repository_name].join(' · ')}
          </span>
        </span>
      </button>
      <div className="flex justify-end">
        {item.installed_elsewhere ? (
          <Chip size="sm" variant="soft" color="warning">
            <Chip.Label>{t('market.elsewhere')}</Chip.Label>
          </Chip>
        ) : item.update_available ? (
          <Button
            size="sm"
            onPress={onInstall}
            data-testid={`market-update-${item.id}`}
          >
            <RefreshCw size={14} />
            {t('market.update', { version: item.version ?? '' })}
          </Button>
        ) : installed ? (
          <Chip size="sm" variant="soft" color="success">
            <Chip.Label>{t('market.installed')}</Chip.Label>
          </Chip>
        ) : item.version ? (
          <Button
            size="sm"
            onPress={onInstall}
            data-testid={`market-install-${item.id}`}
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
