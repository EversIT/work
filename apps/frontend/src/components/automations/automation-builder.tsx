'use client';

import { routes } from '../../lib/routes';
import { branches, elseArm, emptyElse } from '../../lib/automation-branches';
import { confirmAction } from '../ui/confirm-bar';
import { Button, Switch, toast, Label } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRightLeft,
  CalendarClock,
  ChevronDown,
  ChevronUp,
  Columns3,
  FilePlus2,
  FileX,
  Copy,
  GitBranch,
  Lightbulb,
  Link2,
  CornerDownRight,
  Clock,
  GripVertical,
  ListTree,
  Mail,
  MessageSquare,
  MessageSquareDiff,
  MessageSquareX,
  MousePointerClick,
  Loader2,
  Paperclip,
  Pencil,
  Play,
  ScrollText,
  SlidersHorizontal,
  Sparkles,
  Plus,
  Trash2,
  UserRoundPlus,
  Webhook,
  Zap,
  type LucideIcon,
  Eye,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useEffect, useMemo, useState } from 'react';
import { useGetList } from '../../api/generated/lists/lists';
import {
  explainRule,
  resolveDraft,
  type RuleLookups,
  usesStatus,
} from '../../lib/automation-text';
import type { Problem } from '../../lib/automation-check';
import { useAiStatus } from '../../lib/ai';
import { checkRule } from '../../lib/automation-check';
import { RuleGuide } from './rule-guide';
import { TEMPLATES } from '../../lib/automation-templates';
import { AiRuleBar } from './ai-rule';
import {
  useCreateAutomation,
  useGetAutomation,
  useUpdateAutomation,
} from '../../api/generated/automations/automations';
import type { AutomationOut, FieldOut } from '../../api/generated/model';
import { useGetWorkspaceTree } from '../../api/generated/spaces/spaces';
import { body, errorKind, serverMessage } from '../../lib/api';
import { useCardTypes, useMembers, useWorkspace } from '../../lib/hooks';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { SettingsSkeleton } from '../ui/settings';
import {
  ACTIONS,
  Runs,
  StepConfig,
  TRIGGERS,
  TriggerConfig,
  type Draft,
} from './parts';

const ACTION_ICON: Record<string, LucideIcon> = {
  set_field: Pencil,
  set_stage: Columns3,
  change_assignee: UserRoundPlus,
  create_comment: MessageSquare,
  create_card: FilePlus2,
  create_sub_card: ListTree,
  send_webhook: Webhook,
  send_email: Mail,
  condition: GitBranch,
  else_branch: CornerDownRight,
  clone_card: Copy,
  link_issues: Link2,
  delete_issue: Trash2,
  manage_watchers: Eye,
  log_work: Clock,
  log_action: ScrollText,
};
const TRIGGER_ICON: Record<string, LucideIcon> = {
  card_created: FilePlus2,
  field_updated: Pencil,
  stage_changed: ArrowRightLeft,
  comment_created: MessageSquare,
  comment_updated: MessageSquareDiff,
  comment_deleted: MessageSquareX,
  card_deleted: FileX,
  attachment_added: Paperclip,
  attachment_removed: Paperclip,
  assignee_added: UserRoundPlus,
  assignee_removed: UserRoundPlus,
  date_arrives: CalendarClock,
  webhook: Webhook,
  manual: MousePointerClick,
  scheduled: Clock,
};

/** The palette in groups, so a person finds what they look for by what it does. */
const TRIGGER_GROUPS: { key: string; items: string[] }[] = [
  {
    key: 'issues',
    items: ['card_created', 'field_updated', 'stage_changed', 'card_deleted'],
  },
  {
    key: 'comments',
    items: [
      'comment_created',
      'comment_updated',
      'comment_deleted',
      'attachment_added',
      'attachment_removed',
    ],
  },
  { key: 'people', items: ['assignee_added', 'assignee_removed'] },
  { key: 'time', items: ['scheduled', 'date_arrives', 'manual'] },
  { key: 'outside', items: ['webhook'] },
];
const ACTION_GROUPS: { key: string; items: string[] }[] = [
  { key: 'logic', items: ['condition'] },
  {
    key: 'change',
    items: [
      'set_field',
      'set_stage',
      'change_assignee',
      'link_issues',
      'manage_watchers',
      'log_work',
      'delete_issue',
    ],
  },
  { key: 'create', items: ['create_card', 'create_sub_card', 'clone_card'] },
  {
    key: 'tell',
    items: ['create_comment', 'send_email', 'send_webhook', 'log_action'],
  },
];

let keySeq = 0;
const nextKey = () => `s${++keySeq}`;

const STEP = 'application/x-work-step';
const NEW_ACTION = 'application/x-work-action';

const blankStep = (action: string) => ({
  action_type: action,
  config:
    action === 'create_comment'
      ? { content: '' }
      : action === 'condition'
        ? { operator: 'equals' }
        : action === 'log_action'
          ? { message: '' }
          : {},
});

type Selection =
  | 'trigger'
  | 'rule'
  | 'log'
  | number
  /** The component picker: for the trigger, or for a new step at this place. */
  /** `otherwise`: the step is meant for "Else", which the rule may not have yet. */
  | { pick: 'trigger' | number; otherwise?: boolean };

/**
 * The page where an automation is built: the rule as a flow on a canvas (a trigger, then actions
 * in order), a palette to take actions from, and a panel to set up whatever is selected. Actions
 * are put in place and re-ordered by dragging them; the same can be done with the buttons.
 */
export function AutomationBuilder({
  workspaceId,
  id,
  listId,
  describe,
  template,
}: {
  workspaceId: string;
  /** `new`, or the id of the rule. */
  id: string;
  /** The project the rule was opened from; it is the scope of a new rule. */
  listId?: string;
  /** A sentence to draft the rule from ("Create with AI" in the list). */
  describe?: string;
  /** A ready-made rule from the template library. */
  template?: string;
}) {
  const existing = useGetAutomation(id, { query: { enabled: id !== 'new' } });
  const rule = body(existing.data);
  if (id !== 'new' && !rule)
    return (
      <div className="mx-auto max-w-3xl p-6">
        <SettingsSkeleton />
      </div>
    );
  return (
    <BuilderInner
      key={rule?.id ?? 'new'}
      workspaceId={workspaceId}
      rule={rule}
      listId={listId}
      describe={describe}
      template={template}
    />
  );
}

function BuilderInner({
  workspaceId,
  rule,
  listId,
  describe,
  template,
}: {
  workspaceId: string;
  rule?: AutomationOut;
  listId?: string;
  describe?: string;
  template?: string;
}) {
  const t = useTranslations('automations');
  const locale = useLocale();
  const te = useTranslations('errors');
  const router = useRouter();
  const qc = useQueryClient();
  const workspace = useWorkspace(workspaceId);
  const members = useMembers(workspace?.project_id);
  const types = useCardTypes(workspaceId);
  const tree = body(useGetWorkspaceTree(workspaceId).data);
  const create = useCreateAutomation();
  const update = useUpdateAutomation();
  const lists = useMemo(
    () => tree?.spaces.flatMap((s) => s.lists) ?? [],
    [tree],
  );
  const fields: FieldOut[] = types
    .flatMap((c) => c.fields)
    .filter((f, i, a) => a.findIndex((x) => x.slug === f.slug) === i);

  const initial: Draft = useMemo(
    () =>
      rule
        ? {
            name: rule.name,
            trigger_type: rule.trigger_type,
            trigger_config: (rule.trigger_config ?? {}) as Record<
              string,
              unknown
            >,
            steps: rule.steps,
            list:
              rule.locations.find((l) => l.location_type === 'list')
                ?.location_id ?? null,
          }
        : {
            name: '',
            trigger_type: 'card_created',
            trigger_config: {},
            steps: [blankStep('create_comment')],
            list: listId ?? null,
          },
    [rule, listId],
  );
  const [draft, setDraft] = useState<Draft>(initial);
  /** The AI is still writing steps: the place of the next one is shown in the flow. */
  const [writing, setWriting] = useState(false);
  // Stable keys, so a step keeps its identity (and does not replay its entrance) when moved.
  const [keys, setKeys] = useState<string[]>(() =>
    initial.steps.map(() => nextKey()),
  );
  const [enabled, setEnabled] = useState(rule?.is_enabled ?? true);
  const [selected, setSelected] = useState<Selection>(
    rule ? 'trigger' : 'rule',
  );
  const [saved, setSaved] = useState(
    JSON.stringify({ d: initial, e: rule?.is_enabled ?? true }),
  );
  const [error, setError] = useState<string | null>(null);
  const aiOn = !!useAiStatus();
  const [aiOpen, setAiOpen] = useState(!!describe);
  const [dragging, setDragging] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);

  const scopeList = body(
    useGetList(draft.list ?? '', { query: { enabled: !!draft.list } }).data,
  );
  // A sentence that names a status needs a board to take it from: without a choice the first.
  const aiListId = draft.list ?? lists[0]?.id;
  const aiList = body(
    useGetList(aiListId ?? '', { query: { enabled: !!aiListId } }).data,
  );
  // A template from the library fills a new rule once the names it uses can be looked up.
  const [templated, setTemplated] = useState(false);
  const tplStages = scopeList?.stages;
  const tplReady =
    !rule &&
    !templated &&
    !!template &&
    fields.length > 0 &&
    members.length > 0 &&
    (!draft.list || !!tplStages);
  // Set while rendering, like the sentence of "Create with AI": once, when the lookups are there.
  if (tplReady) {
    setTemplated(true);
    const tpl = TEMPLATES.find((x) => x.id === template);
    const r =
      tpl &&
      resolveDraft(tpl.draft, {
        fields,
        stages: tplStages ?? [],
        members: members as RuleLookups['members'],
      });
    if (tpl && r) {
      setDraft({
        ...draft,
        name: t(`tpl.${tpl.id}`),
        trigger_type: r.rule.trigger_type,
        trigger_config: r.rule.trigger_config,
        steps: r.rule.steps,
      });
      setKeys(r.rule.steps.map(() => nextKey()));
      setSelected('trigger');
    }
  }

  /** A new trigger or its settings, keeping what belongs to the rule: may rules start it. */
  const triggerConfig = (cfg: Record<string, unknown>) =>
    draft.trigger_config.allow_rule_trigger
      ? { ...cfg, allow_rule_trigger: true }
      : cfg;
  const dirty = JSON.stringify({ d: draft, e: enabled }) !== saved;
  useEffect(() => {
    if (!dirty) return;
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [dirty]);

  const listName = lists.find((l) => l.id === draft.list);
  const wsKey = workspace?.key_prefix ?? '';
  const settingsPath = (() => {
    const l = lists.find((x) => x.id === (listId ?? draft.list));
    return l
      ? routes.projectSettings(wsKey, l.slug, 'automations')
      : routes.workspaceSettings(wsKey, 'automations');
  })();

  // ---- edits to the flow ----
  /** Puts new steps and their keys in place; an "Else" left without steps goes with them. */
  const putSteps = (steps: Draft['steps'], next: string[]) => {
    const drop = emptyElse(steps);
    setDraft((d) => ({ ...d, steps: drop ? steps.slice(0, -1) : steps }));
    setKeys(drop ? next.slice(0, -1) : next);
  };
  const block = branches(draft.steps);
  const insertStep = (at: number, action: string, otherwise = false) => {
    // The first step of "Else" brings the marker that opens it.
    const open = otherwise && !!block && !elseArm(block);
    const added = [
      ...(open ? [{ action_type: 'else_branch', config: {} }] : []),
      blankStep(action),
    ];
    const place = open ? draft.steps.length : at;
    putSteps(
      [...draft.steps.slice(0, place), ...added, ...draft.steps.slice(place)],
      [
        ...keys.slice(0, place),
        ...added.map(() => nextKey()),
        ...keys.slice(place),
      ],
    );
    setSelected(place + added.length - 1);
  };
  const moveStep = (from: number, to: number, otherwise = false) => {
    const open = otherwise && !!block && !elseArm(block);
    const steps = open
      ? [...draft.steps, { action_type: 'else_branch', config: {} }]
      : draft.steps;
    const ids = open ? [...keys, nextKey()] : keys;
    const goal = open ? steps.length : to;
    // `goal` is a position in the list as it was; moving down shifts it by one.
    const target = from < goal ? goal - 1 : goal;
    if (target === from || target < 0) return;
    const reorder = <T,>(a: T[]) => {
      const c = [...a];
      const [x] = c.splice(from, 1);
      c.splice(target, 0, x);
      return c;
    };
    putSteps(reorder(steps), reorder(ids));
    setSelected(Math.min(target, steps.length - 1));
  };
  const removeStep = async (i: number) => {
    // An arm without its condition goes with its steps (and, for the "If", every "Else"), after
    // asking when that takes anything along.
    const arm = block?.arms.find(
      (a) => a.conditions.length === 1 && a.conditions[0] === i,
    );
    // What goes besides the condition itself: [from, to).
    let from = i;
    let to = i + 1;
    let also = 0;
    if (arm && block) {
      const next = block.arms[block.arms.indexOf(arm) + 1];
      if (arm.marker < 0 && next) {
        // Without the "If" there is no "Else": the other arms go; "Then" stays.
        from = next.marker;
        to = draft.steps.length;
        also = to - from;
      } else if (arm.marker >= 0) {
        from = arm.marker;
        to = next?.marker ?? draft.steps.length;
        also = to - from - 2;
      }
    }
    if (
      also > 0 &&
      !(await confirmAction(t('removeIfElse'), { action: t('removeStep') }))
    )
      return;
    const keep = (_: unknown, j: number) => j !== i && (j < from || j >= to);
    putSteps(draft.steps.filter(keep), keys.filter(keep));
    setSelected('trigger');
  };
  /** A new "Else if", before the "Else". */
  const addElseIf = () => {
    const at = elseArm(block)?.marker ?? draft.steps.length;
    const added = [
      { action_type: 'else_branch', config: {} },
      blankStep('condition'),
    ];
    putSteps(
      [...draft.steps.slice(0, at), ...added, ...draft.steps.slice(at)],
      [...keys.slice(0, at), nextKey(), nextKey(), ...keys.slice(at)],
    );
    setSelected(at + 1);
  };
  /** "All of the conditions" or "one of them", for one arm. */
  const setMatch = (conditions: number[], any: boolean) =>
    setDraft((d) => ({
      ...d,
      steps: d.steps.map((x, j) =>
        conditions.includes(j)
          ? {
              ...x,
              config: {
                ...(x.config as Record<string, unknown>),
                match: any ? 'any' : undefined,
              },
            }
          : x,
      ),
    }));
  const setStep = (i: number, step: Draft['steps'][number]) =>
    setDraft((d) => ({
      ...d,
      steps: d.steps.map((x, j) => (j === i ? step : x)),
    }));

  const save = async () => {
    setError(null);
    if (!draft.name.trim()) {
      setSelected('rule');
      setError(t('nameRequired'));
      return;
    }
    const payload = {
      name: draft.name.trim(),
      trigger_type: draft.trigger_type,
      trigger_config: draft.trigger_config,
      steps: draft.steps,
      locations: draft.list
        ? [{ location_type: 'list', location_id: draft.list }]
        : [],
    };
    try {
      if (rule) {
        await update.mutateAsync({
          id: rule.id,
          data: { ...payload, is_enabled: enabled },
        });
        setSaved(JSON.stringify({ d: draft, e: enabled }));
        await qc.invalidateQueries();
        toast.success(t('savedRule'));
      } else {
        const res = await create.mutateAsync({
          id: workspaceId,
          data: { ...payload, is_enabled: enabled },
        });
        setSaved(JSON.stringify({ d: draft, e: enabled }));
        await qc.invalidateQueries();
        toast.success(t('savedRule'));
        if (res.status === 200)
          router.replace(routes.automation(wsKey, res.data.id, listId));
      }
    } catch (e) {
      setError(serverMessage(e) ?? te(errorKind(e)));
    }
  };

  // ---- drag and drop ----
  const dropAt = (index: number, e: React.DragEvent, otherwise = false) => {
    e.preventDefault();
    const step = e.dataTransfer.getData(STEP);
    const action = e.dataTransfer.getData(NEW_ACTION);
    setOver(null);
    setDragging(null);
    if (step !== '') moveStep(Number(step), index, otherwise);
    else if (action) insertStep(index, action, otherwise);
  };
  const acceptsDrop = (e: React.DragEvent) =>
    e.dataTransfer.types.includes(STEP) ||
    e.dataTransfer.types.includes(NEW_ACTION);

  const sel = selected;
  const stageName = (id: unknown) =>
    scopeList?.stages.find((s) => s.id === id)?.name ?? '';
  /** What a stored value is called: a status, an issue type, a person, or itself. */
  const valueName = (v: unknown): string => {
    const id = String(v ?? '');
    if (id.startsWith('$')) return t(`people.${id.slice(1)}`);
    const m = (members as RuleLookups['members']).find((x) => x.user_id === id);
    return (
      stageName(id) ||
      types.find((x) => x.id === id)?.name ||
      (m ? `${m.first_name} ${m.last_name}` : id)
    );
  };
  const summarise = (s: Draft['steps'][number]): string => {
    const c = s.config as Record<string, unknown>;
    switch (s.action_type) {
      case 'set_stage':
        return stageName(c.stage_id);
      case 'change_assignee': {
        const add = ((c.add as string[] | undefined) ?? []).map(valueName);
        const out = ((c.remove as string[] | undefined) ?? []).map(valueName);
        return [
          c.clear && !add.length ? t('people.nobody') : '',
          add.length ? `+ ${add.join(', ')}` : '',
          out.length ? `− ${out.join(', ')}` : '',
        ]
          .filter(Boolean)
          .join(' ');
      }
      case 'set_field':
        return c.field ? `${String(c.field)} = ${String(c.value ?? '')}` : '';
      case 'create_comment':
        return String(c.content ?? '').slice(0, 80);
      case 'create_card':
      case 'create_sub_card':
        return String(((c.data as Record<string, unknown>) ?? {}).title ?? '');
      case 'send_webhook':
        try {
          return new URL(String(c.url ?? '')).host;
        } catch {
          return '';
        }
      case 'send_email':
        return [c.to ? valueName(c.to) : '', String(c.subject ?? '')]
          .filter(Boolean)
          .join(': ');
      case 'log_action':
        return String(c.message ?? '').slice(0, 80);
      case 'log_work': {
        const h = Number(c.minutes ?? 0) / 60;
        return h ? `${Math.round(h * 100) / 100} h` : '';
      }
      case 'manage_watchers': {
        const add = ((c.add as string[] | undefined) ?? []).map(valueName);
        const out = ((c.remove as string[] | undefined) ?? []).map(valueName);
        return [
          add.length ? `+ ${add.join(', ')}` : '',
          out.length ? `− ${out.join(', ')}` : '',
        ]
          .filter(Boolean)
          .join(' ');
      }
      case 'link_issues':
        return String(c.issue_key ?? '');
      case 'clone_card':
        return String(c.prefix ?? 'CLONE - ');
      case 'condition':
        return c.field
          ? [
              c.field === 'stage'
                ? t('stage')
                : c.field === '$type'
                  ? t('issueType')
                  : c.field === '$initiator'
                    ? t('people.initiator')
                    : (fields.find((f) => f.slug === c.field)?.name ??
                      String(c.field)),
              t(`operators.${String(c.operator ?? 'equals')}`),
              ['is_empty', 'is_not_empty'].includes(String(c.operator))
                ? ''
                : ((Array.isArray(c.value) ? c.value : [c.value]) as unknown[])
                    .map(valueName)
                    .join(', '),
            ]
              .filter(Boolean)
              .join(' ')
          : '';
      default:
        return '';
    }
  };

  const problems = checkRule(draft);
  const problemAt = (at: Problem['at']) =>
    problems.find((p) => p.at === at)?.key;
  const summary = explainRule(
    draft,
    {
      fields,
      stages: scopeList?.stages ?? [],
      types,
      members: members as RuleLookups['members'],
    },
    t,
  );

  const stepNode = (i: number) => {
    const s = draft.steps[i];
    const plain = (x: { action_type: string }) =>
      x.action_type !== 'condition' && x.action_type !== 'else_branch';
    return (
      <FlowNode
        tone={s.action_type === 'condition' ? 'warning' : 'success'}
        label={
          s.action_type === 'condition'
            ? `${
                block?.arms.some(
                  (a) => a.marker >= 0 && a.conditions.includes(i),
                )
                  ? t('elseIf')
                  : t('ifLabel')
              } · ${t('conditionLabel')}`
            : `${elseArm(block)?.steps.includes(i) ? t('elseLabel') : t('then')} · ${t('step', { n: draft.steps.slice(0, i + 1).filter(plain).length })}`
        }
        icon={ACTION_ICON[s.action_type] ?? Play}
        title={t(`action.${s.action_type}`)}
        summary={summarise(s)}
        selected={sel === i}
        warn={problemAt(i) ? t('needsSetup') : undefined}
        onSelect={() => setSelected(i)}
        draggable
        isDragging={dragging === i}
        onDragStart={(e) => {
          e.dataTransfer.setData(STEP, String(i));
          e.dataTransfer.effectAllowed = 'move';
          setDragging(i);
        }}
        onDragEnd={() => {
          setDragging(null);
          setOver(null);
        }}
        onRemove={draft.steps.length > 1 ? () => void removeStep(i) : undefined}
        removeLabel={t('removeStep')}
        testId={`node-step-${i}`}
      />
    );
  };
  const connector = (i: number) => (
    <Connector
      index={i}
      active={over === i && dragging !== i && dragging !== i - 1}
      dragging={dragging !== null}
      onAdd={() => setSelected({ pick: i })}
      onOver={(e) => {
        if (!acceptsDrop(e)) return;
        e.preventDefault();
        setOver(i);
      }}
      onLeave={() => setOver((o) => (o === i ? null : o))}
      onDrop={(e) => dropAt(i, e)}
    />
  );
  /** The end of a branch: a place to drop onto, and a button to add to it. */
  const branchEnd = (at: number, otherwise: boolean, arm = 0) => {
    // Its own mark, so that only this end lights up (the end of "Then" shares its place).
    const mark = otherwise ? -1 : -2 - arm;
    const id = otherwise ? 'add-else' : arm ? `add-then-${arm}` : 'add-then';
    return (
      <div
        onDragOver={(e) => {
          if (!acceptsDrop(e)) return;
          e.preventDefault();
          setOver(mark);
        }}
        onDragLeave={() => setOver((o) => (o === mark ? null : o))}
        onDrop={(e) => dropAt(at, e, otherwise)}
        className={`mt-2 rounded-xl ${over === mark ? 'bg-accent-soft ring-2 ring-accent/50' : ''}`}
      >
        <Button
          variant="secondary"
          size="sm"
          onPress={() => setSelected({ pick: at, otherwise })}
          data-testid={id}
        >
          <Plus size={14} />
          {t('addAction')}
        </Button>
      </div>
    );
  };

  return (
    // On wide screens as high as the window: palette, flow and settings scroll each on their
    // own, so an action from far down the palette can still be dragged to the top of the flow.
    <div
      className="flex min-h-full flex-col lg:h-full lg:min-h-0"
      data-testid="automation-builder"
    >
      {/* Top bar: where you are, the name, on/off, and the one button that saves. */}
      <header className="sticky top-0 z-30 flex flex-wrap items-center gap-3 border-b border-separator bg-surface px-4 py-2.5 md:px-6">
        <Link
          href={settingsPath}
          data-testid="builder-back"
          className="flex h-8 items-center gap-2 rounded-md px-2 text-sm text-muted transition-colors hover:bg-default hover:text-foreground"
        >
          <ArrowLeft size={14} />
          {t('backToRules')}
        </Link>
        <span className="mx-1 hidden h-5 w-px bg-separator md:block" />
        <div className="min-w-48 flex-1 md:max-w-md">
          <TextInput
            label={t('ruleName')}
            value={draft.name}
            onChange={(v) => setDraft({ ...draft, name: v })}
            maxLength={100}
            placeholder={t('untitled')}
          />
        </div>
        <div className="ml-auto flex items-center gap-4">
          {aiOn && (
            <Button
              size="sm"
              variant={aiOpen ? 'secondary' : 'tertiary'}
              onPress={() => setAiOpen((o) => !o)}
              data-testid="toggle-ai-rule"
            >
              <Sparkles size={14} />
              {t('describeWithAi')}
            </Button>
          )}
          {rule && (
            <Button
              size="sm"
              variant={sel === 'log' ? 'secondary' : 'tertiary'}
              onPress={() => setSelected('log')}
              data-testid="rule-audit-log"
            >
              <ScrollText size={14} />
              {t('auditLog')}
            </Button>
          )}
          <Button
            size="sm"
            variant={sel === 'rule' ? 'secondary' : 'tertiary'}
            onPress={() => setSelected('rule')}
            data-testid="rule-settings"
          >
            <SlidersHorizontal size={14} />
            {t('ruleDetails')}
          </Button>
          {dirty && (
            <span className="text-xs text-muted" data-testid="builder-dirty">
              {t('unsavedRule')}
            </span>
          )}
          <Switch isSelected={enabled} onChange={setEnabled}>
            <Switch.Content>
              <Switch.Control>
                <Switch.Thumb />
              </Switch.Control>
              <Label>{t('enabled')}</Label>
            </Switch.Content>
          </Switch>
          <Button
            onPress={save}
            isPending={create.isPending || update.isPending}
            isDisabled={!dirty && !!rule}
            data-testid="builder-save"
          >
            {rule ? t('updateRule') : t('saveRule')}
          </Button>
        </div>
      </header>
      <RuleGuide
        problems={problems}
        stepCount={draft.steps.length}
        isNew={!rule}
        dirty={dirty}
        onGo={(to) => setSelected(to)}
      />
      {aiOpen && (
        <AiRuleBar
          rule={{
            trigger_type: draft.trigger_type,
            trigger_config: draft.trigger_config,
            steps: draft.steps,
          }}
          lookups={{
            fields,
            stages: aiList?.stages ?? [],
            members: members as RuleLookups['members'],
          }}
          initialText={describe}
          onWriting={setWriting}
          onProgress={(r) => {
            // The steps appear as the model writes them; the selection stays where it is.
            setDraft((d) => ({
              ...d,
              list: d.list ?? (usesStatus(r) ? (aiListId ?? null) : null),
              trigger_type: r.trigger_type,
              trigger_config: d.trigger_config.allow_rule_trigger
                ? { ...r.trigger_config, allow_rule_trigger: true }
                : r.trigger_config,
              steps: r.steps,
            }));
            setKeys(r.steps.map(() => nextKey()));
          }}
          onDraft={(r) => {
            const usesStage = usesStatus(r);
            setDraft({
              ...draft,
              // A status belongs to one board, so the rule is limited to the board it was read from.
              list: draft.list ?? (usesStage ? (aiListId ?? null) : null),
              trigger_type: r.trigger_type,
              trigger_config: triggerConfig(r.trigger_config),
              steps: r.steps,
            });
            setKeys(r.steps.map(() => nextKey()));
            // Land on what still has to be filled in (a webhook's address), else on the trigger.
            const first = checkRule({
              name: 'x',
              trigger_type: r.trigger_type,
              trigger_config: r.trigger_config,
              steps: r.steps,
            }).find((p) => p.at !== 'rule');
            setSelected(first ? first.at : 'trigger');
          }}
        />
      )}
      {error && (
        <p
          role="alert"
          className="bg-danger/10 px-6 py-2 text-sm text-danger"
          data-testid="builder-error"
        >
          {error}
        </p>
      )}

      <div className="grid min-h-0 flex-1 lg:grid-cols-[minmax(0,1fr)_26rem]">
        {/* Canvas */}
        <main className="min-w-0 overflow-y-auto bg-surface-secondary px-4 py-8">
          <div className="mx-auto flex w-full max-w-xl flex-col items-stretch">
            <div
              className="mb-6 flex items-start gap-3 rounded-2xl border border-separator bg-surface px-4 py-3 text-sm shadow-xs"
              data-testid="guide-summary"
            >
              <Lightbulb size={16} className="mt-0.5 shrink-0 text-accent" />
              <p>
                <span className="font-medium">{t('inShort')} </span>
                <span className="text-muted">{summary}</span>
              </p>
            </div>
            <FlowNode
              tone="accent"
              label={t('when')}
              icon={TRIGGER_ICON[draft.trigger_type] ?? Zap}
              title={t(`trigger.${draft.trigger_type}`)}
              summary={listName ? `${listName.name}` : t('allLists')}
              selected={sel === 'trigger'}
              warn={problemAt('trigger') ? t('needsSetup') : undefined}
              onSelect={() => setSelected('trigger')}
              testId="node-trigger"
            />
            {draft.steps.slice(0, block ? block.at : undefined).map((_, i) => (
              <div key={keys[i]} className="flex flex-col items-stretch">
                {connector(i)}
                {stepNode(i)}
              </div>
            ))}
            {block && (
              <div className="flex flex-col items-stretch">
                {connector(block.at)}
                <section
                  className="rounded-2xl border border-warning/40 bg-surface/40 p-3"
                  aria-label={t('ifElse')}
                  data-testid="if-block"
                >
                  <h3 className="flex items-center gap-2 pb-2 text-sm font-semibold">
                    <GitBranch size={16} className="text-warning" aria-hidden />
                    {t('ifElse')}
                  </h3>
                  {block.arms
                    .filter((a) => a.conditions.length > 0)
                    .map((arm, n) => (
                      <div
                        key={keys[arm.conditions[0]]}
                        className={n > 0 ? 'mt-4' : ''}
                        data-testid={n > 0 ? `branch-elseif-${n}` : undefined}
                      >
                        {arm.conditions.length > 1 && (
                          <div className="pb-2">
                            <SimpleSelect
                              label={t('match')}
                              value={
                                (
                                  draft.steps[arm.conditions[0]]
                                    .config as Record<string, unknown>
                                ).match === 'any'
                                  ? 'any'
                                  : 'all'
                              }
                              onChange={(v) =>
                                v && setMatch(arm.conditions, v === 'any')
                              }
                              options={[
                                { value: 'all', label: t('matchAll') },
                                { value: 'any', label: t('matchAny') },
                              ]}
                              testId={`match-${n}`}
                            />
                          </div>
                        )}
                        {arm.conditions.map((i, k) => (
                          <div
                            key={keys[i]}
                            className="flex flex-col items-stretch"
                          >
                            {k > 0 && connector(i)}
                            {stepNode(i)}
                          </div>
                        ))}
                        <div
                          className="mt-3 border-l-2 border-success/50 pl-3"
                          data-testid={n === 0 ? 'branch-then' : undefined}
                        >
                          <p className="text-xs font-semibold uppercase tracking-wide text-success">
                            {t('then')}
                          </p>
                          {arm.steps.map((i) => (
                            <div
                              key={keys[i]}
                              className="flex flex-col items-stretch"
                            >
                              {connector(i)}
                              {stepNode(i)}
                            </div>
                          ))}
                          {branchEnd(
                            arm.conditions[arm.conditions.length - 1] +
                              arm.steps.length +
                              1,
                            false,
                            n,
                          )}
                        </div>
                      </div>
                    ))}
                  <Button
                    variant="secondary"
                    size="sm"
                    className="mt-3"
                    onPress={addElseIf}
                    data-testid="add-else-if"
                  >
                    <Plus size={14} />
                    {t('addElseIf')}
                  </Button>
                  <div
                    className="mt-3 border-l-2 border-separator pl-3"
                    data-testid="branch-else"
                  >
                    <p className="text-xs font-semibold uppercase tracking-wide text-muted">
                      {t('elseLabel')}
                    </p>
                    {!elseArm(block) && (
                      <p className="pt-1 text-xs text-muted">
                        {t('elseEmpty')}
                      </p>
                    )}
                    {elseArm(block)?.steps.map((i) => (
                      <div
                        key={keys[i]}
                        className="flex flex-col items-stretch"
                      >
                        {connector(i)}
                        {stepNode(i)}
                      </div>
                    ))}
                    {branchEnd(draft.steps.length, true)}
                  </div>
                </section>
              </div>
            )}
            {writing && (
              <div className="flex flex-col items-stretch" aria-live="polite">
                <div className="mx-auto h-6 w-px bg-separator" />
                <div
                  className="flex animate-pulse items-center gap-3 rounded-xl border border-dashed border-accent/50 bg-surface px-4 py-3 text-sm text-muted"
                  data-testid="writing-step"
                >
                  <Loader2 size={16} className="animate-spin text-accent" />
                  {t('writingNext')}
                </div>
              </div>
            )}
            {!block && (
              <>
                <Connector
                  index={draft.steps.length}
                  active={
                    over === draft.steps.length &&
                    dragging !== draft.steps.length - 1
                  }
                  dragging={dragging !== null}
                  onAdd={() => setSelected({ pick: draft.steps.length })}
                  plain
                  onOver={(e) => {
                    if (!acceptsDrop(e)) return;
                    e.preventDefault();
                    setOver(draft.steps.length);
                  }}
                  onLeave={() =>
                    setOver((o) => (o === draft.steps.length ? null : o))
                  }
                  onDrop={(e) => dropAt(draft.steps.length, e)}
                />
                <Button
                  variant="secondary"
                  onPress={() => setSelected({ pick: draft.steps.length })}
                  data-testid="add-component"
                  className="self-center"
                >
                  <Plus size={14} />
                  {t('addComponent')}
                </Button>
              </>
            )}
          </div>
        </main>

        {/* Configuration of whatever is selected */}
        <aside
          className="overflow-y-auto border-l border-separator bg-surface p-4"
          data-testid="builder-panel"
        >
          <div key={JSON.stringify(sel)} className="flex flex-col gap-4">
            {typeof sel === 'object' && (
              <ComponentPicker
                mode={sel.pick === 'trigger' ? 'trigger' : 'action'}
                current={draft.trigger_type}
                onClose={() =>
                  setSelected(sel.pick === 'trigger' ? 'trigger' : 'rule')
                }
                onPick={(x) => {
                  if (sel.pick === 'trigger') {
                    setDraft({
                      ...draft,
                      trigger_type: x,
                      trigger_config: triggerConfig({}),
                    });
                    setSelected('trigger');
                  } else insertStep(sel.pick, x, sel.otherwise);
                }}
                onDragEnd={() => setOver(null)}
              />
            )}
            {sel === 'log' && rule && (
              <>
                <PanelTitle icon={ScrollText} title={t('auditLog')} />
                <Runs id={rule.id} locale={locale} />
              </>
            )}
            {sel === 'rule' && (
              <>
                <PanelTitle icon={Zap} title={t('ruleSettings')} />
                <SimpleSelect
                  label={t('where')}
                  value={draft.list}
                  allowEmpty
                  onChange={(v) =>
                    setDraft({ ...draft, list: v === '__none' ? null : v })
                  }
                  options={lists.map((l) => ({ value: l.id, label: l.name }))}
                  placeholder={t('allLists')}
                  testId="rule-scope"
                />
                <p className="text-xs text-muted">{t('scopeHelp')}</p>
                {!['manual', 'webhook', 'scheduled', 'date_arrives'].includes(
                  draft.trigger_type,
                ) && (
                  <>
                    <Switch
                      isSelected={!!draft.trigger_config.allow_rule_trigger}
                      onChange={(on) =>
                        setDraft({
                          ...draft,
                          trigger_config: {
                            ...draft.trigger_config,
                            allow_rule_trigger: on || undefined,
                          },
                        })
                      }
                      data-testid="allow-rule-trigger"
                    >
                      <Switch.Content>
                        <Switch.Control>
                          <Switch.Thumb />
                        </Switch.Control>
                        <Label>{t('allowRuleTrigger')}</Label>
                      </Switch.Content>
                    </Switch>
                    <p className="text-xs text-muted">
                      {t('allowRuleTriggerHelp')}
                    </p>
                  </>
                )}
                <p className="text-xs text-muted">
                  {t('placeholderHint', {
                    example: '{{trigger.card.data.title}}',
                  })}
                </p>
              </>
            )}
            {sel === 'trigger' && (
              <>
                <PanelTitle
                  icon={TRIGGER_ICON[draft.trigger_type] ?? Zap}
                  title={t('when')}
                />
                <p className="text-sm text-muted" data-testid="trigger-help">
                  {t(`triggerHelp.${draft.trigger_type}`)}
                </p>
                <Button
                  size="sm"
                  variant="secondary"
                  onPress={() => setSelected({ pick: 'trigger' })}
                  data-testid="change-trigger"
                >
                  {t('changeTrigger')}
                </Button>
                <TriggerConfig
                  draft={draft}
                  fields={fields}
                  members={members}
                  listId={draft.list ?? lists[0]?.id}
                  onChange={(cfg) =>
                    setDraft({ ...draft, trigger_config: triggerConfig(cfg) })
                  }
                />
              </>
            )}
            {typeof sel === 'number' && draft.steps[sel] && (
              <>
                <PanelTitle
                  icon={ACTION_ICON[draft.steps[sel].action_type] ?? Play}
                  title={
                    draft.steps[sel].action_type === 'condition'
                      ? t('conditionLabel')
                      : `${t('then')} · ${t('step', {
                          n: draft.steps
                            .slice(0, sel + 1)
                            .filter(
                              (x) =>
                                x.action_type !== 'condition' &&
                                x.action_type !== 'else_branch',
                            ).length,
                        })}`
                  }
                />
                <p className="text-sm text-muted" data-testid="action-help">
                  {t(`actionHelp.${draft.steps[sel].action_type}`)}
                </p>
                {problemAt(sel) && (
                  <p
                    className="rounded-md bg-warning/10 px-3 py-2 text-sm text-warning"
                    data-testid="step-problem"
                  >
                    {t(`problem.${problemAt(sel)}`)}
                  </p>
                )}
                <SimpleSelect
                  label={t('actionLabel')}
                  value={draft.steps[sel].action_type}
                  onChange={(v) =>
                    v && setStep(sel, { action_type: v, config: {} })
                  }
                  options={ACTIONS.map((x) => ({
                    value: x,
                    label: t(`action.${x}`),
                  }))}
                  testId={`action-type-${sel}`}
                />
                <StepConfig
                  step={draft.steps[sel]}
                  fields={fields}
                  members={members}
                  lists={lists}
                  types={types}
                  defaultList={draft.list ?? lists[0]?.id}
                  onChange={(config) =>
                    setStep(sel, { ...draft.steps[sel], config })
                  }
                />
                <p className="text-xs text-muted">
                  {t('placeholderHint', {
                    example: '{{trigger.card.data.title}}',
                  })}
                </p>
                <div className="flex gap-2 border-t border-separator pt-3">
                  <Button
                    size="sm"
                    variant="tertiary"
                    isDisabled={sel === 0}
                    onPress={() => moveStep(sel, sel - 1)}
                    aria-label={t('moveUp')}
                  >
                    <ChevronUp size={14} />
                    {t('moveUp')}
                  </Button>
                  <Button
                    size="sm"
                    variant="tertiary"
                    isDisabled={sel === draft.steps.length - 1}
                    onPress={() => moveStep(sel, sel + 2)}
                    aria-label={t('moveDown')}
                  >
                    <ChevronDown size={14} />
                    {t('moveDown')}
                  </Button>
                  {draft.steps.length > 1 && (
                    <Button
                      size="sm"
                      variant="danger-soft"
                      className="ml-auto"
                      onPress={() => removeStep(sel)}
                    >
                      <Trash2 size={14} />
                      {t('removeStep')}
                    </Button>
                  )}
                </div>
              </>
            )}
          </div>
        </aside>
      </div>
    </div>
  );
}

function PanelTitle({
  icon: Icon,
  title,
}: {
  icon: LucideIcon;
  title: string;
}) {
  return (
    <div className="flex items-center gap-2 border-b border-separator pb-3">
      <span className="flex size-7 items-center justify-center rounded-md bg-accent-soft text-accent">
        <Icon size={14} />
      </span>
      <h2 className="text-sm font-semibold">{title}</h2>
    </div>
  );
}

/** One box of the flow: the trigger, or an action (which has a handle to drag it by). */
function FlowNode({
  tone,
  label,
  icon: Icon,
  title,
  summary,
  selected,
  onSelect,
  draggable,
  isDragging,
  onDragStart,
  onDragEnd,
  onRemove,
  removeLabel,
  warn,
  testId,
}: {
  tone: 'accent' | 'success' | 'warning';
  label: string;
  icon: LucideIcon;
  title: string;
  summary?: string;
  selected: boolean;
  onSelect: () => void;
  draggable?: boolean;
  isDragging?: boolean;
  onDragStart?: (e: React.DragEvent) => void;
  onDragEnd?: () => void;
  onRemove?: () => void;
  removeLabel?: string;
  /** What is still missing in this box. */
  warn?: string;
  testId: string;
}) {
  const tint =
    tone === 'accent'
      ? 'bg-accent-soft text-accent'
      : tone === 'warning'
        ? 'bg-warning/10 text-warning'
        : 'bg-success/10 text-success';
  return (
    <div
      data-testid={testId}
      className={`group relative flex items-center gap-1 rounded-2xl border bg-surface py-2 pr-3 shadow-sm transition-all duration-150 ${
        selected
          ? 'border-accent ring-2 ring-accent/30'
          : 'border-separator hover:shadow-md'
      } ${isDragging ? 'scale-[0.98] opacity-40' : ''} `}
    >
      {draggable ? (
        <span
          draggable
          onDragStart={(e) => {
            // The whole box travels, not just the handle.
            const box = e.currentTarget.parentElement;
            if (box) e.dataTransfer.setDragImage(box, 24, 24);
            onDragStart?.(e);
          }}
          onDragEnd={onDragEnd}
          data-testid={`${testId}-grip`}
          className="flex h-10 w-6 shrink-0 cursor-grab items-center justify-center text-muted transition-colors hover:text-foreground active:cursor-grabbing"
          title={label}
        >
          <GripVertical size={14} aria-hidden />
        </span>
      ) : (
        <span className="w-2 shrink-0" />
      )}
      <button
        type="button"
        onClick={onSelect}
        aria-pressed={selected}
        data-testid={`${testId}-select`}
        className="flex min-w-0 flex-1 items-center gap-3 rounded-lg px-1 py-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        <span
          className={`flex size-9 shrink-0 items-center justify-center rounded-lg ${tint}`}
        >
          <Icon size={18} />
        </span>
        <span className="min-w-0 flex-1">
          <span
            className={`mb-1 inline-block rounded-full px-2 py-0.5 text-[0.65rem] font-semibold uppercase tracking-wide ${tint}`}
          >
            {label}
          </span>
          <span className="block truncate text-[0.95rem] font-semibold">
            {title}
          </span>
          {summary && (
            <span className="block truncate text-xs text-muted">{summary}</span>
          )}
        </span>
      </button>
      {warn && (
        <span
          className="flex shrink-0 items-center gap-1 rounded-full bg-warning/15 px-2 py-0.5 text-xs font-medium text-warning"
          data-testid={`${testId}-warn`}
          title={warn}
        >
          <AlertTriangle size={12} aria-hidden />
          {warn}
        </span>
      )}
      {onRemove && (
        <Button
          isIconOnly
          size="sm"
          variant="ghost"
          aria-label={removeLabel}
          onPress={onRemove}
          className="opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100"
        >
          <Trash2 size={14} />
        </Button>
      )}
    </div>
  );
}

/**
 * The line between two boxes. It takes an action that is dragged onto it, grows to show where the
 * action will land, and has a "+" for those who would rather click.
 */
function Connector({
  index,
  active,
  dragging,
  onAdd,
  plain,
  onOver,
  onLeave,
  onDrop,
}: {
  index: number;
  active: boolean;
  dragging: boolean;
  onAdd: () => void;
  /** The last line leads to the "Add component" button, so it has no "+" of its own. */
  plain?: boolean;
  onOver: (e: React.DragEvent) => void;
  onLeave: () => void;
  onDrop: (e: React.DragEvent) => void;
}) {
  const t = useTranslations('automations');
  return (
    <div
      onDragEnter={onOver}
      onDragOver={onOver}
      onDragLeave={onLeave}
      onDrop={onDrop}
      data-testid={`connector-${index}`}
      className={`relative flex flex-col items-center justify-center transition-all duration-150 ${
        active ? 'h-16' : dragging ? 'h-12' : 'h-10'
      }`}
    >
      <span
        className={`absolute inset-y-0 left-1/2 w-0.5 -translate-x-1/2 rounded-full transition-colors ${active ? 'bg-accent' : 'bg-border'}`}
        aria-hidden
      />
      {/* The drop hint sits on top of the button instead of replacing it, so the element the
          pointer is over stays put for the whole drag. */}
      {active && (
        <span className="pointer-events-none absolute z-20 rounded-lg border-2 border-dashed border-accent bg-accent-soft px-4 py-1 text-xs font-medium text-accent">
          {t('dropHere')}
        </span>
      )}
      {!plain && (
        <button
          type="button"
          className={`group/add relative z-10 flex size-6 items-center justify-center rounded-full border border-separator bg-surface text-muted shadow-xs outline-none transition-all hover:size-7 hover:border-accent hover:bg-accent hover:text-accent-foreground focus-visible:ring-2 focus-visible:ring-accent/50 ${active ? 'opacity-0' : ''}`}
          aria-label={t('addAction')}
          title={t('addAction')}
          onClick={onAdd}
          data-testid={`add-action-${index}`}
        >
          <Plus size={14} />
        </button>
      )}
    </div>
  );
}

/**
 * Jira's "add a component" panel: a search box and the triggers or actions in groups with what each
 * one does. Actions can be clicked or dragged onto a line of the flow.
 */
function ComponentPicker({
  mode,
  current,
  onPick,
  onClose,
  onDragEnd,
}: {
  mode: 'trigger' | 'action';
  current: string;
  onPick: (x: string) => void;
  onClose: () => void;
  onDragEnd: () => void;
}) {
  const t = useTranslations('automations');
  const [q, setQ] = useState('');
  const groups = mode === 'trigger' ? TRIGGER_GROUPS : ACTION_GROUPS;
  const known: readonly string[] = mode === 'trigger' ? TRIGGERS : ACTIONS;
  const kind = mode === 'trigger' ? 'trigger' : 'action';
  const help = mode === 'trigger' ? 'triggerHelp' : 'actionHelp';
  const needle = q.trim().toLowerCase();
  return (
    <div className="flex flex-col gap-3" data-testid="component-picker">
      <div className="flex items-center justify-between gap-2 border-b border-separator pb-3">
        <h2 className="text-sm font-semibold">
          {mode === 'trigger' ? t('pickTrigger') : t('pickAction')}
        </h2>
        <Button size="sm" variant="ghost" onPress={onClose}>
          {t('close')}
        </Button>
      </div>
      <TextInput
        label={t('searchComponents')}
        value={q}
        onChange={setQ}
        placeholder={t('searchComponents')}
      />
      <p className="text-xs text-muted">
        {mode === 'trigger' ? t('pickTriggerHint') : t('pickActionHint')}
      </p>
      <div className="flex flex-col gap-4" data-testid="palette">
        {groups.map((g) => {
          const items = g.items
            .filter((x) => known.includes(x))
            .filter(
              (x) =>
                !needle ||
                t(x === 'condition' ? 'ifElse' : `${kind}.${x}`)
                  .toLowerCase()
                  .includes(needle) ||
                t(`${help}.${x}`).toLowerCase().includes(needle),
            );
          if (items.length === 0) return null;
          const Icon0 = mode === 'trigger' ? TRIGGER_ICON : ACTION_ICON;
          return (
            <div key={g.key}>
              <p className="pb-1 text-xs font-semibold uppercase tracking-wide text-muted">
                {t(`group.${g.key}`)}
              </p>
              <ul className="flex flex-col gap-1">
                {items.map((x) => {
                  const Icon = Icon0[x] ?? Zap;
                  return (
                    <li key={x}>
                      <button
                        type="button"
                        draggable={mode === 'action'}
                        onDragStart={(e) => {
                          e.dataTransfer.setData(NEW_ACTION, x);
                          e.dataTransfer.effectAllowed = 'copy';
                        }}
                        onDragEnd={onDragEnd}
                        onClick={() => onPick(x)}
                        aria-pressed={mode === 'trigger' && current === x}
                        data-testid={`palette-${x}`}
                        className={`flex w-full items-start gap-3 rounded-lg border px-3 py-2 text-left transition-colors hover:border-accent hover:bg-accent-soft ${
                          mode === 'trigger' && current === x
                            ? 'border-accent bg-accent-soft'
                            : 'border-separator bg-surface'
                        }`}
                      >
                        <span
                          className={`mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-md ${
                            mode === 'trigger'
                              ? 'bg-accent-soft text-accent'
                              : x === 'condition' || x === 'else_branch'
                                ? 'bg-warning/10 text-warning'
                                : 'bg-success/10 text-success'
                          }`}
                        >
                          <Icon size={15} />
                        </span>
                        <span className="min-w-0">
                          <span className="block text-sm font-medium">
                            {t(x === 'condition' ? 'ifElse' : `${kind}.${x}`)}
                          </span>
                          <span className="block text-xs text-muted">
                            {t(`${help}.${x}`)}
                          </span>
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
          );
        })}
      </div>
    </div>
  );
}
