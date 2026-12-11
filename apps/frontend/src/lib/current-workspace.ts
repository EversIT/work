import { useSyncExternalStore } from 'react';

/**
 * The workspace you were in last, for pages whose address names none (the wiki's directory, your
 * settings). Kept in this browser; switching workspaces sets it and every reader follows at once.
 */
const KEY = 'work.lastWorkspace';
const EVENT = 'work:workspace';

export function readRememberedWorkspace(): string | undefined {
  try {
    return localStorage.getItem(KEY) ?? undefined;
  } catch {
    return undefined; // storage may be unavailable
  }
}

export function rememberWorkspace(id: string) {
  try {
    if (localStorage.getItem(KEY) === id) return;
    localStorage.setItem(KEY, id);
  } catch {
    // storage may be unavailable; the switch then lasts until the next page load
  }
  window.dispatchEvent(new Event(EVENT));
}

function subscribe(onChange: () => void) {
  window.addEventListener(EVENT, onChange);
  window.addEventListener('storage', onChange);
  return () => {
    window.removeEventListener(EVENT, onChange);
    window.removeEventListener('storage', onChange);
  };
}

export function useRememberedWorkspace(): string | undefined {
  return useSyncExternalStore(
    subscribe,
    readRememberedWorkspace,
    () => undefined,
  );
}
