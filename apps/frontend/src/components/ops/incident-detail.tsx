'use client';

import { Button, Spinner, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { BookOpen, Link2, Unlink } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useEffect, useState } from 'react';
import { searchWorkspaceCards } from '../../api/generated/cards/cards';
import type { CardOut, IncidentDetail } from '../../api/generated/model';
import {
  createOpsPostmortem,
  linkOpsIncidentAlert,
  postOpsIncidentUpdate,
  putOpsIncidentStakeholders,
  updateOpsIncident,
  useGetOpsIncidentByNumber,
  useListOpsAlerts,
} from '../../api/generated/operations/operations';
import { useListWikiSpaces } from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate, relativeTime } from '../../lib/format';
import { issueTitle } from '../../lib/issue';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { InlinePicker } from '../ui/inline-picker';
import { SimpleSelect, TextAreaInput, TextInput } from '../ui/inputs';
import { EmptyState, ListCard } from '../ui/page';
import { Panel } from '../ui/settings';
import { INCIDENT_STATUS_STYLE } from './incidents-page';
import {
  invalidateOps,
  OpsPage,
  PRIORITIES,
  PriorityBadge,
  useOpsRole,
  useOpsStream,
  usePeopleNames,
} from './ops-ui';

/** Where an incident can go from here: resolve it, close it, or open it again. */
const NEXT: Record<string, string[]> = {
  open: ['resolved', 'closed'],
  resolved: ['closed', 'open'],
  closed: ['open'],
};

export function IncidentDetailPage({ number }: { number: number }) {
  const t = useTranslations('ops');
  const ctx = useWorkspaceCtx();
  useOpsStream(ctx.workspaceId);
  const res = useGetOpsIncidentByNumber(ctx.workspaceId, number, {
    query: { enabled: Number.isFinite(number) },
  });
  const i = body(res.data);
  if (res.isError || (!res.isLoading && !i))
    return (
      <OpsPage title={t('incident')}>
        <EmptyState testId="incident-not-found">
          {t('incidentNotFound')}
        </EmptyState>
      </OpsPage>
    );
  if (!i)
    return (
      <div className="flex justify-center p-12">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  // Fresh editing state for another incident.
  return <IncidentView key={i.id} i={i} />;
}

function IncidentView({ i }: { i: IncidentDetail }) {
  const t = useTranslations('ops');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const people = usePeopleNames();
  const role = useOpsRole();
  const key = ctx.workspace?.key_prefix ?? '';
  const [update, setUpdate] = useState('');
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState(false);
  const [title, setTitle] = useState(i.title);
  const [description, setDescription] = useState(i.description);
  const edit = role.canAct;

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

  return (
    <OpsPage
      testId="incident-detail"
      title={
        <span className="flex items-center gap-3">
          <PriorityBadge priority={i.priority} className="h-6 text-xs" />
          <span className="text-muted">#{i.number}</span>
          <span data-testid="incident-title">{i.title}</span>
        </span>
      }
    >
      <div className="flex flex-wrap items-center gap-2">
        <span
          className={`rounded-full px-2.5 py-0.5 text-xs font-semibold ${INCIDENT_STATUS_STYLE[i.status] ?? ''}`}
          data-testid="incident-status"
        >
          {t(`incidentStatus.${i.status}`)}
        </span>
        <span className="text-xs text-muted">
          {t('openedAt', { time: formatDate(i.created_at, locale, true) })}
          {i.resolved_at &&
            ` · ${t('resolvedAt', { time: formatDate(i.resolved_at, locale, true) })}`}
        </span>
        {edit && (
          <div className="ml-auto flex gap-2">
            {(NEXT[i.status] ?? []).map((st) => (
              <Button
                key={st}
                size="sm"
                variant={st === 'resolved' ? 'primary' : 'secondary'}
                isDisabled={busy}
                data-testid={`incident-to-${st}`}
                onPress={() =>
                  act(() => updateOpsIncident(i.id, { status: st }))
                }
              >
                {t(`incidentAction.${st}`)}
              </Button>
            ))}
          </div>
        )}
      </div>

      <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_20rem]">
        <div className="flex flex-col gap-6">
          <Panel>
            <Panel.Header className="py-3">
              <Panel.Title>{t('description')}</Panel.Title>
              {edit && !editing && (
                <Button
                  size="sm"
                  variant="tertiary"
                  onPress={() => setEditing(true)}
                >
                  {t('edit')}
                </Button>
              )}
            </Panel.Header>
            <div className="px-5 py-4">
              {editing ? (
                <div className="flex flex-col gap-3">
                  <TextInput
                    label={t('incidentTitle')}
                    value={title}
                    onChange={setTitle}
                    maxLength={255}
                  />
                  <TextAreaInput
                    label={t('description')}
                    value={description}
                    onChange={setDescription}
                    rows={6}
                    maxLength={20000}
                  />
                  <div className="flex gap-2">
                    <Button
                      size="sm"
                      isDisabled={!title.trim() || busy}
                      onPress={() =>
                        act(() =>
                          updateOpsIncident(i.id, {
                            title: title.trim(),
                            description,
                          }),
                        ).then((ok) => ok && setEditing(false))
                      }
                    >
                      {t('save')}
                    </Button>
                    <Button
                      size="sm"
                      variant="tertiary"
                      onPress={() => {
                        setTitle(i.title);
                        setDescription(i.description);
                        setEditing(false);
                      }}
                    >
                      {t('cancel')}
                    </Button>
                  </div>
                </div>
              ) : (
                <p className="whitespace-pre-wrap break-words text-sm">
                  {i.description || (
                    <span className="text-muted">{t('noDescription')}</span>
                  )}
                </p>
              )}
            </div>
          </Panel>

          <section aria-label={t('timeline')} className="flex flex-col gap-3">
            <h2 className="text-base font-semibold">{t('timeline')}</h2>
            {edit && (
              <div className="flex flex-col gap-2">
                <TextAreaInput
                  label={t('postUpdate')}
                  hideLabel
                  placeholder={t('updatePlaceholder')}
                  value={update}
                  onChange={setUpdate}
                  rows={3}
                  maxLength={5000}
                />
                <Button
                  size="sm"
                  className="self-start"
                  isDisabled={!update.trim() || busy}
                  data-testid="incident-post-update"
                  onPress={() =>
                    act(
                      () =>
                        postOpsIncidentUpdate(i.id, { text: update.trim() }),
                      t('updateSent'),
                    ).then((ok) => ok && setUpdate(''))
                  }
                >
                  {t('postUpdate')}
                </Button>
              </div>
            )}
            <ol
              className="flex flex-col gap-3 border-l border-separator pl-4"
              data-testid="incident-timeline"
            >
              {[...i.updates].reverse().map((u) => (
                <li key={u.id} className="relative text-sm" data-kind={u.kind}>
                  <span
                    aria-hidden
                    className={`absolute -left-[21px] top-1.5 size-2.5 rounded-full ${
                      u.kind === 'update'
                        ? 'bg-accent'
                        : u.kind === 'status'
                          ? 'bg-success'
                          : 'bg-default-foreground/30'
                    }`}
                  />
                  <p className="text-xs text-muted">
                    <span className="font-semibold text-foreground">
                      {people.name(u.author_id)}
                    </span>{' '}
                    · {t(`updateKind.${u.kind}`)} ·{' '}
                    {relativeTime(u.created_at, locale)}
                  </p>
                  <p className="whitespace-pre-wrap break-words">
                    {u.kind === 'status'
                      ? t(`incidentStatus.${u.message}`)
                      : u.message}
                  </p>
                </li>
              ))}
            </ol>
          </section>
        </div>

        <aside className="flex flex-col gap-4">
          <Panel>
            <div className="flex flex-col gap-3 px-5 py-4 text-sm">
              <Fact label={t('priority')}>
                {edit ? (
                  <SimpleSelect
                    label={t('priority')}
                    hideLabel
                    value={i.priority}
                    onChange={(p) =>
                      p &&
                      p !== i.priority &&
                      act(() => updateOpsIncident(i.id, { priority: p }))
                    }
                    options={PRIORITIES.map((p) => ({
                      value: p,
                      label: t(`priorityName.${p}`),
                    }))}
                  />
                ) : (
                  <PriorityBadge priority={i.priority} />
                )}
              </Fact>
              <Fact label={t('commander')}>
                {edit ? (
                  <InlinePicker
                    label={t('commander')}
                    value={i.commander_id ? [i.commander_id] : []}
                    onChange={(v) =>
                      v[0] &&
                      act(() => updateOpsIncident(i.id, { commander_id: v[0] }))
                    }
                    options={people.options}
                    testId="incident-commander"
                  />
                ) : (
                  people.name(i.commander_id)
                )}
              </Fact>
              <Fact label={t('stakeholders')}>
                {edit ? (
                  <InlinePicker
                    label={t('stakeholders')}
                    value={i.stakeholder_ids}
                    multiple
                    onChange={(v) =>
                      act(() =>
                        putOpsIncidentStakeholders(i.id, { user_ids: v }),
                      )
                    }
                    options={people.options}
                    testId="incident-stakeholders"
                  />
                ) : i.stakeholder_ids.length ? (
                  i.stakeholder_ids.map((s) => people.name(s)).join(', ')
                ) : (
                  '—'
                )}
                <p className="mt-1 text-xs text-muted">
                  {t('stakeholdersHelp')}
                </p>
              </Fact>
              <Fact label={t('issue')}>
                {i.card_key ? (
                  <span className="flex items-center gap-2">
                    <Link
                      href={routes.browse(i.card_key)}
                      className="text-accent hover:underline"
                      data-testid="incident-issue"
                    >
                      {i.card_key}
                    </Link>
                    {edit && (
                      <Button
                        isIconOnly
                        size="sm"
                        variant="ghost"
                        aria-label={t('unlinkIssue')}
                        onPress={() =>
                          act(() =>
                            updateOpsIncident(i.id, { unlink_card: true }),
                          )
                        }
                      >
                        <Unlink size={12} />
                      </Button>
                    )}
                  </span>
                ) : edit ? (
                  <IssueLinker
                    onPick={(card) =>
                      act(() => updateOpsIncident(i.id, { card_id: card.id }))
                    }
                  />
                ) : (
                  '—'
                )}
              </Fact>
              <Fact label={t('postmortem')}>
                {i.postmortem_space_key && i.postmortem_page_number ? (
                  <Link
                    href={routes.wikiPage(
                      i.postmortem_space_key,
                      i.postmortem_page_number,
                    )}
                    className="inline-flex items-center gap-1 text-accent hover:underline"
                    data-testid="incident-postmortem"
                  >
                    <BookOpen size={12} />
                    {t('openPostmortem')}
                  </Link>
                ) : edit ? (
                  <PostmortemWriter
                    onWrite={(space) =>
                      act(
                        () => createOpsPostmortem(i.id, { space_id: space }),
                        t('postmortemWritten'),
                      )
                    }
                    busy={busy}
                  />
                ) : (
                  '—'
                )}
              </Fact>
            </div>
          </Panel>

          <Panel testId="incident-alerts">
            <Panel.Header className="py-3">
              <Panel.Title>{t('linkedAlerts')}</Panel.Title>
            </Panel.Header>
            <div className="flex flex-col gap-2 px-3 py-3">
              {i.alerts.length === 0 && (
                <p className="px-2 text-xs text-muted">{t('noLinkedAlerts')}</p>
              )}
              {i.alerts.length > 0 && (
                <ListCard>
                  {i.alerts.map((a) => (
                    <li
                      key={a.id}
                      className="flex items-center gap-2 px-3 py-2 text-sm"
                    >
                      <PriorityBadge priority={a.priority} />
                      <Link
                        href={routes.opsAlert(key, a.number)}
                        className="min-w-0 flex-1 truncate hover:underline"
                      >
                        #{a.number} {a.message}
                      </Link>
                      <span className="text-xs text-muted">
                        {t(
                          `state.${a.status === 'open' ? (a.acknowledged_at ? 'acknowledged' : 'waiting') : 'closed'}`,
                        )}
                      </span>
                    </li>
                  ))}
                </ListCard>
              )}
              {edit && (
                <AlertLinker
                  exclude={i.alerts.map((a) => a.id)}
                  onPick={(id) =>
                    act(() => linkOpsIncidentAlert(i.id, { alert_id: id }))
                  }
                />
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

/** Links one of the open alerts (by number or message). */
function AlertLinker({
  exclude,
  onPick,
}: {
  exclude: string[];
  onPick: (alertId: string) => void;
}) {
  const t = useTranslations('ops');
  const ctx = useWorkspaceCtx();
  const open =
    body(useListOpsAlerts(ctx.workspaceId, { status: 'open', limit: 100 }).data)
      ?.alerts ?? [];
  const options = open
    .filter((a) => !exclude.includes(a.id))
    .map((a) => ({ value: a.id, label: `#${a.number} ${a.message}` }));
  if (options.length === 0) return null;
  return (
    <InlinePicker
      label={t('linkAlert')}
      value={[]}
      onChange={(v) => v[0] && onPick(v[0])}
      options={options}
      empty={t('linkAlert')}
      testId="incident-link-alert"
    />
  );
}

/** Finds an issue of the workspace by key or title and links it. */
function IssueLinker({ onPick }: { onPick: (card: CardOut) => void }) {
  const t = useTranslations('ops');
  const ctx = useWorkspaceCtx();
  const [q, setQ] = useState('');
  const [results, setResults] = useState<CardOut[]>([]);
  useEffect(() => {
    if (q.trim().length < 2) return;
    const handle = setTimeout(async () => {
      try {
        setResults(
          (
            body(
              await searchWorkspaceCards(ctx.workspaceId, {
                keyword: q.trim(),
              }),
            ) ?? []
          ).slice(0, 8),
        );
      } catch {
        setResults([]);
      }
    }, 200);
    return () => clearTimeout(handle);
  }, [q, ctx.workspaceId]);
  const shown = q.trim().length < 2 ? [] : results;
  return (
    <div className="flex flex-col gap-1" data-testid="incident-link-issue">
      <TextInput
        label={t('linkIssue')}
        hideLabel
        value={q}
        onChange={setQ}
        placeholder={t('searchIssue')}
      />
      {shown.length > 0 && (
        <ul className="flex flex-col rounded-lg border border-separator">
          {shown.map((c) => (
            <li key={c.id}>
              <button
                type="button"
                className="flex w-full items-center gap-2 px-2 py-1.5 text-left text-sm hover:bg-default"
                onClick={() => {
                  onPick(c);
                  setQ('');
                }}
              >
                <Link2 size={12} className="text-muted" />
                <span className="text-xs text-muted">{c.key}</span>
                <span className="truncate">{issueTitle(c, ctx.cardTypes)}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** Writes the post-incident review into a wiki space of the workspace. */
function PostmortemWriter({
  onWrite,
  busy,
}: {
  onWrite: (spaceId: string) => void;
  busy: boolean;
}) {
  const t = useTranslations('ops');
  const ctx = useWorkspaceCtx();
  const spaces = body(useListWikiSpaces(ctx.workspaceId).data) ?? [];
  const [space, setSpace] = useState<string | null>(null);
  const chosen = space ?? spaces[0]?.id ?? null;
  if (spaces.length === 0)
    return <span className="text-xs text-muted">{t('noWikiSpace')}</span>;
  return (
    <div className="flex flex-col gap-2">
      <SimpleSelect
        label={t('wikiSpace')}
        hideLabel
        value={chosen}
        onChange={setSpace}
        options={spaces.map((s) => ({
          value: s.id,
          label: `${s.name} (${s.key})`,
        }))}
      />
      <Button
        size="sm"
        variant="secondary"
        isDisabled={!chosen || busy}
        data-testid="write-postmortem"
        onPress={() => chosen && onWrite(chosen)}
      >
        <BookOpen size={14} />
        {t('writePostmortem')}
      </Button>
    </div>
  );
}
