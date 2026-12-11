'use client';

import { Button } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Plus, Trash2, X } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  createOpsEscalation,
  deleteOpsEscalation,
  putOpsEscalation,
  useListOpsEscalations,
  useListOpsSchedules,
  useListOpsTeams,
} from '../../api/generated/operations/operations';
import type { EscalationOut, StepBody } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { confirmAction } from '../ui/confirm-bar';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { EmptyState } from '../ui/page';
import { Panel } from '../ui/settings';
import { useOpsRole, usePeopleById } from './ops-common';

const TARGETS = ['schedule', 'user', 'team'] as const;

type Draft = {
  name: string;
  steps: StepBody[];
  repeatAfter: string;
  repeatCount: string;
};

const toDraft = (e?: EscalationOut): Draft => ({
  name: e?.name ?? '',
  steps: e?.steps ?? [
    { delay_minutes: 0, target_type: 'schedule', target_id: '' },
  ],
  repeatAfter: e?.repeat_after_minutes ? String(e.repeat_after_minutes) : '',
  repeatCount: e?.repeat_count ? String(e.repeat_count) : '0',
});

/**
 * Who is told when an alert stays unanswered, step by step, as in Opsgenie: each step after a
 * delay from the alert, the whole run repeated while nobody acknowledges.
 */
export function EscalationSettings({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('opsSetup.settings');
  const { isAdmin } = useOpsRole();
  const escalations = body(useListOpsEscalations(workspaceId).data);
  const [creating, setCreating] = useState(false);
  return (
    <div className="flex flex-col gap-4">
      {isAdmin && !creating && (
        <Button
          className="self-start"
          onPress={() => setCreating(true)}
          data-testid="create-escalation"
        >
          <Plus size={14} />
          {t('escalations.new')}
        </Button>
      )}
      {creating && (
        <EscalationEditor
          workspaceId={workspaceId}
          canEdit
          onDone={() => setCreating(false)}
        />
      )}
      {escalations?.length === 0 && !creating && (
        <EmptyState>{t('escalations.empty')}</EmptyState>
      )}
      {escalations?.map((e) => (
        <EscalationEditor
          key={e.id}
          workspaceId={workspaceId}
          escalation={e}
          canEdit={isAdmin}
        />
      ))}
    </div>
  );
}

function EscalationEditor({
  workspaceId,
  escalation,
  canEdit,
  onDone,
}: {
  workspaceId: string;
  escalation?: EscalationOut;
  canEdit: boolean;
  onDone?: () => void;
}) {
  const t = useTranslations('opsSetup.settings');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const { members, name } = usePeopleById();
  const schedules = body(useListOpsSchedules(workspaceId).data) ?? [];
  const teams = body(useListOpsTeams(workspaceId).data) ?? [];
  const [d, setD] = useState<Draft>(() => toDraft(escalation));
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const dirty = JSON.stringify(d) !== JSON.stringify(toDraft(escalation));

  const targets = (type: string) =>
    type === 'user'
      ? members.map((m) => ({ value: m.user_id, label: name(m.user_id) }))
      : type === 'team'
        ? teams.map((x) => ({ value: x.id, label: x.name }))
        : schedules.map((x) => ({ value: x.id, label: x.name }));
  const setStep = (i: number, patch: Partial<StepBody>) =>
    setD((x) => ({
      ...x,
      steps: x.steps.map((s, j) => (j === i ? { ...s, ...patch } : s)),
    }));

  const save = async () => {
    setError(null);
    if (!d.name.trim()) return setError(t('escalations.needName'));
    if (d.steps.some((s) => !s.target_id))
      return setError(t('escalations.needTarget'));
    // The server wants the steps in the order they run; say so before it does.
    if (
      d.steps.some(
        (s, i) => i > 0 && s.delay_minutes < d.steps[i - 1].delay_minutes,
      )
    )
      return setError(t('escalations.ascending'));
    const repeatAfter = d.repeatAfter.trim() ? Number(d.repeatAfter) : null;
    const data = {
      name: d.name.trim(),
      steps: d.steps,
      repeat_after_minutes: repeatAfter,
      repeat_count: repeatAfter ? Number(d.repeatCount) || 0 : 0,
    };
    setSaving(true);
    try {
      if (escalation) await putOpsEscalation(escalation.id, data);
      else await createOpsEscalation(workspaceId, data);
      await qc.invalidateQueries();
      onDone?.();
    } catch (e) {
      setError(serverMessage(e) ?? te(errorKind(e)));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Panel testId={`escalation-${escalation?.name ?? 'new'}`}>
      <Panel.Header className="py-3">
        <div className="max-w-sm flex-1">
          <TextInput
            label={t('name')}
            value={d.name}
            onChange={(name) => setD((x) => ({ ...x, name }))}
            maxLength={100}
          />
        </div>
        {canEdit && escalation && (
          <Button
            isIconOnly
            size="sm"
            variant="ghost"
            aria-label={t('delete')}
            onPress={async () => {
              if (
                !(await confirmAction(
                  t('escalations.confirmDelete', { name: escalation.name }),
                  { action: t('delete') },
                ))
              )
                return;
              try {
                await deleteOpsEscalation(escalation.id);
                await qc.invalidateQueries();
              } catch (e) {
                setError(serverMessage(e) ?? te(errorKind(e)));
              }
            }}
          >
            <Trash2 size={14} />
          </Button>
        )}
      </Panel.Header>
      <Panel.Content>
        <ol className="flex flex-col gap-2" data-testid="escalation-steps">
          {d.steps.map((s, i) => (
            <li
              key={i}
              className="grid grid-cols-[auto_7rem_9rem_1fr_auto] items-end gap-2"
            >
              <span className="pb-2 text-sm text-muted">{i + 1}.</span>
              <TextInput
                label={t('escalations.after')}
                type="number"
                value={String(s.delay_minutes)}
                onChange={(v) =>
                  setStep(i, {
                    delay_minutes: Math.max(0, Math.round(Number(v) || 0)),
                  })
                }
              />
              <SimpleSelect
                label={t('escalations.notify')}
                value={s.target_type}
                onChange={(v) =>
                  v && setStep(i, { target_type: v, target_id: '' })
                }
                options={TARGETS.map((x) => ({
                  value: x,
                  label: t(`escalations.targets.${x}`),
                }))}
              />
              <SimpleSelect
                label={t(`escalations.targets.${s.target_type}`)}
                value={s.target_id || null}
                onChange={(v) => setStep(i, { target_id: v ?? '' })}
                options={targets(s.target_type)}
              />
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('remove')}
                isDisabled={d.steps.length === 1}
                onPress={() =>
                  setD((x) => ({
                    ...x,
                    steps: x.steps.filter((_, j) => j !== i),
                  }))
                }
              >
                <X size={14} />
              </Button>
            </li>
          ))}
        </ol>
        <Button
          size="sm"
          variant="tertiary"
          className="mt-2"
          onPress={() =>
            setD((x) => ({
              ...x,
              steps: [
                ...x.steps,
                {
                  delay_minutes: (x.steps.at(-1)?.delay_minutes ?? 0) + 10,
                  target_type: 'user',
                  target_id: '',
                },
              ],
            }))
          }
        >
          <Plus size={14} />
          {t('escalations.addStep')}
        </Button>
        <div className="mt-4 grid max-w-md grid-cols-2 gap-2">
          <TextInput
            label={t('escalations.repeatAfter')}
            type="number"
            placeholder="—"
            value={d.repeatAfter}
            onChange={(repeatAfter) => setD((x) => ({ ...x, repeatAfter }))}
          />
          <TextInput
            label={t('escalations.repeatCount')}
            type="number"
            value={d.repeatCount}
            onChange={(repeatCount) => setD((x) => ({ ...x, repeatCount }))}
          />
        </div>
        <p className="mt-1 text-xs text-muted">{t('escalations.repeatHint')}</p>
        {error && (
          <p className="mt-2 text-sm text-danger" role="alert">
            {error}
          </p>
        )}
        {canEdit && (dirty || !escalation) && (
          <div className="mt-3 flex gap-2">
            <Button
              onPress={save}
              isPending={saving}
              data-testid="save-escalation"
            >
              {t('save')}
            </Button>
            <Button
              variant="tertiary"
              onPress={() => {
                setD(toDraft(escalation));
                setError(null);
                onDone?.();
              }}
            >
              {t('cancel')}
            </Button>
          </div>
        )}
      </Panel.Content>
    </Panel>
  );
}
