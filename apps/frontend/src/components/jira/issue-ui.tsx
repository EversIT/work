'use client';

import {
  Bookmark,
  Bug,
  Check,
  ChevronDown,
  ChevronUp,
  ChevronsDown,
  ChevronsUp,
  GitBranch,
  Minus,
  Zap,
  type LucideIcon,
} from 'lucide-react';

const TYPE_ICON: Record<string, LucideIcon> = {
  epic: Zap,
  story: Bookmark,
  task: Check,
  bug: Bug,
  subtask: GitBranch,
};
const TYPE_BG: Record<string, string> = {
  purple: '#904EE2',
  green: '#4BCE97',
  blue: '#4688EC',
  red: '#E5493A',
  orange: '#F18D13',
  teal: '#2898BD',
  grey: '#8590A2',
};

/** Jira's issue type glyph: a small coloured rounded square with a white icon. */
export function IssueTypeIcon({
  icon,
  color,
  size = 16,
  title,
}: {
  icon?: string;
  color?: string;
  size?: number;
  title?: string;
}) {
  const Icon = TYPE_ICON[icon ?? 'task'] ?? Check;
  return (
    <span
      title={title}
      aria-label={title}
      role={title ? 'img' : undefined}
      className="inline-flex shrink-0 items-center justify-center rounded-sm text-white"
      style={{
        width: size,
        height: size,
        background: TYPE_BG[color ?? 'blue'] ?? TYPE_BG.blue,
      }}
    >
      <Icon size={Math.round(size * 0.7)} strokeWidth={3} />
    </span>
  );
}

const PRIORITY: Record<string, { Icon: LucideIcon; color: string }> = {
  highest: { Icon: ChevronsUp, color: '#C9372C' },
  high: { Icon: ChevronUp, color: '#E2483D' },
  medium: { Icon: Minus, color: '#E56910' },
  low: { Icon: ChevronDown, color: '#2684FF' },
  lowest: { Icon: ChevronsDown, color: '#2684FF' },
};

export function PriorityIcon({
  value,
  size = 16,
}: {
  value?: unknown;
  size?: number;
}) {
  const key = typeof value === 'string' ? value.toLowerCase() : '';
  const p = PRIORITY[key];
  if (!p) return null;
  const { Icon, color } = p;
  return (
    <span
      title={String(value)}
      className="inline-flex shrink-0"
      style={{ color }}
    >
      <Icon size={size} strokeWidth={3} aria-hidden />
      <span className="sr-only">{`Priority ${String(value)}`}</span>
    </span>
  );
}

/** The colours a status can have (see the `--status-*` variables in `global.css`). */
export const STATUS_COLORS = [
  'grey',
  'blue',
  'purple',
  'green',
  'orange',
  'red',
  'teal',
] as const;
export type StatusColor = (typeof STATUS_COLORS)[number];

/** Where nothing (or the legacy `default`) is picked, the colour follows where the status stands. */
const KIND_COLOR = {
  todo: 'grey',
  progress: 'blue',
  done: 'green',
} as const satisfies Record<string, StatusColor>;

export type LozengeKind = keyof typeof KIND_COLOR;

export function stageKind(
  stage: { is_completed: boolean },
  isFirst: boolean,
): LozengeKind {
  if (stage.is_completed) return 'done';
  return isFirst ? 'todo' : 'progress';
}

const isStatusColor = (c: unknown): c is StatusColor =>
  STATUS_COLORS.includes(c as StatusColor);

/** The colour a status is drawn in: the configured one, else the one of its kind. */
export function statusColor(
  stage: { color?: string | null; is_completed: boolean },
  isFirst: boolean,
): StatusColor {
  return isStatusColor(stage.color)
    ? stage.color
    : KIND_COLOR[stageKind(stage, isFirst)];
}

/**
 * The colours as CSS variables (`--pill-bg`, `--pill-bg-hover`, `--pill-fg`), so that hover and
 * dark mode stay with the stylesheet: `bg-(--pill-bg) hover:bg-(--pill-bg-hover)`.
 */
export function statusVars(color: StatusColor): React.CSSProperties {
  return {
    '--pill-bg': `var(--status-${color})`,
    '--pill-bg-hover': `var(--status-${color}-hover)`,
    '--pill-fg': `var(--status-${color}-fg)`,
  } as React.CSSProperties;
}

/**
 * The status "lozenge": bold upper-case text on a tinted background. `color` (a status colour)
 * wins over `kind`; an unknown colour falls back to the kind.
 */
export function Lozenge({
  children,
  kind = 'todo',
  color,
  className = '',
  trailing,
  title,
  testId,
}: {
  children: React.ReactNode;
  kind?: LozengeKind;
  color?: string | null;
  className?: string;
  trailing?: React.ReactNode;
  title?: string;
  testId?: string;
}) {
  const c = isStatusColor(color) ? color : KIND_COLOR[kind];
  return (
    <span
      title={title}
      data-testid={testId}
      className={`inline-flex max-w-full items-center rounded-sm bg-(--pill-bg) px-1 py-px text-[11px] font-bold uppercase leading-4 tracking-wide text-(--pill-fg) ${className}`}
      style={statusVars(c)}
    >
      <span className="truncate">{children}</span>
      {trailing}
    </span>
  );
}

/** A status as a lozenge in its colour. `stages` (in workflow order) tells the first one. */
export function StageLozenge({
  stage,
  stages,
  className,
}: {
  stage: {
    id: string;
    name: string;
    color?: string | null;
    is_completed: boolean;
  };
  stages: { id: string }[];
  className?: string;
}) {
  return (
    <Lozenge
      color={statusColor(stage, stages[0]?.id === stage.id)}
      className={className}
    >
      {stage.name}
    </Lozenge>
  );
}

/** Story points bubble, as shown on cards and backlog rows. */
export function PointsBadge({ value }: { value: unknown }) {
  if (typeof value !== 'number') return null;
  return (
    <span
      title="Story points"
      className="inline-flex min-w-5 items-center justify-center rounded-full bg-border px-1.5 text-[11px] font-semibold leading-5 text-muted"
    >
      {value}
    </span>
  );
}
