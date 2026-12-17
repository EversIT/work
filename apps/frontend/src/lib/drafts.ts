/**
 * What somebody has typed but not sent yet, kept in this browser so that looking at another issue
 * or reloading does not lose it. Keyed by person: a shared computer shows nobody another's words.
 */
const PREFIX = 'work.draft.';

export function readDraft<T>(key: string): T | null {
  try {
    const stored = window.localStorage.getItem(PREFIX + key);
    return stored ? (JSON.parse(stored) as T) : null;
  } catch {
    return null; // no storage (private window, blocked) or not ours: no draft
  }
}

/** `null` forgets the draft. */
export function writeDraft(key: string, value: unknown): void {
  try {
    if (value === null) window.localStorage.removeItem(PREFIX + key);
    else window.localStorage.setItem(PREFIX + key, JSON.stringify(value));
  } catch {
    // Full or blocked: the draft lives only as long as the page does.
  }
}
