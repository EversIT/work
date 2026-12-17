'use client';
/*
 * The ARIA combobox pattern: focus stays in the input, which handles every key and points at the
 * active option with aria-activedescendant. The options are clicked with the mouse only.
 */
/* oxlint-disable jsx-a11y/prefer-tag-over-role, jsx-a11y/no-noninteractive-element-to-interactive-role, jsx-a11y/click-events-have-key-events */

import { Chip, Label } from '@heroui/react';
import { useQuery } from '@tanstack/react-query';
import { X } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useEffect, useId, useState } from 'react';

export type PickItem = { id: string; label: string; detail?: string };

/**
 * Picks one or several things found by a server search (objects, issues): type to search, pick
 * from the list, remove with the chip's cross. `resolve` names the picked ids.
 */
export function AsyncPicker({
  label,
  hideLabel,
  value,
  multiple,
  onChange,
  search,
  resolve,
  queryKey,
  testId,
}: {
  label: string;
  hideLabel?: boolean;
  value: string[];
  multiple?: boolean;
  onChange: (ids: string[]) => void;
  search: (text: string) => Promise<PickItem[]>;
  resolve: (ids: string[]) => Promise<PickItem[]>;
  /** Distinguishes the searches of different pickers in the cache. */
  queryKey: string;
  testId?: string;
}) {
  const t = useTranslations('common');
  const listId = useId();
  const [text, setText] = useState('');
  const [debounced, setDebounced] = useState('');
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(text.trim()), 200);
    return () => clearTimeout(id);
  }, [text]);
  const found = useQuery({
    queryKey: ['pick', queryKey, debounced],
    queryFn: () => search(debounced),
    enabled: open,
    staleTime: 10_000,
  });
  const picked = useQuery({
    queryKey: ['pick-names', queryKey, [...value].sort().join(',')],
    queryFn: () => resolve(value),
    enabled: value.length > 0,
    staleTime: 60_000,
  });
  const items = (found.data ?? []).filter((i) => !value.includes(i.id));
  const shown = active < items.length ? active : 0;
  const name = (id: string) =>
    picked.data?.find((p) => p.id === id)?.label ?? '…';

  const take = (item: PickItem) => {
    onChange(multiple ? [...value, item.id] : [item.id]);
    setText('');
    setActive(0);
    if (!multiple) setOpen(false);
  };

  return (
    <div className="relative flex flex-col gap-1" data-testid={testId}>
      <Label className={hideLabel ? 'sr-only' : undefined}>{label}</Label>
      <div className="flex min-h-9 flex-wrap items-center gap-1 rounded-field border border-field-border bg-field px-2 py-1 shadow-field focus-within:border-field-border-focus">
        {value.map((id) => (
          <Chip key={id} size="sm">
            <Chip.Label>{name(id)}</Chip.Label>
            <button
              type="button"
              aria-label={t('remove')}
              className="ml-1 text-muted hover:text-foreground"
              onClick={() => onChange(value.filter((v) => v !== id))}
            >
              <X size={12} />
            </button>
          </Chip>
        ))}
        {(multiple || value.length === 0) && (
          <input
            value={text}
            aria-label={label}
            role="combobox"
            aria-expanded={open && items.length > 0}
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={
              open && items.length ? `${listId}-${shown}` : undefined
            }
            placeholder={t('search')}
            className="min-w-24 flex-1 bg-transparent py-1 text-sm outline-none"
            data-testid={testId ? `${testId}-input` : undefined}
            onChange={(e) => {
              setText(e.target.value);
              setOpen(true);
            }}
            onFocus={() => setOpen(true)}
            onBlur={() => setTimeout(() => setOpen(false), 150)}
            onKeyDown={(e) => {
              if (e.key === 'ArrowDown') {
                e.preventDefault();
                setActive((shown + 1) % Math.max(items.length, 1));
              } else if (e.key === 'ArrowUp') {
                e.preventDefault();
                setActive(
                  (shown - 1 + items.length) % Math.max(items.length, 1),
                );
              } else if (e.key === 'Enter' && items[shown]) {
                e.preventDefault();
                take(items[shown]);
              } else if (e.key === 'Escape') setOpen(false);
              else if (e.key === 'Backspace' && !text && value.length)
                onChange(value.slice(0, -1));
            }}
          />
        )}
      </div>
      {open && items.length > 0 && (
        <ul
          id={listId}
          role="listbox"
          aria-label={label}
          className="absolute inset-x-0 top-full z-50 mt-1 max-h-64 overflow-auto rounded-lg border border-border bg-overlay p-1 shadow-lg"
        >
          {items.map((item, i) => (
            <li
              key={item.id}
              id={`${listId}-${i}`}
              role="option"
              aria-selected={i === shown}
              className={`flex cursor-pointer items-center justify-between gap-3 rounded-md px-2 py-1 text-sm ${i === shown ? 'bg-default' : 'hover:bg-default/60'}`}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => take(item)}
              onMouseEnter={() => setActive(i)}
            >
              <span className="truncate">{item.label}</span>
              {item.detail && (
                <span className="shrink-0 text-xs text-muted">
                  {item.detail}
                </span>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
