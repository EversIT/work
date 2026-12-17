'use client';

import { Button, Tabs, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Check, Clock, Plus, X } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useState } from 'react';
import {
  acknowledgeOpsAlert,
  closeOpsAlert,
  createOpsAlert,
  useListOpsAlerts,
  useListOpsTeams,
} from '../../api/generated/operations/operations';
import type { AlertOut } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { relativeTime } from '../../lib/format';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { FormDialog } from '../ui/form-dialog';
import {
  SearchBox,
  SimpleSelect,
  TextAreaInput,
  TextInput,
} from '../ui/inputs';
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

const TABS = ['open', 'unacknowledged', 'closed', 'all'] as const;
type Tab = (typeof TABS)[number];
const PAGE = 50;

/** The alert list: what is open first, the most urgent on top. */
export function AlertsPage() {
  const t = useTranslations('ops');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const role = useOpsRole();
  const people = usePeopleNames();
  const key = ctx.workspace?.key_prefix ?? '';
  const [tab, setTab] = useState<Tab>('open');
  const [priorities, setPriorities] = useState<string[]>([]);
  const [q, setQ] = useState('');
  const [team, setTeam] = useState<string | null>(null);
  const [page, setPage] = useState(1);
  const [creating, setCreating] = useState(false);
  useOpsStream(ctx.workspaceId);

  const teams = body(useListOpsTeams(ctx.workspaceId).data) ?? [];
  const res = useListOpsAlerts(ctx.workspaceId, {
    status: tab,
    priority: priorities.length ? priorities.join(',') : undefined,
    q: q.trim() || undefined,
    team: team ?? undefined,
    page,
    limit: PAGE,
  });
  const data = body(res.data);
  const alerts = data?.alerts ?? [];
  const total = data?.total ?? 0;
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));

  const act = async (fn: () => Promise<unknown>, done: string) => {
    try {
      await fn();
      await invalidateOps(qc);
      toast.success(done);
    } catch (e) {
      fail(e);
    }
  };

  const togglePriority = (p: string) => {
    setPage(1);
    setPriorities((ps) =>
      ps.includes(p) ? ps.filter((x) => x !== p) : [...ps, p],
    );
  };

  return (
    <OpsPage
      title={t('alerts')}
      testId="ops-alerts"
      action={
        role.canAct && (
          <Button onPress={() => setCreating(true)} data-testid="create-alert">
            <Plus size={14} />
            {t('createAlert')}
          </Button>
        )
      }
    >
      <Tabs
        selectedKey={tab}
        onSelectionChange={(k) => {
          setTab(String(k) as Tab);
          setPage(1);
        }}
      >
        <Tabs.ListContainer>
          <Tabs.List aria-label={t('alerts')}>
            {TABS.map((k) => (
              <Tabs.Tab key={k} id={k} data-testid={`alerts-tab-${k}`}>
                {t(`alertTab.${k}`)}
                <Tabs.Indicator />
              </Tabs.Tab>
            ))}
          </Tabs.List>
        </Tabs.ListContainer>
      </Tabs>

      <div className="flex flex-wrap items-end gap-3">
        <div className="w-full max-w-xs">
          <SearchBox
            label={t('search')}
            value={q}
            onChange={(v) => {
              setQ(v);
              setPage(1);
            }}
          />
        </div>
        <fieldset
          className="flex items-center gap-1"
          aria-label={t('priority')}
        >
          {PRIORITIES.map((p) => (
            <button
              key={p}
              type="button"
              aria-pressed={priorities.includes(p)}
              onClick={() => togglePriority(p)}
              data-testid={`priority-filter-${p}`}
              className={`rounded-md p-0.5 transition ${priorities.includes(p) ? 'ring-2 ring-accent' : 'opacity-70 hover:opacity-100'}`}
            >
              <PriorityBadge priority={p} />
            </button>
          ))}
        </fieldset>
        {teams.length > 0 && (
          <div className="w-48">
            <SimpleSelect
              label={t('team')}
              hideLabel
              placeholder={t('allTeams')}
              value={team}
              allowEmpty
              onChange={(v) => {
                setTeam(v === '__none' ? null : v);
                setPage(1);
              }}
              options={teams.map((x) => ({ value: x.id, label: x.name }))}
            />
          </div>
        )}
      </div>

      {res.isError ? (
        <LoadError error={res.error} onRetry={() => void res.refetch()} />
      ) : res.isSuccess && alerts.length === 0 ? (
        <EmptyState testId="alerts-empty">
          {tab === 'closed' ? t('noClosedAlerts') : t('noAlerts')}
        </EmptyState>
      ) : (
        <ListCard testId="alert-list">
          {alerts.map((a) => (
            <AlertRow
              key={a.id}
              a={a}
              href={routes.opsAlert(key, a.number)}
              locale={locale}
              who={people.name}
              canAct={role.canAct}
              onAck={() =>
                act(() => acknowledgeOpsAlert(a.id, {}), t('acknowledged'))
              }
              onClose={() => act(() => closeOpsAlert(a.id, {}), t('closed'))}
            />
          ))}
        </ListCard>
      )}

      {total > PAGE && (
        <div className="flex items-center justify-end gap-2 text-sm text-muted">
          <span>{t('pageOf', { page, pages: Math.ceil(total / PAGE) })}</span>
          <Button
            size="sm"
            variant="tertiary"
            isDisabled={page <= 1}
            onPress={() => setPage((p) => p - 1)}
          >
            {t('previous')}
          </Button>
          <Button
            size="sm"
            variant="tertiary"
            isDisabled={page * PAGE >= total}
            onPress={() => setPage((p) => p + 1)}
          >
            {t('next')}
          </Button>
        </div>
      )}
      <p className="sr-only" aria-live="polite">
        {t('alertCount', { count: total })}
      </p>
      {creating && (
        <CreateAlertDialog
          onClose={() => setCreating(false)}
          teams={teams.map((x) => ({ value: x.id, label: x.name }))}
        />
      )}
    </OpsPage>
  );
}

function AlertRow({
  a,
  href,
  locale,
  who,
  canAct,
  onAck,
  onClose,
}: {
  a: AlertOut;
  href: string;
  locale: string;
  who: (id?: string | null) => string;
  canAct: boolean;
  onAck: () => void;
  onClose: () => void;
}) {
  const t = useTranslations('ops');
  const open = a.status === 'open';
  // The server clears the snooze once it is over (within half a minute).
  const snoozed = !!a.snoozed_until;
  return (
    <li
      className={`flex items-center gap-3 px-4 py-3 text-sm ${open ? '' : 'opacity-70'}`}
      data-testid={`alert-${a.number}`}
    >
      <PriorityBadge priority={a.priority} />
      <span className="w-12 shrink-0 text-xs text-muted">#{a.number}</span>
      <div className="min-w-0 flex-1">
        <Link
          href={href}
          className="block truncate font-medium text-foreground hover:underline"
        >
          {a.message}
        </Link>
        <p className="truncate text-xs text-muted">
          {[
            a.source,
            a.entity,
            relativeTime(a.created_at, locale),
            !open
              ? t('closedBy', { name: who(a.closed_by) })
              : a.acknowledged_at
                ? t('ackedBy', { name: who(a.acknowledged_by) })
                : null,
          ]
            .filter(Boolean)
            .join(' · ')}
        </p>
      </div>
      {a.occurrences > 1 && (
        <span
          className="shrink-0 rounded-full bg-default px-2 py-0.5 text-xs font-medium"
          title={t('occurrences', { count: a.occurrences })}
        >
          ×{a.occurrences}
        </span>
      )}
      {snoozed && (
        <span className="flex shrink-0 items-center gap-1 text-xs text-muted">
          <Clock size={12} />
          {t('snoozedUntil', { time: relativeTime(a.snoozed_until!, locale) })}
        </span>
      )}
      {open && !a.acknowledged_at && !snoozed && (
        <span className="shrink-0 rounded-full bg-danger/15 px-2 py-0.5 text-xs font-medium text-danger">
          {t('state.waiting')}
        </span>
      )}
      {canAct && open && (
        <div className="flex shrink-0 gap-1">
          {!a.acknowledged_at && (
            <Button
              size="sm"
              variant="secondary"
              onPress={onAck}
              data-testid={`ack-${a.number}`}
            >
              <Check size={12} />
              {t('acknowledge')}
            </Button>
          )}
          <Button
            size="sm"
            variant="tertiary"
            onPress={onClose}
            data-testid={`close-${a.number}`}
          >
            <X size={12} />
            {t('close')}
          </Button>
        </div>
      )}
    </li>
  );
}

function CreateAlertDialog({
  onClose,
  teams,
}: {
  onClose: () => void;
  teams: { value: string; label: string }[];
}) {
  const t = useTranslations('ops');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const router = useRouter();
  const [priority, setPriority] = useState<string | null>('P3');
  const [team, setTeam] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={t('createAlert')}
      submitLabel={t('create')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setPending(true);
        setError(null);
        try {
          const res = await createOpsAlert(ctx.workspaceId, {
            message: String(f.get('message') ?? ''),
            description: String(f.get('description') ?? '') || undefined,
            priority: priority ?? 'P3',
            team_id: team && team !== '__none' ? team : undefined,
          });
          await invalidateOps(qc);
          onClose();
          const created = body(res);
          if (created)
            router.push(
              routes.opsAlert(ctx.workspace?.key_prefix ?? '', created.number),
            );
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput label={t('message')} name="message" required maxLength={255} />
      <TextAreaInput
        label={t('description')}
        name="description"
        maxLength={15000}
      />
      <SimpleSelect
        label={t('priority')}
        value={priority}
        onChange={setPriority}
        options={PRIORITIES.map((p) => ({
          value: p,
          label: t(`priorityName.${p}`),
        }))}
        testId="alert-priority"
      />
      {teams.length > 0 && (
        <SimpleSelect
          label={t('team')}
          value={team}
          allowEmpty
          onChange={setTeam}
          options={teams}
        />
      )}
    </FormDialog>
  );
}
