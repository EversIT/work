'use client';

import {
  Button,
  Dropdown,
  Input,
  Popover,
  TextField,
  buttonVariants,
  toast,
} from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Check,
  ChevronDown,
  ChevronRight,
  ListChecks,
  MoreHorizontal,
  Plus,
  Search,
  X,
} from 'lucide-react';
import Link from 'next/link';
import { useTranslations } from 'next-intl';
import { Fragment, useEffect, useRef, useState } from 'react';
import {
  useCreateStage,
  useDeleteStage,
  useReorderStages,
  useUpdateStage,
} from '../../api/generated/lists/lists';
import type { CardOut, CardTypeOut, StageOut } from '../../api/generated/model';
import { fullName } from '../../lib/format';
import { body, errorKind, serverMessage } from '../../lib/api';
import {
  moveColumn,
  olderQuery,
  orderWithNew,
  splitOld,
} from '../../lib/board';
import { routes } from '../../lib/routes';
import { stageOf } from '../../lib/cards';
import { issueAssignees, issueTitle, issueType } from '../../lib/issue';
import {
  IssueTypeIcon,
  PointsBadge,
  PriorityIcon,
  statusColor,
  statusVars,
} from '../issue/issue-ui';
import { useCreateIssue } from '../shell/create-issue-context';
import { UserAvatar } from '../shell/user-avatar';
import { useWorkspaceCtx } from '../shell/workspace-context';
import type { ViewProps } from './types';

/**
 * The board: one column per status, issue cards with type, key, priority, points and assignee.
 * Project admins add, rename, move and delete columns right here. In done columns, issues done
 * for more than a week and a half fold away under "Load older".
 */
export function BoardView({
  list,
  stages: unsorted,
  cards,
  members,
  onOpen,
  onPeek,
  onMove,
  activeSprintId,
  view,
}: ViewProps) {
  const t = useTranslations('views');
  const ts = useTranslations('settings');
  const ctx = useWorkspaceCtx();
  const create = useCreateIssue();
  const qc = useQueryClient();
  const createStage = useCreateStage();
  const updateStage = useUpdateStage();
  const deleteStage = useDeleteStage();
  const reorder = useReorderStages();
  const stages = [...unsorted].sort((a, b) => a.sort_order - b.sort_order);
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const isAdmin = role === 'owner' || role === 'admin';
  const [now] = useState(() => Date.now());
  const [over, setOver] = useState<string | null>(null);
  // While an issue is dragged: the status it comes from, so that columns the workflow does not
  // allow fade out and do not take it.
  const [from, setFrom] = useState<string | null>(null);
  const [dragged, setDragged] = useState<string | null>(null);
  // Where the dragged issue would land: a column and the place among its issues.
  const [drop, setDrop] = useState<{ stage: string; index: number } | null>(
    null,
  );
  // While a column is dragged (admins): it and the place it would land at.
  const [dragColumn, setDragColumn] = useState<string | null>(null);
  const [columnDrop, setColumnDrop] = useState<number | null>(null);
  // Issues keep their place in a column only in manual order; sorted views just change status.
  const manual =
    ((view.options as { sortBy?: string } | null)?.sortBy ?? 'order') ===
    'order';
  const endDrag = () => {
    setFrom(null);
    setDragged(null);
    setDrop(null);
    setOver(null);
  };
  const [showOld, setShowOld] = useState<Set<string>>(new Set());
  const [collapsedLanes, setCollapsedLanes] = useState<Set<string>>(new Set());
  const [renaming, setRenaming] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const source = stages.find((s) => s.id === from);
  const allowed = (to: string) =>
    !source ||
    to === source.id ||
    !source.next?.length ||
    source.next.includes(to);

  const fail = (e: unknown) =>
    toast.danger(
      errorKind(e) === 'conflict'
        ? ts('stageInUse')
        : (serverMessage(e) ?? errorKind(e)),
    );
  const refresh = () => qc.invalidateQueries();
  const act = async (work: () => Promise<unknown>) => {
    try {
      await work();
      await refresh();
    } catch (e) {
      fail(e);
    }
  };
  const addColumn = (name: string) =>
    act(async () => {
      const added = body(
        await createStage.mutateAsync({ id: list.id, data: { name } }),
      );
      if (added) {
        const ids = orderWithNew([...stages, added], added.id);
        await reorder.mutateAsync({ id: list.id, data: { ids } });
      }
    });
  const columnAction = (stage: StageOut, action: string) => {
    if (action === 'rename') setRenaming(stage.id);
    if (action === 'left' || action === 'right')
      act(() =>
        reorder.mutateAsync({
          id: list.id,
          data: {
            ids: moveColumn(stages, stage.id, action === 'left' ? -1 : 1),
          },
        }),
      );
    if (action === 'delete')
      act(() => deleteStage.mutateAsync({ id: stage.id }));
  };
  const dropColumn = () => {
    const at = columnDrop;
    const id = dragColumn;
    setDragColumn(null);
    setColumnDrop(null);
    if (!id || at === null) return;
    const ids = stages.map((s) => s.id);
    const fromIndex = ids.indexOf(id);
    ids.splice(fromIndex, 1);
    ids.splice(at > fromIndex ? at - 1 : at, 0, id);
    if (ids.join() !== stages.map((s) => s.id).join())
      act(() => reorder.mutateAsync({ id: list.id, data: { ids } }));
  };
  /** Drops the dragged issue where the placeholder is. */
  const dropCard = (stage: StageOut, visible: CardOut[]) => {
    const card = cards.find((c) => c.id === dragged);
    const target = drop?.stage === stage.id ? drop.index : null;
    endDrag();
    if (!card) return;
    const others = visible.filter((c) => c.id !== card.id);
    const sameStage = stageOf(card, list.id) === stage.id;
    if (!manual || target === null || target >= others.length) {
      // At the end of the column (or a sorted view: only the status changes).
      if (!sameStage) onMove(card, stage.id);
      else if (manual && visible[visible.length - 1]?.id !== card.id)
        onMove(card, stage.id);
      return;
    }
    if (sameStage && visible.indexOf(card) === target) return;
    const order = others[target].lists.find(
      (l) => l.list_id === list.id,
    )?.sort_order;
    onMove(card, stage.id, order);
  };

  const cardButton = (
    card: CardOut,
    stageId: string,
    onCard?: (after: 0 | 1) => void,
  ) => {
    const type = issueType(card, ctx.cardTypes);
    const people = issueAssignees(card, ctx.cardTypes, members);
    return (
      <button
        type="button"
        key={card.id}
        draggable
        data-testid={`card-${issueTitle(card, ctx.cardTypes)}`}
        onDragStart={(e) => {
          e.dataTransfer.setData('text/card-id', card.id);
          e.dataTransfer.effectAllowed = 'move';
          setFrom(stageId);
          setDragged(card.id);
        }}
        onDragEnd={endDrag}
        onDragOver={(e) => {
          if (!dragged || dragged === card.id || !onCard) return;
          e.preventDefault();
          e.stopPropagation();
          // Over the upper half: in front of this issue, else behind it.
          const r = e.currentTarget.getBoundingClientRect();
          onCard(e.clientY < r.top + r.height / 2 ? 0 : 1);
        }}
        onClick={() => onOpen(card.id)}
        onMouseEnter={() => onPeek?.(card.id)}
        onFocus={() => onPeek?.(card.id)}
        className={`block w-full cursor-pointer rounded-xl border border-separator bg-surface p-3 text-left shadow-sm transition-shadow hover:shadow-md focus:outline-none focus-visible:ring-2 focus-visible:ring-accent ${dragged === card.id ? 'opacity-40' : ''}`}
      >
        <p className="text-sm text-foreground">
          {issueTitle(card, ctx.cardTypes)}
        </p>
        <div className="mt-3 flex items-center gap-2">
          <IssueTypeIcon
            icon={type?.icon}
            color={type?.color}
            title={type?.name}
          />
          <span className="text-xs font-medium text-muted">{card.key}</span>
          <span className="ml-auto flex items-center gap-1.5">
            {card.checklist_total > 0 && (
              <span
                className={`flex items-center gap-0.5 rounded px-1 text-[11px] tabular-nums ${card.checklist_done === card.checklist_total ? 'bg-success-soft text-success' : 'text-muted'}`}
                title={t('checklistProgress', {
                  done: card.checklist_done,
                  total: card.checklist_total,
                })}
                data-testid="card-checklist"
              >
                <ListChecks size={12} />
                {card.checklist_done}/{card.checklist_total}
              </span>
            )}
            <PriorityIcon value={card.data.priority} />
            <PointsBadge value={card.data.story_points} />
            {people[0] && <UserAvatar user={people[0]} size="sm" />}
          </span>
        </div>
      </button>
    );
  };

  const renderRow = (laneCards: CardOut[], laneIndex: number) => (
    <div className="flex items-start gap-3">
      {stages.map((stage, i) => {
        const inStage = laneCards.filter(
          (c) => stageOf(c, list.id) === stage.id,
        );
        // The limit counts the whole column, whichever row an issue sits in.
        const inColumn = cards.filter(
          (c) => stageOf(c, list.id) === stage.id,
        ).length;
        const wipOver = !!stage.wip_limit && inColumn > stage.wip_limit;
        const { recent, old } = splitOld(
          inStage,
          list.id,
          stage.is_completed,
          now,
        );
        const oldOpen = showOld.has(stage.id);
        const open = allowed(stage.id);
        return (
          <Fragment key={stage.id}>
            {columnDrop === i && dragColumn && (
              <ColumnMark onDrop={dropColumn} />
            )}
            <div
              aria-label={stage.name}
              data-testid={`stage-${stage.name}`}
              data-blocked={open ? undefined : 'true'}
              className={`flex w-[272px] shrink-0 flex-col rounded-2xl p-2 transition-opacity ${wipOver ? 'bg-danger-soft ring-1 ring-danger/40' : 'bg-surface-secondary'} ${over === stage.id ? 'ring-2 ring-accent' : ''} ${open ? '' : 'opacity-40'} ${dragColumn === stage.id ? 'hidden' : ''}`}
              onDragOver={(e) => {
                if (dragColumn) {
                  e.preventDefault();
                  // The left half: in front of this column, else behind it.
                  const r = e.currentTarget.getBoundingClientRect();
                  setColumnDrop(e.clientX < r.left + r.width / 2 ? i : i + 1);
                  return;
                }
                if (!open || !dragged) return;
                e.preventDefault();
                setOver(stage.id);
                // Below the issues: at the end.
                if (drop?.stage !== stage.id)
                  setDrop({ stage: stage.id, index: Number.MAX_SAFE_INTEGER });
              }}
              onDragLeave={(e) => {
                if (e.currentTarget.contains(e.relatedTarget as Node)) return;
                setOver((o) => (o === stage.id ? null : o));
                setDrop((d) => (d?.stage === stage.id ? null : d));
              }}
              onDrop={(e) => {
                e.preventDefault();
                if (dragColumn) return dropColumn();
                if (!open) return endDrag();
                dropCard(stage, recent);
              }}
            >
              {laneIndex === 0 && (
                <header
                  className={`flex items-center gap-1 px-1.5 pb-2 pt-1 text-xs font-semibold uppercase tracking-wide text-muted ${isAdmin && renaming !== stage.id ? 'cursor-grab' : ''}`}
                  draggable={isAdmin && renaming !== stage.id}
                  onDragStart={(e) => {
                    const column = e.currentTarget.parentElement;
                    if (column) e.dataTransfer.setDragImage(column, 24, 16);
                    e.dataTransfer.setData('text/column-id', stage.id);
                    e.dataTransfer.effectAllowed = 'move';
                    // Hidden (the placeholder takes its place) only once the browser has its picture.
                    requestAnimationFrame(() => {
                      setDragColumn(stage.id);
                      setColumnDrop(i);
                    });
                  }}
                  onDragEnd={() => {
                    setDragColumn(null);
                    setColumnDrop(null);
                  }}
                  data-testid={`column-handle-${stage.name}`}
                >
                  {renaming === stage.id ? (
                    <ColumnName
                      label={t('columnName')}
                      initial={stage.name}
                      onDone={(name) => {
                        setRenaming(null);
                        if (name && name !== stage.name)
                          act(() =>
                            updateStage.mutateAsync({
                              id: stage.id,
                              data: { name },
                            }),
                          );
                      }}
                    />
                  ) : (
                    <span className="min-w-0 flex-1 truncate">
                      <span
                        className="mr-1.5 inline-block size-2.5 rounded-full border border-(--pill-fg) bg-(--pill-bg) align-[-1px]"
                        style={statusVars(statusColor(stage, i === 0))}
                        aria-hidden
                      />
                      {isAdmin ? (
                        <button
                          type="button"
                          className="cursor-text uppercase hover:text-foreground"
                          title={t('renameColumn')}
                          onClick={() => setRenaming(stage.id)}
                          data-testid={`column-name-${stage.name}`}
                        >
                          {stage.name}
                        </button>
                      ) : (
                        stage.name
                      )}{' '}
                      <WipCount
                        count={inColumn}
                        limit={stage.wip_limit ?? null}
                        canEdit={isAdmin}
                        name={stage.name}
                        onSave={(limit) =>
                          act(() =>
                            updateStage.mutateAsync({
                              id: stage.id,
                              data: { wip_limit: limit ?? 0 },
                            }),
                          )
                        }
                      />
                      {stage.is_completed && (
                        <span className="ml-1 text-success">✓</span>
                      )}
                    </span>
                  )}
                  {isAdmin && renaming !== stage.id && (
                    <Dropdown>
                      <Dropdown.Trigger
                        className={buttonVariants({
                          variant: 'ghost',
                          isIconOnly: true,
                          size: 'sm',
                        })}
                        aria-label={t('columnMenu', { name: stage.name })}
                        data-testid={`column-menu-${stage.name}`}
                      >
                        <MoreHorizontal size={14} />
                      </Dropdown.Trigger>
                      <Dropdown.Popover>
                        <Dropdown.Menu
                          aria-label={t('columnMenu', { name: stage.name })}
                          onAction={(k) => columnAction(stage, String(k))}
                          disabledKeys={[
                            ...(i === 0 ? ['left'] : []),
                            ...(i === stages.length - 1 ? ['right'] : []),
                            ...(stages.length === 1 ? ['delete'] : []),
                          ]}
                        >
                          <Dropdown.Item
                            id="rename"
                            textValue={t('renameColumn')}
                          >
                            {t('renameColumn')}
                          </Dropdown.Item>
                          <Dropdown.Item id="left" textValue={t('moveLeft')}>
                            {t('moveLeft')}
                          </Dropdown.Item>
                          <Dropdown.Item id="right" textValue={t('moveRight')}>
                            {t('moveRight')}
                          </Dropdown.Item>
                          <Dropdown.Item
                            id="delete"
                            textValue={t('deleteColumn')}
                            className="text-danger"
                          >
                            {t('deleteColumn')}
                          </Dropdown.Item>
                        </Dropdown.Menu>
                      </Dropdown.Popover>
                    </Dropdown>
                  )}
                </header>
              )}
              <div className="flex flex-col gap-1.5">
                {(() => {
                  const others = recent.filter((c) => c.id !== dragged);
                  const at =
                    drop?.stage === stage.id
                      ? Math.min(drop.index, others.length)
                      : null;
                  const items = recent.map((card) =>
                    cardButton(card, stage.id, (after) => {
                      const index = others.findIndex((c) => c.id === card.id);
                      setOver(stage.id);
                      setDrop({ stage: stage.id, index: index + after });
                    }),
                  );
                  if (at === null) return items;
                  // The placeholder sits in front of the `at`-th other issue: the rest move down.
                  const before = at < others.length ? others[at].id : null;
                  const pos = before
                    ? items.findIndex((el) => el.key === before)
                    : items.length;
                  items.splice(
                    pos,
                    0,
                    <div
                      key="drop-placeholder"
                      aria-hidden
                      data-testid="drop-placeholder"
                      className="h-12 rounded-xl border-2 border-dashed border-accent/60 bg-accent/5"
                      onDragOver={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                      }}
                    />,
                  );
                  return items;
                })()}
              </div>
              {old.length > 0 && (
                <>
                  <Button
                    variant="ghost"
                    size="sm"
                    className="mt-1.5 justify-start text-muted"
                    onPress={() =>
                      setShowOld((s) => {
                        const next = new Set(s);
                        if (next.has(stage.id)) next.delete(stage.id);
                        else next.add(stage.id);
                        return next;
                      })
                    }
                    aria-expanded={oldOpen}
                    data-testid={`old-issues-${stage.name}`}
                  >
                    {oldOpen ? (
                      <ChevronDown size={14} />
                    ) : (
                      <ChevronRight size={14} />
                    )}
                    {t('oldIssues', { count: old.length })}
                  </Button>
                  <Link
                    href={routes.issues(
                      ctx.workspace?.key_prefix ?? '',
                      olderQuery(list.name, stage.name),
                    )}
                    className="mt-0.5 flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs text-muted hover:bg-default hover:text-foreground"
                    data-testid={`old-issues-search-${stage.name}`}
                  >
                    <Search size={12} />
                    {t('oldIssuesSearch')}
                  </Link>
                  {oldOpen && (
                    <div className="flex flex-col gap-1.5 opacity-80">
                      {old.map((card) => cardButton(card, stage.id))}
                    </div>
                  )}
                </>
              )}
              <Button
                onPress={() =>
                  create.open({
                    listId: list.id,
                    stageId: stage.id,
                    sprintId:
                      list.methodology === 'scrum' ? activeSprintId : undefined,
                  })
                }
                data-testid={`add-card-${stage.name}`}
                variant="ghost"
                size="sm"
                className="mt-1.5 justify-start text-muted"
              >
                <Plus size={14} />
                {t('createIssue')}
              </Button>
            </div>
          </Fragment>
        );
      })}
      {columnDrop === stages.length && dragColumn && (
        <ColumnMark onDrop={dropColumn} />
      )}
      {/* A small "+" after the last column; it opens a new column to name in place. */}
      {isAdmin &&
        laneIndex === 0 &&
        (adding ? (
          <div
            className="flex w-[272px] shrink-0 flex-col gap-2 rounded-2xl bg-surface-secondary p-2"
            data-testid="new-column"
          >
            <ColumnName
              label={t('columnName')}
              initial=""
              confirm={{ ok: t('createColumn'), cancel: t('cancelColumn') }}
              onDone={(name) => {
                setAdding(false);
                if (name) addColumn(name);
              }}
            />
          </div>
        ) : (
          <Button
            isIconOnly
            variant="secondary"
            size="sm"
            className="mt-1 shrink-0"
            aria-label={t('addColumn')}
            onPress={() => setAdding(true)}
            data-testid="add-column"
          >
            <Plus size={16} />
          </Button>
        ))}
    </div>
  );

  const swim =
    (view.options as { swimlanes?: 'none' | 'assignee' | 'epic' } | null)
      ?.swimlanes ?? 'none';
  const lanes = swimlanes(cards, swim, ctx.cardTypes, members, {
    none: t('lane.none'),
    unassigned: t('lane.unassigned'),
    noEpic: t('lane.noEpic'),
  });
  return (
    <div
      className="relative flex flex-col gap-3 overflow-x-auto px-1 pb-4 pt-1"
      data-testid="board"
    >
      {lanes.map((lane, li) =>
        lane.label === null ? (
          <Fragment key={lane.key}>{renderRow(lane.cards, li)}</Fragment>
        ) : (
          <section
            key={lane.key}
            aria-label={lane.label}
            data-testid={`lane-${lane.key}`}
          >
            <button
              type="button"
              aria-expanded={!collapsedLanes.has(lane.key)}
              onClick={() =>
                setCollapsedLanes((s) => {
                  const next = new Set(s);
                  if (next.has(lane.key)) next.delete(lane.key);
                  else next.add(lane.key);
                  return next;
                })
              }
              className="mb-2 flex items-center gap-1.5 rounded-lg px-1.5 py-1 text-sm font-semibold hover:bg-default"
            >
              {collapsedLanes.has(lane.key) ? (
                <ChevronRight size={14} />
              ) : (
                <ChevronDown size={14} />
              )}
              {lane.label}
              <span className="font-normal text-muted">
                {lane.cards.length}
              </span>
            </button>
            {!collapsedLanes.has(lane.key) && renderRow(lane.cards, li)}
          </section>
        ),
      )}
    </div>
  );
}

/** Where a dragged column would land: the columns after it make room, as issues do. */
function ColumnMark({ onDrop }: { onDrop: () => void }) {
  return (
    <div
      aria-hidden
      data-testid="column-drop-mark"
      className="min-h-32 w-[272px] shrink-0 self-stretch rounded-2xl border-2 border-dashed border-accent/60 bg-accent/5"
      onDragOver={(e) => e.preventDefault()}
      onDrop={(e) => {
        e.preventDefault();
        onDrop();
      }}
    />
  );
}

/** A column name typed in place: Enter saves, Escape or leaving the field cancels. */
function ColumnName({
  label,
  initial,
  onDone,
  confirm,
}: {
  label: string;
  initial: string;
  onDone: (name: string | null) => void;
  /** A new column: ✓ and ✕ below the name, and leaving the field keeps what was typed. */
  confirm?: { ok: string; cancel: string };
}) {
  const [value, setValue] = useState(initial);
  const input = useRef<HTMLInputElement>(null);
  // Typed into right away, like a new column in place.
  useEffect(() => input.current?.focus(), []);
  const field = (
    <TextField
      aria-label={label}
      value={value}
      onChange={setValue}
      className="w-full normal-case"
      onKeyDown={(e) => {
        if (e.key === 'Enter') onDone(value.trim() || null);
        if (e.key === 'Escape') onDone(null);
      }}
      onBlur={() => {
        if (!confirm)
          onDone(
            value.trim() && value.trim() !== initial ? value.trim() : null,
          );
        else if (!value.trim()) onDone(null);
      }}
    >
      <Input
        ref={input}
        placeholder={label}
        maxLength={100}
        data-testid="column-name"
        className="text-sm font-normal tracking-normal"
      />
    </TextField>
  );
  if (!confirm) return field;
  return (
    <>
      {field}
      <div className="flex justify-end gap-1">
        <Button
          isIconOnly
          size="sm"
          aria-label={confirm.ok}
          isDisabled={!value.trim()}
          onPress={() => onDone(value.trim() || null)}
          data-testid="column-create"
        >
          <Check size={14} />
        </Button>
        <Button
          isIconOnly
          size="sm"
          variant="tertiary"
          aria-label={confirm.cancel}
          onPress={() => onDone(null)}
          data-testid="column-cancel"
        >
          <X size={14} />
        </Button>
      </div>
    </>
  );
}

type Lane = { key: string; label: string | null; cards: CardOut[] };

/** The rows of the board: all issues in one, or one row per assignee or per parent issue. */
function swimlanes(
  cards: CardOut[],
  by: 'none' | 'assignee' | 'epic',
  types: CardTypeOut[],
  members: ViewProps['members'],
  text: { none: string; unassigned: string; noEpic: string },
): Lane[] {
  if (by === 'none') return [{ key: 'all', label: null, cards }];
  const lanes = new Map<string, Lane>();
  const put = (key: string, label: string, card: CardOut) => {
    const lane = lanes.get(key) ?? { key, label, cards: [] };
    lane.cards.push(card);
    lanes.set(key, lane);
  };
  for (const card of cards) {
    if (by === 'assignee') {
      const who = issueAssignees(card, types, members)[0];
      if (who) put(who.user_id, fullName(who), card);
      else put('none', text.unassigned, card);
    } else {
      const parent = card.parent_id
        ? cards.find((c) => c.id === card.parent_id)
        : undefined;
      if (parent)
        put(parent.id, `${parent.key} ${issueTitle(parent, types)}`, card);
      else put('none', text.noEpic, card);
    }
  }
  // The issues without an owner or parent come last.
  return [...lanes.values()].sort(
    (a, b) =>
      Number(a.key === 'none') - Number(b.key === 'none') ||
      (a.label ?? '').localeCompare(b.label ?? ''),
  );
}

/**
 * The number of issues in a column; with a limit it reads `3/5` and turns amber at the limit and
 * red beyond it. Admins set the limit from here.
 */
function WipCount({
  count,
  limit,
  canEdit,
  name,
  onSave,
}: {
  count: number;
  limit: number | null;
  canEdit: boolean;
  name: string;
  onSave: (limit: number | null) => void;
}) {
  const t = useTranslations('views');
  const [open, setOpen] = useState(false);
  const [text, setText] = useState('');
  const over = limit !== null && count > limit;
  const full = limit !== null && count === limit;
  const tone = over
    ? 'font-semibold text-danger'
    : full
      ? 'font-semibold text-warning'
      : 'font-normal';
  const shown = limit === null ? String(count) : `${count}/${limit}`;
  if (!canEdit)
    return (
      <span
        className={`ml-1 ${tone}`}
        title={limit === null ? undefined : t('wipTitle', { limit })}
      >
        {shown}
      </span>
    );
  return (
    <Popover
      isOpen={open}
      onOpenChange={(v) => {
        setOpen(v);
        if (v) setText(limit === null ? '' : String(limit));
      }}
    >
      <Button
        size="sm"
        variant="ghost"
        className={`ml-0.5 h-5 min-w-0 px-1 text-xs ${tone}`}
        aria-label={t('wipEdit', { name })}
        data-testid={`wip-${name}`}
      >
        {shown}
      </Button>
      <Popover.Content placement="bottom start" className="w-64">
        <Popover.Dialog>
          <Popover.Heading className="text-sm font-semibold normal-case tracking-normal text-foreground">
            {t('wipTitleFor', { name })}
          </Popover.Heading>
          <form
            className="mt-2 flex items-center gap-2 normal-case tracking-normal"
            onSubmit={(e) => {
              e.preventDefault();
              const n = Number.parseInt(text, 10);
              onSave(Number.isFinite(n) && n > 0 ? n : null);
              setOpen(false);
            }}
          >
            <Input
              type="number"
              min={1}
              max={1000}
              value={text}
              onChange={(e) => setText(e.target.value)}
              aria-label={t('wipLimit')}
              placeholder={t('wipNone')}
              data-testid="wip-input"
            />
            <Button type="submit" size="sm" data-testid="wip-save">
              {t('wipSave')}
            </Button>
          </form>
          <p className="mt-2 text-xs font-normal normal-case tracking-normal text-muted">
            {t('wipHint')}
          </p>
        </Popover.Dialog>
      </Popover.Content>
    </Popover>
  );
}
