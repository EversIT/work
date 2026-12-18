'use client';

import {
  Button,
  Input,
  Popover,
  ProgressBar,
  TextArea,
  toast,
} from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Clock, Pencil, Plus, Trash2 } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  addWorklog,
  deleteWorklog,
  getGetCardTimeQueryKey,
  putCardEstimate,
  useGetCardTime,
} from '../../api/generated/cards/cards';
import type { TimeOut } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDuration, parseDuration } from '../../lib/duration';
import { formatDate } from '../../lib/format';
import { Panel } from '../ui/settings';

const cached = <T,>(data: T) => ({
  status: 200 as const,
  data,
  headers: new Headers(),
});

/**
 * Time tracking of an issue like Jira's: the estimate, what is left, the work logged so far as a
 * bar, and a list of worklogs. Time is typed as `2h 30m` (a day is 8 hours).
 */
export function TimeTracking({
  cardId,
  canWrite,
  meId,
}: {
  cardId: string;
  canWrite: boolean;
  meId?: string;
}) {
  const t = useTranslations('time');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const time = body(useGetCardTime(cardId).data);
  const [showAll, setShowAll] = useState(false);
  if (!time) return null;
  const store = (next: TimeOut | undefined) => {
    if (next) qc.setQueryData(getGetCardTimeQueryKey(cardId), cached(next));
  };
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));

  const spent = time.spent_minutes;
  const remaining = time.remaining_minutes;
  const original = time.original_minutes;
  const total = spent + (remaining ?? 0);
  const percent = total > 0 ? Math.min(100, (spent / total) * 100) : 0;
  const empty = original == null && remaining == null && spent === 0;
  const logs = showAll ? time.worklogs : time.worklogs.slice(0, 4);

  return (
    <Panel testId="issue-time">
      <Panel.Header className="py-3">
        <Panel.Title>{t('title')}</Panel.Title>
        {canWrite && (
          <div className="flex items-center gap-1">
            <EstimatePopover
              original={original}
              remaining={remaining}
              onSave={async (o, r) => {
                try {
                  store(
                    body(
                      await putCardEstimate(cardId, {
                        original_minutes: o,
                        remaining_minutes: r,
                      }),
                    ),
                  );
                  return true;
                } catch (e) {
                  fail(e);
                  return false;
                }
              }}
            />
            <LogWorkPopover
              remaining={remaining}
              onSave={async (b) => {
                try {
                  store(body(await addWorklog(cardId, b)));
                  return true;
                } catch (e) {
                  fail(e);
                  return false;
                }
              }}
            />
          </div>
        )}
      </Panel.Header>
      <div className="flex flex-col gap-3 px-5 py-4">
        {empty ? (
          <p className="text-sm text-muted">{t('empty')}</p>
        ) : (
          <>
            <ProgressBar
              aria-label={t('progress')}
              value={percent}
              size="sm"
              data-testid="time-progress"
            >
              <ProgressBar.Track>
                <ProgressBar.Fill />
              </ProgressBar.Track>
            </ProgressBar>
            <dl className="grid grid-cols-3 gap-2 text-xs">
              <Figure label={t('estimated')} value={original} />
              <Figure label={t('spent')} value={spent} always />
              <Figure label={t('remaining')} value={remaining} />
            </dl>
          </>
        )}
        {logs.length > 0 && (
          <ul
            className="flex flex-col gap-2 border-t border-separator pt-3"
            data-testid="worklogs"
          >
            {logs.map((w) => (
              <li key={w.id} className="group flex items-start gap-2 text-sm">
                <Clock
                  size={14}
                  className="mt-0.5 shrink-0 text-muted"
                  aria-hidden
                />
                <div className="min-w-0 flex-1">
                  <p>
                    <span className="font-medium">
                      {formatDuration(w.minutes)}
                    </span>{' '}
                    <span className="text-muted">
                      {w.author_name ?? '—'} ·{' '}
                      {formatDate(w.started_on, locale)}
                    </span>
                  </p>
                  {w.comment && (
                    <p className="break-words text-muted">{w.comment}</p>
                  )}
                </div>
                {canWrite && (!meId || w.author_id === meId) && (
                  <button
                    type="button"
                    aria-label={t('delete')}
                    onClick={async () => {
                      try {
                        store(body(await deleteWorklog(w.id)));
                      } catch (e) {
                        fail(e);
                      }
                    }}
                    className="rounded-md p-1 text-muted opacity-0 transition group-hover:opacity-100 hover:bg-default focus-visible:opacity-100"
                  >
                    <Trash2 size={13} />
                  </button>
                )}
              </li>
            ))}
          </ul>
        )}
        {time.worklogs.length > 4 && (
          <Button
            size="sm"
            variant="ghost"
            className="self-start"
            onPress={() => setShowAll((v) => !v)}
          >
            {showAll
              ? t('showLess')
              : t('showAll', { n: time.worklogs.length })}
          </Button>
        )}
      </div>
    </Panel>
  );
}

function Figure({
  label,
  value,
  always,
}: {
  label: string;
  value: number | null | undefined;
  always?: boolean;
}) {
  return (
    <div className="min-w-0">
      <dt className="truncate text-muted">{label}</dt>
      <dd className="text-sm font-semibold">
        {value == null && !always ? '—' : formatDuration(value ?? 0)}
      </dd>
    </div>
  );
}

function EstimatePopover({
  original,
  remaining,
  onSave,
}: {
  original: number | null | undefined;
  remaining: number | null | undefined;
  onSave: (o: number | null, r: number | null) => Promise<boolean>;
}) {
  const t = useTranslations('time');
  const [open, setOpen] = useState(false);
  const [o, setO] = useState('');
  const [r, setR] = useState('');
  const [bad, setBad] = useState(false);
  const read = (text: string): number | null | undefined =>
    text.trim() === '' ? null : (parseDuration(text) ?? undefined);
  return (
    <Popover
      isOpen={open}
      onOpenChange={(v) => {
        setOpen(v);
        if (v) {
          setO(original != null ? formatDuration(original) : '');
          setR(remaining != null ? formatDuration(remaining) : '');
          setBad(false);
        }
      }}
    >
      <Button
        size="sm"
        variant="ghost"
        isIconOnly
        aria-label={t('editEstimate')}
        data-testid="time-estimate"
      >
        <Pencil size={14} />
      </Button>
      <Popover.Content placement="bottom end" className="w-72">
        <Popover.Dialog>
          <Popover.Heading className="text-sm font-semibold">
            {t('editEstimate')}
          </Popover.Heading>
          <form
            className="mt-3 flex flex-col gap-3"
            onSubmit={async (e) => {
              e.preventDefault();
              const ov = read(o);
              const rv = read(r);
              if (ov === undefined || rv === undefined) return setBad(true);
              if (await onSave(ov, rv)) setOpen(false);
            }}
          >
            <label className="flex flex-col gap-1 text-xs text-muted">
              {t('estimated')}
              <Input
                value={o}
                onChange={(e) => setO(e.target.value)}
                placeholder="2d 4h"
                data-testid="time-original-input"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs text-muted">
              {t('remaining')}
              <Input
                value={r}
                onChange={(e) => setR(e.target.value)}
                placeholder="1d"
                data-testid="time-remaining-input"
              />
            </label>
            <p
              className={`text-xs ${bad ? 'text-danger' : 'text-muted'}`}
              role={bad ? 'alert' : undefined}
            >
              {bad ? t('badTime') : t('timeHint')}
            </p>
            <Button type="submit" size="sm" data-testid="time-estimate-save">
              {t('save')}
            </Button>
          </form>
        </Popover.Dialog>
      </Popover.Content>
    </Popover>
  );
}

function LogWorkPopover({
  remaining,
  onSave,
}: {
  remaining: number | null | undefined;
  onSave: (b: {
    minutes: number;
    started_on: string;
    comment: string;
    remaining_minutes?: number;
  }) => Promise<boolean>;
}) {
  const t = useTranslations('time');
  const today = () => new Date().toISOString().slice(0, 10);
  const [open, setOpen] = useState(false);
  const [spent, setSpent] = useState('');
  const [day, setDay] = useState(today());
  const [left, setLeft] = useState('');
  const [comment, setComment] = useState('');
  const [bad, setBad] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <Popover
      isOpen={open}
      onOpenChange={(v) => {
        setOpen(v);
        if (v) {
          setSpent('');
          setDay(today());
          setLeft('');
          setComment('');
          setBad(false);
        }
      }}
    >
      <Button size="sm" variant="secondary" data-testid="log-work">
        <Plus size={14} />
        {t('logWork')}
      </Button>
      <Popover.Content placement="bottom end" className="w-80">
        <Popover.Dialog>
          <Popover.Heading className="text-sm font-semibold">
            {t('logWork')}
          </Popover.Heading>
          <form
            className="mt-3 flex flex-col gap-3"
            onSubmit={async (e) => {
              e.preventDefault();
              const minutes = parseDuration(spent);
              const rest = left.trim() === '' ? undefined : parseDuration(left);
              if (!minutes || rest === null) return setBad(true);
              setBusy(true);
              const done = await onSave({
                minutes,
                started_on: day,
                comment,
                ...(rest === undefined ? {} : { remaining_minutes: rest }),
              });
              setBusy(false);
              if (done) setOpen(false);
            }}
          >
            <label className="flex flex-col gap-1 text-xs text-muted">
              {t('timeSpent')}
              <Input
                ref={(el: HTMLInputElement | null) => el?.focus()}
                value={spent}
                onChange={(e) => setSpent(e.target.value)}
                placeholder="2h 30m"
                data-testid="worklog-spent"
              />
            </label>
            <label className="flex flex-col gap-1 text-xs text-muted">
              {t('date')}
              <Input
                type="date"
                value={day}
                onChange={(e) => setDay(e.target.value)}
              />
            </label>
            {remaining != null && (
              <label className="flex flex-col gap-1 text-xs text-muted">
                {t('remainingAfter')}
                <Input
                  value={left}
                  onChange={(e) => setLeft(e.target.value)}
                  placeholder={t('automatic')}
                />
              </label>
            )}
            <label className="flex flex-col gap-1 text-xs text-muted">
              {t('comment')}
              <TextArea
                rows={2}
                value={comment}
                onChange={(e) => setComment(e.target.value)}
                maxLength={1000}
              />
            </label>
            <p
              className={`text-xs ${bad ? 'text-danger' : 'text-muted'}`}
              role={bad ? 'alert' : undefined}
            >
              {bad ? t('badTime') : t('timeHint')}
            </p>
            <Button
              type="submit"
              size="sm"
              isPending={busy}
              data-testid="worklog-save"
            >
              {t('log')}
            </Button>
          </form>
        </Popover.Dialog>
      </Popover.Content>
    </Popover>
  );
}
