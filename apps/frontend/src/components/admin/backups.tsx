'use client';

import { Button, Chip, Label, Switch, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ChevronDown,
  ChevronRight,
  Download,
  Pencil,
  Play,
  RotateCcw,
  Trash2,
  Upload,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useRouter } from 'next/navigation';
import { useEffect, useRef, useState } from 'react';
import {
  backupNow,
  createBackupTarget,
  deleteBackupTarget,
  deleteStoredBackup,
  getDownloadStoredBackupUrl,
  getGetBackupsQueryKey,
  getListStoredBackupsQueryKey,
  putBackupSchedule,
  restoreStoredBackup,
  restoreUploadedBackup,
  updateBackupTarget,
  useGetBackups,
  useListStoredBackups,
} from '../../api/generated/admin/admin';
import { useLogout } from '../../api/generated/auth/auth';
import type {
  BackupRunOut,
  BackupsOut,
  TargetOut,
} from '../../api/generated/model';
import { apiFetchBlob } from '../../api/blob';
import { confirmAction } from '../ui/confirm-bar';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { Panel } from '../ui/settings';

type Kind = 'local' | 's3' | 'azure';

/** 1536 -> "1.5 KB". */
export function humanSize(n: number | null | undefined): string {
  if (n === null || n === undefined) return '—';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v < 10 && i > 0 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

/** Minutes after midnight UTC <-> "HH:MM" in the browser's time zone (today's offset). */
function utcToLocal(atMinute: number): string {
  const d = new Date();
  d.setUTCHours(Math.floor(atMinute / 60), atMinute % 60, 0, 0);
  return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
}
function localToUtc(hhmm: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hhmm.trim());
  if (!m) return null;
  const h = Number(m[1]);
  const min = Number(m[2]);
  if (h > 23 || min > 59) return null;
  const d = new Date();
  d.setHours(h, min, 0, 0);
  return d.getUTCHours() * 60 + d.getUTCMinutes();
}
const hhmm = (atMinute: number) =>
  `${String(Math.floor(atMinute / 60)).padStart(2, '0')}:${String(atMinute % 60).padStart(2, '0')}`;

const cfg = (t: TargetOut, key: string) =>
  String((t.config as Record<string, unknown>)[key] ?? '');

/**
 * Backups of the whole instance: when they run, where they go, what happened, and the way back.
 * A restore replaces all data, so it is guarded by typing RESTORE, and afterwards everybody signs
 * in again (the accounts and sessions are the backup's).
 */
export function Backups() {
  const t = useTranslations('backups');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const router = useRouter();
  const logout = useLogout();
  const query = useGetBackups();
  const data = body(query.data);
  const running = data?.runs.some((r) => r.status === 'running') ?? false;
  const [editing, setEditing] = useState<TargetOut | 'new' | null>(null);
  const [restore, setRestore] = useState<
    { target: TargetOut; name: string } | { file: File } | null
  >(null);
  const [busy, setBusy] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);
  // A restore this page started: when it is done, the session is the backup's, so sign in again.
  const [watching, setWatching] = useState(false);

  const refresh = () =>
    qc.invalidateQueries({ queryKey: getGetBackupsQueryKey() });
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));

  // While something runs, the history is fetched again every 3 s.
  useEffect(() => {
    if (!running && !watching) return;
    const id = setInterval(() => void refresh(), 3000);
    return () => clearInterval(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [running, watching]);

  const lastRestore = data?.runs.find((r) => r.kind === 'restore');
  useEffect(() => {
    if (!watching || !lastRestore || lastRestore.status === 'running') return;
    if (lastRestore.status === 'completed') {
      toast.success(t('restore.done'));
      void logout
        .mutateAsync()
        .catch(() => undefined)
        .finally(() => {
          qc.clear();
          router.replace('/login');
        });
    } else {
      toast.danger(t('restore.failed'));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [watching, lastRestore?.status]);

  if (!data) return null;

  const runNow = async (targetIds?: string[]) => {
    setBusy(true);
    try {
      await backupNow({ target_ids: targetIds ?? null });
      toast.success(t('started'));
      await refresh();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-col gap-6" data-testid="admin-backups">
      <StatusPanel data={data} />
      <SchedulePanel data={data} onSaved={refresh} onFail={fail} />

      <Panel testId="backup-targets">
        <Panel.Header>
          <div>
            <Panel.Title>{t('targets.title')}</Panel.Title>
            <Panel.Description>{t('targets.help')}</Panel.Description>
          </div>
          <div className="flex gap-2">
            <Button
              size="sm"
              variant="secondary"
              onPress={() => setEditing('new')}
              data-testid="backup-add-target"
            >
              {t('targets.add')}
            </Button>
            <Button
              size="sm"
              onPress={() => void runNow()}
              isPending={busy}
              isDisabled={data.targets.length === 0}
              data-testid="backup-now"
            >
              <Play size={14} />
              {t('now')}
            </Button>
          </div>
        </Panel.Header>
        {data.targets.length === 0 ? (
          <p className="px-5 py-4 text-sm text-muted">{t('targets.none')}</p>
        ) : (
          <ul className="divide-y divide-separator">
            {data.targets.map((tg) => (
              <TargetRow
                key={tg.id}
                target={tg}
                backupDir={data.backup_dir}
                locale={locale}
                onEdit={() => setEditing(tg)}
                onRun={() => void runNow([tg.id])}
                onRestore={(name) => setRestore({ target: tg, name })}
                onChanged={refresh}
                onFail={fail}
              />
            ))}
          </ul>
        )}
      </Panel>

      <Panel tone="danger" testId="backup-restore-file">
        <Panel.Header>
          <div>
            <Panel.Title>{t('restore.fromFile')}</Panel.Title>
            <Panel.Description>{t('restore.fromFileHelp')}</Panel.Description>
          </div>
          <input
            ref={fileRef}
            type="file"
            accept=".workbackup"
            className="hidden"
            data-testid="backup-file-input"
            onChange={(e) => {
              const file = e.target.files?.[0];
              e.target.value = '';
              if (file) setRestore({ file });
            }}
          />
          <Button
            size="sm"
            variant="danger-soft"
            onPress={() => fileRef.current?.click()}
          >
            <Upload size={14} />
            {t('restore.chooseFile')}
          </Button>
        </Panel.Header>
      </Panel>

      <HistoryPanel runs={data.runs} locale={locale} />

      {editing && (
        <TargetDialog
          target={editing === 'new' ? null : editing}
          data={data}
          onClose={() => setEditing(null)}
          onSaved={async () => {
            setEditing(null);
            await refresh();
          }}
        />
      )}
      {restore && (
        <RestoreDialog
          what={
            'file' in restore
              ? restore.file.name
              : `${restore.name} (${restore.target.name})`
          }
          onClose={() => setRestore(null)}
          onConfirm={async () => {
            if ('file' in restore) {
              await restoreUploadedBackup('RESTORE', restore.file);
            } else {
              await restoreStoredBackup({
                target_id: restore.target.id,
                name: restore.name,
                confirm: 'RESTORE',
              });
            }
            setRestore(null);
            setWatching(true);
            toast.success(t('restore.started'));
            await refresh();
          }}
        />
      )}
    </div>
  );
}

function StatusPanel({ data }: { data: BackupsOut }) {
  const t = useTranslations('backups');
  return (
    <Panel testId="backup-status">
      <Panel.Header>
        <div>
          <Panel.Title>{t('status.title')}</Panel.Title>
          <Panel.Description>
            {t('status.dir', { dir: data.backup_dir })}
          </Panel.Description>
        </div>
        <Chip
          size="sm"
          variant="soft"
          color={data.encrypted ? 'success' : 'warning'}
          data-testid="backup-encryption"
        >
          <Chip.Label>
            {data.encrypted ? t('status.encrypted') : t('status.plain')}
          </Chip.Label>
        </Chip>
      </Panel.Header>
      <div className="flex flex-col gap-2 px-5 py-4 text-sm">
        <p className="text-muted">
          {data.encrypted ? t('status.keyHint') : t('status.plainHint')}
        </p>
        {!data.scheduler && (
          <p className="rounded-lg bg-warning/10 px-3 py-2 text-foreground">
            {t('status.noScheduler')}
          </p>
        )}
      </div>
    </Panel>
  );
}

function SchedulePanel({
  data,
  onSaved,
  onFail,
}: {
  data: BackupsOut;
  onSaved: () => Promise<unknown>;
  onFail: (e: unknown) => void;
}) {
  const t = useTranslations('backups');
  const locale = useLocale();
  const [time, setTime] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const shown = time ?? utcToLocal(data.at_minute);
  const utc = localToUtc(shown);

  const save = async (enabled: boolean, atMinute: number) => {
    setSaving(true);
    try {
      await putBackupSchedule({ enabled, at_minute: atMinute });
      setTime(null);
      toast.success(t('saved'));
      await onSaved();
    } catch (e) {
      onFail(e);
    } finally {
      setSaving(false);
    }
  };

  return (
    <Panel testId="backup-schedule">
      <Panel.Header>
        <div>
          <Panel.Title>{t('schedule.title')}</Panel.Title>
          <Panel.Description>{t('schedule.help')}</Panel.Description>
        </div>
        <Switch
          className="flex flex-row items-center gap-2"
          isSelected={data.enabled}
          isDisabled={saving}
          onChange={(v) => void save(v, utc ?? data.at_minute)}
          data-testid="backup-schedule-enabled"
        >
          <Switch.Control>
            <Switch.Thumb />
          </Switch.Control>
          <Switch.Content>
            <Label>{t('schedule.daily')}</Label>
          </Switch.Content>
        </Switch>
      </Panel.Header>
      <div className="flex flex-wrap items-end gap-3 px-5 py-4">
        <div className="w-36">
          <TextInput
            label={t('schedule.time')}
            type="time"
            value={shown}
            onChange={setTime}
          />
        </div>
        <span className="pb-2 text-xs text-muted">
          {utc === null ? '' : t('schedule.utc', { time: hhmm(utc) })}
        </span>
        <Button
          size="sm"
          variant="secondary"
          isDisabled={time === null || utc === null}
          isPending={saving}
          onPress={() => utc !== null && void save(data.enabled, utc)}
        >
          {t('save')}
        </Button>
        <span className="pb-2 text-sm text-muted" data-testid="backup-next">
          {data.enabled && data.next_run_at
            ? t('schedule.next', {
                when: formatDate(data.next_run_at, locale, true),
              })
            : t('schedule.off')}
        </span>
      </div>
    </Panel>
  );
}

function summary(tg: TargetOut, backupDir: string): string {
  if (tg.kind === 'local')
    return `${backupDir}/${cfg(tg, 'folder') || 'default'}`;
  if (tg.kind === 's3')
    return [
      cfg(tg, 'endpoint') || 'AWS S3',
      cfg(tg, 'bucket'),
      cfg(tg, 'prefix'),
    ]
      .filter(Boolean)
      .join(' / ');
  return [cfg(tg, 'account'), cfg(tg, 'container'), cfg(tg, 'prefix')]
    .filter(Boolean)
    .join(' / ');
}

function TargetRow({
  target,
  backupDir,
  locale,
  onEdit,
  onRun,
  onRestore,
  onChanged,
  onFail,
}: {
  target: TargetOut;
  backupDir: string;
  locale: string;
  onEdit: () => void;
  onRun: () => void;
  onRestore: (name: string) => void;
  onChanged: () => Promise<unknown>;
  onFail: (e: unknown) => void;
}) {
  const t = useTranslations('backups');
  const qc = useQueryClient();
  const [open, setOpen] = useState(false);
  const stored = useListStoredBackups(target.id, { query: { enabled: open } });
  const list = body(stored.data) ?? [];

  const toggleScheduled = async (scheduled: boolean) => {
    try {
      await updateBackupTarget(target.id, {
        name: target.name,
        config: target.config,
        scheduled,
        keep: target.keep,
      });
      await onChanged();
    } catch (e) {
      onFail(e);
    }
  };

  return (
    <li className="flex flex-col gap-2 px-5 py-3" data-testid="backup-target">
      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
          onClick={() => setOpen((o) => !o)}
          aria-expanded={open}
        >
          {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
          <span className="font-medium text-foreground">{target.name}</span>
          <Chip size="sm" variant="soft">
            <Chip.Label>{t(`kind.${target.kind as Kind}`)}</Chip.Label>
          </Chip>
          <span className="truncate text-xs text-muted">
            {summary(target, backupDir)}
          </span>
        </button>
        <span className="text-xs text-muted">
          {target.keep > 0
            ? t('targets.keep', { count: target.keep })
            : t('targets.keepAll')}
        </span>
        <Switch
          className="flex flex-row items-center gap-2"
          isSelected={target.scheduled}
          onChange={(v) => void toggleScheduled(v)}
        >
          <Switch.Control>
            <Switch.Thumb />
          </Switch.Control>
          <Switch.Content>
            <Label className="text-xs">{t('targets.scheduled')}</Label>
          </Switch.Content>
        </Switch>
        <Button size="sm" variant="ghost" onPress={onRun}>
          <Play size={12} />
          {t('targets.runHere')}
        </Button>
        <Button
          isIconOnly
          size="sm"
          variant="ghost"
          aria-label={t('targets.edit')}
          onPress={onEdit}
        >
          <Pencil size={12} />
        </Button>
        <Button
          isIconOnly
          size="sm"
          variant="ghost"
          aria-label={t('targets.delete')}
          onPress={async () => {
            if (!(await confirmAction(t('targets.deleteConfirm')))) return;
            try {
              await deleteBackupTarget(target.id);
              await onChanged();
            } catch (e) {
              onFail(e);
            }
          }}
        >
          <Trash2 size={12} />
        </Button>
      </div>
      {open && (
        <div className="ml-6 rounded-xl border border-separator">
          {stored.isLoading ? (
            <p className="px-3 py-2 text-sm text-muted">…</p>
          ) : stored.isError ? (
            <p className="px-3 py-2 text-sm text-danger">
              {serverMessage(stored.error) ?? t('stored.error')}
            </p>
          ) : list.length === 0 ? (
            <p className="px-3 py-2 text-sm text-muted">{t('stored.none')}</p>
          ) : (
            <ul className="divide-y divide-separator text-sm">
              {list.map((b) => (
                <li
                  key={b.name}
                  className="flex flex-wrap items-center gap-3 px-3 py-2"
                  data-testid="stored-backup"
                >
                  <span className="min-w-0 flex-1 truncate font-mono text-xs">
                    {b.name}
                  </span>
                  <span className="text-xs text-muted">
                    {humanSize(b.size)}
                  </span>
                  <span className="text-xs text-muted">
                    {formatDate(b.modified, locale, true)}
                  </span>
                  <Button
                    size="sm"
                    variant="ghost"
                    onPress={async () => {
                      try {
                        const blob = await apiFetchBlob(
                          getDownloadStoredBackupUrl(target.id, b.name),
                        );
                        const url = URL.createObjectURL(blob);
                        const a = document.createElement('a');
                        a.href = url;
                        a.download = b.name;
                        a.rel = 'noopener';
                        a.click();
                        setTimeout(() => URL.revokeObjectURL(url), 10_000);
                      } catch (e) {
                        onFail(e);
                      }
                    }}
                  >
                    <Download size={12} />
                    {t('stored.download')}
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    onPress={() => onRestore(b.name)}
                    data-testid="stored-restore"
                  >
                    <RotateCcw size={12} />
                    {t('stored.restore')}
                  </Button>
                  <Button
                    isIconOnly
                    size="sm"
                    variant="ghost"
                    aria-label={t('stored.delete')}
                    onPress={async () => {
                      if (!(await confirmAction(t('stored.deleteConfirm'))))
                        return;
                      try {
                        await deleteStoredBackup(target.id, b.name);
                        await qc.invalidateQueries({
                          queryKey: getListStoredBackupsQueryKey(target.id),
                        });
                      } catch (e) {
                        onFail(e);
                      }
                    }}
                  >
                    <Trash2 size={12} />
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </li>
  );
}

function TargetDialog({
  target,
  data,
  onClose,
  onSaved,
}: {
  target: TargetOut | null;
  data: BackupsOut;
  onClose: () => void;
  onSaved: () => Promise<void>;
}) {
  const t = useTranslations('backups');
  const te = useTranslations('errors');
  const [kind, setKind] = useState<Kind>(
    (target?.kind as Kind | undefined) ?? 'local',
  );
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const v = (key: string) => (target ? cfg(target, key) : '');
  const secretHint = target?.has_secret ? t('target.secretStored') : undefined;

  const field = (key: string, required = false) => (
    <TextInput
      key={`${kind}-${key}`}
      label={t(`target.${key}`)}
      name={key}
      defaultValue={v(key)}
      required={required}
      maxLength={500}
    />
  );
  const secret = (key: string) => (
    <TextInput
      key={`${kind}-${key}`}
      label={t(`target.${key}`)}
      name={key}
      type="password"
      placeholder={secretHint}
    />
  );

  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={target ? t('target.editTitle') : t('target.newTitle')}
      submitLabel={t('save')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setError(null);
        setPending(true);
        const str = (k: string) => String(f.get(k) ?? '').trim();
        const config: Record<string, string> = {};
        const keys =
          kind === 'local'
            ? ['folder']
            : kind === 's3'
              ? ['bucket', 'region', 'endpoint', 'prefix']
              : ['account', 'container', 'endpoint', 'prefix'];
        for (const k of keys) if (str(k)) config[k] = str(k);
        const secretKeys =
          kind === 's3'
            ? ['access_key_id', 'secret_access_key']
            : kind === 'azure'
              ? ['access_key']
              : [];
        const given = secretKeys.filter((k) => str(k));
        const secretBody =
          given.length > 0
            ? Object.fromEntries(secretKeys.map((k) => [k, str(k) || null]))
            : null;
        const keep = Number(str('keep') || '14');
        try {
          const payload = {
            name: str('name'),
            config,
            secret: secretBody,
            keep: Number.isFinite(keep) ? keep : 14,
          };
          if (target) await updateBackupTarget(target.id, payload);
          else await createBackupTarget({ ...payload, kind, scheduled: true });
          toast.success(t('saved'));
          await onSaved();
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput
        label={t('target.name')}
        name="name"
        defaultValue={target?.name ?? ''}
        required
        maxLength={100}
      />
      {!target && (
        <SimpleSelect
          label={t('target.kind')}
          value={kind}
          onChange={(k) => k && setKind(k as Kind)}
          options={(['local', 's3', 'azure'] as const).map((k) => ({
            value: k,
            label: t(`kind.${k}`),
          }))}
          testId="backup-target-kind"
        />
      )}
      {kind === 'local' && (
        <>
          {field('folder')}
          <p className="text-xs text-muted">
            {t('target.folderHelp', { dir: data.backup_dir })}
          </p>
        </>
      )}
      {kind === 's3' && (
        <>
          {field('bucket', true)}
          {field('region')}
          {field('endpoint')}
          <p className="text-xs text-muted">{t('target.endpointHelp')}</p>
          {field('prefix')}
        </>
      )}
      {kind === 'azure' && (
        <>
          {field('account', true)}
          {field('container', true)}
          {field('endpoint')}
          {field('prefix')}
        </>
      )}
      {kind !== 'local' &&
        (data.secrets_available ? (
          <>
            {kind === 's3' && secret('access_key_id')}
            {kind === 's3' && secret('secret_access_key')}
            {kind === 'azure' && secret('access_key')}
            <p className="text-xs text-muted">
              {target?.has_secret
                ? t('target.secretKeep')
                : t('target.secretOptional')}
            </p>
          </>
        ) : (
          <p className="rounded-lg bg-warning/10 px-3 py-2 text-xs text-foreground">
            {t('target.noSecrets')}
          </p>
        ))}
      <TextInput
        label={t('target.keep')}
        name="keep"
        type="number"
        defaultValue={String(target?.keep ?? 14)}
      />
      <p className="text-xs text-muted">{t('target.keepHelp')}</p>
    </FormDialog>
  );
}

function RestoreDialog({
  what,
  onClose,
  onConfirm,
}: {
  what: string;
  onClose: () => void;
  onConfirm: () => Promise<void>;
}) {
  const t = useTranslations('backups');
  const te = useTranslations('errors');
  const [typed, setTyped] = useState('');
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={t('restore.title')}
      submitLabel={t('restore.confirm')}
      isPending={pending}
      error={error}
      danger
      onSubmit={async () => {
        if (typed.trim() !== 'RESTORE') return setError(t('restore.mismatch'));
        setError(null);
        setPending(true);
        try {
          await onConfirm();
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <p className="text-sm font-medium text-foreground">
        {t('restore.source', { what })}
      </p>
      <p className="rounded-lg bg-danger/10 px-3 py-2 text-sm text-foreground">
        {t('restore.warning')}
      </p>
      <TextInput
        label={t('restore.type')}
        value={typed}
        onChange={setTyped}
        placeholder="RESTORE"
      />
    </FormDialog>
  );
}

function HistoryPanel({
  runs,
  locale,
}: {
  runs: BackupRunOut[];
  locale: string;
}) {
  const t = useTranslations('backups');
  const color = (s: string) =>
    s === 'completed' ? 'success' : s === 'failed' ? 'danger' : 'accent';
  return (
    <Panel testId="backup-history">
      <Panel.Header>
        <div>
          <Panel.Title>{t('history.title')}</Panel.Title>
          <Panel.Description>{t('history.help')}</Panel.Description>
        </div>
      </Panel.Header>
      {runs.length === 0 ? (
        <p className="px-5 py-4 text-sm text-muted">{t('history.none')}</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full text-sm">
            <thead className="text-left text-xs text-muted">
              <tr>
                <th className="px-5 py-2 font-medium">{t('history.kind')}</th>
                <th className="px-2 py-2 font-medium">{t('history.status')}</th>
                <th className="px-2 py-2 font-medium">{t('history.target')}</th>
                <th className="px-2 py-2 font-medium">{t('history.size')}</th>
                <th className="px-2 py-2 font-medium">
                  {t('history.content')}
                </th>
                <th className="px-5 py-2 font-medium">
                  {t('history.started')}
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-separator">
              {runs.map((r) => (
                <tr key={r.id} data-testid="backup-run">
                  <td className="px-5 py-2">
                    {t(`runKind.${r.kind as 'manual'}`)}
                  </td>
                  <td className="px-2 py-2">
                    <Chip size="sm" variant="soft" color={color(r.status)}>
                      <Chip.Label>
                        {t(`runStatus.${r.status as 'running'}`)}
                      </Chip.Label>
                    </Chip>
                    {r.error && (
                      <p className="mt-1 max-w-md text-xs break-words text-danger">
                        {r.error}
                      </p>
                    )}
                  </td>
                  <td className="px-2 py-2">
                    <div>{r.target_name}</div>
                    {r.object_key && (
                      <div className="font-mono text-xs text-muted">
                        {r.object_key}
                      </div>
                    )}
                  </td>
                  <td className="px-2 py-2">{humanSize(r.size_bytes)}</td>
                  <td className="px-2 py-2 text-xs text-muted">
                    {r.tables !== null && r.tables !== undefined
                      ? t('history.contentLine', {
                          tables: r.tables,
                          files: r.files ?? 0,
                        })
                      : '—'}
                  </td>
                  <td className="px-5 py-2 text-xs text-muted">
                    {formatDate(r.started_at, locale, true)}
                    {r.finished_at && (
                      <div>
                        {t('history.finished', {
                          when: formatDate(r.finished_at, locale, true),
                        })}
                      </div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </Panel>
  );
}
