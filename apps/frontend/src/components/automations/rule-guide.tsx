'use client';

import { Check, ChevronRight, Lightbulb } from 'lucide-react';
import { useTranslations } from 'next-intl';
import type { Problem } from '../../lib/automation-check';

export type GuideTarget = 'rule' | 'trigger' | number;

/**
 * The way through a rule in four steps (name it, say when, say what happens, check and save). It
 * says in plain words which one is next and what is still missing, and jumps to it on a click.
 */
export function RuleGuide({
  problems,
  stepCount,
  summary,
  isNew,
  dirty,
  onGo,
}: {
  problems: Problem[];
  stepCount: number;
  /** The rule as one sentence. */
  summary: string;
  isNew: boolean;
  dirty: boolean;
  onGo: (to: GuideTarget) => void;
}) {
  const t = useTranslations('automations');
  const named = !problems.some((p) => p.at === 'rule' && p.key === 'name');
  const whenOk = !problems.some((p) => p.at === 'trigger');
  const firstStepProblem = problems.find((p) => typeof p.at === 'number');
  const thenOk = stepCount > 0 && !firstStepProblem;
  const finished = problems.length === 0 && !dirty && !isNew;
  const done = [named, whenOk, thenOk, finished];
  const current = done.findIndex((d) => !d);
  const steps: { key: string; to: GuideTarget }[] = [
    { key: 'name', to: 'rule' },
    { key: 'when', to: 'trigger' },
    {
      key: 'then',
      to:
        typeof firstStepProblem?.at === 'number'
          ? firstStepProblem.at
          : stepCount > 0
            ? 0
            : 'rule',
    },
    { key: 'finish', to: 'rule' },
  ];
  const first = problems[0];
  const hint = first
    ? t(`problem.${first.key}`)
    : dirty || isNew
      ? t('guide.ready')
      : t('guide.saved');

  return (
    <section
      aria-label={t('guide.title')}
      className="flex flex-col gap-2 border-b border-separator bg-surface px-4 py-3 md:px-6"
      data-testid="rule-guide"
    >
      <ol className="flex flex-wrap items-center gap-1.5">
        {steps.map((s, i) => {
          const isDone = done[i];
          const isCurrent = i === current;
          return (
            <li key={s.key} className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => onGo(s.to)}
                aria-current={isCurrent ? 'step' : undefined}
                data-testid={`guide-${s.key}`}
                data-state={isDone ? 'done' : isCurrent ? 'current' : 'todo'}
                className={`flex items-center gap-2 rounded-full border px-3 py-1 text-sm transition-colors ${
                  isCurrent
                    ? 'border-accent bg-accent-soft font-medium text-accent'
                    : isDone
                      ? 'border-separator text-foreground hover:bg-default'
                      : 'border-separator text-muted hover:bg-default'
                }`}
              >
                <span
                  className={`flex size-5 items-center justify-center rounded-full text-[0.7rem] font-semibold ${
                    isDone
                      ? 'bg-success text-success-foreground'
                      : isCurrent
                        ? 'bg-accent text-accent-foreground'
                        : 'bg-default text-muted'
                  }`}
                >
                  {isDone ? <Check size={12} /> : i + 1}
                </span>
                {t(`guide.${s.key}`)}
              </button>
              {i < steps.length - 1 && (
                <ChevronRight size={14} className="text-muted" aria-hidden />
              )}
            </li>
          );
        })}
      </ol>
      <div className="flex flex-wrap items-start gap-x-6 gap-y-1 text-sm">
        <p className="flex items-center gap-2" data-testid="guide-hint">
          <Lightbulb
            size={14}
            className={first ? 'text-warning' : 'text-success'}
            aria-hidden
          />
          <span>{hint}</span>
          {first && (
            <button
              type="button"
              className="text-accent hover:underline"
              onClick={() => onGo(first.at)}
              data-testid="guide-fix"
            >
              {t('guide.fix')}
            </button>
          )}
        </p>
        <p className="text-muted" data-testid="guide-summary">
          {summary}
        </p>
      </div>
    </section>
  );
}
