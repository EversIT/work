'use client';

import { XIcon } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useEffect, useRef, type ReactNode } from 'react';
import { createPortal } from 'react-dom';

const WIDTH = {
  sm: 'sm:w-[420px]',
  md: 'sm:w-[540px]',
  lg: 'sm:w-[760px]',
  xl: 'sm:w-[min(1040px,calc(100vw-2rem))]',
} as const;

export type PanelSize = keyof typeof WIDTH;

/** The X of a panel, also for a panel with its own title bar. */
export function PanelCloseButton({
  onClose,
  className = '',
}: {
  onClose: () => void;
  className?: string;
}) {
  const t = useTranslations('common');
  return (
    <button
      type="button"
      onClick={onClose}
      aria-label={t('close')}
      data-testid="panel-close"
      className={`flex size-8 shrink-0 items-center justify-center rounded-lg text-muted transition-colors hover:bg-default hover:text-foreground ${className}`}
    >
      <XIcon className="size-4" />
    </button>
  );
}

/**
 * A panel that slides in at the right edge, instead of a dialog in the middle of the screen: the
 * page stays visible and usable beside it, nothing is dimmed, and it is closed with its X or
 * Escape. Several open panels lie on top of each other, the newest in front.
 */
export function SidePanel({
  isOpen,
  onClose,
  title,
  header,
  children,
  footer,
  size = 'md',
  testId,
  focusField = true,
}: {
  isOpen: boolean;
  onClose: () => void;
  title: string;
  /** Replaces the title bar (used by the issue view). */
  header?: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  size?: PanelSize;
  testId?: string;
  /** Put the cursor in the first field (a form); off for a panel that is mostly read (an issue). */
  focusField?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const onCloseRef = useRef(onClose);
  useEffect(() => {
    onCloseRef.current = onClose;
  });

  // Opening moves the focus in (to the first field, or the panel itself); closing gives it back
  // to where it was, usually the button that opened it.
  useEffect(() => {
    if (!isOpen) return;
    const before = document.activeElement as HTMLElement | null;
    const panel = ref.current;
    const field = !focusField
      ? null
      : panel?.querySelector<HTMLElement>(
          '[autofocus], input:not([type=hidden]):not([disabled]), textarea, select, [contenteditable=true]',
        );
    (field ?? panel)?.focus({ preventScroll: true });
    return () => {
      if (before?.isConnected) before.focus({ preventScroll: true });
    };
  }, [isOpen, focusField]);

  if (!isOpen || typeof document === 'undefined') return null;

  return createPortal(
    // A non-modal <dialog>: the page behind stays usable, nothing is dimmed or blocked.
    // Escape is handled here, in React, so that an inner popup (a menu, a mention list) that
    // used it first can stop it with preventDefault.
    // eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions
    <dialog
      ref={ref}
      open
      aria-label={title}
      tabIndex={-1}
      data-testid={testId}
      data-side-panel=""
      onKeyDown={(e) => {
        // Escape that an inner popup (a menu, a list) has used already is not ours.
        if (e.key !== 'Escape' || e.defaultPrevented) return;
        e.stopPropagation();
        onCloseRef.current();
      }}
      className={`side-panel fixed inset-x-2 top-2 bottom-2 z-50 m-0 flex h-auto max-h-none w-auto max-w-none flex-col p-0 overflow-hidden rounded-2xl border border-separator bg-surface text-foreground shadow-[0_24px_64px_-16px_rgb(9_30_66/0.35),0_4px_12px_-4px_rgb(9_30_66/0.15)] outline-none sm:left-auto ${WIDTH[size]}`}
    >
      {header ?? (
        <div className="flex items-center justify-between gap-3 border-separator border-b px-5 py-3.5">
          <h2 className="truncate font-semibold text-[15px] text-foreground">
            {title}
          </h2>
          <PanelCloseButton onClose={onClose} />
        </div>
      )}
      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">{children}</div>
      {footer && (
        <div className="flex items-center justify-end gap-2 border-separator border-t bg-surface-secondary/60 px-5 py-3">
          {footer}
        </div>
      )}
    </dialog>,
    document.body,
  );
}
