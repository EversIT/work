'use client';

import {
  Button,
  Dropdown,
  Spinner,
  buttonVariants,
  toast,
} from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Check, Clock, Flame, RotateCcw, X } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useState } from 'react';
import {
  acknowledgeOpsAlert,
  closeOpsAlert,
  createIncidentFromAlert,
  noteOpsAlert,
  snoozeOpsAlert,
  unacknowledgeOpsAlert,
  updateOpsAlert,
  useGetOpsAlertByNumber,
} from '../../api/generated/operations/operations';
import type { AlertDetail } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate, relativeTime } from '../../lib/format';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { InlinePicker } from '../ui/inline-picker';
import { SimpleSelect, TextAreaInput } from '../ui/inputs';
import { EmptyState } from '../ui/page';
import { Panel } from '../ui/settings';
import {
  invalidateOps,
  OpsPage,
  PRIORITIES,
  PriorityBadge,
  useOpsRole,
  useOpsStream,
  usePeopleNames,
} from './ops-ui';

const SNOOZE = [15, 60, 240, 1440] as const;

/** One alert: what it says, what was done about it, and the actions on it. */
export function AlertDetailPage({ number }: { number: number }) {
  const t = useTranslations('ops');
  const ctx = useWorkspaceCtx();
  useOpsStream(ctx.workspaceId);
  const res = useGetOpsAlertByNumber(ctx.workspaceId, number, {
    query: { enabled: Number.isFinite(number) },
  });
  const a = body(res.data);
  if (res.isError || (!res.isLoading && !a))
    return (
      <OpsPage title={t('alert', { number })}>
        <EmptyState testId="alert-not-found">{t('alertNotFound')}</EmptyState>
      </OpsPage>
    );
  if (!a)
    return (
      <div className="flex justify-center p-12">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  return <AlertView a={a} />;
}

function AlertView({ a }: { a: AlertDetail }) {
  const t = useTranslations('ops');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const router = useRouter();
  const ctx = useWorkspaceCtx();
  const people = usePeopleNames();
  const role = useOpsRole();
  const key = ctx.workspace?.key_prefix ?? '';
  const [note, setNote] = useState('');
  const [busy, setBusy] = useState(false);
  const open = a.status === 'open';
  // The server clears the snooze once it is over (within half a minute).
  const snoozed = !!a.snoozed_until;

  const act = async (fn: () => Promise<unknown>, done?: string) => {
    setBusy(true);
    try {
      await fn();
      await invalidateOps(qc);
      if (done) toast.success(done);
      return true;
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
      return false;
    } finally {
      setBusy(false);
    }
  };

  const details = Object.entries(a.details ?? {});

  return (
    <OpsPage
      testId="alert-detail"
      title={
        <span className="flex items-center gap-3">
          <PriorityBadge priority={a.priority} className="h-6 text-xs" />
          <span className="text-muted">#{a.number}</span>
          <span data-testid="alert-message">{a.message}</span>
        </span>
      }
    >
      <div className="flex flex-wrap items-center gap-2">
        <span
          className={`rounded-full px-2.5 py-0.5 text-xs font-semibold ${
            !open
              ? 'bg-default text-muted'
              : a.acknowledged_at
                ? 'bg-accent-soft text-accent'
                : 'bg-danger/15 text-danger'
          }`}
          data-testid="alert-state"
        >
          {!open
            ? t('state.closed')
            : a.acknowledged_at
              ? t('state.acknowledged')
              : t('state.waiting')}
        </span>
        {snoozed && (
          <span className="flex items-center gap-1 text-xs text-muted">
            <Clock size={12} />
            {t('snoozedUntil', {
              time: formatDate(a.snoozed_until, locale, true),
            })}
          </span>
        )}
        {a.next_escalation_at && open && !a.acknowledged_at && (
          <span className="text-xs text-muted" data-testid="next-escalation">
            {t('nextEscalation', {
              time: relativeTime(a.next_escalation_at, locale),
            })}
          </span>
        )}
        {role.canAct && open && (
          <div className="ml-auto flex flex-wrap gap-2">
            {a.acknowledged_at ? (
              <Button
                size="sm"
                variant="tertiary"
                isDisabled={busy}
                onPress={() => act(() => unacknowledgeOpsAlert(a.id))}
                data-testid="alert-unack"
              >
                <RotateCcw size={14} />
                {t('unacknowledge')}
              </Button>
            ) : (
              <Button
                size="sm"
                isDisabled={busy}
                onPress={() =>
                  act(() => acknowledgeOpsAlert(a.id, {}), t('acknowledged'))
                }
                data-testid="alert-ack"
              >
                <Check size={14} />
                {t('acknowledge')}
              </Button>
            )}
            <Dropdown>
              <Dropdown.Trigger
                // The trigger lays its children out as a column; a button keeps icon and text in a row.
                className={buttonVariants({
                  size: 'sm',
                  variant: 'secondary',
                  className: '!flex !flex-row !items-center gap-1',
                })}
                aria-label={t('snooze')}
                data-testid="alert-snooze"
              >
                <Clock size={14} />
                {t('snooze')}
              </Dropdown.Trigger>
              <Dropdown.Popover>
                <Dropdown.Menu
                  aria-label={t('snooze')}
                  onAction={(k) =>
                    act(
                      () => snoozeOpsAlert(a.id, { minutes: Number(k) }),
                      t('snoozed'),
                    )
                  }
                >
                  {SNOOZE.map((m) => (
                    <Dropdown.Item
                      key={m}
                      id={String(m)}
                      textValue={t(`snoozeFor.${m}`)}
                    >
                      {t(`snoozeFor.${m}`)}
                    </Dropdown.Item>
                  ))}
                </Dropdown.Menu>
              </Dropdown.Popover>
            </Dropdown>
            <Button
              size="sm"
              variant="secondary"
              isDisabled={busy}
              onPress={() =>
                act(
                  () => closeOpsAlert(a.id, { note: note.trim() || undefined }),
                  t('closed'),
                ).then((ok) => ok && setNote(''))
              }
              data-testid="alert-close"
            >
              <X size={14} />
              {t('close')}
            </Button>
          </div>
        )}
      </div>

      <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_18rem]">
        <div className="flex flex-col gap-6">
          {a.description && (
            <Panel>
              <Panel.Header className="py-3">
                <Panel.Title>{t('description')}</Panel.Title>
              </Panel.Header>
              <p className="whitespace-pre-wrap break-words px-5 py-4 text-sm">
                {a.description}
              </p>
            </Panel>
          )}
          {details.length > 0 && (
            <Panel testId="alert-details">
              <Panel.Header className="py-3">
                <Panel.Title>{t('details')}</Panel.Title>
              </Panel.Header>
              <dl className="grid grid-cols-[minmax(8rem,auto)_1fr] gap-x-4 gap-y-1.5 px-5 py-4 text-sm">
                {details.map(([k, v]) => (
                  <div key={k} className="contents">
                    <dt className="font-medium text-muted">{k}</dt>
                    <dd className="break-all">
                      {typeof v === 'string' ? v : JSON.stringify(v)}
                    </dd>
                  </div>
                ))}
              </dl>
            </Panel>
          )}

          <section aria-label={t('activity')} className="flex flex-col gap-3">
            <h2 className="text-base font-semibold">{t('activity')}</h2>
            {role.canAct && (
              <div className="flex flex-col gap-2">
                <TextAreaInput
                  label={t('addNote')}
                  hideLabel
                  value={note}
                  onChange={setNote}
                  rows={2}
                  maxLength={5000}
                />
                <Button
                  size="sm"
                  className="self-start"
                  isDisabled={!note.trim() || busy}
                  onPress={() =>
                    act(() => noteOpsAlert(a.id, { text: note.trim() })).then(
                      (ok) => ok && setNote(''),
                    )
                  }
                  data-testid="alert-add-note"
                >
                  {t('addNote')}
                </Button>
              </div>
            )}
            <ol
              className="flex flex-col gap-3 border-l border-separator pl-4"
              data-testid="alert-log"
            >
              {[...a.log].reverse().map((l) => (
                <li key={l.id} className="relative text-sm" data-kind={l.kind}>
                  <span
                    aria-hidden
                    className={`absolute -left-[21px] top-1.5 size-2.5 rounded-full ${
                      l.kind === 'escalated' || l.kind === 'notified'
                        ? 'bg-danger'
                        : l.kind === 'acknowledged' || l.kind === 'closed'
                          ? 'bg-success'
                          : 'bg-default-foreground/30'
                    }`}
                  />
                  <p className="text-xs text-muted">
                    <span className="font-semibold text-foreground">
                      {l.actor_id ? people.name(l.actor_id) : t('system')}
                    </span>{' '}
                    · {t(`log.${l.kind}`)} ·{' '}
                    {relativeTime(l.created_at, locale)}
                  </p>
                  {l.message && (
                    <p className="whitespace-pre-wrap break-words">
                      {l.message}
                    </p>
                  )}
                </li>
              ))}
            </ol>
          </section>
        </div>

        <aside className="flex flex-col gap-4">
          <Panel>
            <div className="flex flex-col gap-3 px-5 py-4 text-sm">
              <Fact label={t('priority')}>
                {role.canAct && open ? (
                  <SimpleSelect
                    label={t('priority')}
                    hideLabel
                    value={a.priority}
                    onChange={(p) =>
                      p &&
                      p !== a.priority &&
                      act(() => updateOpsAlert(a.id, { priority: p }))
                    }
                    options={PRIORITIES.map((p) => ({
                      value: p,
                      label: t(`priorityName.${p}`),
                    }))}
                    testId="alert-priority-select"
                  />
                ) : (
                  <PriorityBadge priority={a.priority} />
                )}
              </Fact>
              <Fact label={t('owner')}>
                {role.canAct ? (
                  <InlinePicker
                    label={t('owner')}
                    value={a.owner_id ? [a.owner_id] : []}
                    onChange={(v) =>
                      act(() =>
                        updateOpsAlert(
                          a.id,
                          v[0] ? { owner_id: v[0] } : { clear_owner: true },
                        ),
                      )
                    }
                    options={people.options}
                    testId="alert-owner"
                  />
                ) : (
                  people.name(a.owner_id)
                )}
              </Fact>
              <Fact label={t('incident')}>
                {a.incident_number ? (
                  <Link
                    className="text-accent hover:underline"
                    href={routes.opsIncident(key, a.incident_number)}
                    data-testid="alert-incident-link"
                  >
                    #{a.incident_number}
                  </Link>
                ) : role.canAct ? (
                  <Button
                    size="sm"
                    variant="secondary"
                    isDisabled={busy}
                    data-testid="declare-incident"
                    onPress={async () => {
                      setBusy(true);
                      try {
                        const inc = body(
                          await createIncidentFromAlert(a.id, {}),
                        );
                        await invalidateOps(qc);
                        if (inc)
                          router.push(routes.opsIncident(key, inc.number));
                      } catch (e) {
                        toast.danger(serverMessage(e) ?? te(errorKind(e)));
                      } finally {
                        setBusy(false);
                      }
                    }}
                  >
                    <Flame size={14} />
                    {t('declareIncident')}
                  </Button>
                ) : (
                  '—'
                )}
              </Fact>
              <Fact label={t('source')}>{a.source || '—'}</Fact>
              {a.entity && <Fact label={t('entity')}>{a.entity}</Fact>}
              <Fact label={t('alias')}>
                <span className="break-all font-mono text-xs">{a.alias}</span>
              </Fact>
              <Fact label={t('occurrencesLabel')}>
                {a.occurrences} ·{' '}
                {t('lastSeen', {
                  time: relativeTime(a.last_occurred_at, locale),
                })}
              </Fact>
              {a.tags.length > 0 && (
                <Fact label={t('tags')}>
                  <span className="flex flex-wrap gap-1">
                    {a.tags.map((tag) => (
                      <span
                        key={tag}
                        className="rounded-sm bg-default px-1.5 py-0.5 text-xs"
                      >
                        {tag}
                      </span>
                    ))}
                  </span>
                </Fact>
              )}
              <Fact label={t('created')}>
                {formatDate(a.created_at, locale, true)}
              </Fact>
              {a.acknowledged_at && (
                <Fact label={t('state.acknowledged')}>
                  {people.name(a.acknowledged_by)} ·{' '}
                  {formatDate(a.acknowledged_at, locale, true)}
                </Fact>
              )}
              {a.closed_at && (
                <Fact label={t('state.closed')}>
                  {people.name(a.closed_by)} ·{' '}
                  {formatDate(a.closed_at, locale, true)}
                </Fact>
              )}
            </div>
          </Panel>
        </aside>
      </div>
    </OpsPage>
  );
}

function Fact({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs font-medium text-muted">{label}</span>
      <div>{children}</div>
    </div>
  );
}
