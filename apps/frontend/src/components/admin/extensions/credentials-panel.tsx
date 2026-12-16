'use client';

import { Button, Chip } from '@heroui/react';
import { LogIn, PlugZap, Unplug } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import {
  authorizeAppCredential,
  checkAppCredential,
  disconnectAppCredential,
} from '../../../api/generated/extensions/extensions';
import type { AppOut, CredentialOut } from '../../../api/generated/model';
import { pickText } from '../../../lib/extensions';
import { formatDate } from '../../../lib/format';

const COLOR = {
  connected: 'success',
  needs_reconnect: 'danger',
  not_connected: 'default',
} as const;

/**
 * The tokens work gets for an app from a service and renews itself. Nothing here is ever a token: only
 * where each stands. For a sign-in in the browser the administrator is sent to the service and comes back
 * to this page; the other kinds are checked from here.
 */
export function CredentialsPanel({
  app,
  credentials,
  save,
  run,
  refresh,
}: {
  app: AppOut;
  credentials: CredentialOut[];
  /** Saves what is typed in first, so the service is asked with what is on screen. */
  save: () => Promise<void>;
  run: (f: () => Promise<void>, done?: string) => Promise<void>;
  refresh: () => Promise<unknown>;
}) {
  const t = useTranslations('extensions.credentials');
  const locale = useLocale();
  if (credentials.length === 0) return null;
  return (
    <div
      className="flex flex-col gap-4 border-t border-separator pt-3"
      data-testid="app-credentials"
    >
      <p className="text-sm font-medium text-foreground">{t('title')}</p>
      {credentials.map((c) => {
        const browser = c.grant === 'authorization_code';
        const status = c.status as keyof typeof COLOR;
        return (
          <div
            key={c.key}
            className="flex flex-col gap-2"
            data-testid={`credential-${c.key}`}
          >
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-sm text-foreground">
                {pickText(c.label, locale)}
              </span>
              <Chip
                size="sm"
                variant="soft"
                color={COLOR[status] ?? 'default'}
                data-testid={`credential-status-${c.key}`}
              >
                <Chip.Label>{t(`status.${status}`)}</Chip.Label>
              </Chip>
            </div>
            {status === 'connected' && c.expires_at && (
              <p className="text-xs text-muted">
                {t('validUntil', { date: formatDate(c.expires_at, locale) })}
              </p>
            )}
            {status === 'needs_reconnect' && (
              <p className="text-xs text-danger">
                {t('refused', { code: c.last_error ?? '' })}
              </p>
            )}
            {browser && c.redirect_uri && (
              <p className="text-xs text-muted">
                {t('redirectHelp')}{' '}
                <code
                  className="select-all break-all rounded bg-default px-1 py-0.5"
                  data-testid={`credential-redirect-${c.key}`}
                >
                  {c.redirect_uri}
                </code>
              </p>
            )}
            {!c.configured && (
              <p className="text-xs text-muted">{t('fillIn')}</p>
            )}
            <div className="flex flex-wrap gap-2">
              {browser ? (
                <Button
                  size="sm"
                  variant="secondary"
                  isDisabled={!c.configured}
                  onPress={() =>
                    void run(async () => {
                      await save();
                      const r = await authorizeAppCredential(app.id, c.key);
                      if (r.status !== 200) return;
                      // Only to the service's https page.
                      const to = new URL(r.data.url);
                      if (to.protocol !== 'https:') return;
                      window.location.assign(to.toString());
                    })
                  }
                  data-testid={`credential-signin-${c.key}`}
                >
                  <LogIn size={14} />
                  {t(status === 'connected' ? 'signInAgain' : 'signIn')}
                </Button>
              ) : (
                <Button
                  size="sm"
                  variant="secondary"
                  isDisabled={!c.configured}
                  onPress={() =>
                    void run(async () => {
                      await save();
                      await checkAppCredential(app.id, c.key);
                      await refresh();
                    }, t('checked'))
                  }
                  data-testid={`credential-check-${c.key}`}
                >
                  <PlugZap size={14} />
                  {t('check')}
                </Button>
              )}
              {status !== 'not_connected' && (
                <Button
                  size="sm"
                  variant="tertiary"
                  onPress={() =>
                    void run(async () => {
                      await disconnectAppCredential(app.id, c.key);
                      await refresh();
                    }, t('disconnected'))
                  }
                  data-testid={`credential-disconnect-${c.key}`}
                >
                  <Unplug size={14} />
                  {t('disconnect')}
                </Button>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}
