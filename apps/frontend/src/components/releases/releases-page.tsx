'use client';

import { Button, Dropdown, Spinner, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  MoreHorizontal,
  PackageCheck,
  Pencil,
  Plus,
  Rocket,
  RotateCcw,
  Trash2,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useState, useSyncExternalStore } from 'react';
import type { ReleaseOut } from '../../api/generated/model';
import {
  createRelease,
  deleteRelease,
  getListReleasesQueryKey,
  shipRelease,
  updateRelease,
  useListReleaseIssues,
  useListReleases,
} from '../../api/generated/releases/releases';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { issueTitle, issueType } from '../../lib/issue';
import {
  dayNumber,
  releaseNotes,
  releaseProgress,
  releaseState,
  timeline,
  todayNumber,
  type ReleaseState,
} from '../../lib/releases';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { confirmAction } from '../ui/confirm-bar';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { GlowPage, SectionTitle } from '../ui/page';
import Link from 'next/link';

const noSubscription = () => () => {};

/** Today as the reader's calendar has it; nothing while the server renders. */
function useToday(): number | null {
  return useSyncExternalStore(
    noSubscription,
    () => todayNumber(),
    () => null,
  );
}

const TONE: Record<ReleaseState, string> = {
  shipped: 'bg-success-soft text-success',
  overdue: 'bg-danger-soft text-danger',
  ready: 'bg-accent-soft text-accent',
  active: 'bg-(--brand-soft) text-(--brand)',
  planned: 'bg-default text-muted',
};
const BAR: Record<ReleaseState, string> = {
  shipped: 'bg-success/70',
  overdue: 'bg-danger/70',
  ready: 'bg-accent/70',
  active: 'bg-(--brand)',
  planned: 'bg-muted/50',
};

/**
 * The releases of a project: a timeline of all of them side by side, then one card per release
 * with its progress, what is in it, and what to do next (ship it, carrying over what is not done).
 * Release notes write themselves from the finished issues.
 */
export function ReleasesPage({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('releases');
  const ctx = useWorkspaceCtx();
  const today = useToday();
  const q = useListReleases(workspaceId);
  const releases = body(q.data) ?? [];
  const [editing, setEditing] = useState<ReleaseOut | 'new' | null>(null);
  const [shipping, setShipping] = useState<ReleaseOut | null>(null);
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const canEdit = role !== 'viewer';
  const open = releases.filter((r) => !r.released_at);
  const shipped = releases.filter((r) => r.released_at);
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-5xl flex-col gap-8 px-6 py-8 md:px-10"
        data-testid="releases-page"
      >
        <header className="flex items-start gap-3">
          <div className="flex-1">
            <h1 className="text-2xl font-bold tracking-tight">{t('title')}</h1>
            <p className="mt-1 text-sm text-muted">{t('intro')}</p>
          </div>
          {canEdit && (
            <Button
              size="sm"
              onPress={() => setEditing('new')}
              data-testid="release-new"
            >
              <Plus size={14} />
              {t('new')}
            </Button>
          )}
        </header>

        {q.isPending ? (
          <Spinner aria-label={t('loading')} className="self-center" />
        ) : releases.length === 0 ? (
          <div className="flex flex-col items-center gap-3 rounded-2xl border border-dashed border-border bg-surface/60 p-12 text-center">
            <Rocket size={32} className="text-muted" />
            <p className="font-semibold">{t('empty')}</p>
            <p className="max-w-md text-sm text-muted">{t('emptyHint')}</p>
          </div>
        ) : (
          <>
            {today !== null && <Timeline releases={releases} today={today} />}
            <section aria-label={t('open')} className="flex flex-col gap-3">
              <SectionTitle count={open.length}>{t('open')}</SectionTitle>
              {open.length === 0 && (
                <p className="text-sm text-muted">{t('nothingOpen')}</p>
              )}
              {open.map((r) => (
                <ReleaseCard
                  key={r.id}
                  release={r}
                  today={today}
                  canEdit={canEdit}
                  onEdit={() => setEditing(r)}
                  onShip={() => setShipping(r)}
                />
              ))}
            </section>
            {shipped.length > 0 && (
              <section
                aria-label={t('shipped')}
                className="flex flex-col gap-3"
              >
                <SectionTitle count={shipped.length}>
                  {t('shipped')}
                </SectionTitle>
                {shipped.map((r) => (
                  <ReleaseCard
                    key={r.id}
                    release={r}
                    today={today}
                    canEdit={canEdit}
                    onEdit={() => setEditing(r)}
                    onShip={() => setShipping(r)}
                  />
                ))}
              </section>
            )}
          </>
        )}
      </div>
      {editing && (
        <ReleaseDialog
          workspaceId={workspaceId}
          release={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
        />
      )}
      {shipping && (
        <ShipDialog
          workspaceId={workspaceId}
          release={shipping}
          others={open.filter((r) => r.id !== shipping.id)}
          onClose={() => setShipping(null)}
        />
      )}
    </GlowPage>
  );
}

/** All releases with dates on one time axis, today marked, progress filled in. */
function Timeline({
  releases,
  today,
}: {
  releases: ReleaseOut[];
  today: number;
}) {
  const t = useTranslations('releases');
  const locale = useLocale();
  const tl = timeline(releases, today);
  if (!tl) return null;
  const byId = new Map(releases.map((r) => [r.id, r]));
  // A tick at the start of each month inside the axis.
  const ticks: { at: number; label: string }[] = [];
  const first = new Date(tl.from * 86_400_000);
  for (
    let d = new Date(
      Date.UTC(first.getUTCFullYear(), first.getUTCMonth() + 1, 1),
    );
    d.getTime() / 86_400_000 < tl.to;
    d = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 1))
  ) {
    ticks.push({
      at: ((d.getTime() / 86_400_000 - tl.from) / (tl.to - tl.from)) * 100,
      label: d.toLocaleDateString(locale, {
        month: 'short',
        year: '2-digit',
        timeZone: 'UTC',
      }),
    });
  }
  return (
    <section
      aria-label={t('timeline')}
      className="rounded-2xl border border-separator bg-surface p-4"
      data-testid="release-timeline"
    >
      <div className="grid grid-cols-[8rem_1fr] gap-x-3 gap-y-1.5">
        <span />
        <div className="relative h-5 text-[11px] text-muted">
          {ticks.map((k) => (
            <span
              key={k.at}
              className="absolute -translate-x-1/2"
              style={{ left: `${k.at}%` }}
            >
              {k.label}
            </span>
          ))}
        </div>
        {tl.bars.map((b) => {
          const r = byId.get(b.id)!;
          const state = releaseState(r, today);
          return (
            <div key={b.id} className="contents">
              <span className="truncate self-center text-sm font-medium">
                {r.name}
              </span>
              <div className="relative h-7 rounded-md bg-default/60">
                {ticks.map((k) => (
                  <span
                    key={k.at}
                    aria-hidden
                    className="absolute inset-y-0 w-px bg-separator"
                    style={{ left: `${k.at}%` }}
                  />
                ))}
                <div
                  className={`absolute inset-y-1 overflow-hidden rounded ${BAR[state]} opacity-40`}
                  style={{ left: `${b.left}%`, width: `${b.width}%` }}
                />
                <div
                  className={`absolute inset-y-1 rounded ${BAR[state]}`}
                  style={{
                    left: `${b.left}%`,
                    width: `${(b.width * releaseProgress(r)) / 100}%`,
                  }}
                  title={`${r.name}: ${releaseProgress(r)} %`}
                />
                <span
                  aria-hidden
                  className="absolute inset-y-0 w-0.5 bg-danger"
                  style={{ left: `${tl.today}%` }}
                />
              </div>
            </div>
          );
        })}
      </div>
      <p className="mt-2 flex items-center gap-1.5 text-[11px] text-muted">
        <span aria-hidden className="inline-block h-3 w-0.5 bg-danger" />
        {t('today')}
      </p>
    </section>
  );
}

function ReleaseCard({
  release: r,
  today,
  canEdit,
  onEdit,
  onShip,
}: {
  release: ReleaseOut;
  today: number | null;
  canEdit: boolean;
  onEdit: () => void;
  onShip: () => void;
}) {
  const t = useTranslations('releases');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const [open, setOpen] = useState(false);
  const state = today === null ? 'planned' : releaseState(r, today);
  const progress = releaseProgress(r);
  const refresh = () =>
    qc.invalidateQueries({
      queryKey: getListReleasesQueryKey(r.workspace_id),
    });
  const run = async (fn: () => Promise<unknown>) => {
    try {
      await fn();
      await refresh();
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    }
  };
  return (
    <article
      className="rounded-2xl border border-separator bg-surface"
      data-testid={`release-${r.name}`}
    >
      <div className="flex items-center gap-3 p-4">
        <button
          type="button"
          onClick={() => setOpen((o) => !o)}
          aria-expanded={open}
          aria-label={r.name}
          className="flex size-6 shrink-0 items-center justify-center rounded-md text-muted hover:bg-default"
        >
          {open ? <ChevronDown size={16} /> : <ChevronRight size={16} />}
        </button>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate font-semibold">{r.name}</h3>
            <span
              className={`rounded-full px-2 py-0.5 text-xs font-medium ${TONE[state]}`}
              data-testid="release-state"
            >
              {t(`state.${state}`)}
            </span>
          </div>
          <p className="mt-0.5 text-xs text-muted">
            {r.released_at
              ? t('shippedOn', { date: formatDate(r.released_at, locale) })
              : r.due_on
                ? t('dueOn', { date: formatDate(r.due_on, locale) })
                : t('noDate')}
            {r.starts_on && !r.released_at
              ? ` · ${t('startsOn', { date: formatDate(r.starts_on, locale) })}`
              : ''}
          </p>
        </div>
        <div className="hidden w-48 shrink-0 sm:block">
          <div
            aria-hidden
            className="h-2 overflow-hidden rounded-full bg-default"
          >
            <div
              className={`h-full rounded-full ${BAR[state]}`}
              style={{ width: `${progress}%` }}
            />
          </div>
          <p className="mt-1 text-right text-xs text-muted">
            {t('progress', { done: r.done_count, total: r.issue_count })}
          </p>
        </div>
        {canEdit && (
          <>
            {r.released_at ? (
              <Button
                size="sm"
                variant="tertiary"
                onPress={() =>
                  void run(() => shipRelease(r.id, { shipped: false }))
                }
              >
                <RotateCcw size={14} />
                {t('reopen')}
              </Button>
            ) : (
              <Button
                size="sm"
                variant={state === 'ready' ? 'primary' : 'secondary'}
                onPress={onShip}
                data-testid="release-ship"
              >
                <PackageCheck size={14} />
                {t('ship')}
              </Button>
            )}
            <Dropdown>
              <Dropdown.Trigger>
                <Button
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  aria-label={t('more', { name: r.name })}
                >
                  <MoreHorizontal size={16} />
                </Button>
              </Dropdown.Trigger>
              <Dropdown.Popover placement="bottom end">
                <Dropdown.Menu
                  onAction={(key) => {
                    if (key === 'edit') onEdit();
                    if (key === 'delete')
                      void confirmAction(t('confirmDelete', { name: r.name }), {
                        action: t('delete'),
                      }).then((yes) => {
                        if (yes) void run(() => deleteRelease(r.id));
                      });
                  }}
                >
                  <Dropdown.Item id="edit" textValue={t('edit')}>
                    <Pencil size={14} />
                    {t('edit')}
                  </Dropdown.Item>
                  <Dropdown.Item
                    id="delete"
                    textValue={t('delete')}
                    variant="danger"
                  >
                    <Trash2 size={14} />
                    {t('delete')}
                  </Dropdown.Item>
                </Dropdown.Menu>
              </Dropdown.Popover>
            </Dropdown>
          </>
        )}
      </div>
      {open && <ReleaseIssues release={r} cardTypes={ctx.cardTypes} />}
    </article>
  );
}

function ReleaseIssues({
  release: r,
  cardTypes,
}: {
  release: ReleaseOut;
  cardTypes: ReturnType<typeof useWorkspaceCtx>['cardTypes'];
}) {
  const t = useTranslations('releases');
  const q = useListReleaseIssues(r.id);
  const data = body(q.data);
  if (q.isPending)
    return (
      <div className="flex justify-center border-t border-separator p-4">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  const issues = data?.issues ?? [];
  const done = new Set(data?.done ?? []);
  const asNote = (c: (typeof issues)[number]) => ({
    key: c.key,
    title: issueTitle(c, cardTypes),
    type: issueType(c, cardTypes)?.name ?? '—',
  });
  const copy = async () => {
    const text = releaseNotes(
      r.name,
      issues.filter((c) => done.has(c.id)).map(asNote),
      issues.filter((c) => !done.has(c.id)).map(asNote),
      { notes: t('notesNothing'), unfinished: t('notesUnfinished') },
    );
    try {
      await navigator.clipboard.writeText(text);
      toast.success(t('notesCopied'));
    } catch {
      toast.danger(t('notesNotCopied'));
    }
  };
  return (
    <div className="border-t border-separator px-4 pb-4 pt-3">
      {r.description && (
        <p className="mb-3 text-sm text-muted">{r.description}</p>
      )}
      {issues.length === 0 ? (
        <p className="text-sm text-muted">{t('noIssues')}</p>
      ) : (
        <>
          <ul className="flex flex-col divide-y divide-separator">
            {issues.map((c) => (
              <li key={c.id} className="flex items-center gap-3 py-1.5 text-sm">
                <span
                  aria-hidden
                  className={`flex size-4 shrink-0 items-center justify-center rounded-full ${
                    done.has(c.id)
                      ? 'bg-success text-white'
                      : 'border border-border'
                  }`}
                >
                  {done.has(c.id) && <Check size={10} />}
                </span>
                <Link
                  href={routes.browse(c.key)}
                  className="w-24 shrink-0 text-xs font-medium text-accent hover:underline"
                >
                  {c.key}
                </Link>
                <span
                  className={`min-w-0 flex-1 truncate ${done.has(c.id) ? 'text-muted line-through' : ''}`}
                >
                  {issueTitle(c, cardTypes)}
                </span>
                <span className="text-xs text-muted">
                  {issueType(c, cardTypes)?.name}
                </span>
              </li>
            ))}
          </ul>
          <Button
            size="sm"
            variant="tertiary"
            className="mt-3"
            onPress={() => void copy()}
            data-testid="release-copy-notes"
          >
            <Copy size={14} />
            {t('copyNotes')}
          </Button>
        </>
      )}
    </div>
  );
}

function ReleaseDialog({
  workspaceId,
  release,
  onClose,
}: {
  workspaceId: string;
  release: ReleaseOut | null;
  onClose: () => void;
}) {
  const t = useTranslations('releases');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={release ? t('editTitle', { name: release.name }) : t('newTitle')}
      submitLabel={release ? undefined : t('create')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setError(null);
        const text = (k: string) => String(f.get(k) ?? '').trim();
        const starts = text('starts');
        const due = text('due');
        if (starts && due && dayNumber(starts) > dayNumber(due)) {
          setError(t('datesOrder'));
          return;
        }
        setPending(true);
        try {
          const data = {
            name: text('name'),
            description: text('description'),
            starts_on: starts || null,
            due_on: due || null,
            clear_starts_on: !starts,
            clear_due_on: !due,
          };
          if (release) await updateRelease(release.id, data);
          else await createRelease(workspaceId, data);
          await qc.invalidateQueries({
            queryKey: getListReleasesQueryKey(workspaceId),
          });
          onClose();
        } catch (e) {
          setError(
            errorKind(e) === 'conflict'
              ? t('nameTaken')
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
        defaultValue={release?.name}
        required
        maxLength={100}
        placeholder="1.0"
      />
      <TextInput
        label={t('description')}
        name="description"
        defaultValue={release?.description}
        maxLength={2000}
      />
      <div className="grid grid-cols-2 gap-3">
        <TextInput
          label={t('start')}
          name="starts"
          type="date"
          defaultValue={release?.starts_on ?? ''}
        />
        <TextInput
          label={t('due')}
          name="due"
          type="date"
          defaultValue={release?.due_on ?? ''}
        />
      </div>
    </FormDialog>
  );
}

/** Ship a release: what is not done can move on to another open release in the same step. */
function ShipDialog({
  workspaceId,
  release,
  others,
  onClose,
}: {
  workspaceId: string;
  release: ReleaseOut;
  others: ReleaseOut[];
  onClose: () => void;
}) {
  const t = useTranslations('releases');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const unfinished = release.issue_count - release.done_count;
  const [target, setTarget] = useState<string | null>(
    others[0]?.id ?? '__stay',
  );
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={t('shipTitle', { name: release.name })}
      submitLabel={t('ship')}
      isPending={pending}
      error={error}
      onSubmit={async () => {
        setError(null);
        setPending(true);
        try {
          await shipRelease(release.id, {
            shipped: true,
            carry_over_to:
              unfinished > 0 && target && target !== '__stay' ? target : null,
          });
          await qc.invalidateQueries({
            queryKey: getListReleasesQueryKey(workspaceId),
          });
          onClose();
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <p className="text-sm">
        {unfinished === 0
          ? t('shipAllDone', { count: release.issue_count })
          : t('shipUnfinished', {
              unfinished,
              total: release.issue_count,
            })}
      </p>
      {unfinished > 0 && (
        <SimpleSelect
          label={t('carryOver')}
          value={target}
          onChange={setTarget}
          options={[
            ...others.map((o) => ({ value: o.id, label: o.name })),
            { value: '__stay', label: t('carryStay') },
          ]}
          testId="release-carry-over"
        />
      )}
    </FormDialog>
  );
}
