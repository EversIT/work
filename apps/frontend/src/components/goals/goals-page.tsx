'use client';

import { Button, Dropdown, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ChevronDown,
  ChevronRight,
  MoreHorizontal,
  Pencil,
  Plus,
  Trash2,
  X,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useState } from 'react';
import { searchWorkspaceCards } from '../../api/generated/cards/cards';
import {
  createGoal,
  deleteGoal,
  getListGoalIssuesQueryKey,
  getListGoalsQueryKey,
  putGoalIssues,
  updateGoal,
  useListGoalIssues,
  useListGoals,
} from '../../api/generated/goals/goals';
import type { GoalOut } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate, fullName, toDateInput } from '../../lib/format';
import {
  GOAL_STATUSES,
  STATUS_STYLE,
  goalOverdue,
  goalProgress,
  type GoalStatus,
} from '../../lib/goals';
import { issueTitle } from '../../lib/issue';
import { routes } from '../../lib/routes';
import { UserAvatar } from '../shell/user-avatar';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { AsyncPicker } from '../ui/async-picker';
import { confirmAction } from '../ui/confirm-bar';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { GlowPage } from '../ui/page';
import { Panel } from '../ui/settings';

/**
 * What the project is trying to reach: each goal has an owner, a due date and a status the owner
 * keeps up to date. Progress comes from the issues linked to it.
 */
export function GoalsPage({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('goals');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const rows = body(useListGoals(workspaceId).data);
  const [editing, setEditing] = useState<GoalOut | 'new' | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const canEdit = role !== 'viewer';
  const [today] = useState(() => new Date().toISOString().slice(0, 10));
  const refresh = () =>
    qc.invalidateQueries({ queryKey: getListGoalsQueryKey(workspaceId) });
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-4xl flex-col gap-6 px-6 py-8 md:px-10"
        data-testid="goals-page"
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
              data-testid="goal-new"
            >
              <Plus size={14} />
              {t('new')}
            </Button>
          )}
        </header>
        {!rows ? (
          <div className="flex justify-center py-16">
            <Spinner />
          </div>
        ) : rows.length === 0 ? (
          <p
            className="rounded-xl border border-dashed border-separator py-14 text-center text-sm text-muted"
            data-testid="goals-empty"
          >
            {t('empty')}
          </p>
        ) : (
          <Panel testId="goals-list">
            <ul className="divide-y divide-separator">
              {rows.map((g) => (
                <GoalRow
                  key={g.id}
                  goal={g}
                  today={today}
                  canEdit={canEdit}
                  isOpen={open === g.id}
                  onToggle={() => setOpen(open === g.id ? null : g.id)}
                  onEdit={() => setEditing(g)}
                  onChanged={refresh}
                />
              ))}
            </ul>
          </Panel>
        )}
      </div>
      {editing && (
        <GoalDialog
          workspaceId={workspaceId}
          goal={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
        />
      )}
    </GlowPage>
  );
}

function StatusChip({ status }: { status: string }) {
  const t = useTranslations('goals.status');
  const style = STATUS_STYLE[status as GoalStatus] ?? STATUS_STYLE.on_track;
  return (
    <span
      className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${style.chip}`}
    >
      {t(status as GoalStatus)}
    </span>
  );
}

function GoalRow({
  goal: g,
  today,
  canEdit,
  isOpen,
  onToggle,
  onEdit,
  onChanged,
}: {
  goal: GoalOut;
  today: string;
  canEdit: boolean;
  isOpen: boolean;
  onToggle: () => void;
  onEdit: () => void;
  onChanged: () => Promise<unknown>;
}) {
  const t = useTranslations('goals');
  const locale = useLocale();
  const pct = goalProgress(g);
  const overdue = goalOverdue(g, today);
  const style = STATUS_STYLE[g.status as GoalStatus] ?? STATUS_STYLE.on_track;
  return (
    <li data-testid={`goal-${g.name}`}>
      <div className="flex items-center gap-3 px-5 py-3">
        <button
          type="button"
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
          aria-expanded={isOpen}
          onClick={onToggle}
        >
          {isOpen ? (
            <ChevronDown size={16} className="text-muted" />
          ) : (
            <ChevronRight size={16} className="text-muted" />
          )}
          <span className="min-w-0">
            <span className="block truncate text-sm font-medium">{g.name}</span>
            <span
              className={`block truncate text-xs ${overdue ? 'text-danger' : 'text-muted'}`}
            >
              {g.due_date
                ? t(overdue ? 'overdue' : 'due', {
                    date: formatDate(g.due_date, locale),
                  })
                : t('noDate')}
            </span>
          </span>
        </button>
        <StatusChip status={g.status} />
        <span className="hidden w-36 items-center gap-2 text-xs text-muted sm:flex">
          {g.owner_name ? (
            <>
              <UserAvatar
                user={{
                  first_name: g.owner_name.split(' ')[0],
                  last_name: g.owner_name.split(' ').slice(1).join(' '),
                }}
              />
              <span className="truncate">{g.owner_name}</span>
            </>
          ) : (
            t('noOwner')
          )}
        </span>
        <span className="w-28 text-right text-xs text-muted">
          <span className="block">{pct} %</span>
          <span
            className="mt-1 block h-1.5 rounded-full bg-muted/20"
            aria-hidden
          >
            <span
              className={`block h-full rounded-full ${style.bar}`}
              style={{ width: `${pct}%` }}
            />
          </span>
        </span>
        {canEdit && (
          <Dropdown>
            <Dropdown.Trigger
              className="rounded-md p-1.5 text-muted hover:bg-default"
              aria-label={t('more')}
            >
              <MoreHorizontal size={16} />
            </Dropdown.Trigger>
            <Dropdown.Popover>
              <Dropdown.Menu
                aria-label={t('more')}
                onAction={async (key) => {
                  if (key === 'edit') onEdit();
                  if (key === 'delete') {
                    if (
                      !(await confirmAction(
                        t('confirmDelete', { name: g.name }),
                      ))
                    )
                      return;
                    await deleteGoal(g.id);
                    await onChanged();
                  }
                }}
              >
                <Dropdown.Item id="edit" textValue={t('edit')}>
                  <span className="flex items-center gap-2">
                    <Pencil size={14} />
                    {t('edit')}
                  </span>
                </Dropdown.Item>
                <Dropdown.Item
                  id="delete"
                  textValue={t('delete')}
                  variant="danger"
                >
                  <span className="flex items-center gap-2">
                    <Trash2 size={14} />
                    {t('delete')}
                  </span>
                </Dropdown.Item>
              </Dropdown.Menu>
            </Dropdown.Popover>
          </Dropdown>
        )}
      </div>
      {isOpen && (
        <GoalDetail goal={g} canEdit={canEdit} onChanged={onChanged} />
      )}
    </li>
  );
}

function GoalDetail({
  goal,
  canEdit,
  onChanged,
}: {
  goal: GoalOut;
  canEdit: boolean;
  onChanged: () => Promise<unknown>;
}) {
  const t = useTranslations('goals');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const data = body(useListGoalIssues(goal.id).data);
  const wsKey = ctx.workspace?.key_prefix ?? '';
  const ids = data?.issues.map((c) => c.id) ?? [];
  const save = async (next: string[]) => {
    await putGoalIssues(goal.id, { card_ids: next });
    await Promise.all([
      qc.invalidateQueries({ queryKey: getListGoalIssuesQueryKey(goal.id) }),
      onChanged(),
    ]);
  };
  return (
    <div
      className="flex flex-col gap-3 bg-surface-secondary/50 px-12 py-3"
      data-testid="goal-detail"
    >
      {goal.description && (
        <p className="text-sm text-muted">{goal.description}</p>
      )}
      {!data ? (
        <Spinner size="sm" />
      ) : data.issues.length === 0 ? (
        <p className="text-xs text-muted">{t('noIssues')}</p>
      ) : (
        <ul>
          {data.issues.map((c) => (
            <li key={c.id} className="flex items-center gap-2 py-1 text-sm">
              <Link
                href={routes.issue(wsKey, c.key)}
                className="w-20 shrink-0 text-xs font-medium text-muted hover:underline"
              >
                {c.key}
              </Link>
              <span
                className={`min-w-0 flex-1 truncate ${data.done.includes(c.id) ? 'text-muted line-through' : ''}`}
              >
                {issueTitle(c, ctx.cardTypes)}
              </span>
              {canEdit && (
                <button
                  type="button"
                  aria-label={t('unlink', { key: c.key })}
                  className="rounded p-1 text-muted hover:bg-default"
                  onClick={() => save(ids.filter((i) => i !== c.id))}
                >
                  <X size={14} />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {canEdit && data && (
        <AsyncPicker
          label={t('addIssue')}
          value={[]}
          queryKey={`goal-${goal.id}`}
          onChange={(added) =>
            void save([...ids, ...added.filter((a) => !ids.includes(a))])
          }
          search={async (text) =>
            (
              body(
                await searchWorkspaceCards(ctx.workspaceId, { keyword: text }),
              ) ?? []
            )
              .filter((c) => !ids.includes(c.id))
              .slice(0, 8)
              .map((c) => ({
                id: c.id,
                label: `${c.key} ${issueTitle(c, ctx.cardTypes)}`,
              }))
          }
          resolve={async () => []}
          testId="goal-add-issue"
        />
      )}
    </div>
  );
}

function GoalDialog({
  workspaceId,
  goal,
  onClose,
}: {
  workspaceId: string;
  goal: GoalOut | null;
  onClose: () => void;
}) {
  const t = useTranslations('goals');
  const ts = useTranslations('goals.status');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const [owner, setOwner] = useState<string | null>(
    goal ? (goal.owner_id ?? null) : (ctx.me?.id ?? null),
  );
  const [status, setStatus] = useState<string>(goal?.status ?? 'on_track');
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={goal ? t('editTitle', { name: goal.name }) : t('newTitle')}
      submitLabel={goal ? undefined : t('create')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setError(null);
        setPending(true);
        try {
          const due = String(f.get('due') ?? '');
          const data = {
            name: String(f.get('name') ?? '').trim(),
            description: String(f.get('description') ?? '').trim(),
            owner_id: owner,
            clear_owner: !owner,
            due_date: due || null,
            clear_due_date: !due,
            status,
          };
          if (goal) await updateGoal(goal.id, data);
          else await createGoal(workspaceId, data);
          await qc.invalidateQueries({
            queryKey: getListGoalsQueryKey(workspaceId),
          });
          onClose();
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput
        label={t('name')}
        name="name"
        defaultValue={goal?.name}
        required
        maxLength={150}
      />
      <TextInput
        label={t('description')}
        name="description"
        defaultValue={goal?.description}
        maxLength={4000}
      />
      <div className="grid gap-4 sm:grid-cols-2">
        <SimpleSelect
          label={t('owner')}
          value={owner ?? '__none'}
          onChange={(v) => setOwner(!v || v === '__none' ? null : v)}
          options={[
            { value: '__none', label: t('noOwner') },
            ...ctx.members.map((m) => ({
              value: m.user_id,
              label: fullName(m),
            })),
          ]}
          testId="goal-owner"
        />
        <SimpleSelect
          label={t('statusLabel')}
          value={status}
          onChange={(v) => v && setStatus(v)}
          options={GOAL_STATUSES.map((s) => ({ value: s, label: ts(s) }))}
          testId="goal-status"
        />
      </div>
      <TextInput
        label={t('dueDate')}
        name="due"
        type="date"
        defaultValue={toDateInput(goal?.due_date)}
      />
    </FormDialog>
  );
}
