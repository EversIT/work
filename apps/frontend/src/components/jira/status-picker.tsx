'use client';

import { Dropdown } from '@heroui/react';
import { ChevronDown } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import { Lozenge, statusColor, statusVars } from './issue-ui';

export type PickerStage = {
  id: string;
  name: string;
  color?: string | null;
  is_completed: boolean;
  /** The statuses an issue in this one may move to. Empty: any (no rule). */
  next?: string[] | null;
};

/** The statuses the workflow lets an issue in `from` move to. */
export function allowedNext<S extends PickerStage>(stages: S[], from: S): S[] {
  return stages.filter(
    (s) => s.id !== from.id && (!from.next?.length || from.next.includes(s.id)),
  );
}

const SIZE = {
  // Rows (lists, tables, backlog, sub-tasks): as small as the lozenge it replaces.
  sm: 'h-5 gap-0.5 rounded-sm pl-1 pr-0.5 text-[11px] uppercase tracking-wide',
  // The issue's sidebar: a button, like Jira's status button.
  md: 'h-8 gap-1.5 rounded-md px-3 text-sm',
} as const;

/**
 * An issue's status, Jira style: the status itself is the button, in the status' colour, and its
 * menu offers only the statuses the workflow allows from here, each in its colour. Without write
 * access, or where the workflow allows no move, it is a plain lozenge (no empty menu).
 */
export function StatusPicker({
  stages,
  stage,
  canWrite,
  onChange,
  size = 'sm',
  testId,
  className = '',
}: {
  /** The list's statuses, in workflow order (the first one is "to do"). */
  stages: PickerStage[];
  stage: PickerStage;
  canWrite: boolean;
  onChange: (stageId: string) => void | Promise<void>;
  size?: 'sm' | 'md';
  testId?: string;
  className?: string;
}) {
  const t = useTranslations('issue');
  const [pending, setPending] = useState(false);
  const isFirst = (s: PickerStage) => stages[0]?.id === s.id;
  const color = statusColor(stage, isFirst(stage));
  const targets = allowedNext(stages, stage);

  if (!canWrite || targets.length === 0)
    return (
      <Lozenge
        color={color}
        className={
          size === 'md'
            ? `!h-8 !rounded-md !px-3 !text-sm !normal-case !tracking-normal ${className}`
            : className
        }
        testId={testId}
        title={canWrite ? t('noTransitions') : undefined}
        trailing={
          // Says why there is no menu: the workflow ends here, it is not about rights.
          canWrite ? (
            <span className="sr-only">{t('noTransitions')}</span>
          ) : undefined
        }
      >
        {stage.name}
      </Lozenge>
    );

  return (
    <Dropdown>
      <Dropdown.Trigger
        data-testid={testId}
        aria-label={t('statusOf', { status: stage.name })}
        isDisabled={pending}
        className={`!inline-flex max-w-full shrink-0 items-center bg-(--pill-bg) font-bold text-(--pill-fg) hover:bg-(--pill-bg-hover) ${SIZE[size]} ${className}`}
        style={statusVars(color)}
      >
        <span className="truncate">{stage.name}</span>
        <ChevronDown
          size={size === 'md' ? 16 : 12}
          strokeWidth={2.5}
          className="shrink-0"
          aria-hidden
        />
      </Dropdown.Trigger>
      <Dropdown.Popover>
        <Dropdown.Menu
          aria-label={t('status')}
          onAction={async (key) => {
            setPending(true);
            try {
              await onChange(String(key));
            } finally {
              setPending(false);
            }
          }}
        >
          {targets.map((s) => (
            <Dropdown.Item key={s.id} id={s.id} textValue={s.name}>
              <Lozenge color={statusColor(s, isFirst(s))}>{s.name}</Lozenge>
            </Dropdown.Item>
          ))}
        </Dropdown.Menu>
      </Dropdown.Popover>
    </Dropdown>
  );
}
