'use client';

import { Button, Dropdown, toast } from '@heroui/react';
import {
  CalendarDays,
  Eye,
  EyeOff,
  GripVertical,
  MoreHorizontal,
  Trash2,
  UserRound,
  X,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useEffect, useRef, useState } from 'react';
import {
  createChecklistItem,
  deleteChecklist,
  deleteChecklistItem,
  reorderChecklistItems,
  updateChecklist,
  updateChecklistItem,
} from '../../api/generated/checklists/checklists';
import type { ChecklistItemOut, ChecklistOut } from '../../api/generated/model';
import { errorKind, serverMessage } from '../../lib/api';
import { dayOf, dueState, moveItem, progress } from '../../lib/checklists';
import { fullName } from '../../lib/format';
import { UserAvatar } from '../shell/user-avatar';
import { confirmAction } from '../ui/confirm-bar';

export type Person = { user_id: string; first_name: string; last_name: string };

const DUE_CLASS = {
  overdue: 'bg-danger-soft text-danger',
  today: 'bg-accent-soft text-accent',
  week: 'bg-default text-foreground',
  later: 'bg-default text-muted',
} as const;

/**
 * One checklist: its items with a tick, a due date and someone to do them (on an issue), a bar
 * showing how far it is, and a field to add the next item that stays open for more. Items are
 * dragged into order; ticked ones can be hidden.
 */
export function ChecklistCard({
  list,
  people,
  canWrite,
  onChanged,
}: {
  list: ChecklistOut;
  /** Who items can be given to; none on one's own lists. */
  people?: Person[];
  canWrite: boolean;
  /** After a change: the caller fetches again. */
  onChanged: () => Promise<unknown> | void;
}) {
  const t = useTranslations('checklists');
  const te = useTranslations('errors');
  const [items, setItems] = useState(list.items);
  const [hideDone, setHideDone] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [draft, setDraft] = useState('');
  const [dragged, setDragged] = useState<string | null>(null);
  const [before, setBefore] = useState<string | null | undefined>(undefined);
  // The server's copy wins whenever it changes.
  const [seen, setSeen] = useState(list.items);
  if (seen !== list.items) {
    setSeen(list.items);
    setItems(list.items);
  }
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  const run = async (work: () => Promise<unknown>) => {
    try {
      await work();
    } catch (e) {
      fail(e);
    }
    await onChanged();
  };
  const p = progress(items);
  const shown = hideDone ? items.filter((i) => !i.done) : items;

  const patch = (item: ChecklistItemOut, data: Record<string, unknown>) => {
    // At once on screen; the server follows.
    setItems((all) =>
      all.map((i) => (i.id === item.id ? { ...i, ...data } : i)),
    );
    void run(() => updateChecklistItem(item.id, data));
  };
  const add = async () => {
    const text = draft.trim();
    if (!text) return;
    setDraft('');
    await run(() => createChecklistItem(list.id, { text }));
  };
  const drop = () => {
    const id = dragged;
    const at = before;
    setDragged(null);
    setBefore(undefined);
    if (!id || at === undefined || at === id) return;
    const ids = moveItem(
      items.map((i) => i.id),
      id,
      at,
    );
    setItems(ids.map((x) => items.find((i) => i.id === x)!));
    void run(() => reorderChecklistItems(list.id, { ids }));
  };

  return (
    <section
      className="rounded-xl border border-separator bg-surface p-3"
      data-testid={`checklist-${list.title}`}
      aria-label={list.title}
    >
      <header className="mb-2 flex items-center gap-2">
        {renaming ? (
          <InlineText
            label={t('title')}
            initial={list.title}
            onDone={(v) => {
              setRenaming(false);
              if (v && v !== list.title)
                void run(() => updateChecklist(list.id, { title: v }));
            }}
          />
        ) : (
          <button
            type="button"
            className="min-w-0 flex-1 truncate text-left text-sm font-semibold disabled:cursor-default"
            onClick={() => setRenaming(true)}
            disabled={!canWrite}
            title={canWrite ? t('rename') : undefined}
          >
            {list.title}
          </button>
        )}
        <span
          className="text-xs tabular-nums text-muted"
          data-testid="checklist-progress"
        >
          {p.done}/{p.total}
        </span>
        <Dropdown>
          <Dropdown.Trigger
            aria-label={t('menu', { name: list.title })}
            className="rounded-md p-1 text-muted hover:bg-default hover:text-foreground"
          >
            <MoreHorizontal size={16} />
          </Dropdown.Trigger>
          <Dropdown.Popover>
            <Dropdown.Menu
              aria-label={t('menu', { name: list.title })}
              disabledKeys={canWrite ? [] : ['rename', 'delete']}
              onAction={async (k) => {
                if (k === 'hide') setHideDone((h) => !h);
                if (k === 'rename') setRenaming(true);
                if (
                  k === 'delete' &&
                  (await confirmAction(
                    t('deleteQuestion', { name: list.title }),
                    {
                      action: t('delete'),
                    },
                  ))
                )
                  void run(() => deleteChecklist(list.id));
              }}
            >
              <Dropdown.Item id="hide" textValue={t('hideDone')}>
                {hideDone ? <Eye size={14} /> : <EyeOff size={14} />}
                {hideDone ? t('showDone') : t('hideDone')}
              </Dropdown.Item>
              <Dropdown.Item id="rename" textValue={t('rename')}>
                {t('rename')}
              </Dropdown.Item>
              <Dropdown.Item
                id="delete"
                textValue={t('delete')}
                className="text-danger"
              >
                <Trash2 size={14} />
                {t('delete')}
              </Dropdown.Item>
            </Dropdown.Menu>
          </Dropdown.Popover>
        </Dropdown>
      </header>
      {p.total > 0 && (
        <div
          aria-hidden
          className="mb-2 h-1.5 overflow-hidden rounded-full bg-default"
        >
          <div
            className={`h-full rounded-full transition-[width] duration-300 ${p.percent === 100 ? 'bg-success' : 'bg-accent'}`}
            style={{ width: `${p.percent}%` }}
          />
        </div>
      )}
      <ul className="flex flex-col">
        {shown.map((item) => (
          <li key={item.id}>
            <div
              className={`${dragged === item.id ? 'opacity-40' : ''} ${before === item.id && dragged !== item.id ? 'border-t-2 border-accent' : 'border-t-2 border-transparent'}`}
              onDragOver={(e) => {
                if (!dragged) return;
                e.preventDefault();
                const r = e.currentTarget.getBoundingClientRect();
                const after = e.clientY > r.top + r.height / 2;
                const idx = shown.findIndex((i) => i.id === item.id);
                setBefore(after ? (shown[idx + 1]?.id ?? null) : item.id);
              }}
              onDrop={(e) => {
                e.preventDefault();
                drop();
              }}
            >
              <Item
                item={item}
                people={people}
                canWrite={canWrite}
                onPatch={(data) => patch(item, data)}
                onDelete={() => {
                  setItems((all) => all.filter((i) => i.id !== item.id));
                  void run(() => deleteChecklistItem(item.id));
                }}
                onDragStart={() => setDragged(item.id)}
                onDragEnd={() => {
                  setDragged(null);
                  setBefore(undefined);
                }}
              />
            </div>
          </li>
        ))}
        {dragged && (
          <li aria-hidden>
            <div
              className={`h-3 ${before === null ? 'border-t-2 border-accent' : ''}`}
              onDragOver={(e) => {
                e.preventDefault();
                setBefore(null);
              }}
              onDrop={(e) => {
                e.preventDefault();
                drop();
              }}
            />
          </li>
        )}
      </ul>
      {hideDone && p.done > 0 && (
        <p className="px-1 pt-1 text-xs text-muted">
          {t('hiddenDone', { count: p.done })}
        </p>
      )}
      {canWrite && (
        <input
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void add();
            if (e.key === 'Escape') setDraft('');
          }}
          maxLength={1000}
          placeholder={t('addItem')}
          aria-label={t('addItem')}
          data-testid="checklist-add"
          className="mt-1 w-full rounded-lg border border-transparent bg-transparent px-2 py-1.5 text-sm placeholder:text-muted hover:border-separator focus:border-accent focus:outline-none"
        />
      )}
    </section>
  );
}

function Item({
  item,
  people,
  canWrite,
  onPatch,
  onDelete,
  onDragStart,
  onDragEnd,
}: {
  item: ChecklistItemOut;
  people?: Person[];
  canWrite: boolean;
  onPatch: (data: Record<string, unknown>) => void;
  onDelete: () => void;
  onDragStart: () => void;
  onDragEnd: () => void;
}) {
  const t = useTranslations('checklists');
  const locale = useLocale();
  const [editing, setEditing] = useState(false);
  const [today] = useState(() => dayOf(new Date()));
  const due = dueState(item.due_date, today);
  const assignee = people?.find((p) => p.user_id === item.assignee_id);
  const dateInput = useRef<HTMLInputElement>(null);

  return (
    <div className="group flex items-center gap-2 rounded-lg px-1 py-1 hover:bg-default/60">
      {canWrite && (
        <button
          type="button"
          draggable
          tabIndex={-1}
          aria-label={t('drag')}
          className="cursor-grab text-muted opacity-0 group-hover:opacity-100"
          onDragStart={(e) => {
            const row = e.currentTarget.closest('li');
            if (row) e.dataTransfer.setDragImage(row, 12, 12);
            e.dataTransfer.effectAllowed = 'move';
            onDragStart();
          }}
          onDragEnd={onDragEnd}
        >
          <GripVertical size={14} />
        </button>
      )}
      <input
        type="checkbox"
        checked={item.done}
        disabled={!canWrite}
        onChange={(e) => onPatch({ done: e.target.checked })}
        aria-label={item.text}
        data-testid={`checklist-item-${item.text}`}
        className="size-4 shrink-0 cursor-pointer accent-(--accent)"
      />
      {editing ? (
        <InlineText
          label={t('itemText')}
          initial={item.text}
          onDone={(v) => {
            setEditing(false);
            if (v && v !== item.text) onPatch({ text: v });
          }}
        />
      ) : (
        <button
          type="button"
          onClick={() => canWrite && setEditing(true)}
          className={`min-w-0 flex-1 text-left text-sm break-words ${item.done ? 'text-muted line-through' : ''}`}
        >
          {item.text}
        </button>
      )}
      {/* A due date: a chip when set, else a calendar that shows on hover. */}
      <span className="relative flex items-center">
        {item.due_date ? (
          <button
            type="button"
            disabled={!canWrite}
            onClick={() => dateInput.current?.showPicker?.()}
            className={`rounded-md px-1.5 py-0.5 text-xs whitespace-nowrap ${item.done ? 'bg-default text-muted' : DUE_CLASS[due!]}`}
            data-testid="checklist-due"
          >
            {new Date(`${item.due_date}T00:00:00`).toLocaleDateString(locale, {
              day: 'numeric',
              month: 'short',
            })}
          </button>
        ) : (
          canWrite && (
            <button
              type="button"
              onClick={() => dateInput.current?.showPicker?.()}
              aria-label={t('setDue')}
              title={t('setDue')}
              className="rounded-md p-1 text-muted opacity-0 group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100"
            >
              <CalendarDays size={14} />
            </button>
          )
        )}
        <input
          ref={dateInput}
          type="date"
          tabIndex={-1}
          aria-label={t('setDue')}
          value={item.due_date ?? ''}
          onChange={(e) => onPatch({ due_date: e.target.value || null })}
          className="pointer-events-none absolute inset-0 opacity-0"
        />
      </span>
      {people && (
        <Dropdown>
          <Dropdown.Trigger
            isDisabled={!canWrite}
            aria-label={assignee ? fullName(assignee) : t('assign')}
            className={`rounded-full ${assignee ? '' : 'p-1 text-muted opacity-0 group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100'}`}
          >
            {assignee ? (
              <UserAvatar user={assignee} size="sm" />
            ) : (
              <UserRound size={14} />
            )}
          </Dropdown.Trigger>
          <Dropdown.Popover>
            <Dropdown.Menu
              aria-label={t('assign')}
              onAction={(k) =>
                onPatch({ assignee_id: k === 'none' ? null : String(k) })
              }
            >
              <>
                {people.map((p) => (
                  <Dropdown.Item
                    key={p.user_id}
                    id={p.user_id}
                    textValue={fullName(p)}
                  >
                    <UserAvatar user={p} size="sm" />
                    {fullName(p)}
                  </Dropdown.Item>
                ))}
                <Dropdown.Item id="none" textValue={t('unassign')}>
                  {t('unassign')}
                </Dropdown.Item>
              </>
            </Dropdown.Menu>
          </Dropdown.Popover>
        </Dropdown>
      )}
      {canWrite && (
        <button
          type="button"
          onClick={onDelete}
          aria-label={t('deleteItem', { text: item.text })}
          className="rounded-md p-1 text-muted opacity-0 group-hover:opacity-100 hover:text-danger focus-visible:opacity-100"
        >
          <X size={14} />
        </button>
      )}
    </div>
  );
}

/** Text typed in place: Enter keeps it, Escape leaves it as it was. */
export function InlineText({
  label,
  initial,
  onDone,
}: {
  label: string;
  initial: string;
  onDone: (value: string | null) => void;
}) {
  const [value, setValue] = useState(initial);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);
  return (
    <input
      ref={input}
      value={value}
      aria-label={label}
      maxLength={1000}
      onChange={(e) => setValue(e.target.value)}
      onKeyDown={(e) => {
        if (e.key === 'Enter') onDone(value.trim() || null);
        if (e.key === 'Escape') onDone(null);
      }}
      onBlur={() => onDone(value.trim() || null)}
      className="min-w-0 flex-1 rounded-md border border-accent bg-transparent px-1.5 py-0.5 text-sm focus:outline-none"
    />
  );
}

/** "+ Checklist": names a new list in place. */
export function NewChecklist({
  onCreate,
  label,
}: {
  onCreate: (title: string) => Promise<unknown>;
  label: string;
}) {
  const t = useTranslations('checklists');
  const [open, setOpen] = useState(false);
  return open ? (
    <div className="flex items-center gap-2 rounded-xl border border-separator p-2">
      <InlineText
        label={t('title')}
        initial={t('defaultTitle')}
        onDone={(v) => {
          setOpen(false);
          if (v) void onCreate(v);
        }}
      />
    </div>
  ) : (
    <Button
      size="sm"
      variant="ghost"
      onPress={() => setOpen(true)}
      data-testid="new-checklist"
    >
      {label}
    </Button>
  );
}
