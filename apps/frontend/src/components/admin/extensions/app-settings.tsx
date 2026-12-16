'use client';

import { Button, Chip, Label, Switch, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  connectApp,
  getGetAppSettingsQueryKey,
  putAppSettings,
  useGetAppSettings,
} from '../../../api/generated/extensions/extensions';
import type { AppOut } from '../../../api/generated/model';
import { body, errorKind, serverMessage } from '../../../lib/api';
import { pickText } from '../../../lib/extensions';
import { FormDialog } from '../../ui/form-dialog';
import { TextInput } from '../../ui/inputs';
import { CredentialsPanel } from './credentials-panel';
import { ServicePanel } from './service-panel';

/**
 * The settings of an app: for one with its own server where it is, its secrets (never shown again), and
 * whether work may reach it on an internal address ("Connect" tells the app its signing secret); for an
 * app that runs in the instance only its values and secrets.
 */
export function AppSettings({
  app,
  onClose,
}: {
  app: AppOut;
  onClose: () => void;
}) {
  const t = useTranslations('extensions.settings');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const settings = body(useGetAppSettings(app.id).data);
  const [edits, setEdits] = useState<Record<string, string>>({});
  // The time a secret runs out, as the date picked (`''` clears it). Left alone it stays as it is.
  const [times, setTimes] = useState<Record<string, string>>({});
  const [allowPrivate, setAllowPrivate] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (!settings) return null;
  const server = app.runtime === 'http';
  const agreed = allowPrivate ?? settings.allow_private;
  const refresh = () =>
    qc.invalidateQueries({ queryKey: getGetAppSettingsQueryKey(app.id) });

  const save = async () => {
    const values: Record<string, unknown> = {};
    for (const f of settings.fields) {
      const v = edits[f.key];
      if (v === undefined) continue;
      if (v === '') {
        // An empty secret leaves it as it is; an empty value of another kind removes it.
        if (!f.secret) values[f.key] = null;
      } else values[f.key] = f.type === 'number' ? Number(v) : v;
    }
    // The secret runs out at the end of the day picked, local time.
    const expires: Record<string, string | null> = {};
    for (const [k, d] of Object.entries(times)) {
      expires[k] = d === '' ? null : new Date(`${d}T23:59:59`).toISOString();
    }
    await putAppSettings(app.id, {
      values,
      expires: Object.keys(expires).length > 0 ? expires : undefined,
      allow_private: server ? (allowPrivate ?? undefined) : undefined,
    });
    setEdits({});
    setTimes({});
    setAllowPrivate(null);
    await refresh();
  };
  const run = async (f: () => Promise<void>, done?: string) => {
    setBusy(true);
    setError(null);
    try {
      await f();
      if (done) toast.success(done);
    } catch (e) {
      setError(serverMessage(e) ?? te(errorKind(e)));
    } finally {
      setBusy(false);
    }
  };

  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={t('title', { name: app.name })}
      submitLabel={t('save')}
      isPending={busy}
      error={error}
      onSubmit={() => run(save, t('saved'))}
    >
      <div className="flex flex-col gap-4" data-testid="app-settings">
        {settings.fields.map((f) => (
          <div key={f.key} className="flex flex-col gap-1">
            <TextInput
              label={`${pickText(f.label, locale)}${f.required ? ' *' : ''}`}
              name={f.key}
              type={
                f.secret ? 'password' : f.type === 'number' ? 'number' : 'text'
              }
              value={
                edits[f.key] ??
                (f.secret ? '' : f.value == null ? '' : String(f.value))
              }
              placeholder={f.secret && f.is_set ? t('secretSet') : undefined}
              onChange={(v) => setEdits((e) => ({ ...e, [f.key]: v }))}
            />
            {f.help && Object.keys(f.help).length > 0 && (
              <p className="text-xs text-muted">{pickText(f.help, locale)}</p>
            )}
            {f.secret && (f.is_set || edits[f.key]) && (
              <label className="flex flex-wrap items-center gap-2 text-xs text-muted">
                {t('expires')}
                <input
                  type="date"
                  value={
                    times[f.key] ??
                    (edits[f.key] || !f.expires_at
                      ? ''
                      : f.expires_at.slice(0, 10))
                  }
                  onChange={(e) =>
                    setTimes((x) => ({ ...x, [f.key]: e.target.value }))
                  }
                  className="rounded-md bg-default px-1.5 py-1 text-xs text-foreground"
                  data-testid={`secret-expires-${f.key}`}
                />
                {f.expired && (
                  <span
                    className="font-medium text-danger"
                    data-testid={`secret-expired-${f.key}`}
                  >
                    {t('expired')}
                  </span>
                )}
              </label>
            )}
          </div>
        ))}
        {/* Internal addresses and connecting are about the server of an app; a module has none. */}
        {server && (
          <Switch
            className="flex flex-row items-start gap-2"
            isSelected={agreed}
            onChange={setAllowPrivate}
            data-testid="app-allow-private"
          >
            <Switch.Control>
              <Switch.Thumb />
            </Switch.Control>
            <Switch.Content>
              <Label>{t('allowPrivate')}</Label>
              <p className="text-xs text-muted">{t('allowPrivateHelp')}</p>
            </Switch.Content>
          </Switch>
        )}
        <CredentialsPanel
          app={app}
          credentials={settings.credentials}
          save={save}
          run={run}
          refresh={refresh}
        />
        <ServicePanel app={app} />
        {(server || settings.can_connect) && (
          <div className="flex flex-wrap items-center gap-3 border-t border-separator pt-3">
            <Chip
              size="sm"
              variant="soft"
              color={settings.connected ? 'success' : 'default'}
              data-testid="app-connected"
            >
              <Chip.Label>
                {settings.connected ? t('connected') : t('notConnected')}
              </Chip.Label>
            </Chip>
            <Button
              size="sm"
              variant="secondary"
              isDisabled={busy || !settings.can_connect}
              onPress={() =>
                void run(async () => {
                  await save();
                  await connectApp(app.id);
                  await refresh();
                }, t('connectedToast'))
              }
              data-testid="app-connect"
            >
              {t('connect')}
            </Button>
            <p className="basis-full text-xs text-muted">
              {t(server ? 'connectHelp' : 'connectHelpModule')}
            </p>
          </div>
        )}
      </div>
    </FormDialog>
  );
}
