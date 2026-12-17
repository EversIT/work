'use client';

import { Switch, Label, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { CalendarDays, ListTodo } from 'lucide-react';
import Link from 'next/link';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  createChecklistItem,
  createMyChecklist,
  getListMyChecklistsQueryKey,
  updateChecklistItem,
  useListMyChecklists,
  useListMyTasks,
} from '../../api/generated/checklists/checklists';
import type { TaskOut } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { dayOf, dueState, groupTasks } from '../../lib/checklists';
import { routes } from '../../lib/routes';
import { ChecklistCard, NewChecklist } from './checklist-card';

const GROUP_CLASS = {
  overdue: 'text-danger',
  today: 'text-accent',
  week: 'text-foreground',
  later: 'text-foreground',
  someday: 'text-muted',
  done: 'text-muted',
} as const;

/**
 * One's tasks, as a to-do app shows them: what is due when (one's own items and the checklist
 * items of issues given to one), a field to note something quickly, and one's own lists.
 */
export function TasksPage() {
  const t = useTranslations('checklists');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const [showDone, setShowDone] = useState(false);
  const tasks =
    body(useListMyTasks(showDone ? { include_done: true } : undefined).data) ??
    [];
  const lists = body(useListMyChecklists().data) ?? [];
  const [today] = useState(() => dayOf(new Date()));
  const [text, setText] = useState('');
  const [due, setDue] = useState('');
  const [target, setTarget] = useState('');
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  const refresh = () =>
    Promise.all([
      qc.invalidateQueries({ queryKey: ['/api/v1/me/tasks'] }),
      qc.invalidateQueries({ queryKey: getListMyChecklistsQueryKey() }),
      qc.invalidateQueries({ queryKey: ['/api/v1/cards'] }),
    ]);

  /** Noted quickly: into the chosen list, else the first one (made if there is none). */
  const quickAdd = async () => {
    const value = text.trim();
    if (!value) return;
    setText('');
    try {
      let listId: string | undefined = target || lists[0]?.id;
      if (!listId)
        listId = body(await createMyChecklist({ title: t('defaultList') }))?.id;
      if (listId)
        await createChecklistItem(listId, {
          text: value,
          due_date: due || null,
        });
      setDue('');
    } catch (e) {
      fail(e);
    }
    await refresh();
  };
  const tick = async (task: TaskOut, done: boolean) => {
    try {
      await updateChecklistItem(task.id, { done });
    } catch (e) {
      fail(e);
    }
    await refresh();
  };

  return (
    <div
      className="mx-auto flex max-w-6xl flex-col gap-6 p-6"
      data-testid="tasks-page"
    >
      <header className="flex items-center gap-3">
        <span className="flex size-10 items-center justify-center rounded-xl bg-accent-soft text-accent">
          <ListTodo size={20} />
        </span>
        <div>
          <h1 className="text-2xl font-bold text-foreground">{t('myTasks')}</h1>
          <p className="text-sm text-muted">{t('myTasksHelp')}</p>
        </div>
      </header>

      <div className="flex flex-wrap items-center gap-2 rounded-xl border border-separator bg-surface p-2 shadow-xs">
        <input
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && void quickAdd()}
          placeholder={t('quickAdd')}
          aria-label={t('quickAdd')}
          maxLength={1000}
          data-testid="quick-add"
          className="min-w-48 flex-1 bg-transparent px-2 py-1.5 text-sm focus:outline-none"
        />
        <label className="flex items-center gap-1 text-xs text-muted">
          <CalendarDays size={14} />
          <span className="sr-only">{t('setDue')}</span>
          <input
            type="date"
            value={due}
            onChange={(e) => setDue(e.target.value)}
            className="rounded-md bg-default px-1.5 py-1 text-xs text-foreground"
            data-testid="quick-add-due"
          />
        </label>
        {lists.length > 1 && (
          <select
            value={target}
            onChange={(e) => setTarget(e.target.value)}
            aria-label={t('intoList')}
            className="rounded-md bg-default px-1.5 py-1 text-xs"
          >
            {lists.map((l) => (
              <option key={l.id} value={l.id}>
                {l.title}
              </option>
            ))}
          </select>
        )}
      </div>

      <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
        <section aria-label={t('overview')} className="flex flex-col gap-4">
          <div className="flex items-center justify-between">
            <h2 className="text-base font-semibold">{t('overview')}</h2>
            <Switch isSelected={showDone} onChange={setShowDone}>
              <Switch.Content>
                <Switch.Control>
                  <Switch.Thumb />
                </Switch.Control>
                <Label className="text-xs">{t('showDone')}</Label>
              </Switch.Content>
            </Switch>
          </div>
          {tasks.length === 0 && (
            <p className="rounded-xl border border-dashed border-separator p-6 text-center text-sm text-muted">
              {t('nothingToDo')}
            </p>
          )}
          {groupTasks(tasks, today).map(({ group, tasks: items }) => (
            <div key={group} data-testid={`task-group-${group}`}>
              <h3
                className={`mb-1 text-xs font-semibold uppercase tracking-wide ${GROUP_CLASS[group]}`}
              >
                {t(`group.${group}`)}{' '}
                <span className="font-normal text-muted">{items.length}</span>
              </h3>
              <ul className="flex flex-col divide-y divide-separator rounded-xl border border-separator bg-surface">
                {items.map((task) => (
                  <TaskRow
                    key={task.id}
                    task={task}
                    today={today}
                    onTick={(d) => void tick(task, d)}
                  />
                ))}
              </ul>
            </div>
          ))}
        </section>

        <section aria-label={t('myLists')} className="flex flex-col gap-3">
          <div className="flex items-center justify-between">
            <h2 className="text-base font-semibold">{t('myLists')}</h2>
            <NewChecklist
              label={`+ ${t('newList')}`}
              onCreate={async (title) => {
                try {
                  await createMyChecklist({ title });
                } catch (e) {
                  fail(e);
                }
                await refresh();
              }}
            />
          </div>
          {lists.map((l) => (
            <ChecklistCard key={l.id} list={l} canWrite onChanged={refresh} />
          ))}
        </section>
      </div>
    </div>
  );
}

function TaskRow({
  task,
  today,
  onTick,
}: {
  task: TaskOut;
  today: string;
  onTick: (done: boolean) => void;
}) {
  const locale = useLocale();
  const due = dueState(task.due_date, today);
  return (
    <li className="flex items-center gap-3 px-3 py-2">
      <div className="min-w-0 flex-1">
        <label className="flex cursor-pointer items-center gap-3">
          <input
            type="checkbox"
            checked={task.done}
            onChange={(e) => onTick(e.target.checked)}
            data-testid={`task-${task.text}`}
            className="size-4 shrink-0 cursor-pointer accent-(--accent)"
          />
          <span
            className={`text-sm ${task.done ? 'text-muted line-through' : ''}`}
          >
            {task.text}
          </span>
        </label>
        <p className="truncate pl-7 text-xs text-muted">
          {task.card_key ? (
            <Link
              href={routes.browse(task.card_key)}
              className="hover:text-accent hover:underline"
            >
              {task.card_key} · {task.card_title}
            </Link>
          ) : (
            task.checklist_title
          )}
        </p>
      </div>
      {task.due_date && (
        <span
          className={`rounded-md px-1.5 py-0.5 text-xs whitespace-nowrap ${
            task.done
              ? 'bg-default text-muted'
              : due === 'overdue'
                ? 'bg-danger-soft text-danger'
                : due === 'today'
                  ? 'bg-accent-soft text-accent'
                  : 'bg-default text-foreground'
          }`}
        >
          {new Date(`${task.due_date}T00:00:00`).toLocaleDateString(locale, {
            weekday: 'short',
            day: 'numeric',
            month: 'short',
          })}
        </span>
      )}
    </li>
  );
}
