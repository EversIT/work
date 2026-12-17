'use client';

import { Button, Chip, Label, Switch, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Copy, KeyRound, Plus, RefreshCw, Trash2 } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  createOpsIntegration,
  deleteOpsIntegration,
  rotateOpsIntegrationKey,
  updateOpsIntegration,
  useListOpsEscalations,
  useListOpsIntegrations,
  useListOpsTeams,
} from '../../api/generated/operations/operations';
import type {
  IntegrationBody,
  OpsIntegrationOut,
} from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { relativeTime } from '../../lib/format';
import { confirmAction } from '../ui/confirm-bar';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { EmptyState } from '../ui/page';
import { Panel } from '../ui/settings';
import { PRIORITIES, useOpsRole } from './ops-common';
import { useFail } from './ops-settings';
import { useBusy } from '../ui/use-busy';

/** The address monitoring tools send to: Opsgenie's API, on this instance. */
function apiUrl(): string {
  return typeof window === 'undefined'
    ? '/api/v1/ops/'
    : `${window.location.origin}/api/v1/ops/`;
}

/**
 * Monitoring tools that raise alerts: each has an API key (shown once) and, when the instance has
 * a mail domain, an address. The API speaks Opsgenie's, so tools with an Opsgenie integration work
 * by changing its URL.
 */
export function IntegrationSettings({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('opsSetup.settings');
  const { isAdmin } = useOpsRole();
  const integrations = body(
    useListOpsIntegrations(workspaceId, { query: { enabled: isAdmin } }).data,
  );
  const [editing, setEditing] = useState<OpsIntegrationOut | 'new' | null>(
    null,
  );
  // The key is only in the answer that made it: shown here once, never again.
  const [fresh, setFresh] = useState<{ name: string; key: string } | null>(
    null,
  );

  if (!isAdmin) return <EmptyState>{t('integrations.adminOnly')}</EmptyState>;
  return (
    <div className="flex flex-col gap-4">
      <Button
        className="self-start"
        onPress={() => setEditing('new')}
        data-testid="create-integration"
      >
        <Plus size={14} />
        {t('integrations.new')}
      </Button>
      {fresh && (
        <KeyBox
          name={fresh.name}
          apiKey={fresh.key}
          onClose={() => setFresh(null)}
        />
      )}
      {integrations?.length === 0 && (
        <EmptyState>{t('integrations.empty')}</EmptyState>
      )}
      {integrations?.map((i) => (
        <IntegrationRow
          key={i.id}
          integration={i}
          onEdit={() => setEditing(i)}
          onKey={(key) => setFresh({ name: i.name, key })}
        />
      ))}
      <HowToConnect apiKey={fresh?.key} />
      {editing && (
        <IntegrationDialog
          workspaceId={workspaceId}
          integration={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
          onCreated={(i) =>
            i.api_key && setFresh({ name: i.name, key: i.api_key })
          }
        />
      )}
    </div>
  );
}

function IntegrationRow({
  integration: i,
  onEdit,
  onKey,
}: {
  integration: OpsIntegrationOut;
  onEdit: () => void;
  onKey: (key: string) => void;
}) {
  const t = useTranslations('opsSetup.settings');
  const locale = useLocale();
  const qc = useQueryClient();
  const fail = useFail();
  const [busy, run] = useBusy();
  const update = async (patch: Partial<IntegrationBody>) => {
    try {
      await updateOpsIntegration(i.id, {
        name: i.name,
        team_id: i.team_id ?? null,
        escalation_id: i.escalation_id ?? null,
        default_priority: i.default_priority,
        email_local: i.email_local ?? null,
        enabled: i.enabled,
        ...patch,
      });
      await qc.invalidateQueries();
    } catch (e) {
      fail(e);
    }
  };
  return (
    <Panel testId={`integration-${i.name}`}>
      <div className="flex flex-wrap items-center gap-3 px-5 py-3">
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-2 font-medium text-foreground">
            {i.name}
            <Chip size="sm" variant="soft">
              <Chip.Label>{i.default_priority}</Chip.Label>
            </Chip>
          </p>
          <p className="text-xs text-muted">
            <span className="font-mono">{i.token_prefix}…</span>
            {i.email_address && <> · {i.email_address}</>} ·{' '}
            {i.last_used_at
              ? t('integrations.lastUsed', {
                  when: relativeTime(i.last_used_at, locale),
                })
              : t('integrations.neverUsed')}
          </p>
        </div>
        <Switch
          isSelected={i.enabled}
          aria-label={`${t('integrations.enabled')}: ${i.name}`}
          isDisabled={busy}
          onChange={(enabled) => void run(() => update({ enabled }))}
        >
          <Switch.Content>
            <Switch.Control>
              <Switch.Thumb />
            </Switch.Control>
            <Label>{t('integrations.enabled')}</Label>
          </Switch.Content>
        </Switch>
        <Button size="sm" variant="tertiary" onPress={onEdit}>
          {t('edit')}
        </Button>
        <Button
          size="sm"
          variant="tertiary"
          onPress={async () => {
            if (
              !(await confirmAction(
                t('integrations.confirmRotate', { name: i.name }),
                {
                  action: t('integrations.rotate'),
                },
              ))
            )
              return;
            try {
              const res = await rotateOpsIntegrationKey(i.id);
              if (res.status === 200 && res.data.api_key)
                onKey(res.data.api_key);
              await qc.invalidateQueries();
            } catch (e) {
              fail(e);
            }
          }}
        >
          <RefreshCw size={14} />
          {t('integrations.rotate')}
        </Button>
        <Button
          isIconOnly
          size="sm"
          variant="ghost"
          aria-label={t('delete')}
          onPress={async () => {
            if (
              !(await confirmAction(
                t('integrations.confirmDelete', { name: i.name }),
                {
                  action: t('delete'),
                },
              ))
            )
              return;
            try {
              await deleteOpsIntegration(i.id);
              await qc.invalidateQueries();
            } catch (e) {
              fail(e);
            }
          }}
        >
          <Trash2 size={14} />
        </Button>
      </div>
    </Panel>
  );
}

function IntegrationDialog({
  workspaceId,
  integration,
  onClose,
  onCreated,
}: {
  workspaceId: string;
  integration: OpsIntegrationOut | null;
  onClose: () => void;
  onCreated: (i: OpsIntegrationOut) => void;
}) {
  const t = useTranslations('opsSetup.settings');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const teams = body(useListOpsTeams(workspaceId).data) ?? [];
  const escalations = body(useListOpsEscalations(workspaceId).data) ?? [];
  const [team, setTeam] = useState<string | null>(integration?.team_id ?? null);
  const [escalation, setEscalation] = useState<string | null>(
    integration?.escalation_id ?? null,
  );
  const [priority, setPriority] = useState<string | null>(
    integration?.default_priority ?? 'P3',
  );
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={integration ? t('integrations.edit') : t('integrations.new')}
      submitLabel={t('save')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setPending(true);
        setError(null);
        const data: IntegrationBody = {
          name: String(f.get('name') ?? '').trim(),
          team_id: team,
          escalation_id: escalation,
          default_priority: priority,
          email_local: String(f.get('email') ?? '').trim() || null,
          enabled: integration?.enabled ?? true,
        };
        try {
          if (integration) {
            await updateOpsIntegration(integration.id, data);
          } else {
            const res = await createOpsIntegration(workspaceId, data);
            if (res.status === 200) onCreated(res.data);
          }
          await qc.invalidateQueries();
          onClose();
        } catch (e) {
          setError(
            errorKind(e) === 'conflict'
              ? t('integrations.addressTaken')
              : (serverMessage(e) ?? te(errorKind(e))),
          );
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput
        label={t('name')}
        name="name"
        required
        maxLength={100}
        defaultValue={integration?.name}
        placeholder="Prometheus"
      />
      <SimpleSelect
        label={t('integrations.team')}
        value={team}
        onChange={setTeam}
        allowEmpty
        options={teams.map((x) => ({ value: x.id, label: x.name }))}
      />
      <SimpleSelect
        label={t('integrations.escalation')}
        value={escalation}
        onChange={setEscalation}
        allowEmpty
        options={escalations.map((x) => ({ value: x.id, label: x.name }))}
      />
      <SimpleSelect
        label={t('integrations.priority')}
        value={priority}
        onChange={setPriority}
        options={PRIORITIES.map((p) => ({ value: p, label: p }))}
      />
      <TextInput
        label={t('integrations.email')}
        name="email"
        maxLength={63}
        defaultValue={integration?.email_local ?? ''}
        placeholder="alerts"
      />
      <p className="-mt-2 text-xs text-muted">{t('integrations.emailHint')}</p>
    </FormDialog>
  );
}

function copy(text: string, done: string) {
  void navigator.clipboard?.writeText(text).then(() => toast.success(done));
}

/** The key, once: copy it now, it is never shown again. */
function KeyBox({
  name,
  apiKey,
  onClose,
}: {
  name: string;
  apiKey: string;
  onClose: () => void;
}) {
  const t = useTranslations('opsSetup.settings');
  return (
    <output
      className="flex flex-col gap-2 rounded-xl border border-warning/50 bg-warning/10 p-4"
      data-testid="integration-key"
    >
      <p className="flex items-center gap-2 text-sm font-semibold text-foreground">
        <KeyRound size={14} />
        {t('integrations.keyFor', { name })}
      </p>
      <p className="text-xs text-foreground">{t('integrations.keyOnce')}</p>
      <div className="flex items-center gap-2">
        <code
          className="min-w-0 flex-1 truncate rounded-md bg-surface px-2 py-1.5 font-mono text-xs"
          data-testid="integration-key-value"
        >
          {apiKey}
        </code>
        <Button size="sm" onPress={() => copy(apiKey, t('copied'))}>
          <Copy size={14} />
          {t('copy')}
        </Button>
        <Button size="sm" variant="tertiary" onPress={onClose}>
          {t('integrations.done')}
        </Button>
      </div>
    </output>
  );
}

/** How to point Alertmanager, Grafana or anything with curl at this instance. */
function HowToConnect({ apiKey }: { apiKey?: string }) {
  const t = useTranslations('opsSetup.settings');
  const url = apiUrl();
  const key = apiKey ?? '<API_KEY>';
  const snippets = [
    {
      id: 'alertmanager',
      code: `receivers:\n  - name: work\n    opsgenie_configs:\n      - api_key: ${key}\n        api_url: ${url}`,
    },
    {
      id: 'grafana',
      code: `Contact point → Integration: Opsgenie\nAPI key: ${key}\nAlert API URL: ${url}v2/alerts`,
    },
    {
      id: 'curl',
      code: `curl -X POST ${url}v2/alerts \\\n  -H "Authorization: GenieKey ${key}" \\\n  -H 'Content-Type: application/json' \\\n  -d '{"message":"Disk full","alias":"disk-1","priority":"P2"}'`,
    },
    {
      id: 'close',
      code: `curl -X POST "${url}v2/alerts/disk-1/close?identifierType=alias" \\\n  -H "Authorization: GenieKey ${key}" \\\n  -H 'Content-Type: application/json' -d '{"note":"resolved"}'`,
    },
  ];
  return (
    <Panel testId="integration-howto">
      <Panel.Header>
        <div>
          <Panel.Title>{t('integrations.howTo')}</Panel.Title>
          <Panel.Description>{t('integrations.howToHelp')}</Panel.Description>
        </div>
      </Panel.Header>
      <Panel.Content>
        <p className="mb-3 text-sm">
          {t('integrations.apiUrl')}{' '}
          <code className="rounded bg-default px-1.5 py-0.5 font-mono text-xs">
            {url}
          </code>
        </p>
        <div className="flex flex-col gap-3">
          {snippets.map((s) => (
            <div key={s.id}>
              <div className="mb-1 flex items-center justify-between">
                <span className="text-xs font-semibold uppercase tracking-wide text-muted">
                  {t(`integrations.snippet.${s.id}`)}
                </span>
                <Button
                  size="sm"
                  variant="ghost"
                  onPress={() => copy(s.code, t('copied'))}
                  aria-label={`${t('copy')}: ${t(`integrations.snippet.${s.id}`)}`}
                >
                  <Copy size={12} />
                </Button>
              </div>
              <pre className="overflow-x-auto rounded-lg bg-default p-3 font-mono text-xs text-foreground">
                {s.code}
              </pre>
            </div>
          ))}
        </div>
      </Panel.Content>
    </Panel>
  );
}
