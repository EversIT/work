'use client';

import { Button, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Download,
  MessageSquare,
  Paperclip,
  Pencil,
  Reply,
  Tag,
  Trash2,
  X,
} from 'lucide-react';
import Link from 'next/link';
import { useLocale, useTranslations } from 'next-intl';
import { useEffect, useRef, useState } from 'react';
import type { JSONContent } from '@tiptap/core';
import { uploadFile } from '../../api/generated/files/files';
import type { PageCommentOut, PageOut } from '../../api/generated/model';
import {
  addWikiPageAttachment,
  createWikiPageComment,
  deleteWikiPageComment,
  getGetWikiPageLabelsQueryKey,
  getListWikiPageAttachmentsQueryKey,
  getListWikiPageCommentsQueryKey,
  putWikiPageLabels,
  removeWikiPageAttachment,
  updateWikiPageComment,
  useGetWikiPageLabels,
  useListWikiPageAttachments,
  useListWikiPageComments,
} from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { useLiveStream } from '../../lib/events';
import { formatDate, fullName, relativeTime } from '../../lib/format';
import { isEmptyDoc } from '../../lib/rich';
import { routes } from '../../lib/routes';
import { downloadFile } from '../cards/files';
import { RichEditor } from '../rich/lazy';
import { mentionedIds, type Person } from '../rich/mention-suggest';
import type { UploadImage } from '../rich/rich-editor';
import { RichView } from '../rich/rich-view';
import { useWorkspaceCtx } from '../shell/workspace-context';

/** The project's people, for the `@` picker of the page and its comments. */
export function usePeople(): () => Person[] {
  const ctx = useWorkspaceCtx();
  // Read when `@` is typed, so the editor (made once) always offers the current members.
  const ref = useRef<Person[]>([]);
  useEffect(() => {
    ref.current = ctx.members.map((m) => ({
      id: m.user_id,
      label: fullName(m),
    }));
  });
  const [get] = useState(() => () => ref.current);
  return get;
}

/** Uploads a file into the project and attaches it to the page. */
export function useAttachUpload(page: PageOut): UploadImage {
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  return async (file) => {
    const projectId = ctx.workspace?.project_id;
    if (!projectId) return null;
    const stored = body(await uploadFile(projectId, { file }));
    if (!stored) return null;
    await addWikiPageAttachment(page.id, { file_id: stored.id });
    await qc.invalidateQueries({
      queryKey: getListWikiPageAttachmentsQueryKey(page.id),
    });
    return { id: stored.id, name: stored.name };
  };
}

// ---- labels --------------------------------------------------------------------------------

export function PageLabels({ page }: { page: PageOut }) {
  const t = useTranslations('wiki');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const labels = body(useGetWikiPageLabels(page.id).data)?.labels ?? [];
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState('');
  const [error, setError] = useState<string | null>(null);
  const save = async (next: string[]) => {
    setError(null);
    try {
      const saved = body(await putWikiPageLabels(page.id, { labels: next }));
      qc.setQueryData(getGetWikiPageLabelsQueryKey(page.id), {
        status: 200,
        data: saved,
      });
    } catch (e) {
      setError(serverMessage(e) ?? t('failed'));
    }
  };
  const key = ctx.workspace?.key_prefix ?? '';
  if (!labels.length && !page.can_edit) return null;
  return (
    <div
      className="flex flex-wrap items-center gap-1.5"
      data-testid="wiki-labels"
    >
      <Tag size={14} className="text-muted" aria-label={t('labels')} />
      {labels.map((l) => (
        <span
          key={l}
          className="flex items-center gap-1 rounded-sm bg-surface-tertiary px-1.5 py-0.5 text-xs"
        >
          <Link
            href={`${routes.wiki(key)}?label=${encodeURIComponent(l)}`}
            className="hover:underline"
            data-testid={`wiki-label-${l}`}
          >
            {l}
          </Link>
          {page.can_edit && (
            <button
              type="button"
              aria-label={t('removeLabel', { label: l })}
              onClick={() => void save(labels.filter((x) => x !== l))}
              className="text-muted hover:text-foreground"
            >
              <X size={12} />
            </button>
          )}
        </span>
      ))}
      {page.can_edit &&
        (adding ? (
          <input
            ref={(el) => el?.focus()}
            value={draft}
            maxLength={50}
            aria-label={t('addLabel')}
            placeholder={t('addLabel')}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={() => {
              setAdding(false);
              setDraft('');
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && draft.trim()) {
                e.preventDefault();
                void save([...labels, draft]);
                setDraft('');
              } else if (e.key === 'Escape') setAdding(false);
            }}
            className="h-6 w-32 rounded-sm border border-field-border bg-surface px-1.5 text-xs outline-none focus:border-accent"
            data-testid="wiki-label-input"
          />
        ) : (
          <button
            type="button"
            onClick={() => setAdding(true)}
            className="rounded-sm px-1.5 py-0.5 text-xs text-muted hover:bg-default hover:text-foreground"
            data-testid="wiki-add-label"
          >
            + {t('addLabel')}
          </button>
        ))}
      {error && <span className="text-xs text-danger">{error}</span>}
    </div>
  );
}

// ---- attachments ---------------------------------------------------------------------------

export function PageAttachments({ page }: { page: PageOut }) {
  const t = useTranslations('wiki');
  const locale = useLocale();
  const qc = useQueryClient();
  const upload = useAttachUpload(page);
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const files = body(useListWikiPageAttachments(page.id).data) ?? [];
  if (!files.length && !page.can_edit) return null;
  return (
    <section
      aria-label={t('attachments')}
      className="flex flex-col gap-2"
      data-testid="wiki-attachments"
    >
      <div className="flex items-center gap-2">
        <h2 className="flex items-center gap-1.5 text-sm font-semibold">
          <Paperclip size={14} />
          {t('attachments')}
          <span className="font-normal text-muted">{files.length}</span>
        </h2>
        {page.can_edit && (
          <>
            <Button
              size="sm"
              variant="ghost"
              isPending={busy}
              onPress={() => input.current?.click()}
              data-testid="wiki-attach"
            >
              {t('attach')}
            </Button>
            <input
              ref={input}
              type="file"
              hidden
              data-testid="wiki-attach-input"
              onChange={async (e) => {
                const file = e.target.files?.[0];
                if (!file) return;
                setBusy(true);
                setError(null);
                try {
                  await upload(file);
                } catch (err) {
                  setError(serverMessage(err) ?? t('failed'));
                } finally {
                  setBusy(false);
                  e.target.value = '';
                }
              }}
            />
          </>
        )}
      </div>
      {error && <p className="text-sm text-danger">{error}</p>}
      {files.length > 0 && (
        <ul className="flex flex-col">
          {files.map((f) => (
            <li
              key={f.id}
              className="flex items-center gap-3 border-b border-separator py-1.5 text-sm"
            >
              <span className="min-w-0 flex-1 truncate">{f.name}</span>
              <span className="text-xs text-muted">
                {Math.max(1, Math.round(f.size / 1024))} KB ·{' '}
                {formatDate(f.added_at, locale)}
              </span>
              <button
                type="button"
                aria-label={t('download', { name: f.name })}
                onClick={() => void downloadFile(f.id, f.name)}
                className="text-muted hover:text-foreground"
              >
                <Download size={14} />
              </button>
              {page.can_edit && (
                <button
                  type="button"
                  aria-label={t('removeAttachment', { name: f.name })}
                  onClick={async () => {
                    await removeWikiPageAttachment(page.id, f.id);
                    await qc.invalidateQueries({
                      queryKey: getListWikiPageAttachmentsQueryKey(page.id),
                    });
                  }}
                  className="text-muted hover:text-danger"
                >
                  <Trash2 size={14} />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

// ---- comments ------------------------------------------------------------------------------

/** Comments below a page, with replies, kept up to date live. */
export function PageComments({ page }: { page: PageOut }) {
  const t = useTranslations('wiki');
  const qc = useQueryClient();
  const queryKey = getListWikiPageCommentsQueryKey(page.id);
  const q = useListWikiPageComments(page.id);
  const comments = body(q.data);
  const reload = () => void qc.invalidateQueries({ queryKey });
  useLiveStream(`/api/v1/pages/${page.id}/comments/events`, reload, reload);
  const top = comments?.filter((c) => !c.parent_id) ?? [];
  return (
    <section
      aria-label={t('comments')}
      className="flex flex-col gap-4"
      data-testid="wiki-comments"
    >
      <h2 className="flex items-center gap-1.5 text-sm font-semibold">
        <MessageSquare size={14} />
        {t('comments')}
        <span className="font-normal text-muted">
          {comments?.filter((c) => !c.deleted).length ?? ''}
        </span>
      </h2>
      {!comments ? (
        <Spinner size="sm" aria-label={t('loading')} />
      ) : (
        top.map((c) => (
          <Comment
            key={c.id}
            comment={c}
            page={page}
            replies={comments.filter((r) => r.parent_id === c.id)}
            onChange={reload}
          />
        ))
      )}
      {page.can_edit && <Composer page={page} onPosted={reload} />}
    </section>
  );
}

function Comment({
  comment,
  page,
  replies,
  onChange,
}: {
  comment: PageCommentOut;
  page: PageOut;
  replies?: PageCommentOut[];
  onChange: () => void;
}) {
  const t = useTranslations('wiki');
  const locale = useLocale();
  const ctx = useWorkspaceCtx();
  const people = usePeople();
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState<JSONContent | null>(null);
  const [replying, setReplying] = useState(false);
  const mine = comment.author_id === ctx.me?.id;
  return (
    <div className="flex flex-col gap-2" data-testid="wiki-comment">
      <div className="rounded-md border border-separator px-3 py-2">
        <p className="mb-1 flex items-center gap-2 text-xs text-muted">
          <span className="font-medium text-foreground">
            {comment.author_name ?? '—'}
          </span>
          <span title={formatDate(comment.created_at, locale, true)}>
            {relativeTime(comment.created_at, locale)}
          </span>
          {comment.updated_at !== comment.created_at && !comment.deleted && (
            <span>· {t('edited')}</span>
          )}
        </p>
        {comment.deleted ? (
          <p className="text-sm italic text-muted">{t('commentDeleted')}</p>
        ) : editing ? (
          <div className="flex flex-col gap-2">
            <RichEditor
              label={t('comment')}
              value={comment.body}
              onChange={setDraft}
              people={people}
            />
            <div className="flex gap-2">
              <Button
                size="sm"
                onPress={async () => {
                  if (draft && !isEmptyDoc(draft))
                    await updateWikiPageComment(comment.id, { body: draft });
                  setEditing(false);
                  onChange();
                }}
              >
                {t('save')}
              </Button>
              <Button
                size="sm"
                variant="tertiary"
                onPress={() => setEditing(false)}
              >
                {t('cancel')}
              </Button>
            </div>
          </div>
        ) : (
          <RichView value={comment.body} />
        )}
        {!comment.deleted && !editing && (
          <div className="mt-1 flex gap-3 text-xs text-muted">
            {page.can_edit && !comment.parent_id && (
              <button
                type="button"
                onClick={() => setReplying((r) => !r)}
                className="flex items-center gap-1 hover:text-foreground"
                data-testid="wiki-reply"
              >
                <Reply size={12} />
                {t('reply')}
              </button>
            )}
            {mine && (
              <button
                type="button"
                onClick={() => setEditing(true)}
                className="flex items-center gap-1 hover:text-foreground"
              >
                <Pencil size={12} />
                {t('edit')}
              </button>
            )}
            {(mine || page.can_admin) && (
              <button
                type="button"
                onClick={async () => {
                  await deleteWikiPageComment(comment.id);
                  onChange();
                }}
                className="flex items-center gap-1 hover:text-danger"
                data-testid="wiki-delete-comment"
              >
                <Trash2 size={12} />
                {t('deleteComment')}
              </button>
            )}
          </div>
        )}
      </div>
      {((replies?.length ?? 0) > 0 || replying) && (
        <div className="ml-6 flex flex-col gap-2 border-l-2 border-separator pl-3">
          {replies?.map((r) => (
            <Comment key={r.id} comment={r} page={page} onChange={onChange} />
          ))}
          {replying && (
            <Composer
              page={page}
              parentId={comment.id}
              onPosted={() => {
                setReplying(false);
                onChange();
              }}
            />
          )}
        </div>
      )}
    </div>
  );
}

function Composer({
  page,
  parentId,
  onPosted,
}: {
  page: PageOut;
  parentId?: string;
  onPosted: () => void;
}) {
  const t = useTranslations('wiki');
  const te = useTranslations('errors');
  const people = usePeople();
  const [doc, setDoc] = useState<JSONContent | null>(null);
  // A new editor after each post, so it starts empty.
  const [round, setRound] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <div className="flex flex-col gap-2" data-testid="wiki-composer">
      <RichEditor
        key={round}
        label={parentId ? t('reply') : t('addComment')}
        value={null}
        onChange={setDoc}
        people={people}
        testId="wiki-comment-editor"
      />
      {error && <p className="text-sm text-danger">{error}</p>}
      <div>
        <Button
          size="sm"
          isPending={busy}
          isDisabled={!doc || isEmptyDoc(doc)}
          data-testid="wiki-post-comment"
          onPress={async () => {
            if (!doc) return;
            setBusy(true);
            setError(null);
            try {
              await createWikiPageComment(page.id, {
                id: crypto.randomUUID(),
                parent_id: parentId ?? null,
                body: doc,
                mentions: mentionedIds(doc),
              });
              setDoc(null);
              setRound((r) => r + 1);
              onPosted();
            } catch (e) {
              setError(serverMessage(e) ?? te(errorKind(e)));
            } finally {
              setBusy(false);
            }
          }}
        >
          {parentId ? t('reply') : t('postComment')}
        </Button>
      </div>
    </div>
  );
}
