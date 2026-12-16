'use client';

import { Button } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { CheckCircle2, MessageSquarePlus, RotateCcw } from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from 'react';
import { createPortal } from 'react-dom';
import type { PageCommentOut, PageOut } from '../../api/generated/model';
import {
  getListWikiPageCommentsQueryKey,
  resolveWikiPageComment,
  useListWikiPageComments,
} from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { useLiveStream } from '../../lib/events';
import {
  anchorText,
  findAnchor,
  occurrenceAt,
  offsetOf,
  rangeAt,
} from '../../lib/text-anchors';
import { toast } from '@heroui/react';
import { Comment, Composer } from './page-extras';

/** A passage chosen for a new thread. */
export type Draft = { quote: string; occurrence: number };

/** The comments of a page, kept up to date live. */
export function usePageComments(pageId: string) {
  const qc = useQueryClient();
  const comments = body(useListWikiPageComments(pageId).data);
  const reload = useCallback(
    () =>
      void qc.invalidateQueries({
        queryKey: getListWikiPageCommentsQueryKey(pageId),
      }),
    [qc, pageId],
  );
  useLiveStream(`/api/v1/pages/${pageId}/comments/events`, reload, reload);
  return { comments, reload };
}

const HIGHLIGHT = 'wiki-comment';
const HIGHLIGHT_ACTIVE = 'wiki-comment-active';

/** Browsers without the CSS Custom Highlight API simply show no marks; comments still work. */
const highlights = () =>
  typeof CSS !== 'undefined' && 'highlights' in CSS ? CSS.highlights : null;

/**
 * Finds every open thread's passage in the rendered page and marks it, the chosen one stronger.
 * Returns where each thread starts in the page's text (-1: its passage is gone), to sort them.
 * Clicking a marked passage picks its thread. The page's DOM is not changed.
 */
export function useCommentMarks(
  rootRef: RefObject<HTMLElement | null>,
  threads: PageCommentOut[],
  active: string | null,
  onPick: (id: string) => void,
  /** Off while the page is edited: the editor is not the read view the anchors count in. */
  enabled = true,
): Map<string, number> {
  const [positions, setPositions] = useState<Map<string, number>>(new Map());
  // The rendered text changes later too (code is coloured after loading); follow it.
  const [version, setVersion] = useState(0);
  useEffect(() => {
    const root = rootRef.current;
    if (!root || !enabled) return;
    let frame = 0;
    const observer = new MutationObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => setVersion((v) => v + 1));
    });
    observer.observe(root, {
      childList: true,
      subtree: true,
      characterData: true,
    });
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [rootRef, enabled]);

  const spans = useRef(new Map<string, [number, number]>());
  useLayoutEffect(() => {
    const root = rootRef.current;
    const registry = highlights();
    if (!root || !enabled) {
      registry?.delete(HIGHLIGHT);
      registry?.delete(HIGHLIGHT_ACTIVE);
      return;
    }
    const text = anchorText(root);
    const next = new Map<string, number>();
    const marks: Range[] = [];
    const strong: Range[] = [];
    spans.current = new Map();
    for (const c of threads) {
      if (!c.quote) continue;
      const start = findAnchor(text, c.quote, c.occurrence);
      next.set(c.id, start);
      if (start < 0 || c.resolved) continue;
      const end = start + c.quote.length;
      spans.current.set(c.id, [start, end]);
      const range = rangeAt(root, start, end);
      if (range) (c.id === active ? strong : marks).push(range);
    }
    setPositions((old) =>
      old.size === next.size && [...next].every(([k, v]) => old.get(k) === v)
        ? old
        : next,
    );
    if (registry) {
      registry.set(HIGHLIGHT, new Highlight(...marks));
      registry.set(HIGHLIGHT_ACTIVE, new Highlight(...strong));
    }
  }, [rootRef, threads, active, version, enabled]);
  useEffect(
    () => () => {
      highlights()?.delete(HIGHLIGHT);
      highlights()?.delete(HIGHLIGHT_ACTIVE);
    },
    [],
  );

  // A click on a marked passage (not the end of a selection) picks its thread.
  const pick = useRef(onPick);
  useEffect(() => {
    pick.current = onPick;
  });
  useEffect(() => {
    const root = rootRef.current;
    if (!root || !enabled) return;
    const onClick = (e: MouseEvent) => {
      if (!document.getSelection()?.isCollapsed) return;
      const at = caretAt(e.clientX, e.clientY);
      if (!at || !root.contains(at.node)) return;
      const offset = offsetOf(root, at.node, at.offset);
      for (const [id, [start, end]] of spans.current)
        if (offset >= start && offset <= end) return pick.current(id);
    };
    root.addEventListener('click', onClick);
    return () => root.removeEventListener('click', onClick);
  }, [rootRef, enabled]);
  return positions;
}

function caretAt(x: number, y: number): { node: Node; offset: number } | null {
  const d = document as Document & {
    caretPositionFromPoint?: (
      x: number,
      y: number,
    ) => { offsetNode: Node; offset: number } | null;
  };
  if (d.caretPositionFromPoint) {
    const p = d.caretPositionFromPoint(x, y);
    return p && { node: p.offsetNode, offset: p.offset };
  }
  const r = document.caretRangeFromPoint?.(x, y);
  return r && { node: r.startContainer, offset: r.startOffset };
}

/** Scrolls the page to a thread's passage. */
export function revealPassage(root: HTMLElement | null, c: PageCommentOut) {
  if (!root || !c.quote) return;
  const start = findAnchor(anchorText(root), c.quote, c.occurrence);
  const range = start < 0 ? null : rangeAt(root, start, start + c.quote.length);
  const el = range?.startContainer.parentElement;
  el?.scrollIntoView({ behavior: 'smooth', block: 'center' });
}

/**
 * The "Comment" button over selected text of the page. It keeps the selection (pressing it does
 * not take the focus) and hands the passage on.
 */
export function SelectionCommentButton({
  rootRef,
  onComment,
}: {
  rootRef: RefObject<HTMLElement | null>;
  onComment: (d: Draft) => void;
}) {
  const t = useTranslations('wiki');
  const [at, setAt] = useState<{ top: number; left: number } | null>(null);
  useEffect(() => {
    const update = () => {
      const root = rootRef.current;
      const sel = document.getSelection();
      if (!root || !sel || sel.isCollapsed || sel.rangeCount === 0)
        return setAt(null);
      const range = sel.getRangeAt(0);
      const text = range.toString().trim();
      if (
        !text ||
        text.length > 2000 ||
        !root.contains(range.commonAncestorContainer)
      )
        return setAt(null);
      const rect = range.getBoundingClientRect();
      setAt({ top: rect.top, left: rect.right });
    };
    document.addEventListener('selectionchange', update);
    window.addEventListener('scroll', update, { capture: true, passive: true });
    return () => {
      document.removeEventListener('selectionchange', update);
      window.removeEventListener('scroll', update, { capture: true });
    };
  }, [rootRef]);
  if (!at) return null;
  const take = () => {
    const root = rootRef.current;
    const sel = document.getSelection();
    if (!root || !sel || sel.rangeCount === 0) return;
    const range = sel.getRangeAt(0);
    const text = anchorText(root);
    let start = offsetOf(root, range.startContainer, range.startOffset);
    let end = offsetOf(root, range.endContainer, range.endOffset);
    // Without the spaces around it, so the passage is the words themselves.
    while (start < end && /\s/.test(text[start])) start++;
    while (end > start && /\s/.test(text[end - 1])) end--;
    const quote = text.slice(start, end);
    if (!quote) return;
    onComment({ quote, occurrence: occurrenceAt(text, quote, start) });
    sel.removeAllRanges();
    setAt(null);
  };
  return createPortal(
    <button
      type="button"
      // Keep the selection: the button must not take the focus on press.
      onMouseDown={(e) => e.preventDefault()}
      onClick={take}
      className="fixed z-40 flex -translate-x-1/2 -translate-y-full items-center gap-1.5 rounded-lg border border-separator bg-overlay px-2.5 py-1.5 text-xs font-medium text-foreground shadow-lg transition hover:bg-default"
      style={{
        top: at.top - 6,
        left: Math.min(at.left, window.innerWidth - 80),
      }}
      data-testid="wiki-comment-selection"
    >
      <MessageSquarePlus size={14} className="text-accent" />
      {t('commentSelection')}
    </button>,
    document.body,
  );
}

/**
 * The threads of a page beside it: in the order of their passages, then those whose passage is
 * gone and those about the whole page; resolved threads on request. A new thread is written at
 * the top.
 */
export function CommentsColumn({
  page,
  comments,
  reload,
  positions,
  draft,
  onDraftDone,
  active,
  setActive,
  rootRef,
}: {
  page: PageOut;
  comments: PageCommentOut[] | undefined;
  reload: () => void;
  positions: Map<string, number>;
  draft: Draft | null;
  onDraftDone: () => void;
  active: string | null;
  setActive: (id: string | null) => void;
  rootRef: RefObject<HTMLElement | null>;
}) {
  const t = useTranslations('wiki');
  const [showResolved, setShowResolved] = useState(false);
  const top = (comments ?? []).filter((c) => !c.parent_id);
  const open = top.filter((c) => !c.resolved);
  const resolved = top.filter((c) => c.resolved);
  const pos = (c: PageCommentOut) =>
    c.quote
      ? (positions.get(c.id) ?? Number.MAX_SAFE_INTEGER - 1)
      : Number.MAX_SAFE_INTEGER;
  const sorted = [...open].sort((a, b) => {
    const pa = pos(a) < 0 ? Number.MAX_SAFE_INTEGER - 1 : pos(a);
    const pb = pos(b) < 0 ? Number.MAX_SAFE_INTEGER - 1 : pos(b);
    return pa - pb || a.created_at.localeCompare(b.created_at);
  });
  const shown = showResolved ? [...sorted, ...resolved] : sorted;

  // A new thread is written at once: the cursor goes into its field (the editor loads lazily).
  const draftRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!draft) return;
    let tries = 0;
    let frame = 0;
    const focus = () => {
      const field = draftRef.current?.querySelector<HTMLElement>(
        '[contenteditable="true"]',
      );
      if (field) {
        field.focus();
        draftRef.current?.scrollIntoView({
          behavior: 'smooth',
          block: 'nearest',
        });
      } else if (tries++ < 60) frame = requestAnimationFrame(focus);
    };
    focus();
    return () => cancelAnimationFrame(frame);
  }, [draft]);

  // The chosen thread scrolls into view in the column.
  useEffect(() => {
    if (!active) return;
    document
      .querySelector(`[data-thread="${active}"]`)
      ?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  }, [active]);

  return (
    <section
      aria-label={t('comments')}
      className="flex flex-col gap-3"
      data-testid="wiki-comments"
    >
      <header className="flex items-center gap-2">
        <h2 className="flex-1 text-xs font-semibold uppercase tracking-wider text-muted">
          {t('comments')}
          {open.length > 0 && (
            <span className="ml-2 rounded-full bg-default px-2 py-0.5 text-[11px] font-medium tracking-normal">
              {open.length}
            </span>
          )}
        </h2>
        {resolved.length > 0 && (
          <button
            type="button"
            className="text-xs text-muted hover:text-foreground"
            onClick={() => setShowResolved((s) => !s)}
            data-testid="wiki-show-resolved"
          >
            {showResolved
              ? t('hideResolved')
              : t('showResolved', { count: resolved.length })}
          </button>
        )}
      </header>

      {draft && (
        <div
          ref={draftRef}
          className="flex flex-col gap-2 rounded-2xl border border-accent/50 bg-surface p-3 shadow-sm ring-4 ring-accent/10"
          data-testid="wiki-comment-draft"
        >
          <Quote text={draft.quote} />
          <Composer
            page={page}
            quote={draft.quote}
            occurrence={draft.occurrence}
            onPosted={(id) => {
              onDraftDone();
              reload();
              setActive(id);
            }}
            onCancel={onDraftDone}
          />
        </div>
      )}

      {!draft && shown.length === 0 && (
        <p className="rounded-2xl border border-dashed border-separator px-4 py-6 text-center text-sm text-muted">
          {page.can_edit ? t('noCommentsHint') : t('noComments')}
        </p>
      )}

      {shown.map((c) => {
        const where = positions.get(c.id);
        const detached = !!c.quote && where !== undefined && where < 0;
        return (
          // A card: picking it marks its passage in the page and scrolls there.
          // oxlint-disable-next-line jsx-a11y/no-static-element-interactions jsx-a11y/click-events-have-key-events -- the passage is also reached from its quote button
          <div
            key={c.id}
            data-thread={c.id}
            onClick={() => setActive(c.id)}
            className={`flex flex-col gap-1 rounded-2xl border bg-surface p-3 shadow-xs transition ${
              active === c.id
                ? 'border-accent/60 ring-4 ring-accent/10'
                : 'border-separator'
            } ${c.resolved ? 'opacity-70' : ''}`}
            data-testid="wiki-thread"
          >
            <div className="flex items-start gap-2">
              <div className="min-w-0 flex-1">
                {c.quote ? (
                  <button
                    type="button"
                    className="block w-full text-left"
                    onClick={() => revealPassage(rootRef.current, c)}
                  >
                    <Quote text={c.quote} muted={detached} />
                  </button>
                ) : (
                  <p className="text-xs text-muted">{t('wholePage')}</p>
                )}
                {detached && (
                  <p className="mt-1 text-xs text-muted">{t('detached')}</p>
                )}
              </div>
              {page.can_edit && !c.deleted && (
                <ResolveButton comment={c} onDone={reload} />
              )}
            </div>
            <Comment
              comment={c}
              page={page}
              replies={comments?.filter((r) => r.parent_id === c.id)}
              onChange={reload}
            />
          </div>
        );
      })}
    </section>
  );
}

function Quote({ text, muted }: { text: string; muted?: boolean }) {
  return (
    <span
      className={`line-clamp-2 border-l-2 pl-2 text-xs ${
        muted
          ? 'border-separator text-muted line-through'
          : 'border-warning text-muted'
      }`}
    >
      {text}
    </span>
  );
}

function ResolveButton({
  comment,
  onDone,
}: {
  comment: PageCommentOut;
  onDone: () => void;
}) {
  const t = useTranslations('wiki');
  const te = useTranslations('errors');
  const [busy, setBusy] = useState(false);
  const label = comment.resolved ? t('reopen') : t('resolve');
  return (
    <Button
      isIconOnly
      size="sm"
      variant="ghost"
      aria-label={label}
      isPending={busy}
      className={comment.resolved ? 'text-muted' : 'text-success'}
      data-testid="wiki-resolve"
      onPress={async () => {
        setBusy(true);
        try {
          await resolveWikiPageComment(comment.id, {
            resolved: !comment.resolved,
          });
          onDone();
        } catch (e) {
          toast.danger(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setBusy(false);
        }
      }}
    >
      {comment.resolved ? <RotateCcw size={15} /> : <CheckCircle2 size={16} />}
    </Button>
  );
}

/** Comments about the whole page, below it, as in Confluence. */
export function PageComments({
  page,
  comments,
  reload,
}: {
  page: PageOut;
  comments: PageCommentOut[] | undefined;
  reload: () => void;
}) {
  const t = useTranslations('wiki');
  const [writing, setWriting] = useState(false);
  const threads = (comments ?? []).filter((c) => !c.parent_id && !c.quote);
  if (!threads.length && !page.can_edit) return null;
  return (
    <section
      aria-label={t('comments')}
      className="mt-14 flex flex-col gap-4 border-t border-separator pt-6"
      data-testid="wiki-page-comments"
    >
      <h2 className="text-sm font-semibold">{t('comments')}</h2>
      {threads.map((c) => (
        <div key={c.id} data-testid="wiki-page-thread">
          <Comment
            comment={c}
            page={page}
            replies={comments?.filter((r) => r.parent_id === c.id)}
            onChange={reload}
          />
        </div>
      ))}
      {page.can_edit &&
        (writing ? (
          <Composer
            page={page}
            onPosted={() => {
              setWriting(false);
              reload();
            }}
            onCancel={() => setWriting(false)}
          />
        ) : (
          <button
            type="button"
            onClick={() => setWriting(true)}
            className="rounded-lg border border-field-border px-3 py-2 text-left text-sm text-muted hover:border-accent"
            data-testid="wiki-write-comment"
          >
            {t('writeComment')}
          </button>
        ))}
    </section>
  );
}
