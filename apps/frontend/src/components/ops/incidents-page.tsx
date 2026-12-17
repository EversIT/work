'use client';

import { Button, Tabs } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Plus } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useState } from 'react';
import {
  createOpsIncident,
  useListOpsIncidents,
} from '../../api/generated/operations/operations';
import { body, errorKind, serverMessage } from '../../lib/api';
import { relativeTime } from '../../lib/format';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { FormDialog } from '../ui/form-dialog';
import { InlinePicker } from '../ui/inline-picker';
import { SimpleSelect, TextAreaInput, TextInput } from '../ui/inputs';
import { EmptyState, ListCard } from '../ui/page';
import {
  invalidateOps,
  OpsPage,
  PRIORITIES,
  PriorityBadge,
  useOpsRole,
  useOpsStream,
  usePeopleNames,
  LoadError,
} from './ops-ui';

const TABS = ['open', 'closed', 'all'] as const;
type Tab = (typeof TABS)[number];

export const INCIDENT_STATUS_STYLE: Record<string, string> = {
  open: 'bg-danger/15 text-danger',
  resolved: 'bg-success/15 text-success',
  closed: 'bg-default text-muted',
};

/** The workspace's incidents: open and resolved ones first. */
export function IncidentsPage() {
  const t = useTranslations('ops');
  const locale = useLocale();
  const ctx = useWorkspaceCtx();
  const role = useOpsRole();
  const people = usePeopleNames();
  const key = ctx.workspace?.key_prefix ?? '';
  const [tab, setTab] = useState<Tab>('open');
  const [creating, setCreating] = useState(false);
  useOpsStream(ctx.workspaceId);
  const res = useListOpsIncidents(ctx.workspaceId, { status: tab });
  const incidents = body(res.data) ?? [];

  return (
    <OpsPage
      title={t('incidents')}
      testId="ops-incidents"
      action={
        role.canAct && (
          <Button
            onPress={() => setCreating(true)}
            data-testid="create-incident"
          >
            <Plus size={14} />
            {t('createIncident')}
          </Button>
        )
      }
    >
      <Tabs
        selectedKey={tab}
        onSelectionChange={(k) => setTab(String(k) as Tab)}
      >
        <Tabs.ListContainer>
          <Tabs.List aria-label={t('incidents')}>
            {TABS.map((k) => (
              <Tabs.Tab key={k} id={k}>
                {t(`incidentTab.${k}`)}
                <Tabs.Indicator />
              </Tabs.Tab>
            ))}
          </Tabs.List>
        </Tabs.ListContainer>
      </Tabs>
      {res.isError ? (
        <LoadError error={res.error} onRetry={() => void res.refetch()} />
      ) : res.isSuccess && incidents.length === 0 ? (
        <EmptyState testId="incidents-empty">{t('noIncidents')}</EmptyState>
      ) : (
        <ListCard testId="incident-list">
          {incidents.map((i) => (
            <li
              key={i.id}
              className="flex items-center gap-3 px-4 py-3 text-sm"
              data-testid={`incident-${i.number}`}
            >
              <PriorityBadge priority={i.priority} />
              <span className="w-12 shrink-0 text-xs text-muted">
                #{i.number}
              </span>
              <div className="min-w-0 flex-1">
                <Link
                  href={routes.opsIncident(key, i.number)}
                  className="block truncate font-medium text-foreground hover:underline"
                >
                  {i.title}
                </Link>
                <p className="truncate text-xs text-muted">
                  {[
                    i.commander_id
                      ? t('commanderIs', { name: people.name(i.commander_id) })
                      : null,
                    t('alertCount', { count: i.alert_count }),
                    relativeTime(i.created_at, locale),
                  ]
                    .filter(Boolean)
                    .join(' · ')}
                </p>
              </div>
              <span
                className={`shrink-0 rounded-full px-2.5 py-0.5 text-xs font-semibold ${INCIDENT_STATUS_STYLE[i.status] ?? ''}`}
              >
                {t(`incidentStatus.${i.status}`)}
              </span>
            </li>
          ))}
        </ListCard>
      )}
      {creating && <CreateIncidentDialog onClose={() => setCreating(false)} />}
    </OpsPage>
  );
}

function CreateIncidentDialog({ onClose }: { onClose: () => void }) {
  const t = useTranslations('ops');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const router = useRouter();
  const people = usePeopleNames();
  const [priority, setPriority] = useState<string | null>('P2');
  const [commander, setCommander] = useState<string[]>(
    ctx.me ? [ctx.me.id] : [],
  );
  const [stakeholders, setStakeholders] = useState<string[]>([]);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={t('createIncident')}
      submitLabel={t('create')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setPending(true);
        setError(null);
        try {
          const res = await createOpsIncident(ctx.workspaceId, {
            title: String(f.get('title') ?? ''),
            description: String(f.get('description') ?? '') || undefined,
            priority: priority ?? 'P2',
            commander_id: commander[0],
            stakeholder_ids: stakeholders,
          });
          await invalidateOps(qc);
          onClose();
          const created = body(res);
          if (created)
            router.push(
              routes.opsIncident(
                ctx.workspace?.key_prefix ?? '',
                created.number,
              ),
            );
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput
        label={t('incidentTitle')}
        name="title"
        required
        maxLength={255}
      />
      <TextAreaInput
        label={t('description')}
        name="description"
        maxLength={20000}
      />
      <SimpleSelect
        label={t('priority')}
        value={priority}
        onChange={setPriority}
        options={PRIORITIES.map((p) => ({
          value: p,
          label: t(`priorityName.${p}`),
        }))}
      />
      <div className="flex flex-col gap-1">
        <span className="text-sm font-medium">{t('commander')}</span>
        <InlinePicker
          label={t('commander')}
          value={commander}
          onChange={(v) => setCommander(v.slice(-1))}
          options={people.options}
        />
      </div>
      <div className="flex flex-col gap-1">
        <span className="text-sm font-medium">{t('stakeholders')}</span>
        <InlinePicker
          label={t('stakeholders')}
          value={stakeholders}
          onChange={setStakeholders}
          options={people.options}
          multiple
        />
      </div>
    </FormDialog>
  );
}
