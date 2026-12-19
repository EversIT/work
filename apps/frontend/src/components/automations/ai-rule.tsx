'use client';

import { Button } from '@heroui/react';
import { Check, Loader2, Sparkles } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { type ComponentProps, useState } from 'react';
import {
  explainRule,
  parseRuleText,
  resolveDraft,
  type DraftRule,
  type ModelDraft,
  type RuleLike,
  type RuleLookups,
} from '../../lib/automation-text';
import { streamAi, useAiStatus } from '../../lib/ai';
import { checkRule } from '../../lib/automation-check';
import { TextInput } from '../ui/inputs';

/**
 * The bar at the top of the rule builder: "Describe your rule" turns a sentence into a draft the
 * person reviews step by step, and "Explain this rule" says in one sentence what the rule does.
 * Rules of thumb, not a model: it understands the usual ways to say a trigger and an action.
 */
function AiRuleBarPanel({
  rule,
  lookups,
  initialText,
  onDraft,
  onProgress,
  onWriting,
}: {
  /** The rule as it stands in the builder. */
  rule: RuleLike;
  lookups: RuleLookups;
  /** A sentence to draft from as soon as the lookups are there (from "Create with AI"). */
  initialText?: string;
  onDraft: (rule: RuleLike) => void;
  /** What is written so far, while the model still writes: the builder shows it without moving the selection. */
  onProgress?: (rule: RuleLike) => void;
  /** True while the model still writes: the builder shows the place of the next step. */
  onWriting?: (writing: boolean) => void;
}) {
  const t = useTranslations('automations');
  const [text, setText] = useState(initialText ?? '');
  const [result, setResult] = useState<{
    understood: string[];
    unknown: string[];
    /** What the rule still needs before it can be saved. */
    missing?: string[];
    /** What the sentence asks for that the draft does not do (found by the second look). */
    leftOut?: string[];
    none: boolean;
  } | null>(null);
  const [explained, setExplained] = useState<string | null>(null);
  const [auto, setAuto] = useState(false);
  const [busy, setBusy] = useState(false);
  /** What the model has written so far: the trigger and the steps, as they arrive. */
  const [live, setLive] = useState<{
    trigger: string | null;
    steps: string[];
    again: string[] | null;
  } | null>(null);

  /** The model writes the rule; where it fails or has no answer, the rules of thumb try the sentence. */
  const draft = async (sentence: string) => {
    // Never cut a text: half of it would give a rule nobody asked for.
    if (sentence.trim().length > MAX_SENTENCE) return;
    setBusy(true);
    onWriting?.(true);
    setExplained(null);
    setResult(null);
    setLive({ trigger: null, steps: [], again: null });
    let d: DraftRule | null = null;
    let leftOut: string[] = [];
    const partial: ModelDraft = {
      name: '',
      trigger_type: '',
      trigger_config: {},
      steps: [],
    };
    const show = () => {
      if (!partial.trigger_type) return;
      const p = resolveDraft(partial, lookups);
      if (p) onProgress?.(p.rule);
    };
    try {
      const res = await streamAi<ModelDraft & { left_out?: string[] }>(
        '/ai/automation',
        {
          description: sentence,
          known: {
            stages: lookups.stages.map((s) => s.name),
            fields: lookups.fields.map((f) => ({
              name: f.name,
              options: Array.isArray(f.items)
                ? (f.items as { item: unknown }[]).map((i) => String(i.item))
                : [],
            })),
            people: lookups.members.map(
              (m) => `${m.first_name} ${m.last_name}`,
            ),
          },
        },
        {
          onEvent: (name, data) => {
            const v = data as Record<string, unknown>;
            if (name === 'trigger') {
              partial.trigger_type = String(v.type);
              partial.trigger_config = (v.config ?? {}) as Record<
                string,
                unknown
              >;
              partial.name = String(v.name ?? '');
              setLive((l) => l && { ...l, trigger: partial.trigger_type });
            } else if (name === 'step') {
              const st = v.step as ModelDraft['steps'][number];
              partial.steps[Number(v.index)] = st;
              setLive(
                (l) =>
                  l && {
                    ...l,
                    steps: partial.steps.map((s) => s.action_type),
                  },
              );
            } else if (name === 'retry') {
              partial.steps = [];
              setLive(
                (l) =>
                  l && {
                    ...l,
                    steps: [],
                    again: (v.left_out ?? []) as string[],
                  },
              );
            } else return;
            show();
          },
        },
      );
      leftOut = res.left_out ?? [];
      d = resolveDraft(res, lookups);
    } catch {
      // No model answer: fall through to the rules of thumb.
    }
    d ??= parseRuleText(sentence, lookups);
    setBusy(false);
    onWriting?.(false);
    setLive(null);
    if (!d) return setResult({ understood: [], unknown: [], none: true });
    onDraft(d.rule);
    // What the sentence did not say (an address, a status) is asked for, not left to a failing save.
    const missing = checkRule({
      name: 'x',
      trigger_type: d.rule.trigger_type,
      trigger_config: d.rule.trigger_config,
      steps: d.rule.steps,
    })
      .filter((p) => p.at !== 'rule')
      .map((p) => t(`problem.${p.key}`));
    setResult({
      leftOut,
      understood: d.understood,
      unknown: d.unknown,
      missing,
      none: false,
    });
  };
  // A sentence that came with the link is drafted once, when the fields, statuses and people it refers to are loaded.
  if (
    initialText &&
    !auto &&
    lookups.fields.length > 0 &&
    lookups.stages.length > 0 &&
    lookups.members.length > 0
  ) {
    setAuto(true);
    void draft(initialText);
  }

  const tooLong = text.trim().length > MAX_SENTENCE;

  return (
    <div
      className="flex flex-col gap-2 border-b border-separator bg-surface-secondary px-4 py-3 md:px-6"
      data-testid="ai-rule-bar"
    >
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (text.trim()) void draft(text);
        }}
      >
        <div className="min-w-64 flex-1">
          <TextInput
            label={t('describeRule')}
            placeholder={t('describePlaceholder')}
            value={text}
            onChange={setText}
          />
        </div>
        <Button
          type="submit"
          size="sm"
          variant="secondary"
          isDisabled={!text.trim() || tooLong}
          isPending={busy}
          data-testid="draft-rule"
        >
          <Sparkles size={14} />
          {t('draftRule')}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          onPress={() => setExplained(explainRule(rule, lookups, t))}
          data-testid="explain-rule"
        >
          {t('explainRule')}
        </Button>
      </form>
      {tooLong && (
        <p
          role="alert"
          className="rounded-md bg-warning/10 px-3 py-2 text-sm text-warning"
          data-testid="rule-too-long"
        >
          {t('tooLong', { n: text.trim().length, max: MAX_SENTENCE })}
        </p>
      )}
      {live && (
        <ol
          className="flex flex-col gap-1 text-sm"
          aria-live="polite"
          data-testid="rule-progress"
        >
          {live.again && (
            <li className="text-warning">
              {t('secondLook')}
              {live.again.length > 0 && `: ${live.again.join(', ')}`}
            </li>
          )}
          {live.trigger ? (
            <li className="flex items-center gap-2">
              <Check size={14} className="text-success" />
              {t(`trigger.${live.trigger}`)}
            </li>
          ) : (
            <li className="flex items-center gap-2 text-muted">
              <Loader2 size={14} className="animate-spin" />
              {t('thinking')}
            </li>
          )}
          {live.steps.map((s, i) => (
            <li key={i} className="flex items-center gap-2">
              <Check size={14} className="text-success" />
              {t(`action.${s}`)}
              <span className="text-xs text-muted">{t('stepDone')}</span>
            </li>
          ))}
        </ol>
      )}
      {explained && (
        <p className="text-sm" data-testid="rule-explained">
          {explained}
        </p>
      )}
      {result && !result.none && (result.missing?.length ?? 0) > 0 && (
        <p
          className="rounded-md bg-warning/10 px-3 py-2 text-sm text-warning"
          data-testid="rule-missing"
        >
          {t('stillMissing')} {result.missing?.join(' ')}
        </p>
      )}
      {result && !result.none && (result.leftOut?.length ?? 0) > 0 && (
        <p
          className="rounded-md bg-warning/10 px-3 py-2 text-sm text-warning"
          data-testid="rule-left-out"
        >
          {t('notCovered')} {result.leftOut?.join(', ')}
        </p>
      )}
      {result?.none && (
        <p className="text-sm text-muted">{t('describeNone')}</p>
      )}
      {result && !result.none && (
        <p className="text-xs text-muted" data-testid="rule-understood">
          {t('understood')}: {result.understood.join(' → ')}
          {result.unknown.length > 0 && (
            <span className="text-danger">
              {' '}
              · {t('notUnderstood')}: {result.unknown.join(', ')}
            </span>
          )}
        </p>
      )}
    </div>
  );
}

/** Describing a rule in a sentence is an AI feature: the bar appears only while a model is set up. */
/** What the server takes for one rule. */
const MAX_SENTENCE = 1000;

export function AiRuleBar(props: ComponentProps<typeof AiRuleBarPanel>) {
  return useAiStatus() ? <AiRuleBarPanel {...props} /> : null;
}
