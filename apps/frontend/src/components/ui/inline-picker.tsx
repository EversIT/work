'use client';
/*
 * The ARIA combobox pattern: focus stays in the input, which handles every key and points at the
 * active option with aria-activedescendant. The list items are clicked with the mouse only, so
 * they need no key handlers of their own, and a native <select> cannot hold avatars or chips.
 */
/* oxlint-disable jsx-a11y/prefer-tag-over-role, jsx-a11y/no-noninteractive-element-to-interactive-role, jsx-a11y/click-events-have-key-events */

import { ChevronDown, X } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useEffect, useId, useMemo, useRef, useState } from 'react';

const cx = (...parts: (string | false | null | undefined)[]) =>
  parts.filter(Boolean).join(' ');

export type PickerOption = {
  value: string;
  label: string;
  /** Drawn before the label: an avatar, a coloured dot, an icon. */
  lead?: React.ReactNode;
};

/**
 * A value of the details column as Jira shows it: plain text (an avatar and a name, chips) that
 * turns into a search field when clicked. Typing narrows the list at once; Enter or a click picks,
 * Escape leaves. Several values show as chips: the chosen ones leave the list instead of getting a
 * tick, Backspace in the empty field removes the last one.
 */
export function InlinePicker({
  label,
  value,
  onChange,
  options,
  multiple,
  placeholder,
  testId,
  empty,
}: {
  label: string;
  value: string[];
  onChange: (v: string[]) => void;
  options: PickerOption[];
  multiple?: boolean;
  placeholder?: string;
  testId?: string;
  /** What an empty field says; "None" by default. */
  empty?: string;
}) {
  const t = useTranslations('common');
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const box = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const listId = useId();
  const byValue = useMemo(
    () => new Map(options.map((o) => [o.value, o])),
    [options],
  );
  const chosen = value.map((v) => byValue.get(v) ?? { value: v, label: v });

  const q = query.trim().toLowerCase();
  const shown = options.filter(
    (o) =>
      !(multiple && value.includes(o.value)) &&
      (!q || o.label.toLowerCase().includes(q)),
  );

  useEffect(() => {
    if (!open) return;
    input.current?.focus();
    const away = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) close();
    };
    document.addEventListener('pointerdown', away);
    return () => document.removeEventListener('pointerdown', away);
  }, [open]);

  function close() {
    setOpen(false);
    setQuery('');
    setActive(0);
  }
  const pick = (o: PickerOption) => {
    if (multiple) {
      onChange([...value, o.value]);
      setQuery('');
      setActive(0);
      input.current?.focus();
    } else {
      onChange(value[0] === o.value ? [] : [o.value]);
      close();
    }
  };
  const remove = (v: string) => onChange(value.filter((x) => x !== v));

  const chips = (editable: boolean) =>
    chosen.map((o) => (
      <span
        key={o.value}
        className="inline-flex max-w-full items-center gap-1 rounded-md bg-default py-0.5 pl-1.5 pr-0.5 text-xs font-medium text-foreground"
      >
        {o.lead}
        <span className="truncate">{o.label}</span>
        {editable && (
          <button
            type="button"
            aria-label={t('removeValue', { value: o.label })}
            className="rounded p-0.5 text-muted hover:bg-default-hover hover:text-foreground"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={(e) => {
              e.stopPropagation();
              remove(o.value);
            }}
          >
            <X size={11} />
          </button>
        )}
      </span>
    ));

  if (!open)
    return (
      <div className="group relative" data-testid={testId}>
        <button
          type="button"
          aria-label={`${label}: ${chosen.map((o) => o.label).join(', ') || (empty ?? t('none'))}`}
          aria-haspopup="listbox"
          onClick={() => setOpen(true)}
          className="flex min-h-9 w-full flex-wrap items-center gap-1 rounded-md px-2 py-1 text-left text-sm transition-colors hover:bg-default"
        >
          {chosen.length === 0 ? (
            <span className="text-muted">{empty ?? t('none')}</span>
          ) : multiple ? (
            <span
              className="flex flex-wrap gap-1"
              data-testid="selected-values"
            >
              {chips(false)}
            </span>
          ) : (
            <span className="flex min-w-0 items-center gap-2">
              {chosen[0].lead}
              <span className="truncate">{chosen[0].label}</span>
            </span>
          )}
          <ChevronDown
            size={14}
            className="ml-auto shrink-0 text-muted opacity-0 transition-opacity group-hover:opacity-100"
          />
        </button>
      </div>
    );

  return (
    <div ref={box} className="relative" data-testid={testId}>
      <div className="flex min-h-9 flex-wrap items-center gap-1 rounded-md border border-[var(--field-border-focus)] bg-[var(--field-background)] px-1.5 py-1">
        {multiple && (
          <span className="contents" data-testid="selected-values">
            {chips(true)}
          </span>
        )}
        <input
          ref={input}
          role="combobox"
          aria-label={label}
          aria-expanded
          aria-controls={listId}
          aria-activedescendant={
            shown[active] ? `${listId}-${active}` : undefined
          }
          value={query}
          placeholder={
            placeholder ??
            (multiple || chosen.length === 0 ? t('search') : chosen[0].label)
          }
          data-testid="select-search"
          onChange={(e) => {
            setQuery(e.target.value);
            setActive(0);
          }}
          onKeyDown={(e) => {
            if (e.key === 'ArrowDown') {
              e.preventDefault();
              setActive((a) => Math.min(a + 1, shown.length - 1));
            } else if (e.key === 'ArrowUp') {
              e.preventDefault();
              setActive((a) => Math.max(a - 1, 0));
            } else if (e.key === 'Enter') {
              e.preventDefault();
              if (shown[active]) pick(shown[active]);
            } else if (e.key === 'Escape') {
              e.preventDefault();
              e.stopPropagation();
              close();
            } else if (
              e.key === 'Backspace' &&
              !query &&
              multiple &&
              value.length
            ) {
              remove(value[value.length - 1]);
            } else if (e.key === 'Tab') {
              close();
            }
          }}
          className="min-w-16 flex-1 bg-transparent px-1 py-0.5 text-sm outline-none"
        />
      </div>
      <ul
        id={listId}
        role="listbox"
        aria-label={label}
        className="absolute inset-x-0 top-full z-30 mt-1 max-h-64 overflow-y-auto rounded-lg border border-separator bg-overlay p-1 shadow-lg"
      >
        {!multiple && chosen.length > 0 && !q && (
          <li
            role="option"
            aria-selected={false}
            className="cursor-pointer rounded-md px-2 py-1.5 text-sm text-muted hover:bg-default"
            onPointerDown={(e) => e.preventDefault()}
            onClick={() => {
              onChange([]);
              close();
            }}
          >
            {empty ?? t('none')}
          </li>
        )}
        {shown.length === 0 ? (
          <li className="px-2 py-1.5 text-sm text-muted">{t('noMatches')}</li>
        ) : (
          shown.map((o, i) => (
            <li
              key={o.value}
              id={`${listId}-${i}`}
              role="option"
              aria-selected={value.includes(o.value)}
              className={cx(
                'flex cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-sm',
                i === active ? 'bg-default' : 'hover:bg-default',
                value.includes(o.value) && 'font-medium text-accent',
              )}
              onPointerDown={(e) => e.preventDefault()}
              onPointerEnter={() => setActive(i)}
              onClick={() => pick(o)}
            >
              {o.lead}
              <span className="truncate">{o.label}</span>
            </li>
          ))
        )}
      </ul>
    </div>
  );
}
