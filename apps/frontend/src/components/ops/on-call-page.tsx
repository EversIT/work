'use client';

import { Button, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ChevronLeft,
  ChevronRight,
  Settings,
  Trash2,
  UserRound,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useEffect, useMemo, useState } from 'react';
import {
  createOpsOverride,
  deleteOpsOverride,
  useGetOpsScheduleTimeline,
  useListOpsSchedules,
} from '../../api/generated/operations/operations';
import type { ScheduleOut, Shift } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { UserAvatar } from '../shell/user-avatar';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { EmptyState } from '../ui/page';
import { Panel } from '../ui/settings';
import {
  fromLocalInput,
  personStyle,
  toLocalInput,
  useOpsRole,
  usePeopleById,
} from './ops-common';
import { LoadError } from './ops-ui';

const DAYS = 14;
const DAY_MS = 24 * 60 * 60 * 1000;

function startOfDay(d: Date): Date {
  const x = new Date(d);
  x.setHours(0, 0, 0, 0);
  return x;
}

/**
 * Who is on call: for every schedule the people on call now and when that changes,
 * then two weeks of shifts, one bar per day. Members can stand in for someone (an override).
 */
export function OnCallPage() {
  const t = useTranslations('opsSetup.oncall');
  const { workspaceId, workspace } = useWorkspaceCtx();
  const { isAdmin } = useOpsRole();
  const res = useListOpsSchedules(workspaceId);
  const schedules = body(res.data);
  const [from, setFrom] = useState(() => startOfDay(new Date()));
  const to = new Date(from.getTime() + DAYS * DAY_MS);
  const locale = useLocale();
  const range = `${from.toLocaleDateString(locale, { day: 'numeric', month: 'short' })} – ${new Date(
    to.getTime() - 1,
  ).toLocaleDateString(locale, {
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  })}`;

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-6 px-4 py-6 md:px-8">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="text-2xl font-semibold text-foreground">
            {t('title')}
          </h1>
          <p className="text-sm text-muted">{t('subtitle')}</p>
        </div>
        {isAdmin && workspace && (
          <Link
            href={routes.opsSettings(workspace.key_prefix, 'schedules')}
            className="inline-flex items-center gap-1.5 text-sm text-accent hover:underline"
            data-testid="oncall-manage"
          >
            <Settings size={14} />
            {t('manage')}
          </Link>
        )}
      </header>

      {res.isError && (
        <LoadError error={res.error} onRetry={() => void res.refetch()} />
      )}

      {schedules && schedules.length === 0 && (
        <EmptyState testId="oncall-empty">
          <span className="block font-medium text-foreground">
            {t('empty')}
          </span>
          {t('emptyHint')}
        </EmptyState>
      )}

      {schedules && schedules.length > 0 && (
        <>
          <section
            className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3"
            data-testid="oncall-now"
          >
            {schedules.map((s) => (
              <NowCard key={s.id} schedule={s} />
            ))}
          </section>

          <div className="flex items-center justify-between gap-2">
            <h2 className="text-base font-semibold text-foreground">
              {t('timeline')}
            </h2>
            <div className="flex items-center gap-1">
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('previous')}
                onPress={() =>
                  setFrom(new Date(from.getTime() - DAYS * DAY_MS))
                }
              >
                <ChevronLeft size={16} />
              </Button>
              <Button
                size="sm"
                variant="tertiary"
                onPress={() => setFrom(startOfDay(new Date()))}
              >
                {t('today')}
              </Button>
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('next')}
                onPress={() =>
                  setFrom(new Date(from.getTime() + DAYS * DAY_MS))
                }
              >
                <ChevronRight size={16} />
              </Button>
              <span className="ml-2 text-sm text-muted">{range}</span>
            </div>
          </div>
          {schedules.map((s) => (
            <ScheduleTimeline key={s.id} schedule={s} from={from} to={to} />
          ))}
        </>
      )}
    </div>
  );
}

function NowCard({ schedule }: { schedule: ScheduleOut }) {
  const t = useTranslations('opsSetup.oncall');
  const locale = useLocale();
  const { byId, name } = usePeopleById();
  return (
    <Panel testId={`oncall-card-${schedule.name}`}>
      <div className="flex flex-col gap-3 p-4">
        <p className="text-sm font-semibold text-foreground">{schedule.name}</p>
        {schedule.on_call.length === 0 ? (
          <p className="text-sm text-warning">{t('nobody')}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {schedule.on_call.map((u) => {
              const m = byId.get(u);
              return (
                <li key={u} className="flex items-center gap-2 text-sm">
                  {m ? (
                    <UserAvatar user={m} />
                  ) : (
                    <UserRound size={18} className="text-muted" />
                  )}
                  <span className="font-medium text-foreground">{name(u)}</span>
                </li>
              );
            })}
          </ul>
        )}
        {schedule.next_handover && (
          <p className="text-xs text-muted">
            {t('handover', {
              when: new Date(schedule.next_handover).toLocaleString(locale, {
                weekday: 'short',
                day: 'numeric',
                month: 'short',
                hour: '2-digit',
                minute: '2-digit',
              }),
            })}
          </p>
        )}
      </div>
    </Panel>
  );
}

/** The shifts of one schedule, cut into days: one horizontal bar per day, 00:00 to 24:00. */
function ScheduleTimeline({
  schedule,
  from,
  to,
}: {
  schedule: ScheduleOut;
  from: Date;
  to: Date;
}) {
  const t = useTranslations('opsSetup.oncall');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const { canAct } = useOpsRole();
  const { members, name } = usePeopleById();
  // The window the override dialog proposes, chosen when it opens.
  const [takingOver, setTakingOver] = useState<{
    from: string;
    to: string;
  } | null>(null);
  const [who, setWho] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const timeline = useGetOpsScheduleTimeline(schedule.id, {
    from: from.toISOString(),
    to: to.toISOString(),
  }).data;
  const shifts = useMemo(() => body(timeline) ?? [], [timeline]);

  const days = useMemo(
    () =>
      Array.from(
        { length: Math.round((to.getTime() - from.getTime()) / DAY_MS) },
        (_, i) => {
          const start = new Date(from.getTime() + i * DAY_MS);
          const end = new Date(start.getTime() + DAY_MS);
          return { start, end, parts: clip(shifts, start, end) };
        },
      ),
    [shifts, from, to],
  );
  const now = useNow();
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));

  return (
    <Panel testId={`timeline-${schedule.name}`}>
      <Panel.Header className="py-3">
        <Panel.Title>{schedule.name}</Panel.Title>
        {canAct && (
          <Button
            size="sm"
            variant="secondary"
            onPress={() => {
              setWho(null);
              setError(null);
              const start = new Date();
              setTakingOver({
                from: toLocalInput(start),
                to: toLocalInput(
                  new Date(start.getTime() + 8 * 60 * 60 * 1000),
                ),
              });
            }}
            data-testid="take-over"
          >
            {t('takeOver')}
          </Button>
        )}
      </Panel.Header>
      <ul className="flex flex-col gap-1 p-4">
        {days.map((d) => {
          const today = d.start.getTime() <= now && now < d.end.getTime();
          return (
            <li
              key={d.start.toISOString()}
              className="grid grid-cols-[6.5rem_1fr] items-center gap-2"
            >
              <span
                className={`text-xs ${today ? 'font-semibold text-accent' : 'text-muted'}`}
              >
                {d.start.toLocaleDateString(locale, {
                  weekday: 'short',
                  day: 'numeric',
                  month: 'short',
                })}
              </span>
              <div className="relative h-7 overflow-hidden rounded-md bg-default">
                {d.parts.map((p) => (
                  <div
                    key={`${p.start}-${p.users.join()}`}
                    className={`absolute inset-y-0 flex items-center overflow-hidden px-1.5 text-[11px] font-medium ${
                      p.overridden ? 'ring-2 ring-inset ring-warning' : ''
                    }`}
                    style={{
                      left: `${p.left}%`,
                      width: `${p.width}%`,
                      ...(p.users[0] ? personStyle(p.users[0]) : {}),
                    }}
                    title={`${p.users.map(name).join(', ') || t('nobody')} · ${p.label}${
                      p.overridden ? ` · ${t('override')}` : ''
                    }`}
                  >
                    <span className="truncate">
                      {p.users.length ? p.users.map(name).join(', ') : '—'}
                    </span>
                  </div>
                ))}
                {today && (
                  <div
                    aria-hidden
                    className="absolute inset-y-0 w-0.5 bg-danger"
                    style={{
                      left: `${((now - d.start.getTime()) / DAY_MS) * 100}%`,
                    }}
                  />
                )}
              </div>
            </li>
          );
        })}
      </ul>

      {schedule.overrides.length > 0 && (
        <div className="border-t border-separator px-4 py-3">
          <p className="mb-2 text-xs font-semibold uppercase tracking-wide text-muted">
            {t('overrides')}
          </p>
          <ul className="flex flex-col gap-1.5" data-testid="override-list">
            {schedule.overrides.map((o) => (
              <li key={o.id} className="flex items-center gap-2 text-sm">
                <span className="font-medium text-foreground">
                  {name(o.user_id)}
                </span>
                <span className="text-muted">
                  {new Date(o.starts_at).toLocaleString(locale, {
                    dateStyle: 'medium',
                    timeStyle: 'short',
                  })}{' '}
                  –{' '}
                  {new Date(o.ends_at).toLocaleString(locale, {
                    dateStyle: 'medium',
                    timeStyle: 'short',
                  })}
                </span>
                {canAct && (
                  <Button
                    isIconOnly
                    size="sm"
                    variant="ghost"
                    className="ml-auto"
                    aria-label={t('removeOverride')}
                    onPress={async () => {
                      try {
                        await deleteOpsOverride(o.id);
                        await qc.invalidateQueries();
                      } catch (e) {
                        fail(e);
                      }
                    }}
                  >
                    <Trash2 size={14} />
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}

      {takingOver && (
        <FormDialog
          isOpen
          onClose={() => setTakingOver(null)}
          title={t('takeOverTitle', { schedule: schedule.name })}
          submitLabel={t('takeOver')}
          isPending={pending}
          error={error}
          onSubmit={async (f) => {
            const starts = fromLocalInput(String(f.get('from') ?? ''));
            const ends = fromLocalInput(String(f.get('to') ?? ''));
            if (!who || !starts || !ends) {
              setError(t('takeOverIncomplete'));
              return;
            }
            setPending(true);
            setError(null);
            try {
              await createOpsOverride(schedule.id, {
                user_id: who,
                starts_at: starts,
                ends_at: ends,
              });
              await qc.invalidateQueries();
              setTakingOver(null);
              toast.success(t('takenOver'));
            } catch (e) {
              setError(serverMessage(e) ?? te(errorKind(e)));
            } finally {
              setPending(false);
            }
          }}
        >
          <SimpleSelect
            label={t('who')}
            value={who}
            onChange={setWho}
            options={members
              .filter((m) => m.role !== 'viewer')
              .map((m) => ({ value: m.user_id, label: name(m.user_id) }))}
            testId="override-user"
          />
          <DateTimeField
            label={t('from')}
            name="from"
            defaultValue={takingOver.from}
          />
          <DateTimeField
            label={t('to')}
            name="to"
            defaultValue={takingOver.to}
          />
        </FormDialog>
      )}
    </Panel>
  );
}

/** The time now, moving on every minute (for the "now" line of the timeline). */
function useNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 60_000);
    return () => clearInterval(id);
  }, []);
  return now;
}

/** A local date and time, in a form (`name`) or controlled (`value`). */
export function DateTimeField({
  label,
  name,
  defaultValue,
  value,
  onChange,
  required = true,
}: {
  label: string;
  name?: string;
  defaultValue?: string;
  value?: string;
  onChange?: (v: string) => void;
  required?: boolean;
}) {
  return (
    <TextInput
      label={label}
      name={name}
      type="datetime-local"
      required={required}
      defaultValue={defaultValue}
      value={value}
      onChange={onChange}
    />
  );
}

/** The parts of the shifts inside one day, as percentages of the day. */
function clip(shifts: Shift[], start: Date, end: Date) {
  const s0 = start.getTime();
  const span = end.getTime() - s0;
  const time = (ms: number) =>
    new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  return shifts
    .map((sh) => {
      const a = Math.max(new Date(sh.starts_at).getTime(), s0);
      const b = Math.min(new Date(sh.ends_at).getTime(), end.getTime());
      return { sh, a, b };
    })
    .filter(({ a, b }) => b > a)
    .map(({ sh, a, b }) => ({
      start: a,
      users: sh.user_ids,
      overridden: sh.overridden,
      left: ((a - s0) / span) * 100,
      width: ((b - a) / span) * 100,
      label: `${time(a)}–${time(b)}`,
    }));
}
