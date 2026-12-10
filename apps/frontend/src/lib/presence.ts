// Who else is editing a shared document. Pure helpers, kept apart from the editor so they can be
// tested and used without loading it.

/** Caret colours: distinct from each other, readable with white text, in light and dark mode. */
export const PRESENCE_COLORS = [
  '#0c66e4',
  '#1f845a',
  '#ae2e24',
  '#6e5dc6',
  '#b65c02',
  '#206a83',
  '#943d73',
  '#5b7f24',
] as const;

/** The same person gets the same colour everywhere, without anyone choosing it. */
export function colorFor(userId: string): string {
  let h = 0;
  for (const c of userId) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return PRESENCE_COLORS[h % PRESENCE_COLORS.length];
}

export type Peer = { id: string; name: string; color: string };

/**
 * The people behind the editors in an awareness state map, each once (two tabs of the same person
 * are one person), without this editor itself, in a stable order.
 */
export function peersOf(
  states: Map<number, Record<string, unknown>>,
  ownClient: number,
): Peer[] {
  const seen = new Map<string, Peer>();
  for (const [client, state] of states) {
    if (client === ownClient) continue;
    const user = state?.user as Partial<Peer> | undefined;
    if (!user?.id || typeof user.name !== 'string' || seen.has(user.id))
      continue;
    seen.set(user.id, {
      id: user.id,
      name: user.name,
      color: user.color ?? colorFor(user.id),
    });
  }
  return [...seen.values()].sort((a, b) => a.name.localeCompare(b.name));
}

export function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  return (
    (parts[0]?.[0] ?? '?') + (parts.length > 1 ? parts.at(-1)![0] : '')
  ).toUpperCase();
}
