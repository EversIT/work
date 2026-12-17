'use client';

import { Button, Checkbox, Label, Switch, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useTranslations } from 'next-intl';
import {
  useGetSlackAuthUrl,
  useListIntegrations,
  useListSlackChannels,
  useSlackDisconnect,
} from '../../api/generated/integrations/integrations';
import {
  useGetNotificationPreferences,
  usePutNotificationPreference,
} from '../../api/generated/notifications/notifications';
import { body, errorKind, serverMessage } from '../../lib/api';
import { SimpleSelect } from '../ui/inputs';
import { Panel } from '../ui/settings';
import { useBusy } from '../ui/use-busy';

/** Kinds of notification that can come by e-mail; mentions and assignments are on by default. */
const EMAIL_KINDS = [
  'mention',
  'assigned',
  'unassigned',
  'comment',
  'stage_updated',
  'automation',
  'subscription',
  'system_announcement',
] as const;
const DEFAULT_EMAIL_KINDS: string[] = ['mention', 'assigned'];

/** How you hear about changes: in the app, by e-mail and, if connected, in Slack. */
export function AccountNotifications() {
  return (
    <div className="flex flex-col gap-6">
      <NotificationSettings />
      <SlackSettings />
    </div>
  );
}

function useFail() {
  const te = useTranslations('errors');
  return (e: unknown) => toast.danger(serverMessage(e) ?? te(errorKind(e)));
}

function NotificationSettings() {
  const t = useTranslations('settings');
  const qc = useQueryClient();
  const prefs = body(useGetNotificationPreferences().data) ?? [];
  const put = usePutNotificationPreference();
  const get = (c: string) => prefs.find((p) => p.channel === c);
  const fail = useFail();
  const [busy, run] = useBusy();
  const set = async (
    channel: string,
    enabled: boolean,
    config?: Record<string, unknown>,
  ) => {
    await run(async () => {
      try {
        await put.mutateAsync({
          channel,
          data: {
            enabled,
            config:
              config ?? (get(channel)?.config as Record<string, unknown>) ?? {},
          },
        });
        await qc.invalidateQueries();
      } catch (e) {
        fail(e);
      }
    });
  };
  const configured = (get('email')?.config as { kinds?: string[] } | undefined)
    ?.kinds;
  const chosen = configured ?? DEFAULT_EMAIL_KINDS;
  return (
    <Panel>
      <Panel.Header>
        <Panel.Title>{t('notifications')}</Panel.Title>
      </Panel.Header>
      <Panel.Content className="flex flex-col gap-3">
        {(['in_app', 'email'] as const).map((c) => (
          <Switch
            key={c}
            isSelected={get(c)?.enabled ?? c === 'in_app'}
            isDisabled={busy}
            onChange={(v) => set(c, v)}
            data-testid={`pref-${c}`}
          >
            <Switch.Content>
              <Switch.Control>
                <Switch.Thumb />
              </Switch.Control>
              <Label>{t(`channel.${c}`)}</Label>
            </Switch.Content>
          </Switch>
        ))}
        {get('email')?.enabled && (
          <fieldset
            className="flex flex-col gap-2 border-t border-border pt-3"
            data-testid="email-kinds"
          >
            <legend className="text-sm font-medium">{t('emailKinds')}</legend>
            <p className="text-xs text-muted">{t('emailKindsHelp')}</p>
            {EMAIL_KINDS.map((k) => (
              <Checkbox
                key={k}
                isSelected={chosen.includes(k)}
                isDisabled={busy}
                onChange={(on) =>
                  set('email', true, {
                    ...(get('email')?.config as object),
                    kinds: on ? [...chosen, k] : chosen.filter((x) => x !== k),
                  })
                }
                data-testid={`email-kind-${k}`}
              >
                <Checkbox.Content>
                  <Checkbox.Control>
                    <Checkbox.Indicator />
                  </Checkbox.Control>
                  <Label>{t(`kind.${k}`)}</Label>
                </Checkbox.Content>
              </Checkbox>
            ))}
          </fieldset>
        )}
      </Panel.Content>
    </Panel>
  );
}

function SlackSettings() {
  const t = useTranslations('settings');
  const qc = useQueryClient();
  const integrations = body(useListIntegrations().data);
  const slackEnabled = integrations?.enabled.includes('slack');
  const connected = integrations?.connected.find((c) => c.type === 'slack');
  const authUrl = useGetSlackAuthUrl({ query: { enabled: false } });
  const disconnect = useSlackDisconnect();
  const channels =
    body(useListSlackChannels({ query: { enabled: !!connected } }).data) ?? [];
  const prefs = body(useGetNotificationPreferences().data) ?? [];
  const slack = prefs.find((p) => p.channel === 'slack');
  const cfg = (slack?.config ?? {}) as {
    isDmEnabled?: boolean;
    channelId?: string;
  };
  const put = usePutNotificationPreference();
  const fail = useFail();
  const [busy, run] = useBusy();
  if (!slackEnabled) return null;
  const save = (enabled: boolean, config: Record<string, unknown>) =>
    run(async () => {
      try {
        await put.mutateAsync({ channel: 'slack', data: { enabled, config } });
        await qc.invalidateQueries();
      } catch (e) {
        fail(e);
      }
    });
  return (
    <Panel>
      <Panel.Header>
        <Panel.Title>Slack</Panel.Title>
      </Panel.Header>
      <Panel.Content className="flex flex-col gap-3">
        {!connected ? (
          <Button
            className="self-start"
            onPress={async () => {
              const r = await authUrl.refetch();
              const url = body(r.data)?.url;
              if (url) window.location.assign(url);
            }}
          >
            {t('connectSlack')}
          </Button>
        ) : (
          <>
            <p className="text-sm text-muted">{t('slackConnected')}</p>
            <Switch
              isSelected={slack?.enabled ?? false}
              isDisabled={busy}
              onChange={(v) => save(v, cfg)}
            >
              <Switch.Content>
                <Switch.Control>
                  <Switch.Thumb />
                </Switch.Control>
                <Label>{t('slackNotifications')}</Label>
              </Switch.Content>
            </Switch>
            <Switch
              isSelected={cfg.isDmEnabled ?? false}
              isDisabled={busy}
              onChange={(v) =>
                save(slack?.enabled ?? false, { ...cfg, isDmEnabled: v })
              }
            >
              <Switch.Content>
                <Switch.Control>
                  <Switch.Thumb />
                </Switch.Control>
                <Label>{t('slackDm')}</Label>
              </Switch.Content>
            </Switch>
            <SimpleSelect
              label={t('slackChannel')}
              value={cfg.channelId ?? null}
              allowEmpty
              onChange={(v) =>
                save(slack?.enabled ?? false, {
                  ...cfg,
                  channelId: v === '__none' ? '' : v,
                })
              }
              options={channels.map((c) => ({
                value: c.id,
                label: `#${c.name}`,
              }))}
            />
            <Button
              variant="danger-soft"
              className="self-start"
              onPress={async () => {
                await disconnect.mutateAsync();
                await qc.invalidateQueries();
              }}
            >
              {t('disconnect')}
            </Button>
          </>
        )}
      </Panel.Content>
    </Panel>
  );
}
