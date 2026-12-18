export type Recent = { key: string; title: string; typeId: string };

const MAX = 8;
const slot = (workspaceId: string) => `recent-issues:${workspaceId}`;

/** The issues this person opened last in a workspace, newest first. */
export function recentIssues(workspaceId: string): Recent[] {
  try {
    const v: unknown = JSON.parse(
      localStorage.getItem(slot(workspaceId)) ?? '[]',
    );
    return Array.isArray(v)
      ? v.filter((r): r is Recent => !!r && typeof r.key === 'string')
      : [];
  } catch {
    return [];
  }
}

/** Remembers an opened issue at the top; it is only kept on this device. */
export function rememberIssue(workspaceId: string, r: Recent): void {
  try {
    const rest = recentIssues(workspaceId).filter((x) => x.key !== r.key);
    localStorage.setItem(
      slot(workspaceId),
      JSON.stringify([r, ...rest].slice(0, MAX)),
    );
  } catch {
    /* storage is full or off: nothing to remember */
  }
}
