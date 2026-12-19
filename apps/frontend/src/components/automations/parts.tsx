'use client';

import { Button, Checkbox, Chip, Label, Switch } from '@heroui/react';
import { Plus, Trash2 } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';
import { explainFailure, summarizeRuns } from '../../lib/automation-text';
import { useListAutomationRuns } from '../../api/generated/automations/automations';
import { useGetList } from '../../api/generated/lists/lists';
import type { FieldOut, StepIo } from '../../api/generated/model';
import { body } from '../../lib/api';
import { fullName, relativeTime } from '../../lib/format';
import { itemsOf } from '../cards/field-input';
import { SimpleSelect, TextAreaInput, TextInput } from '../ui/inputs';
import { useAiStatus } from '../../lib/ai';

export const TRIGGERS = [
  'card_created',
  'field_updated',
  'stage_changed',
  'comment_created',
  'comment_updated',
  'comment_deleted',
  'card_deleted',
  'attachment_added',
  'attachment_removed',
  'assignee_added',
  'assignee_removed',
  'date_arrives',
  'webhook',
  'manual',
  'scheduled',
] as const;
export const ACTIONS = [
  'condition',
  'else_branch',
  'set_field',
  'set_stage',
  'change_assignee',
  'create_comment',
  'create_card',
  'create_sub_card',
  'send_webhook',
  'send_email',
  'clone_card',
  'link_issues',
  'log_action',
  'delete_issue',
  'manage_watchers',
  'log_work',
] as const;

/** What a condition can compare: the id is what the server understands. */
export const OPERATORS = [
  'equals',
  'not_equals',
  'contains',
  'not_contains',
  'is_empty',
  'is_not_empty',
  'greater',
  'less',
  'one_of',
  'not_one_of',
] as const;

/** People a step can name that are only known when the rule runs. */
export const DYNAMIC_PEOPLE = ['$assignee', '$reporter', '$initiator'] as const;

/** A rule as the builder edits it. */
export type Draft = {
  name: string;
  trigger_type: string;
  trigger_config: Record<string, unknown>;
  steps: StepIo[];
  /** The project the rule is limited to; `null` = every project of the workspace. */
  list: string | null;
};

export function Runs({ id, locale }: { id: string; locale: string }) {
  const t = useTranslations('automations');
  const runs = body(useListAutomationRuns(id).data) ?? [];
  const ai = useAiStatus();
  const [summary, setSummary] = useState<string | null>(null);
  if (runs.length === 0)
    return <p className="text-sm text-muted">{t('noRuns')}</p>;
  return (
    <>
      <div className="mb-2 flex flex-col gap-1">
        {ai && (
          <button
            type="button"
            onClick={() => setSummary(summarizeRuns(runs, t))}
            className="self-start text-sm text-accent hover:underline"
            data-testid="summarize-runs"
          >
            {t('summarizeFailures')}
          </button>
        )}
        {summary && (
          <p className="text-sm" data-testid="runs-summary">
            {summary}
          </p>
        )}
      </div>
      <ul className="divide-y divide-separator text-sm">
        {runs.map((r) => (
          <li
            key={r.id}
            className="flex flex-wrap items-center justify-between gap-x-3 py-1"
          >
            <span>{relativeTime(r.started_at, locale)}</span>
            <Chip
              size="sm"
              color={
                r.status === 'completed'
                  ? 'success'
                  : r.status === 'failed'
                    ? 'danger'
                    : r.status === 'stopped'
                      ? 'warning'
                      : 'default'
              }
            >
              <Chip.Label>{r.status}</Chip.Label>
            </Chip>
            {r.error && (
              <span
                className={`text-xs ${r.status === 'stopped' ? 'text-muted' : 'text-danger'}`}
              >
                {r.error}
              </span>
            )}
            {r.log && (
              <pre
                className="w-full whitespace-pre-wrap rounded-md bg-default px-2 py-1 text-xs text-muted"
                data-testid="run-log"
              >
                {r.log.trim()}
              </pre>
            )}
            {ai && r.error && explainFailure(r.error, t) && (
              <span
                className="w-full text-xs text-muted"
                data-testid="why-failed"
              >
                {t('whyFailed')} {explainFailure(r.error, t)}
              </span>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

export type Member = { user_id: string; first_name: string; last_name: string };

export function TriggerConfig({
  draft,
  fields,
  members,
  listId,
  onChange,
}: {
  draft: Draft;
  fields: FieldOut[];
  members: Member[];
  listId?: string;
  onChange: (c: Record<string, unknown>) => void;
}) {
  const t = useTranslations('automations');
  const list = body(
    useGetList(listId ?? '', {
      query: {
        enabled:
          !!listId &&
          (draft.trigger_type === 'stage_changed' ||
            draft.trigger_type === 'scheduled'),
      },
    }).data,
  );
  const c = draft.trigger_config;
  const set = (k: string, v: unknown) =>
    onChange({
      ...c,
      [k]: v === null || v === '' || v === '__none' ? undefined : v,
    });
  if (draft.trigger_type === 'field_updated') {
    const f = fields.find((x) => x.slug === c.field);
    const opts = f ? itemsOf(f) : [];
    return (
      <div className="grid gap-3">
        <SimpleSelect
          label={t('field')}
          value={(c.field as string) ?? null}
          allowEmpty
          onChange={(v) => onChange({ field: v === '__none' ? undefined : v })}
          options={fields
            .filter((x) => !['rich', 'card'].includes(x.type))
            .map((x) => ({ value: x.slug, label: x.name }))}
        />
        {opts.length > 0 ? (
          <>
            <SimpleSelect
              label={t('from')}
              value={(c.from as string) ?? null}
              allowEmpty
              onChange={(v) => set('from', v)}
              options={opts.map((o) => ({ value: o, label: o }))}
            />
            <SimpleSelect
              label={t('to')}
              value={(c.to as string) ?? null}
              allowEmpty
              onChange={(v) => set('to', v)}
              options={opts.map((o) => ({ value: o, label: o }))}
            />
          </>
        ) : (
          <>
            <TextInput
              label={t('from')}
              value={(c.from as string) ?? ''}
              onChange={(v) => set('from', v)}
            />
            <TextInput
              label={t('to')}
              value={(c.to as string) ?? ''}
              onChange={(v) => set('to', v)}
            />
          </>
        )}
      </div>
    );
  }
  if (draft.trigger_type === 'stage_changed') {
    const stages = list?.stages ?? [];
    return (
      <div className="grid gap-3">
        <SimpleSelect
          label={t('from')}
          value={((c.from as string[]) ?? [])[0] ?? null}
          allowEmpty
          onChange={(v) => set('from', v && v !== '__none' ? [v] : undefined)}
          options={stages.map((s) => ({ value: s.id, label: s.name }))}
        />
        <SimpleSelect
          label={t('to')}
          value={((c.to as string[]) ?? [])[0] ?? null}
          allowEmpty
          onChange={(v) => set('to', v && v !== '__none' ? [v] : undefined)}
          options={stages.map((s) => ({ value: s.id, label: s.name }))}
          testId="trigger-to"
        />
      </div>
    );
  }
  if (draft.trigger_type === 'scheduled') {
    const every = (c.every as string) ?? 'day';
    const stages = list?.stages ?? [];
    return (
      <div className="grid gap-3">
        <SimpleSelect
          label={t('every')}
          value={every}
          onChange={(v) => v && onChange({ ...c, every: v })}
          options={['hour', 'day', 'week', 'month'].map((x) => ({
            value: x,
            label: t(`everyOptions.${x}`),
          }))}
          testId="schedule-every"
        />
        {every === 'week' && (
          <SimpleSelect
            label={t('weekday')}
            value={String((c.weekday as number) ?? 0)}
            onChange={(v) => v && onChange({ ...c, weekday: Number(v) })}
            options={[0, 1, 2, 3, 4, 5, 6].map((d) => ({
              value: String(d),
              label: t(`weekdays.${d}`),
            }))}
          />
        )}
        {every === 'month' && (
          <TextInput
            label={t('dayOfMonth')}
            value={String((c.day as number) ?? 1)}
            onChange={(v) => {
              const n = Math.min(28, Math.max(1, Number(v) || 1));
              onChange({ ...c, day: n });
            }}
          />
        )}
        <TextInput
          label={every === 'hour' ? t('atMinute') : t('atTime')}
          value={(c.at as string) ?? '08:00'}
          onChange={(v) => onChange({ ...c, at: v })}
          placeholder="08:00"
          maxLength={5}
        />
        {stages.length > 0 && (
          <SimpleSelect
            label={t('forIssuesIn')}
            value={(c.stage_id as string) ?? null}
            allowEmpty
            onChange={(v) =>
              onChange({ ...c, stage_id: v && v !== '__none' ? v : undefined })
            }
            options={stages.map((s) => ({ value: s.id, label: s.name }))}
          />
        )}
        <p className="text-xs text-muted">{t('scheduleHint')}</p>
      </div>
    );
  }
  if (draft.trigger_type === 'date_arrives') {
    const dates = fields.filter(
      (x) => x.type === 'date' || x.type === 'date_time',
    );
    // Hours before (negative) or after (positive) the date; stored as minutes.
    const hours =
      typeof c.offset_minutes === 'number' ? String(c.offset_minutes / 60) : '';
    return (
      <div className="grid gap-3">
        <SimpleSelect
          label={t('dateField')}
          value={(c.field as string) ?? 'due_at'}
          onChange={(v) => v && onChange({ ...c, field: v })}
          options={dates.map((x) => ({ value: x.slug, label: x.name }))}
          testId="date-field"
        />
        <TextInput
          label={t('offsetHours')}
          value={hours}
          onChange={(v) => {
            const n = Number(v);
            onChange({
              ...c,
              offset_minutes:
                v.trim() === '' || !Number.isFinite(n)
                  ? undefined
                  : Math.round(n * 60),
            });
          }}
          placeholder="-24"
        />
        <p className="text-xs text-muted">{t('dateHint')}</p>
      </div>
    );
  }
  if (
    draft.trigger_type === 'assignee_added' ||
    draft.trigger_type === 'assignee_removed'
  ) {
    return (
      <SimpleSelect
        label={t('user')}
        value={(c.user_id as string) ?? null}
        allowEmpty
        onChange={(v) => set('user_id', v)}
        options={members.map((m) => ({ value: m.user_id, label: fullName(m) }))}
      />
    );
  }
  return null;
}

export function StepConfig({
  step,
  fields,
  members,
  lists,
  defaultList,
  types = [],
  onChange,
}: {
  step: StepIo;
  /** The issue types of the project, for conditions and new issues. */
  types?: { id: string; name: string }[];
  fields: FieldOut[];
  members: Member[];
  lists: { id: string; name: string }[];
  defaultList?: string;
  onChange: (c: Record<string, unknown>) => void;
}) {
  const t = useTranslations('automations');
  const c = step.config as Record<string, unknown>;
  const targetList = (c.list_id as string) ?? defaultList;
  const list = body(
    useGetList(targetList ?? '', {
      query: {
        enabled:
          !!targetList &&
          (['set_stage', 'create_card'].includes(step.action_type) ||
            (step.action_type === 'condition' && c.field === 'stage')),
      },
    }).data,
  );
  // What the form shows must be what gets saved: persist the default list right away.
  useEffect(() => {
    if (step.action_type === 'create_card' && !c.list_id && targetList)
      onChange({ ...c, list_id: targetList });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [step.action_type, targetList]);
  const dynamic = (keys: readonly string[]) =>
    keys.map((k) => ({ value: k, label: t(`people.${k.slice(1)}`) }));
  switch (step.action_type) {
    case 'set_field': {
      const f = fields.find((x) => x.slug === c.field);
      const coerce = (v: string): unknown =>
        f && ['number', 'percentage', 'currency'].includes(f.type)
          ? v === ''
            ? null
            : Number(v)
          : f?.type === 'checkbox'
            ? v === 'true'
            : f && ['user', 'dropdown', 'label'].includes(f.type) && f.multiple
              ? [v]
              : v;
      const opts = f
        ? f.type === 'user'
          ? members.map((m) => ({ value: m.user_id, label: fullName(m) }))
          : itemsOf(f).map((o) => ({ value: o, label: o }))
        : [];
      return (
        <div className="grid gap-3">
          <SimpleSelect
            label={t('field')}
            value={(c.field as string) ?? null}
            onChange={(v) => v && onChange({ field: v })}
            options={fields
              .filter((x) => !['rich', 'card'].includes(x.type))
              .map((x) => ({ value: x.slug, label: x.name }))}
          />
          {!!f?.multiple && (
            <SimpleSelect
              label={t('changeMode')}
              value={(c.mode as string) ?? 'set'}
              onChange={(v) =>
                v && onChange({ ...c, mode: v === 'set' ? undefined : v })
              }
              options={['set', 'add', 'remove'].map((m) => ({
                value: m,
                label: t(`changeModes.${m}`),
              }))}
              testId="set-mode"
            />
          )}
          {opts.length > 0 ? (
            <SimpleSelect
              label={t('value')}
              value={
                Array.isArray(c.value)
                  ? (c.value[0] as string)
                  : ((c.value as string) ?? null)
              }
              onChange={(v) => v && onChange({ ...c, value: coerce(v) })}
              options={opts}
            />
          ) : (
            <TextInput
              label={t('value')}
              value={
                c.value === undefined || c.value === null ? '' : String(c.value)
              }
              onChange={(v) => onChange({ ...c, value: coerce(v) })}
            />
          )}
        </div>
      );
    }
    case 'set_stage':
      return (
        <div className="grid gap-3">
          <SimpleSelect
            label={t('list')}
            value={targetList ?? null}
            onChange={(v) => v && onChange({ list_id: v })}
            options={lists.map((l) => ({ value: l.id, label: l.name }))}
          />
          <SimpleSelect
            label={t('stage')}
            value={(c.stage_id as string) ?? null}
            onChange={(v) => v && onChange({ ...c, stage_id: v })}
            options={(list?.stages ?? []).map((s) => ({
              value: s.id,
              label: s.name,
            }))}
            testId="set-stage"
          />
        </div>
      );
    case 'change_assignee': {
      const people = members.map((m) => ({
        value: m.user_id,
        label: fullName(m),
      }));
      return (
        <div className="grid gap-3">
          <SimpleSelect
            label={t('add')}
            value={
              c.clear && !((c.add as string[]) ?? []).length
                ? '$nobody'
                : (((c.add as string[]) ?? [])[0] ?? null)
            }
            allowEmpty
            onChange={(v) =>
              onChange({
                ...c,
                add: v && v !== '__none' && v !== '$nobody' ? [v] : [],
                // "Unassigned" takes everyone off.
                clear: v === '$nobody' ? true : undefined,
              })
            }
            options={[
              { value: '$nobody', label: t('people.nobody') },
              ...dynamic(['$reporter', '$initiator']),
              ...people,
            ]}
            testId="assign-add"
          />
          <SimpleSelect
            label={t('remove')}
            value={((c.remove as string[]) ?? [])[0] ?? null}
            allowEmpty
            onChange={(v) =>
              onChange({ ...c, remove: v && v !== '__none' ? [v] : [] })
            }
            options={[...dynamic(['$reporter', '$initiator']), ...people]}
          />
        </div>
      );
    }
    case 'condition': {
      const isStage = c.field === 'stage';
      const f = fields.find((x) => x.slug === c.field);
      const op = String(c.operator ?? 'equals');
      const noValue = ['is_empty', 'is_not_empty'].includes(op);
      const several = ['one_of', 'not_one_of'].includes(op);
      const people = members.map((m) => ({
        value: m.user_id,
        label: fullName(m),
      }));
      const opts = isStage
        ? (list?.stages ?? []).map((s) => ({ value: s.id, label: s.name }))
        : c.field === '$type'
          ? types.map((x) => ({ value: x.id, label: x.name }))
          : c.field === '$initiator'
            ? people
            : f
              ? f.type === 'user'
                ? people
                : itemsOf(f).map((o) => ({ value: o, label: o }))
              : [];
      // "Is one of" holds a list, every other operator one value.
      const picked = Array.isArray(c.value)
        ? (c.value as string[])
        : c.value
          ? [String(c.value)]
          : [];
      return (
        <div className="grid gap-3" data-testid="condition-config">
          <SimpleSelect
            label={t('field')}
            value={(c.field as string) ?? null}
            onChange={(v) =>
              v &&
              onChange({
                field: v,
                operator: c.operator ?? 'equals',
                match: c.match,
              })
            }
            options={[
              { value: 'stage', label: t('stage') },
              { value: '$type', label: t('issueType') },
              { value: '$initiator', label: t('people.initiator') },
              ...fields
                .filter((x) => !['rich', 'card'].includes(x.type))
                .map((x) => ({ value: x.slug, label: x.name })),
            ]}
            testId="condition-field"
          />
          <SimpleSelect
            label={t('operator')}
            value={op}
            onChange={(v) =>
              v &&
              onChange({
                ...c,
                operator: v,
                value: ['one_of', 'not_one_of'].includes(v)
                  ? picked
                  : (picked[0] ?? c.value),
              })
            }
            options={OPERATORS.map((o) => ({
              value: o,
              label: t(`operators.${o}`),
            }))}
            testId="condition-operator"
          />
          {noValue ? null : several && opts.length > 0 ? (
            <fieldset className="grid gap-2" data-testid="condition-values">
              <legend className="pb-1 text-sm font-medium">{t('value')}</legend>
              {opts.map((o) => (
                <Checkbox
                  key={o.value}
                  isSelected={picked.includes(o.value)}
                  onChange={(on) =>
                    onChange({
                      ...c,
                      value: on
                        ? [...picked, o.value]
                        : picked.filter((x) => x !== o.value),
                    })
                  }
                >
                  <Checkbox.Content>
                    <Checkbox.Control>
                      <Checkbox.Indicator />
                    </Checkbox.Control>
                    <Label>{o.label}</Label>
                  </Checkbox.Content>
                </Checkbox>
              ))}
            </fieldset>
          ) : opts.length > 0 ? (
            <SimpleSelect
              label={t('value')}
              value={picked[0] ?? null}
              onChange={(v) => v && onChange({ ...c, value: v })}
              options={opts}
              testId="condition-value"
            />
          ) : (
            <TextInput
              label={several ? t('valueList') : t('value')}
              value={picked.join(', ')}
              onChange={(v) =>
                onChange({
                  ...c,
                  value: several ? v.split(',').map((x) => x.trimStart()) : v,
                })
              }
            />
          )}
          <p className="text-xs text-muted">{t('conditionHint')}</p>
        </div>
      );
    }
    case 'else_branch':
      return <p className="text-sm text-muted">{t('elseHint')}</p>;
    case 'clone_card':
      return (
        <div className="grid gap-3">
          <TextInput
            label={t('clonePrefix')}
            value={(c.prefix as string) ?? 'CLONE - '}
            onChange={(v) => onChange({ ...c, prefix: v })}
            maxLength={40}
          />
          <p className="text-xs text-muted">{t('cloneHint')}</p>
        </div>
      );
    case 'delete_issue':
      return <p className="text-sm text-danger">{t('deleteHint')}</p>;
    case 'manage_watchers': {
      const options = [
        ...dynamic(DYNAMIC_PEOPLE),
        ...members.map((m) => ({ value: m.user_id, label: fullName(m) })),
      ];
      return (
        <div className="grid gap-3">
          {(['add', 'remove'] as const).map((key) => (
            <SimpleSelect
              key={key}
              label={t(key === 'add' ? 'watchAdd' : 'watchRemove')}
              value={((c[key] as string[]) ?? [])[0] ?? null}
              allowEmpty
              onChange={(v) =>
                onChange({ ...c, [key]: v && v !== '__none' ? [v] : [] })
              }
              options={options}
              testId={`watch-${key}`}
            />
          ))}
        </div>
      );
    }
    case 'log_work':
      return (
        <div className="grid gap-3">
          <TextInput
            label={t('workHours')}
            type="number"
            value={c.minutes ? String(Number(c.minutes) / 60) : ''}
            onChange={(v) =>
              onChange({
                ...c,
                minutes: v ? Math.round(Number(v) * 60) : undefined,
              })
            }
          />
          <TextInput
            label={t('workComment')}
            value={(c.comment as string) ?? ''}
            onChange={(v) => onChange({ ...c, comment: v })}
            maxLength={1000}
          />
        </div>
      );
    case 'link_issues':
      return (
        <div className="grid gap-3">
          <SimpleSelect
            label={t('linkType')}
            value={(c.link_type as string) ?? 'relates'}
            onChange={(v) => v && onChange({ ...c, link_type: v })}
            options={['blocks', 'duplicates', 'relates', 'clones'].map((x) => ({
              value: x,
              label: t(`linkTypes.${x}`),
            }))}
          />
          <TextInput
            label={t('issueKey')}
            value={(c.issue_key as string) ?? ''}
            onChange={(v) => onChange({ ...c, issue_key: v })}
            placeholder="ACME-12"
            maxLength={40}
          />
        </div>
      );
    case 'log_action':
      return (
        <TextAreaInput
          label={t('logMessage')}
          rows={2}
          value={(c.message as string) ?? ''}
          onChange={(v) => onChange({ message: v })}
          maxLength={500}
        />
      );
    case 'create_comment':
      return (
        <TextAreaInput
          label={t('comment')}
          rows={3}
          value={(c.content as string) ?? ''}
          onChange={(v) => onChange({ content: v })}
          maxLength={20000}
        />
      );
    case 'create_card':
      return (
        <div className="grid gap-3">
          <SimpleSelect
            label={t('list')}
            value={targetList ?? null}
            onChange={(v) => v && onChange({ ...c, list_id: v })}
            options={lists.map((l) => ({ value: l.id, label: l.name }))}
          />
          <SimpleSelect
            label={t('stage')}
            value={(c.stage_id as string) ?? null}
            allowEmpty
            onChange={(v) =>
              onChange({ ...c, stage_id: v && v !== '__none' ? v : undefined })
            }
            options={(list?.stages ?? []).map((s) => ({
              value: s.id,
              label: s.name,
            }))}
          />
          <TextInput
            label={t('cardTitle')}
            value={String(
              ((c.data as Record<string, unknown>) ?? {}).title ?? '',
            )}
            onChange={(v) =>
              onChange({
                ...c,
                data: { ...(c.data as object | undefined), title: v },
              })
            }
            maxLength={500}
          />
          <SimpleSelect
            label={t('issueType')}
            value={(c.card_type_id as string) ?? null}
            allowEmpty
            onChange={(v) =>
              onChange({
                ...c,
                card_type_id: v && v !== '__none' ? v : undefined,
              })
            }
            options={types.map((x) => ({ value: x.id, label: x.name }))}
            testId="new-type"
          />
          {fields
            .filter(
              (x) =>
                x.type === 'dropdown' && !x.multiple && itemsOf(x).length > 0,
            )
            .map((x) => {
              const data = (c.data as Record<string, unknown>) ?? {};
              return (
                <SimpleSelect
                  key={x.slug}
                  label={x.name}
                  value={(data[x.slug] as string) ?? null}
                  allowEmpty
                  onChange={(v) =>
                    onChange({
                      ...c,
                      data: {
                        ...data,
                        [x.slug]: v && v !== '__none' ? v : undefined,
                      },
                    })
                  }
                  options={itemsOf(x).map((o) => ({ value: o, label: o }))}
                />
              );
            })}
        </div>
      );
    case 'send_webhook':
      return <WebRequestConfig c={c} onChange={onChange} />;
    case 'send_email':
      return (
        <div className="flex flex-col gap-2">
          <SimpleSelect
            label={t('to')}
            value={(c.to as string) ?? null}
            onChange={(v) => v && onChange({ ...c, to: v })}
            options={[
              ...dynamic(DYNAMIC_PEOPLE),
              ...members.map((m) => ({
                value: m.user_id,
                label: fullName(m),
              })),
            ]}
            testId="email-to"
          />
          <TextInput
            label={t('subject')}
            value={(c.subject as string) ?? ''}
            onChange={(v) => onChange({ ...c, subject: v })}
            maxLength={200}
          />
          <TextAreaInput
            label={t('emailBody')}
            rows={4}
            value={(c.body as string) ?? ''}
            onChange={(v) => onChange({ ...c, body: v })}
            maxLength={20000}
          />
        </div>
      );
    case 'create_sub_card':
      return (
        <div className="grid gap-3">
          <TextInput
            label={t('cardTitle')}
            value={String(
              ((c.data as Record<string, unknown>) ?? {}).title ?? '',
            )}
            onChange={(v) =>
              onChange({
                ...c,
                data: { ...(c.data as object | undefined), title: v },
              })
            }
            maxLength={500}
          />
          <SimpleSelect
            label={t('issueType')}
            value={(c.card_type_id as string) ?? null}
            allowEmpty
            onChange={(v) =>
              onChange({
                ...c,
                card_type_id: v && v !== '__none' ? v : undefined,
              })
            }
            options={types.map((x) => ({ value: x.id, label: x.name }))}
            testId="new-type"
          />
          {fields
            .filter(
              (x) =>
                x.type === 'dropdown' && !x.multiple && itemsOf(x).length > 0,
            )
            .map((x) => {
              const data = (c.data as Record<string, unknown>) ?? {};
              return (
                <SimpleSelect
                  key={x.slug}
                  label={x.name}
                  value={(data[x.slug] as string) ?? null}
                  allowEmpty
                  onChange={(v) =>
                    onChange({
                      ...c,
                      data: {
                        ...data,
                        [x.slug]: v && v !== '__none' ? v : undefined,
                      },
                    })
                  }
                  options={itemsOf(x).map((o) => ({ value: o, label: o }))}
                />
              );
            })}
        </div>
      );
    default:
      return null;
  }
}

type Header = { name: string; value: string; hidden?: boolean };

/**
 * The web request of Jira's automation ("Send web request"): the address, the method, what is
 * sent (the issue as JSON, the signed event of this app, or text of one's own), headers, and
 * whether the rule waits for the answer.
 */
function WebRequestConfig({
  c,
  onChange,
}: {
  c: Record<string, unknown>;
  onChange: (c: Record<string, unknown>) => void;
}) {
  const t = useTranslations('automations');
  const method = (c.method as string) ?? 'POST';
  // Rules from before the choice: `raw` meant "as written", the rest the signed event.
  const mode = (c.mode as string) ?? (c.raw === true ? 'custom' : 'automation');
  const headers = (Array.isArray(c.headers) ? c.headers : []) as Header[];
  const sendsBody = method !== 'GET' && method !== 'DELETE';
  const setHeaders = (h: Header[]) =>
    onChange({ ...c, headers: h.length ? h : undefined });
  const custom =
    typeof c.body === 'string'
      ? c.body
      : c.body
        ? JSON.stringify(c.body, null, 2)
        : '';
  return (
    <div className="flex flex-col gap-3" data-testid="web-request">
      <TextInput
        label={t('webhookUrl')}
        value={(c.url as string) ?? ''}
        onChange={(v) => onChange({ ...c, url: v })}
        placeholder="https://hooks.example.com/…"
        maxLength={2000}
      />
      <p className="-mt-1 text-xs text-muted">{t('webhookUrlHelp')}</p>
      <SimpleSelect
        label={t('httpMethod')}
        value={method}
        onChange={(v) => v && onChange({ ...c, method: v })}
        options={['POST', 'GET', 'PUT', 'PATCH', 'DELETE'].map((m) => ({
          value: m,
          label: m,
        }))}
        testId="webhook-method"
      />
      {sendsBody && (
        <>
          <SimpleSelect
            label={t('requestBody')}
            value={mode}
            onChange={(v) => v && onChange({ ...c, mode: v, raw: undefined })}
            options={['issue', 'automation', 'custom'].map((m) => ({
              value: m,
              label: t(`bodyMode.${m}`),
            }))}
            testId="webhook-mode"
          />
          <p className="-mt-1 text-xs text-muted">
            {t(`bodyModeHelp.${mode}`)}
          </p>
          {mode === 'custom' && (
            <>
              <TextAreaInput
                label={t('customData')}
                rows={6}
                value={custom}
                onChange={(v) => onChange({ ...c, body: v || undefined })}
              />
              <p className="-mt-1 text-xs text-muted">
                {t('customDataHelp', { example: '{{issue.key}}' })}
              </p>
            </>
          )}
        </>
      )}
      <div className="flex flex-col gap-2">
        <p className="text-sm font-medium">{t('headers')}</p>
        {headers.map((h, i) => (
          <div
            key={i}
            className="flex items-end gap-2"
            data-testid={`header-${i}`}
          >
            <div className="min-w-0 flex-1">
              <TextInput
                label={t('headerName')}
                value={h.name}
                onChange={(v) =>
                  setHeaders(
                    headers.map((x, j) => (j === i ? { ...x, name: v } : x)),
                  )
                }
                placeholder="Authorization"
                maxLength={100}
              />
            </div>
            <div className="min-w-0 flex-1">
              <TextInput
                label={t('headerValue')}
                type={h.hidden ? 'password' : 'text'}
                value={h.value}
                onChange={(v) =>
                  setHeaders(
                    headers.map((x, j) => (j === i ? { ...x, value: v } : x)),
                  )
                }
                maxLength={2000}
              />
            </div>
            <Button
              isIconOnly
              size="sm"
              variant="ghost"
              aria-label={t('removeHeader')}
              onPress={() => setHeaders(headers.filter((_, j) => j !== i))}
            >
              <Trash2 size={14} />
            </Button>
          </div>
        ))}
        <div className="flex flex-wrap items-center gap-3">
          <Button
            size="sm"
            variant="secondary"
            onPress={() => setHeaders([...headers, { name: '', value: '' }])}
            data-testid="add-header"
          >
            <Plus size={14} />
            {t('addHeader')}
          </Button>
          {headers.length > 0 && (
            <Switch
              isSelected={headers.some((h) => h.hidden)}
              onChange={(v) =>
                setHeaders(headers.map((h) => ({ ...h, hidden: v })))
              }
            >
              <Switch.Content>
                <Switch.Control>
                  <Switch.Thumb />
                </Switch.Control>
                <Label>{t('hideHeaderValues')}</Label>
              </Switch.Content>
            </Switch>
          )}
        </div>
      </div>
      <Switch
        isSelected={c.wait !== false}
        onChange={(v) => onChange({ ...c, wait: v ? undefined : false })}
        data-testid="webhook-wait"
      >
        <Switch.Content>
          <Switch.Control>
            <Switch.Thumb />
          </Switch.Control>
          <Label>{t('waitForResponse')}</Label>
        </Switch.Content>
      </Switch>
      <p className="-mt-1 text-xs text-muted">
        {t('waitForResponseHelp', {
          example: '{{webhookResponse.status}}, {{webhookResponse.body}}',
        })}
      </p>
      <p className="text-xs text-muted">
        {t('issuePlaceholders', {
          list: '{{issue.key}}, {{issue.summary}}, {{issue.url}}, {{issue.description}}, {{issue.status.name}}, {{issue.issueType.name}}, {{issue.priority.name}}, {{issue.assignee.displayName}}, {{issue.reporter.displayName}}, {{issue.duedate}}, {{issue.labels}}, {{issue.project.name}}, {{issue.fields.<slug>}}',
          whole: '{{issue}}',
        })}
      </p>
    </div>
  );
}
