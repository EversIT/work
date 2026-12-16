'use client';

import { Button, Chip, Label, Switch, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ChevronDown,
  ChevronRight,
  Puzzle,
  Settings,
  Trash2,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useEffect, useState } from 'react';
import {
  getExtensionCatalogQueryKey,
  getListExtensionAppsQueryKey,
  setExtensionAppEnabled,
  uninstallExtensionApp,
  useListExtensionApps,
} from '../../../api/generated/extensions/extensions';
import type { AppOut } from '../../../api/generated/model';
import { body, errorKind, serverMessage } from '../../../lib/api';
import { pickText } from '../../../lib/extensions';
import { formatDate } from '../../../lib/format';
import { routes } from '../../../lib/routes';
import { confirmAction } from '../../ui/confirm-bar';
import { Panel } from '../../ui/settings';
import { getAppMediaUrl } from '../../../api/generated/extensions/extensions';
import { AppSettings } from './app-settings';
import { Leftovers } from './leftovers';
import { AppPanel } from './listing-panels';
import { AppIcon } from './store';
import { RemoveApp } from './remove-app';
import { ScopeList } from './scope-list';

const STATUS_COLOR = {
  enabled: 'success',
  disabled: 'default',
  revoked: 'danger',
} as const;

/** What is installed: switch an app off, see what it may do, remove it. */
export function Apps() {
  const t = useTranslations('extensions');
  const apps = body(useListExtensionApps().data);
  // Back from signing in at a service for an app: say how it went, and take it off the address.
  useEffect(() => {
    const q = new URLSearchParams(window.location.search);
    const ok = q.get('connected');
    const bad = q.get('connect_error');
    if (!ok && !bad) return;
    if (ok) toast.success(t('credentials.signedIn'));
    else toast.danger(t('credentials.signInFailed'));
    q.delete('connected');
    q.delete('connect_error');
    const rest = q.toString();
    window.history.replaceState(
      null,
      '',
      window.location.pathname + (rest ? `?${rest}` : ''),
    );
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  if (!apps) return null;
  if (apps.length === 0) {
    return (
      <div className="flex flex-col gap-6">
        <Panel testId="apps-empty">
          <div className="flex flex-col items-center gap-3 px-5 py-10 text-center">
            <Puzzle size={28} className="text-muted" />
            <p className="text-sm text-muted">{t('apps.none')}</p>
            <Link
              href={routes.admin('marketplace')}
              className="text-sm font-medium text-accent hover:underline"
            >
              {t('apps.browse')}
            </Link>
          </div>
        </Panel>
        <Leftovers />
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-6">
      <Panel testId="apps-list">
        <ul className="divide-y divide-separator">
          {apps.map((a) => (
            <AppRow key={a.id} app={a} />
          ))}
        </ul>
      </Panel>
      <Leftovers />
    </div>
  );
}

function AppRow({ app }: { app: AppOut }) {
  const t = useTranslations('extensions');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [configuring, setConfiguring] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [details, setDetails] = useState(false);
  const revoked = app.status === 'revoked';

  const changed = async () => {
    await Promise.all([
      qc.invalidateQueries({ queryKey: getListExtensionAppsQueryKey() }),
      qc.invalidateQueries({ queryKey: getExtensionCatalogQueryKey() }),
    ]);
  };
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));

  const toggle = async (enabled: boolean) => {
    setBusy(true);
    try {
      await setExtensionAppEnabled(app.id, { enabled });
      await changed();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };
  const remove = async () => {
    // An app that keeps something, or wants to hear it goes, asks what happens to its data.
    if (app.stored_entries > 0 || app.tells_on_uninstall) {
      setRemoving(true);
      return;
    }
    const ok = await confirmAction(
      t('apps.confirmRemove', { name: app.name }),
      {
        action: t('apps.remove'),
      },
    );
    if (!ok) return;
    setBusy(true);
    try {
      await uninstallExtensionApp(app.id);
      toast.success(t('apps.removed', { name: app.name }));
      await changed();
    } catch (e) {
      fail(e);
      setBusy(false);
    }
  };

  return (
    <li data-testid={`app-${app.ext_id}`} className="px-5 py-4">
      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          onClick={() => setOpen(!open)}
          aria-expanded={open}
          aria-label={t('apps.details', { name: app.name })}
          className="text-muted hover:text-foreground"
        >
          {open ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
        </button>
        <button
          type="button"
          onClick={() => setDetails(true)}
          aria-label={t('store.openDetails', { name: app.name })}
          data-testid={`app-details-${app.ext_id}`}
          className="rounded-[22%] focus-visible:outline-2 focus-visible:outline-accent"
        >
          <AppIcon
            url={app.has_icon ? getAppMediaUrl(app.id, 'icon') : null}
            name={app.name}
            size={36}
          />
        </button>
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium text-foreground">
            {app.name}{' '}
            <span className="font-normal text-muted">{app.version}</span>
          </p>
          <p className="text-xs text-muted">
            {t('apps.from', { source: app.source })} ·{' '}
            {formatDate(app.installed_at, locale)}
          </p>
        </div>
        {app.secrets_expired.length > 0 && (
          <Chip
            size="sm"
            variant="soft"
            color="danger"
            data-testid={`app-secrets-expired-${app.ext_id}`}
          >
            <Chip.Label>{t('apps.secretExpired')}</Chip.Label>
          </Chip>
        )}
        {app.secrets_expired.length === 0 &&
          app.secrets_expiring.length > 0 && (
            <Chip
              size="sm"
              variant="soft"
              color="warning"
              data-testid={`app-secrets-expiring-${app.ext_id}`}
            >
              <Chip.Label>{t('apps.secretExpiring')}</Chip.Label>
            </Chip>
          )}
        <Chip
          size="sm"
          variant="soft"
          color={
            STATUS_COLOR[app.status as keyof typeof STATUS_COLOR] ?? 'default'
          }
          data-testid={`app-status-${app.ext_id}`}
        >
          <Chip.Label>
            {t(`status.${app.status as 'enabled' | 'disabled' | 'revoked'}`)}
          </Chip.Label>
        </Chip>
        <Switch
          className="flex flex-row items-center gap-2"
          isSelected={app.status === 'enabled'}
          isDisabled={busy || revoked}
          onChange={(v) => void toggle(v)}
          aria-label={t('apps.enable', { name: app.name })}
          data-testid={`app-enabled-${app.ext_id}`}
        >
          <Switch.Control>
            <Switch.Thumb />
          </Switch.Control>
          <Switch.Content>
            <Label>{t('apps.enabled')}</Label>
          </Switch.Content>
        </Switch>
        {(app.runtime === 'http' ||
          (app.runtime === 'wasm' && app.has_settings)) && (
          <Button
            size="sm"
            variant="secondary"
            isDisabled={busy}
            onPress={() => setConfiguring(true)}
            data-testid={`app-settings-${app.ext_id}`}
          >
            <Settings size={14} />
            {t('apps.settings')}
          </Button>
        )}
        <Button
          size="sm"
          variant="danger-soft"
          isDisabled={busy}
          onPress={() => void remove()}
          data-testid={`app-remove-${app.ext_id}`}
        >
          <Trash2 size={14} />
          {t('apps.remove')}
        </Button>
      </div>
      {configuring && (
        <AppSettings app={app} onClose={() => setConfiguring(false)} />
      )}
      {details && <AppPanel app={app} onClose={() => setDetails(false)} />}
      {removing && (
        <RemoveApp
          app={app}
          onClose={() => setRemoving(false)}
          onRemoved={changed}
        />
      )}
      {revoked && (
        <p className="mt-3 rounded-lg bg-danger/10 px-3 py-2 text-sm text-foreground">
          {t('apps.revoked')}
        </p>
      )}
      {open && (
        <div className="mt-4 flex flex-col gap-3 pl-7">
          <p className="text-sm text-foreground">
            {pickText(app.description, locale)}
          </p>
          <p className="text-xs text-muted">
            {t('apps.runtime')}: {t(`runtime.${runtime(app.runtime)}`)}
          </p>
          <ScopeList scopes={app.scopes} egress={app.egress} />
        </div>
      )}
    </li>
  );
}

export const runtime = (r: string): 'ui' | 'http' | 'wasm' =>
  r === 'http' || r === 'wasm' ? r : 'ui';
