'use client';

import { FileCard } from '../rich/file-card';
import { Avatar, Button, Chip, Input, Popover } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Download, Pencil, Plus, Tag, Trash2, X } from 'lucide-react';
import Link from 'next/link';
import { useLocale, useTranslations } from 'next-intl';
import { useRef, useState } from 'react';
import { uploadFile } from '../../api/generated/files/files';
import type { PageCommentOut, PageOut } from '../../api/generated/model';
import {
  addWikiPageAttachment,
  createWikiPageComment,
  deleteWikiPageComment,
  getGetWikiPageLabelsQueryKey,
  getListWikiPageAttachmentsQueryKey,
  putWikiPageLabels,
  removeWikiPageAttachment,
  updateWikiPageComment,
  useGetWikiPageLabels,
  useListWikiPageAttachments,
} from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate, relativeTime } from '../../lib/format';
import { imagesIn, filesIn } from '../../lib/issue-files';
import {
  isEmptyDoc,
  mentionedIds,
  stampedName,
  type Doc,
} from '../../lib/rich';
import { routes } from '../../lib/routes';
import { downloadFile } from '../cards/files';
import { RichEditor } from '../rich/lazy';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { usePeople } from '../rich/use-people';
import type { UploadImage } from '../rich/rich-editor';
import { RichView } from '../rich/rich-view';

/** Uploads a file into the project and attaches it to the page. */
export function useAttachUpload(page: PageOut): UploadImage {
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  return async (picked) => {
    // Every pasted screenshot is called `image.png`: one name each, or they would pass for
    // versions of one file.
    const file =
      picked.name === 'image.png'
        ? new File([picked], stampedName('image'), { type: picked.type })
        : picked;
    const projectId = ctx.workspace?.project_id;
    if (!projectId) return null;
    const stored = body(await uploadFile(projectId, { file }));
    if (!stored?.id) return null;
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
  const qc = useQueryClient();
  const labels = body(useGetWikiPageLabels(page.id).data)?.labels ?? [];
  const [draft, setDraft] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [adding, setAdding] = useState(false);
  const save = async (next: string[]) => {
    setError(null);
    setBusy(true);
    try {
      const saved = body(await putWikiPageLabels(page.id, { labels: next }));
      if (saved)
        qc.setQueryData(getGetWikiPageLabelsQueryKey(page.id), {
          status: 200,
          data: saved,
          headers: new Headers(),
        });
      return true;
    } catch (e) {
      setError(serverMessage(e) ?? t('failed'));
      return false;
    } finally {
      setBusy(false);
    }
  };
  const add = async () => {
    if (!draft.trim() || busy) return;
    // The text stays when the server refuses it, to be corrected.
    if (!(await save([...labels, draft.trim()]))) return;
    setDraft('');
    setAdding(false);
  };
  if (!labels.length && !page.can_edit) return null;
  return (
    <div
      className="flex flex-wrap items-center gap-1.5 sm:border-l sm:border-separator sm:pl-4"
      data-testid="wiki-labels"
    >
      <Tag size={14} className="text-muted" aria-label={t('labels')} />
      {labels.map((l) => (
        <Chip key={l} size="md" variant="soft" color="accent">
          <Chip.Label>
            <Link
              href={`${routes.wiki()}?label=${encodeURIComponent(l)}`}
              className="hover:underline"
              data-testid={`wiki-label-${l}`}
            >
              {l}
            </Link>
          </Chip.Label>
          {page.can_edit && (
            <button
              type="button"
              aria-label={t('removeLabel', { label: l })}
              onClick={() => void save(labels.filter((x) => x !== l))}
              className="rounded-full p-0.5 opacity-60 transition hover:bg-accent/15 hover:opacity-100"
            >
              <X size={12} />
            </button>
          )}
        </Chip>
      ))}
      {page.can_edit && (
        <Popover
          isOpen={adding}
          onOpenChange={(open) => {
            setAdding(open);
            setError(null);
          }}
        >
          <Button
            size="sm"
            variant="ghost"
            className="h-7 rounded-full border border-dashed border-separator px-2 text-xs text-muted hover:border-accent/50 hover:text-accent"
            data-testid="wiki-add-label"
          >
            <Plus size={14} />
            {t('addLabel')}
          </Button>
          <Popover.Content placement="top start" className="w-72">
            <Popover.Dialog>
              <Popover.Heading className="text-sm font-semibold">
                {t('addLabel')}
              </Popover.Heading>
              <form
                className="mt-2 flex items-center gap-2"
                onSubmit={(e) => {
                  e.preventDefault();
                  void add();
                }}
              >
                <Input
                  ref={(el: HTMLInputElement | null) => el?.focus()}
                  fullWidth
                  value={draft}
                  maxLength={50}
                  aria-label={t('addLabel')}
                  placeholder={t('labelPlaceholder')}
                  onChange={(e) => setDraft(e.target.value)}
                  data-testid="wiki-label-input"
                />
                <Button
                  type="submit"
                  size="sm"
                  isPending={busy}
                  isDisabled={!draft.trim()}
                >
                  {t('add')}
                </Button>
              </form>
              <p
                className={`mt-2 text-xs ${error ? 'text-danger' : 'text-muted'}`}
                role={error ? 'alert' : undefined}
              >
                {error ?? t('labelHint')}
              </p>
            </Popover.Dialog>
          </Popover.Content>
        </Popover>
      )}
    </div>
  );
}

// ---- attachments ---------------------------------------------------------------------------

/**
 * Files of the page that its text does not show, as cards below it, so a reader sees there is
 * more. Files of the same name are versions: the newest one.
 */
export function PageFileCards({ page }: { page: PageOut }) {
  const t = useTranslations('wiki');
  const files = body(useListWikiPageAttachments(page.id).data) ?? [];
  const shown = new Set(
    [...imagesIn(page.body), ...filesIn(page.body)].map((f) => f.id),
  );
  const newest = new Map<string, (typeof files)[number]>();
  for (const f of [...files].sort((a, b) =>
    a.added_at.localeCompare(b.added_at),
  ))
    newest.set(f.name, f);
  const rest = [...newest.values()].filter((f) => !shown.has(f.id));
  if (rest.length === 0) return null;
  return (
    <section
      aria-label={t('attachments')}
      className="mt-6 flex flex-col gap-1 border-t border-separator pt-4"
      data-testid="wiki-page-files"
    >
      <h2 className="text-sm font-semibold text-muted">
        {t('attachments')} ({rest.length})
      </h2>
      <div className="grid gap-x-3 sm:grid-cols-2">
        {rest.map((f) => (
          <FileCard
            key={f.id}
            fileId={f.id}
            name={f.name}
            contentType={f.content_type}
            bytes={f.size}
          />
        ))}
      </div>
    </section>
  );
}

/**
 * The page's files.
 * Files of the same name are versions of one attachment, the newest shown.
 */
export function PageAttachments({ page }: { page: PageOut }) {
  const t = useTranslations('wiki');
  const locale = useLocale();
  const qc = useQueryClient();
  const upload = useAttachUpload(page);
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const files = body(useListWikiPageAttachments(page.id).data) ?? [];
  const byName = new Map<string, typeof files>();
  for (const f of [...files].sort((a, b) =>
    b.added_at.localeCompare(a.added_at),
  )) {
    const versions = byName.get(f.name);
    if (versions) versions.push(f);
    else byName.set(f.name, [f]);
  }
  // A file the page shows stays: without its link the page's restrictions would not cover it.
  const shown = new Set(
    [...imagesIn(page.body), ...filesIn(page.body)].map((i) => i.id),
  );
  const row = (f: (typeof files)[number], label: string) => (
    <div className="flex items-center gap-3">
      <span className="min-w-0 flex-1 truncate">{label}</span>
      <span className="text-xs text-muted">
        {Math.max(1, Math.round(f.size / 1024))} KB ·{' '}
        {formatDate(f.added_at, locale, true)}
      </span>
      <button
        type="button"
        aria-label={t('download', { name: f.name })}
        onClick={() => void downloadFile(f.id, f.name)}
        className="text-muted hover:text-foreground"
      >
        <Download size={14} />
      </button>
    </div>
  );
  return (
    <section
      aria-label={t('attachments')}
      className="flex flex-col gap-2"
      data-testid="wiki-attachments"
    >
      <div>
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
      {files.length === 0 && (
        <p className="text-sm text-muted">{t('noAttachments')}</p>
      )}
      <ul className="flex flex-col">
        {[...byName].map(([name, [latest, ...older]]) => (
          <li
            key={name}
            className="flex flex-col gap-1 border-b border-separator py-2 text-sm"
          >
            <div className="flex items-center gap-3">
              <div className="min-w-0 flex-1">{row(latest, name)}</div>
              {page.can_edit &&
                ![latest, ...older].some((f) => shown.has(f.id)) && (
                  <button
                    type="button"
                    aria-label={t('removeAttachment', { name })}
                    onClick={async () => {
                      for (const f of [latest, ...older])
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
            </div>
            {older.length > 0 && (
              <details data-testid="wiki-versions">
                <summary className="cursor-pointer text-xs text-muted">
                  {t('olderVersions', { count: older.length })}
                </summary>
                <div className="mt-1 flex flex-col gap-1 pl-3">
                  {older.map((f, i) => (
                    <div key={f.id}>
                      {row(f, t('version', { version: older.length - i }))}
                    </div>
                  ))}
                </div>
              </details>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}

// ---- comments ----

/** The round initials of someone, as next to a comment in Confluence. */
export function NameAvatar({
  name,
  size = 'sm',
}: {
  name: string | null | undefined;
  size?: 'sm' | 'md';
}) {
  const parts = (name ?? '').trim().split(/\s+/).filter(Boolean);
  const letters =
    parts.length > 1
      ? `${parts[0][0]}${parts[parts.length - 1][0]}`
      : (parts[0]?.slice(0, 2) ?? '?');
  return (
    <Avatar size={size} className="shrink-0">
      <Avatar.Fallback>{letters.toUpperCase()}</Avatar.Fallback>
    </Avatar>
  );
}

// ---- comments (cont.) ------------------------------------------------------------------------------

/** One comment of a thread, and below it its replies. */
export function Comment({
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
  const [draft, setDraft] = useState<Doc | null>(null);
  const [replying, setReplying] = useState(false);
  const mine = comment.author_id === ctx.me?.id;
  return (
    <div className="flex flex-col gap-2" data-testid="wiki-comment">
      <div className="flex gap-3 py-1">
        <NameAvatar name={comment.author_name} />
        <div className="min-w-0 flex-1">
          <p className="mb-1 flex items-center gap-2 text-xs text-muted">
            <span className="text-sm font-semibold text-foreground">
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
            <div className="mt-1 flex items-center gap-1 text-xs text-muted [&>button+button]:before:mr-2 [&>button+button]:before:content-['·']">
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
      </div>
      {((replies?.length ?? 0) > 0 ||
        replying ||
        (page.can_edit && !comment.parent_id && !comment.deleted)) && (
        <div className="ml-11 flex flex-col gap-2">
          {replies?.map((r) => (
            <Comment key={r.id} comment={r} page={page} onChange={onChange} />
          ))}
          {!replying &&
            page.can_edit &&
            !comment.parent_id &&
            !comment.deleted && (
              <button
                type="button"
                onClick={() => setReplying(true)}
                className="rounded-full border border-field-border px-3 py-1.5 text-left text-sm text-muted hover:border-accent"
                data-testid="wiki-reply"
              >
                {t('replyPlaceholder')}
              </button>
            )}
          {replying && (
            <Composer
              page={page}
              parentId={comment.id}
              onPosted={() => {
                setReplying(false);
                onChange();
              }}
              onCancel={() => setReplying(false)}
            />
          )}
        </div>
      )}
    </div>
  );
}

/** Writes a comment: a new thread on `quote` (its `occurrence`), or a reply to `parentId`. */
export function Composer({
  page,
  parentId,
  quote,
  occurrence,
  onPosted,
  onCancel,
}: {
  page: PageOut;
  parentId?: string;
  quote?: string;
  occurrence?: number;
  onPosted: (id: string) => void;
  onCancel?: () => void;
}) {
  const t = useTranslations('wiki');
  const te = useTranslations('errors');
  const people = usePeople();
  const [doc, setDoc] = useState<Doc | null>(null);
  // A new editor after each post, so it starts empty.
  const [round, setRound] = useState(0);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const me = useWorkspaceCtx().me;
  return (
    <div className="flex gap-3" data-testid="wiki-composer">
      <NameAvatar name={me ? `${me.first_name} ${me.last_name}` : null} />
      <div className="flex min-w-0 flex-1 flex-col gap-2">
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
                const id = crypto.randomUUID();
                await createWikiPageComment(page.id, {
                  id,
                  parent_id: parentId ?? null,
                  body: doc,
                  mentions: mentionedIds(doc),
                  ...(quote !== undefined && {
                    quote,
                    occurrence: occurrence ?? 0,
                  }),
                });
                setDoc(null);
                setRound((r) => r + 1);
                onPosted(id);
              } catch (e) {
                setError(serverMessage(e) ?? te(errorKind(e)));
              } finally {
                setBusy(false);
              }
            }}
          >
            {parentId ? t('reply') : t('postComment')}
          </Button>
          {onCancel && (
            <Button
              size="sm"
              variant="tertiary"
              className="ml-2"
              onPress={onCancel}
            >
              {t('cancel')}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}
