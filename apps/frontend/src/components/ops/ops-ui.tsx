'use client';

import { Button } from '@heroui/react';
import { useQueryClient, type QueryClient } from '@tanstack/react-query';
import { useTranslations } from 'next-intl';
import { errorKind, serverMessage } from '../../lib/api';
import { fullName } from '../../lib/format';
import { useLiveStream } from '../../lib/events';
import { useWorkspaceCtx } from '../shell/workspace-context';

export const PRIORITIES = ['P1', 'P2', 'P3', 'P4', 'P5'] as const;

/** Opsgenie's colours, from the status tokens: P1 red down to P5 grey. */
const PRIORITY_STYLE: Record<string, string> = {
  P1: 'bg-(--status-red) text-(--status-red-fg)',
  P2: 'bg-(--status-orange) text-(--status-orange-fg)',
  P3: 'bg-(--status-yellow) text-(--status-yellow-fg)',
  P4: 'bg-(--status-blue) text-(--status-blue-fg)',
  P5: 'bg-(--status-grey) text-(--status-grey-fg)',
};

export function PriorityBadge({
  priority,
  className = '',
}: {
  priority: string;
  className?: string;
}) {
  return (
    <span
      className={`inline-flex h-5 min-w-7 shrink-0 items-center justify-center rounded-sm px-1 text-[11px] font-bold ${PRIORITY_STYLE[priority] ?? PRIORITY_STYLE.P5} ${className}`}
      data-testid="priority-badge"
    >
      {priority}
    </span>
  );
}

/** Every cached operations query (alerts, incidents, schedules) is stale. */
export function invalidateOps(qc: QueryClient) {
  return qc.invalidateQueries({
    predicate: (q) => String(q.queryKey[0] ?? '').includes('/ops/'),
  });
}

/** Keeps the operations pages current: any alert or incident change reloads them. */
export function useOpsStream(workspaceId: string) {
  const qc = useQueryClient();
  const reload = () => void invalidateOps(qc);
  useLiveStream(
    workspaceId ? `/api/v1/workspaces/${workspaceId}/ops/events` : null,
    reload,
    reload,
  );
}

/** Names of the workspace's people, for log entries and pickers. */
export function usePeopleNames() {
  const ctx = useWorkspaceCtx();
  const t = useTranslations('ops');
  const byId = new Map(ctx.members.map((m) => [m.user_id, m]));
  return {
    name: (id?: string | null) => {
      if (!id) return t('system');
      const m = byId.get(id);
      return m ? fullName(m) : t('someone');
    },
    member: (id?: string | null) => (id ? byId.get(id) : undefined),
    options: ctx.members
      .filter((m) => !(m as { restricted?: boolean }).restricted)
      .map((m) => ({ value: m.user_id, label: fullName(m) })),
  };
}

/** The caller's role in the workspace: viewers watch, members act, admins set up. */
export function useOpsRole() {
  const ctx = useWorkspaceCtx();
  const me = ctx.members.find((m) => m.user_id === ctx.me?.id);
  const role = me?.role ?? 'viewer';
  return {
    canAct: role !== 'viewer',
    isAdmin: role === 'admin' || role === 'owner',
    restricted: !!(me as { restricted?: boolean } | undefined)?.restricted,
  };
}

/** The frame of an operations page: a title, an action and the content. */
export function OpsPage({
  title,
  action,
  children,
  testId,
}: {
  title: React.ReactNode;
  action?: React.ReactNode;
  children: React.ReactNode;
  testId?: string;
}) {
  return (
    <div
      className="mx-auto flex max-w-6xl flex-col gap-6 px-4 pt-8 pb-16 md:px-8"
      data-testid={testId}
    >
      <header className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-2xl font-bold tracking-tight text-foreground">
          {title}
        </h1>
        {action}
      </header>
      {children}
    </div>
  );
}

/** Said instead of a list that could not be loaded, so that a failure does not look like "nothing there". */
export function LoadError({
  error,
  onRetry,
}: {
  error: unknown;
  onRetry: () => void;
}) {
  const t = useTranslations('common');
  const te = useTranslations('errors');
  return (
    <div
      role="alert"
      className="flex flex-col items-center gap-3 rounded-2xl border border-dashed border-separator px-6 py-8 text-center text-sm text-muted"
    >
      <p>{serverMessage(error) ?? te(errorKind(error))}</p>
      <Button size="sm" variant="secondary" onPress={onRetry}>
        {t('retry')}
      </Button>
    </div>
  );
}
