'use client';

/* A combobox after the WAI-ARIA pattern: a textarea with a listbox of suggestions, driven by the
   keyboard from the textarea (see `onKeyDown`); the options only take clicks. */
/* oxlint-disable jsx-a11y/prefer-tag-over-role, jsx-a11y/no-noninteractive-element-to-interactive-role, jsx-a11y/click-events-have-key-events */

import { Button, Popover } from '@heroui/react';
import { CircleHelp, Search } from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  useGetQueryCatalog,
  validateQuery,
} from '../../api/generated/query/query';
import {
  useGetAqlCatalog,
  validateAql,
} from '../../api/generated/assets/assets';
import type { QueryCatalogOut, QueryError } from '../../api/generated/model';
import { body } from '../../lib/api';
import {
  applySuggestion,
  roles,
  suggest,
  tokenize,
  type Role,
  type Suggestion,
} from '../../lib/query-lang';

const ROLE_CLASS: Record<Role, string> = {
  field: 'text-sky-700 dark:text-sky-300',
  operator: 'text-fuchsia-700 dark:text-fuchsia-300',
  keyword: 'font-semibold text-violet-700 dark:text-violet-300',
  value: 'text-foreground',
  string: 'text-emerald-700 dark:text-emerald-300',
  function: 'text-amber-700 dark:text-amber-300',
  punct: 'text-muted',
  error: 'text-danger',
};

const KIND_CLASS: Record<Suggestion['kind'], string> = {
  field: ROLE_CLASS.field,
  operator: ROLE_CLASS.operator,
  keyword: ROLE_CLASS.keyword,
  value: ROLE_CLASS.value,
  function: ROLE_CLASS.function,
};

/** Character (code point) offsets, as the server and the tokenizer count, to and from UTF-16. */
const toChars = (s: string, utf16: number) =>
  Array.from(s.slice(0, utf16)).length;
const toUtf16 = (s: string, chars: number) =>
  Array.from(s).slice(0, chars).join('').length;

/** Which language: issue queries, or AQL over asset objects. */
export type QueryLanguage = 'issues' | 'assets';

/** The project's catalog: what queries can name, for suggestions. Shared by every editor. */
export function useQueryCatalog(
  projectId: string | undefined,
  language: QueryLanguage = 'issues',
): QueryCatalogOut | undefined {
  const options = { query: { enabled: !!projectId, staleTime: 60_000 } };
  const issues = useGetQueryCatalog(projectId ?? '', {
    query: { ...options.query, enabled: !!projectId && language === 'issues' },
  });
  const assets = useGetAqlCatalog(projectId ?? '', {
    query: { ...options.query, enabled: !!projectId && language === 'assets' },
  });
  return body(language === 'issues' ? issues.data : assets.data);
}

async function check(
  projectId: string,
  language: QueryLanguage,
  query: string,
): Promise<QueryError | undefined | null> {
  const res =
    language === 'issues'
      ? body(await validateQuery(projectId, { query }))
      : body(await validateAql(projectId, { query }));
  return res ? res.errors[0] : null;
}

/** The query with each token coloured, and the part an error is about underlined. */
function Highlighted({ text, error }: { text: string; error?: QueryError }) {
  const chars = Array.from(text);
  const tokens = tokenize(text);
  const rs = roles(tokens);
  const parts: React.ReactNode[] = [];
  let at = 0;
  const push = (end: number, cls?: string) => {
    if (end <= at) return;
    // Split at the error range so it can be underlined on its own.
    const cuts = [at, end];
    if (error) {
      for (const c of [error.start, Math.max(error.end, error.start + 1)])
        if (c > at && c < end) cuts.splice(cuts.length - 1, 0, c);
    }
    for (let i = 0; i < cuts.length - 1; i++) {
      const [a, b] = [cuts[i], cuts[i + 1]];
      const bad =
        error && a >= error.start && b <= Math.max(error.end, error.start + 1);
      parts.push(
        <span
          key={`${a}`}
          className={`${cls ?? ''} ${bad ? 'underline decoration-danger decoration-wavy underline-offset-4' : ''}`}
        >
          {chars.slice(a, b).join('')}
        </span>,
      );
    }
    at = end;
  };
  tokens.forEach((t, i) => {
    push(t.start);
    push(t.end, ROLE_CLASS[rs[i] ?? 'value']);
  });
  push(chars.length);
  // An error at the very end (a missing value) is marked with a space to underline.
  if (error && error.start >= chars.length)
    parts.push(
      <span
        key="end"
        className="underline decoration-danger decoration-wavy underline-offset-4"
      >
        {'  '}
      </span>,
    );
  // A trailing newline needs something after it, or the box is a line short.
  return (
    <>
      {parts}
      {'​'}
    </>
  );
}

/**
 * A query input like Jira's JQL box: coloured as you type, with suggestions for fields,
 * operators, values and functions, and the first mistake underlined (checked by the server).
 * Enter runs the query; Shift+Enter starts a new line.
 */
export function QueryEditor({
  projectId,
  language = 'issues',
  placeholder,
  examples,
  value,
  onChange,
  onSubmit,
  testId = 'query-editor',
  submitLabel,
}: {
  projectId: string | undefined;
  language?: QueryLanguage;
  placeholder?: string;
  /** Example queries for the help popover (default: issue queries). */
  examples?: string[];
  value: string;
  onChange: (v: string) => void;
  onSubmit: (v: string) => void;
  testId?: string;
  /** Shows a search button after the input. */
  submitLabel?: string;
}) {
  const t = useTranslations('query');
  const catalog = useQueryCatalog(projectId, language);
  const area = useRef<HTMLTextAreaElement>(null);
  const listId = useId();
  const [focused, setFocused] = useState(false);
  const [cursor, setCursor] = useState(0);
  const [active, setActive] = useState(0);
  // Enter takes a suggestion only once the arrows picked one; otherwise it runs the query.
  const [picked, setPicked] = useState(false);
  const [closed, setClosed] = useState(false);
  const [checked, setChecked] = useState<{
    query: string;
    error?: QueryError;
  }>({ query: '' });

  // Checked by the server a moment after typing stops: it knows every name.
  useEffect(() => {
    if (!projectId || !value.trim()) return;
    const timer = setTimeout(async () => {
      try {
        const res = await check(projectId, language, value);
        if (res !== null) setChecked({ query: value, error: res });
      } catch {
        /* the search will say what is wrong */
      }
    }, 400);
    return () => clearTimeout(timer);
  }, [projectId, language, value]);
  const error =
    value.trim() && checked.query === value ? checked.error : undefined;

  const suggestions = useMemo(() => {
    if (!catalog || !focused || closed) return null;
    const s = suggest(value, cursor, catalog);
    return s.items.length ? s : null;
  }, [catalog, focused, closed, value, cursor]);
  const shownActive =
    suggestions && active < suggestions.items.length ? active : 0;

  // The box grows with the query, up to eight lines.
  useLayoutEffect(() => {
    const el = area.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, 8 * 24 + 16)}px`;
  }, [value]);

  const readCursor = () => {
    const el = area.current;
    if (el) setCursor(toChars(el.value, el.selectionStart));
  };

  const accept = (item: Suggestion) => {
    if (!suggestions) return;
    const next = applySuggestion(value, suggestions, item.insert);
    onChange(next.text);
    setCursor(next.cursor);
    setActive(0);
    setPicked(false);
    requestAnimationFrame(() => {
      const el = area.current;
      if (!el) return;
      const pos = toUtf16(next.text, next.cursor);
      el.focus();
      el.setSelectionRange(pos, pos);
    });
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (suggestions) {
      const n = suggestions.items.length;
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        setActive((shownActive + 1) % n);
        setPicked(true);
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        setActive((shownActive - 1 + n) % n);
        setPicked(true);
        return;
      }
      if (e.key === 'Tab' || (e.key === 'Enter' && !e.shiftKey && picked)) {
        e.preventDefault();
        accept(suggestions.items[shownActive]);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        setClosed(true);
        return;
      }
    }
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      setClosed(true);
      onSubmit(value);
    }
  };

  const box =
    'col-start-1 row-start-1 m-0 w-full whitespace-pre-wrap break-words px-3 py-2 font-mono text-sm leading-6';
  return (
    <div className="flex flex-col gap-1" data-testid={testId}>
      <div className="flex items-start gap-2">
        <div className="relative min-w-0 flex-1">
          <div
            className={`grid rounded-lg border bg-field transition-colors ${
              error
                ? 'border-danger'
                : focused
                  ? 'border-accent'
                  : 'border-border'
            }`}
          >
            <pre
              aria-hidden
              className={`${box} pointer-events-none overflow-hidden`}
            >
              {value ? (
                <Highlighted text={value} error={error} />
              ) : (
                <span className="text-muted">
                  {placeholder ?? t('placeholder')}
                </span>
              )}
            </pre>
            <textarea
              ref={area}
              rows={1}
              value={value}
              spellCheck={false}
              autoCapitalize="off"
              autoComplete="off"
              aria-label={t('label')}
              aria-invalid={!!error}
              aria-autocomplete="list"
              aria-expanded={!!suggestions}
              aria-controls={suggestions ? listId : undefined}
              aria-activedescendant={
                suggestions ? `${listId}-${shownActive}` : undefined
              }
              role="combobox"
              data-testid={`${testId}-input`}
              className={`${box} resize-none overflow-auto bg-transparent text-transparent caret-foreground outline-none selection:bg-accent/25`}
              onChange={(e) => {
                onChange(e.target.value);
                setCursor(toChars(e.target.value, e.target.selectionStart));
                setClosed(false);
                setActive(0);
                setPicked(false);
              }}
              onKeyDown={onKeyDown}
              onKeyUp={(e) => {
                if (['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key))
                  readCursor();
              }}
              onClick={() => {
                readCursor();
                setClosed(false);
              }}
              onFocus={() => {
                setFocused(true);
                readCursor();
              }}
              onBlur={() => setFocused(false)}
            />
          </div>
          {suggestions && (
            <ul
              id={listId}
              role="listbox"
              aria-label={t('suggestions')}
              data-testid={`${testId}-suggestions`}
              className="absolute inset-x-0 top-full z-50 mt-1 max-h-72 overflow-auto rounded-lg border border-border bg-overlay p-1 shadow-lg"
            >
              {suggestions.items.map((item, i) => (
                <li
                  key={`${item.kind}:${item.label}`}
                  id={`${listId}-${i}`}
                  role="option"
                  aria-selected={i === shownActive}
                  className={`flex cursor-pointer items-center justify-between gap-3 rounded-md px-2 py-1 font-mono text-sm ${
                    i === shownActive ? 'bg-default' : 'hover:bg-default/60'
                  }`}
                  // Keeps the focus in the input.
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => accept(item)}
                  onMouseEnter={() => setActive(i)}
                >
                  <span className={KIND_CLASS[item.kind]}>{item.label}</span>
                  <span className="truncate text-xs text-muted">
                    {item.detail ?? t(`kind.${item.kind}`)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
        <QueryHelp examples={examples} />
        {submitLabel && (
          <Button
            variant="primary"
            onPress={() => onSubmit(value)}
            data-testid={`${testId}-submit`}
          >
            <Search size={14} />
            {submitLabel}
          </Button>
        )}
      </div>
      {error && (
        <p
          className="text-xs text-danger"
          role="alert"
          data-testid={`${testId}-error`}
        >
          {error.message}
        </p>
      )}
    </div>
  );
}

/** Examples of the language, one click away from the input. */
function QueryHelp({ examples: given }: { examples?: string[] }) {
  const t = useTranslations('query');
  const examples = given ?? [
    'assignee = currentUser() AND statusCategory != Done',
    'project = WEB AND type = Bug AND priority >= High ORDER BY created DESC',
    'text ~ "login" AND updated >= -7d',
    'sprint in openSprints() AND labels in (frontend, backend)',
    'status changed to Done after startOfWeek()',
    'due_at < now() AND status was not Done',
  ];
  return (
    <Popover>
      <Button
        isIconOnly
        variant="ghost"
        aria-label={t('help')}
        data-testid="query-help"
      >
        <CircleHelp size={16} />
      </Button>
      <Popover.Content placement="bottom end">
        <Popover.Dialog>
          <div className="flex max-w-md flex-col gap-2 p-3 text-sm">
            <p className="font-semibold">{t('helpTitle')}</p>
            <p className="text-muted">{t('helpIntro')}</p>
            <ul className="flex flex-col gap-1">
              {examples.map((x) => (
                <li key={x}>
                  <code className="rounded bg-surface-secondary px-1.5 py-0.5 font-mono text-xs">
                    {x}
                  </code>
                </li>
              ))}
            </ul>
            <p className="text-xs text-muted">{t('helpKeys')}</p>
          </div>
        </Popover.Dialog>
      </Popover.Content>
    </Popover>
  );
}
