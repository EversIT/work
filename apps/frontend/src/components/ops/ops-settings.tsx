'use client';

import { Button, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ArrowDown,
  ArrowUp,
  CalendarClock,
  Pencil,
  Plug,
  Plus,
  Siren,
  Trash2,
  Users,
  X,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { notFound } from 'next/navigation';
import { useState } from 'react';
import {
  createOpsRotation,
  createOpsSchedule,
  createOpsTeam,
  deleteOpsRotation,
  deleteOpsSchedule,
  deleteOpsTeam,
  putOpsTeamMembers,
  updateOpsRotation,
  updateOpsSchedule,
  updateOpsTeam,
  useListOpsSchedules,
  useListOpsTeams,
} from '../../api/generated/operations/operations';
import type {
  RotationOut,
  ScheduleOut,
  TeamOut,
} from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { confirmAction } from '../ui/confirm-bar';
import { FormDialog } from '../ui/form-dialog';
import { MultiCheck, SimpleSelect, TextInput } from '../ui/inputs';
import { EmptyState } from '../ui/page';
import { EditScope, Panel } from '../ui/settings';
import { DateTimeField } from './on-call-page';
import { EscalationSettings } from './ops-escalations';
import { IntegrationSettings } from './ops-integrations';
import {
  fromLocalInput,
  toLocalInput,
  useOpsRole,
  usePeopleById,
} from './ops-common';
import { SettingsShell, type NavGroup } from '../settings/settings-shell';
import { OPS_SECTIONS } from '../../lib/sections';

const SECTIONS = OPS_SECTIONS;
type Section = (typeof SECTIONS)[number];

const ICON = {
  teams: Users,
  schedules: CalendarClock,
  escalations: Siren,
  integrations: Plug,
} as const;

/** Everything an admin sets up for operations: teams, on-call schedules, escalations, integrations. */
export function OpsSettingsShell({ segment }: { segment?: string }) {
  const section: Section = segment
    ? (SECTIONS.find((s) => s === segment) ?? notFound())
    : 'teams';
  const t = useTranslations('opsSetup.settings');
  const { workspaceId, workspace } = useWorkspaceCtx();
  const { isAdmin } = useOpsRole();
  const key = workspace?.key_prefix ?? '';
  const item = (s: Section) => ({
    id: s,
    href: routes.opsSettings(key, s === 'teams' ? undefined : s),
    icon: ICON[s],
    label: t(`nav.${s}`),
    testId: `ops-tab-${s}`,
  });
  const groups: NavGroup[] = [
    { label: t('group.people'), items: [item('teams'), item('schedules')] },
    {
      label: t('group.alerting'),
      items: [item('escalations'), item('integrations')],
    },
  ];
  return (
    <SettingsShell
      scope="ops"
      back={{
        href: routes.opsOnCall(key),
        label: t('back'),
        testId: 'back-to-operations',
      }}
      identity={{
        initials: (workspace?.name ?? '··').slice(0, 2).toUpperCase(),
        name: workspace?.name ?? '…',
        caption: t('title'),
      }}
      groups={groups}
      activeId={section}
      trail={`${workspace?.name ?? ''} / ${t('title')}`}
      page={{
        icon: ICON[section],
        title: t(`page.${section}.title`),
        description: t(`page.${section}.description`),
      }}
      ready={!!workspace}
    >
      {!isAdmin && (
        <p
          className="mb-4 rounded-lg bg-warning/10 px-4 py-3 text-sm text-foreground"
          data-testid="ops-settings-readonly"
        >
          {t('adminOnly')}
        </p>
      )}
      <EditScope canEdit={isAdmin}>
        {section === 'teams' && <TeamSettings workspaceId={workspaceId} />}
        {section === 'schedules' && (
          <ScheduleSettings workspaceId={workspaceId} />
        )}
        {section === 'escalations' && (
          <EscalationSettings workspaceId={workspaceId} />
        )}
        {section === 'integrations' && (
          <IntegrationSettings workspaceId={workspaceId} />
        )}
      </EditScope>
    </SettingsShell>
  );
}

export function useFail() {
  const te = useTranslations('errors');
  return (e: unknown) => toast.danger(serverMessage(e) ?? te(errorKind(e)));
}

// ---- teams --------------------------------------------------------------------------------------

function TeamSettings({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('opsSetup.settings');
  const qc = useQueryClient();
  const fail = useFail();
  const { isAdmin } = useOpsRole();
  const teams = body(useListOpsTeams(workspaceId).data);
  const [name, setName] = useState('');
  return (
    <div className="flex flex-col gap-4">
      {isAdmin && (
        <form
          className="flex items-end gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            if (!name.trim()) return;
            try {
              await createOpsTeam(workspaceId, { name: name.trim() });
              setName('');
              await qc.invalidateQueries();
            } catch (err) {
              fail(err);
            }
          }}
        >
          <TextInput
            label={t('teams.new')}
            value={name}
            onChange={setName}
            maxLength={100}
          />
          <Button type="submit" data-testid="create-team">
            <Plus size={14} />
            {t('add')}
          </Button>
        </form>
      )}
      {teams?.length === 0 && <EmptyState>{t('teams.empty')}</EmptyState>}
      {teams?.map((team) => (
        <TeamRow key={team.id} team={team} canEdit={isAdmin} />
      ))}
    </div>
  );
}

function TeamRow({ team, canEdit }: { team: TeamOut; canEdit: boolean }) {
  const t = useTranslations('opsSetup.settings');
  const qc = useQueryClient();
  const fail = useFail();
  const { members, name } = usePeopleById();
  const [renaming, setRenaming] = useState(false);
  return (
    <Panel testId={`team-${team.name}`}>
      <Panel.Header className="py-3">
        <Panel.Title>{team.name}</Panel.Title>
        {canEdit && (
          <div className="flex gap-1">
            <Button
              isIconOnly
              size="sm"
              variant="ghost"
              aria-label={t('rename')}
              onPress={() => setRenaming(true)}
            >
              <Pencil size={14} />
            </Button>
            <Button
              isIconOnly
              size="sm"
              variant="ghost"
              aria-label={t('delete')}
              onPress={async () => {
                if (
                  !(await confirmAction(
                    t('teams.confirmDelete', { name: team.name }),
                    { action: t('delete') },
                  ))
                )
                  return;
                try {
                  await deleteOpsTeam(team.id);
                  await qc.invalidateQueries();
                } catch (e) {
                  fail(e);
                }
              }}
            >
              <Trash2 size={14} />
            </Button>
          </div>
        )}
      </Panel.Header>
      <Panel.Content>
        <MultiCheck
          label={t('teams.members')}
          value={team.member_ids}
          options={members.map((m) => ({
            value: m.user_id,
            label: name(m.user_id),
          }))}
          onChange={async (ids) => {
            try {
              await putOpsTeamMembers(team.id, { user_ids: ids });
              await qc.invalidateQueries();
            } catch (e) {
              fail(e);
            }
          }}
        />
      </Panel.Content>
      {renaming && (
        <NameDialog
          title={t('rename')}
          initial={team.name}
          onClose={() => setRenaming(false)}
          onSave={async (n) => {
            await updateOpsTeam(team.id, { name: n });
            await qc.invalidateQueries();
          }}
        />
      )}
    </Panel>
  );
}

/** A dialog asking for one name; `onSave` may throw, the message is shown. */
export function NameDialog({
  title,
  initial,
  onClose,
  onSave,
  children,
}: {
  title: string;
  initial?: string;
  onClose: () => void;
  onSave: (name: string) => Promise<void>;
  children?: React.ReactNode;
}) {
  const t = useTranslations('opsSetup.settings');
  const te = useTranslations('errors');
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={title}
      isPending={pending}
      error={error}
      submitLabel={t('save')}
      onSubmit={async (f) => {
        setPending(true);
        setError(null);
        try {
          await onSave(String(f.get('name') ?? '').trim());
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
        defaultValue={initial}
        required
        maxLength={100}
      />
      {children}
    </FormDialog>
  );
}

// ---- schedules ----------------------------------------------------------------------------------

function ScheduleSettings({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('opsSetup.settings');
  const qc = useQueryClient();
  const { isAdmin } = useOpsRole();
  const schedules = body(useListOpsSchedules(workspaceId).data);
  const teams = body(useListOpsTeams(workspaceId).data) ?? [];
  const [creating, setCreating] = useState(false);
  const [team, setTeam] = useState<string | null>(null);
  return (
    <div className="flex flex-col gap-4">
      {isAdmin && (
        <Button
          className="self-start"
          onPress={() => {
            setTeam(null);
            setCreating(true);
          }}
          data-testid="create-schedule"
        >
          <Plus size={14} />
          {t('schedules.new')}
        </Button>
      )}
      {schedules?.length === 0 && (
        <EmptyState>{t('schedules.empty')}</EmptyState>
      )}
      {schedules?.map((s) => (
        <ScheduleCard key={s.id} schedule={s} teams={teams} canEdit={isAdmin} />
      ))}
      {creating && (
        <NameDialog
          title={t('schedules.new')}
          onClose={() => setCreating(false)}
          onSave={async (name) => {
            await createOpsSchedule(workspaceId, { name, team_id: team });
            await qc.invalidateQueries();
          }}
        >
          <SimpleSelect
            label={t('schedules.team')}
            value={team}
            onChange={setTeam}
            allowEmpty
            options={teams.map((x) => ({ value: x.id, label: x.name }))}
          />
        </NameDialog>
      )}
    </div>
  );
}

function lengthLabel(
  minutes: number,
  t: ReturnType<typeof useTranslations>,
): string {
  if (minutes === 1440) return t('schedules.daily');
  if (minutes === 10080) return t('schedules.weekly');
  return t('schedules.everyHours', {
    hours: Math.round((minutes / 60) * 10) / 10,
  });
}

function ScheduleCard({
  schedule,
  teams,
  canEdit,
}: {
  schedule: ScheduleOut;
  teams: TeamOut[];
  canEdit: boolean;
}) {
  const t = useTranslations('opsSetup.settings');
  const locale = useLocale();
  const qc = useQueryClient();
  const fail = useFail();
  const { name } = usePeopleById();
  const [editing, setEditing] = useState(false);
  const [team, setTeam] = useState<string | null>(schedule.team_id ?? null);
  const [rotation, setRotation] = useState<RotationOut | 'new' | null>(null);
  return (
    <Panel testId={`schedule-${schedule.name}`}>
      <Panel.Header className="py-3">
        <div>
          <Panel.Title>{schedule.name}</Panel.Title>
          <Panel.Description>
            {teams.find((x) => x.id === schedule.team_id)?.name ??
              t('schedules.noTeam')}
          </Panel.Description>
        </div>
        {canEdit && (
          <div className="flex gap-1">
            <Button
              size="sm"
              variant="secondary"
              onPress={() => setRotation('new')}
              data-testid="add-rotation"
            >
              <Plus size={14} />
              {t('schedules.addRotation')}
            </Button>
            <Button
              isIconOnly
              size="sm"
              variant="ghost"
              aria-label={t('rename')}
              onPress={() => {
                setTeam(schedule.team_id ?? null);
                setEditing(true);
              }}
            >
              <Pencil size={14} />
            </Button>
            <Button
              isIconOnly
              size="sm"
              variant="ghost"
              aria-label={t('delete')}
              onPress={async () => {
                if (
                  !(await confirmAction(
                    t('schedules.confirmDelete', { name: schedule.name }),
                    { action: t('delete') },
                  ))
                )
                  return;
                try {
                  await deleteOpsSchedule(schedule.id);
                  await qc.invalidateQueries();
                } catch (e) {
                  fail(e);
                }
              }}
            >
              <Trash2 size={14} />
            </Button>
          </div>
        )}
      </Panel.Header>
      <ul className="divide-y divide-separator">
        {schedule.rotations.length === 0 && (
          <li className="px-5 py-3 text-sm text-muted">
            {t('schedules.noRotations')}
          </li>
        )}
        {schedule.rotations.map((r) => (
          <li key={r.id} className="flex items-start gap-3 px-5 py-3 text-sm">
            <div className="min-w-0 flex-1">
              <p className="font-medium text-foreground">
                {r.name}{' '}
                <span className="font-normal text-muted">
                  · {lengthLabel(r.length_minutes, t)} ·{' '}
                  {t('schedules.since', {
                    when: new Date(r.starts_at).toLocaleString(locale, {
                      dateStyle: 'medium',
                      timeStyle: 'short',
                    }),
                  })}
                  {r.ends_at &&
                    ` · ${t('schedules.until', {
                      when: new Date(r.ends_at).toLocaleString(locale, {
                        dateStyle: 'medium',
                        timeStyle: 'short',
                      }),
                    })}`}
                </span>
              </p>
              <p className="text-muted">
                {r.participants.length
                  ? r.participants.map(name).join(' → ')
                  : t('schedules.noParticipants')}
              </p>
            </div>
            {canEdit && (
              <div className="flex shrink-0 gap-1">
                <Button
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  aria-label={t('edit')}
                  onPress={() => setRotation(r)}
                >
                  <Pencil size={14} />
                </Button>
                <Button
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  aria-label={t('delete')}
                  onPress={async () => {
                    try {
                      await deleteOpsRotation(r.id);
                      await qc.invalidateQueries();
                    } catch (e) {
                      fail(e);
                    }
                  }}
                >
                  <Trash2 size={14} />
                </Button>
              </div>
            )}
          </li>
        ))}
      </ul>
      {editing && (
        <NameDialog
          title={t('rename')}
          initial={schedule.name}
          onClose={() => setEditing(false)}
          onSave={async (n) => {
            await updateOpsSchedule(schedule.id, { name: n, team_id: team });
            await qc.invalidateQueries();
          }}
        >
          <SimpleSelect
            label={t('schedules.team')}
            value={team}
            onChange={setTeam}
            allowEmpty
            options={teams.map((x) => ({ value: x.id, label: x.name }))}
          />
        </NameDialog>
      )}
      {rotation && (
        <RotationDialog
          scheduleId={schedule.id}
          rotation={rotation === 'new' ? null : rotation}
          onClose={() => setRotation(null)}
        />
      )}
    </Panel>
  );
}

const LENGTHS = ['daily', 'weekly', 'custom'] as const;

function RotationDialog({
  scheduleId,
  rotation,
  onClose,
}: {
  scheduleId: string;
  rotation: RotationOut | null;
  onClose: () => void;
}) {
  const t = useTranslations('opsSetup.settings');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const { members, name } = usePeopleById();
  const initialLength = rotation?.length_minutes ?? 10080;
  const [kind, setKind] = useState<string | null>(
    initialLength === 1440
      ? 'daily'
      : initialLength === 10080
        ? 'weekly'
        : 'custom',
  );
  const [hours, setHours] = useState(String(Math.round(initialLength / 60)));
  const [people, setPeople] = useState<string[]>(rotation?.participants ?? []);
  const [pick, setPick] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const move = (i: number, by: number) =>
    setPeople((p) => {
      const n = [...p];
      const j = i + by;
      if (j < 0 || j >= n.length) return p;
      [n[i], n[j]] = [n[j], n[i]];
      return n;
    });

  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={
        rotation ? t('schedules.editRotation') : t('schedules.addRotation')
      }
      submitLabel={t('save')}
      isPending={pending}
      error={error}
      size="lg"
      onSubmit={async (f) => {
        const starts = fromLocalInput(String(f.get('starts') ?? ''));
        const ends = fromLocalInput(String(f.get('ends') ?? ''));
        const length =
          kind === 'daily'
            ? 1440
            : kind === 'weekly'
              ? 10080
              : Math.round(Number(hours) * 60);
        if (!starts || !Number.isFinite(length) || length < 60) {
          setError(t('schedules.invalid'));
          return;
        }
        setPending(true);
        setError(null);
        const data = {
          name: String(f.get('name') ?? '').trim(),
          starts_at: starts,
          ends_at: ends,
          length_minutes: length,
          participants: people,
        };
        try {
          if (rotation) await updateOpsRotation(rotation.id, data);
          else await createOpsRotation(scheduleId, data);
          await qc.invalidateQueries();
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
        required
        maxLength={100}
        defaultValue={rotation?.name ?? t('schedules.defaultRotation')}
      />
      <DateTimeField
        label={t('schedules.starts')}
        name="starts"
        defaultValue={toLocalInput(
          rotation ? new Date(rotation.starts_at) : nextMonday(),
        )}
      />
      <DateTimeField
        label={t('schedules.ends')}
        name="ends"
        required={false}
        defaultValue={
          rotation?.ends_at ? toLocalInput(new Date(rotation.ends_at)) : ''
        }
      />
      <SimpleSelect
        label={t('schedules.length')}
        value={kind}
        onChange={setKind}
        options={LENGTHS.map((l) => ({
          value: l,
          label: t(`schedules.lengths.${l}`),
        }))}
        testId="rotation-length"
      />
      {kind === 'custom' && (
        <TextInput
          label={t('schedules.hours')}
          type="number"
          value={hours}
          onChange={setHours}
        />
      )}
      <div className="flex flex-col gap-2">
        <p className="text-sm font-medium text-foreground">
          {t('schedules.participants')}
        </p>
        <ol className="flex flex-col gap-1" data-testid="rotation-participants">
          {people.map((p, i) => (
            <li
              key={p}
              className="flex items-center gap-2 rounded-lg border border-separator px-2 py-1 text-sm"
            >
              <span className="w-5 text-muted">{i + 1}.</span>
              <span className="flex-1">{name(p)}</span>
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('up')}
                isDisabled={i === 0}
                onPress={() => move(i, -1)}
              >
                <ArrowUp size={12} />
              </Button>
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('down')}
                isDisabled={i === people.length - 1}
                onPress={() => move(i, 1)}
              >
                <ArrowDown size={12} />
              </Button>
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('remove')}
                onPress={() => setPeople((x) => x.filter((y) => y !== p))}
              >
                <X size={12} />
              </Button>
            </li>
          ))}
        </ol>
        <SimpleSelect
          label={t('schedules.addParticipant')}
          value={pick}
          onChange={(v) => {
            if (v) setPeople((x) => (x.includes(v) ? x : [...x, v]));
            setPick(null);
          }}
          options={members
            .filter((m) => !people.includes(m.user_id))
            .map((m) => ({ value: m.user_id, label: name(m.user_id) }))}
          testId="rotation-add-person"
        />
      </div>
    </FormDialog>
  );
}

/** Rotations usually hand over on Monday morning. */
function nextMonday(): Date {
  const d = new Date();
  d.setHours(9, 0, 0, 0);
  d.setDate(d.getDate() + ((8 - d.getDay()) % 7 || 7));
  return d;
}
