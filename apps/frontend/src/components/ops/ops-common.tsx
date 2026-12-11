'use client';

import { useWorkspaceCtx } from '../shell/workspace-context';
import { fullName } from '../../lib/format';
import type { Member } from '../views/types';

/** The caller's say in the workspace's operations: admins set up, members act, viewers watch. */
export function useOpsRole() {
  const ctx = useWorkspaceCtx();
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  return {
    isAdmin: role === 'admin' || role === 'owner',
    canAct: !!role && role !== 'viewer',
  };
}

/** Names and colours of the people in the workspace, by user id. */
export function usePeopleById() {
  const { members } = useWorkspaceCtx();
  const byId = new Map<string, Member>(members.map((m) => [m.user_id, m]));
  const name = (id: string) => {
    const m = byId.get(id);
    return m ? fullName(m) : '…';
  };
  return { members, byId, name };
}

/**
 * A steady colour per person, so the same person looks the same on every day of the timeline. The
 * status colours are the design tokens for tinted labels, with light and dark values.
 */
const PERSON_COLORS = [
  'blue',
  'green',
  'purple',
  'orange',
  'teal',
  'red',
  'grey',
];

export function personStyle(id: string): React.CSSProperties {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  const c = PERSON_COLORS[h % PERSON_COLORS.length];
  return {
    background: `var(--status-${c})`,
    color: `var(--status-${c}-fg)`,
  };
}

/** `<input type="datetime-local">` value of a date, in local time. */
export function toLocalInput(d: Date): string {
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}

/** And back: a local `datetime-local` value as an ISO instant. */
export function fromLocalInput(v: string): string | null {
  if (!v) return null;
  const d = new Date(v);
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}

export const PRIORITIES = ['P1', 'P2', 'P3', 'P4', 'P5'] as const;
