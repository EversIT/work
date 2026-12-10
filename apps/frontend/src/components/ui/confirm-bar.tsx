'use client';

import { Button } from '@heroui/react';
import { useTranslations } from 'next-intl';
import { useEffect, useRef, useSyncExternalStore } from 'react';

/**
 * A question before something that cannot be taken back ("Delete this issue?"), asked in a small
 * bar at the bottom of the screen instead of a dialog: nothing is blocked or dimmed, Enter or the
 * button confirms, Escape or "Cancel" does not. A new question replaces one still open (which
 * then counts as cancelled).
 */
type Ask = {
  message: string;
  action?: string;
  danger: boolean;
  resolve: (ok: boolean) => void;
};

let current: Ask | null = null;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());

function settle(ok: boolean) {
  const ask = current;
  current = null;
  emit();
  ask?.resolve(ok);
}

/**
 * Asks `message` and resolves `true` once it is confirmed. `action` names the button ("Delete");
 * without it the button says "Confirm". In place of `window.confirm`.
 */
export function confirmAction(
  message: string,
  { action, danger = true }: { action?: string; danger?: boolean } = {},
): Promise<boolean> {
  if (current) settle(false);
  return new Promise((resolve) => {
    current = { message, action, danger, resolve };
    emit();
  });
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => listeners.delete(l);
};

/** Where the questions appear; mounted once for the whole app. */
export function ConfirmBarHost() {
  const ask = useSyncExternalStore(
    subscribe,
    () => current,
    () => null,
  );
  const t = useTranslations('common');
  const confirmRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!ask) return;
    const before = document.activeElement as HTMLElement | null;
    confirmRef.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        settle(false);
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => {
      window.removeEventListener('keydown', onKey, true);
      if (before?.isConnected) before.focus({ preventScroll: true });
    };
  }, [ask]);

  if (!ask) return null;
  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-6 z-[60] flex justify-center px-4">
      <div
        role="alertdialog"
        aria-modal="false"
        aria-label={ask.message}
        data-testid="confirm-bar"
        className="confirm-bar pointer-events-auto flex w-full max-w-lg items-center gap-4 rounded-2xl border border-separator bg-overlay py-2.5 pr-2.5 pl-5 text-foreground shadow-[0_16px_48px_-12px_rgb(9_30_66/0.4),0_2px_8px_-2px_rgb(9_30_66/0.2)]"
      >
        <p className="min-w-0 flex-1 text-sm">{ask.message}</p>
        <div className="flex shrink-0 items-center gap-1.5">
          <Button
            size="sm"
            variant="tertiary"
            onPress={() => settle(false)}
            data-testid="confirm-no"
          >
            {t('cancel')}
          </Button>
          <Button
            ref={confirmRef}
            size="sm"
            variant={ask.danger ? 'danger' : 'primary'}
            onPress={() => settle(true)}
            data-testid="confirm-yes"
          >
            {ask.action ?? t('confirm')}
          </Button>
        </div>
      </div>
    </div>
  );
}
