'use client';

import { Button, Chip, Spinner } from '@heroui/react';
import { Download, RefreshCw } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import {
  getAppMediaUrl,
  getCatalogMediaUrl,
  useAppListing,
  useCatalogListing,
} from '../../../api/generated/extensions/extensions';
import type { AppOut, CatalogItem } from '../../../api/generated/model';
import { body } from '../../../lib/api';
import { PanelCloseButton, PanelDialog } from '../../ui/panel-dialog';
import { AppIcon, ListingView } from './store';

function Header({
  icon,
  name,
  line,
  onClose,
}: {
  icon: string | null;
  name: string;
  line?: string | null;
  onClose: () => void;
}) {
  return (
    <div className="flex min-w-0 items-center gap-4 border-b border-separator px-5 py-5">
      <AppIcon url={icon} name={name} size={64} />
      <div className="min-w-0 flex-1">
        <p className="truncate text-lg font-semibold text-foreground">{name}</p>
        {line && <p className="truncate text-sm text-muted">{line}</p>}
      </div>
      <PanelCloseButton onPress={onClose} />
    </div>
  );
}

/** The page of an app on offer: what it says about itself, and the way to install or update it. */
export function CatalogPanel({
  item,
  onClose,
  onInstall,
}: {
  item: CatalogItem;
  onClose: () => void;
  onInstall: () => void;
}) {
  const t = useTranslations('extensions');
  const listing = body(useCatalogListing(item.repository_id, item.id).data);
  const media = (n: string) =>
    getCatalogMediaUrl(item.repository_id, item.id, n);
  const installed = !!item.installed_version;
  return (
    <PanelDialog
      isOpen
      onClose={onClose}
      title={item.name}
      size="xl"
      testId="store-detail"
      header={
        <Header
          onClose={onClose}
          icon={item.has_icon ? media('icon') : null}
          name={item.name}
          line={
            listing?.publisher
              ? t('repos.by', { name: listing.publisher })
              : null
          }
        />
      }
      footer={
        <>
          <Button variant="tertiary" onPress={onClose}>
            {t('store.close')}
          </Button>
          {item.installed_elsewhere ? (
            <Chip size="sm" variant="soft" color="warning">
              <Chip.Label>{t('market.elsewhere')}</Chip.Label>
            </Chip>
          ) : item.update_available ? (
            <Button onPress={onInstall} data-testid="store-update">
              <RefreshCw size={14} />
              {t('market.update', { version: item.version ?? '' })}
            </Button>
          ) : installed ? (
            <Chip size="sm" variant="soft" color="success">
              <Chip.Label>{t('market.installed')}</Chip.Label>
            </Chip>
          ) : item.version ? (
            <Button onPress={onInstall} data-testid="store-install">
              <Download size={14} />
              {t('market.install')}
            </Button>
          ) : (
            <span className="text-xs text-muted">{t('market.noRelease')}</span>
          )}
        </>
      }
    >
      {listing ? (
        <ListingView listing={listing} mediaUrl={media} />
      ) : (
        <Spinner size="sm" />
      )}
    </PanelDialog>
  );
}

/** The same page for an app that is installed, from the package that is installed. */
export function AppPanel({
  app,
  onClose,
}: {
  app: AppOut;
  onClose: () => void;
}) {
  const t = useTranslations('extensions');
  const locale = useLocale();
  void locale;
  const listing = body(useAppListing(app.id).data);
  const media = (n: string) => getAppMediaUrl(app.id, n);
  return (
    <PanelDialog
      isOpen
      onClose={onClose}
      title={app.name}
      size="xl"
      testId="app-detail"
      header={
        <Header
          onClose={onClose}
          icon={app.has_icon ? media('icon') : null}
          name={app.name}
          line={`${app.version} · ${t('apps.from', { source: app.source })}`}
        />
      }
      footer={
        <Button variant="tertiary" onPress={onClose}>
          {t('store.close')}
        </Button>
      }
    >
      {listing ? (
        <ListingView listing={listing} mediaUrl={media} />
      ) : (
        <Spinner size="sm" />
      )}
    </PanelDialog>
  );
}
