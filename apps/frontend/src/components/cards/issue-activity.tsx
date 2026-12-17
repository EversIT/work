'use client';

import { Button, Chip, toast, Tabs } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { ArrowDownUp, Paperclip } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useEffect, useRef, useState } from 'react';
import {
  getListCardActivitiesQueryKey,
  useCreateCardActivity,
  useDeleteActivity,
  useListCardActivities,
  useUpdateActivity,
} from '../../api/generated/activities/activities';
import { uploadFile } from '../../api/generated/files/files';
import type { ActivityOut } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { fullName, relativeTime } from '../../lib/format';
import { UserAvatar } from '../shell/user-avatar';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { asStrings } from '../../lib/cards';
import { AssetValue } from './field-value';
import {
  isElement,
  isEmptyDoc,
  mentionedIds,
  plainText,
  toDoc,
} from '../../lib/rich';
import { RichEditor } from '../rich/lazy';
import { RichView } from '../rich/rich-view';
import { usePeople } from '../rich/use-people';
import {
  ReplyChips,
  SUMMARY_FROM,
  ThreadSummary,
  ToneCheck,
} from './ai-comments';
import { downloadFile } from './files';
import { hasFiles } from './issue-files';
import {
  patchActivities,
  upsertActivity,
  useActivityStream,
} from '../../lib/activity-live';
import { newId } from '../../lib/ids';
import { readDraft, writeDraft } from '../../lib/drafts';

type Member = { user_id: string; first_name: string; last_name: string };
type Tab = 'all' | 'comments' | 'history';
type Attached = { id: string; name: string; content_type: string };
type Draft = { doc: unknown; files: Attached[] };

/** The activity section: tabs (All / Comments / History) and a comment composer. */
export function IssueActivity({
  cardId,
  projectId,
  serviceRequest = false,
}: {
  cardId: string;
  projectId?: string;
  /** A service desk request: comments are either a reply the customer sees or an internal note. */
  serviceRequest?: boolean;
}) {
  const t = useTranslations('issue');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const members = ctx.members;
  const people = usePeople();
  const acts = body(useListCardActivities(cardId).data) ?? [];
  const create = useCreateCardActivity();
  const del = useDeleteActivity();
  const update = useUpdateActivity();
  const me = ctx.members.find((m) => m.user_id === ctx.me?.id);
  const moderator = me?.role === 'admin' || me?.role === 'owner';
  const [tab, setTab] = useState<Tab>('all');
  const [composing, setComposing] = useState(false);
  const [newestFirst, setNewestFirst] = useState(true);
  const draftKey = `comment.${ctx.me?.id}.${cardId}`;
  const [kept] = useState(() => readDraft<Draft>(draftKey));
  const [doc, setDoc] = useState<unknown>(kept?.doc ?? null);
  // Internal by default, so nothing reaches a customer by mistake.
  const [reply, setReply] = useState(false);
  const tr = useTranslations('serviceRequest');
  const [editorKey, setEditorKey] = useState(0);
  const [files, setFiles] = useState<Attached[]>(kept?.files ?? []);
  // Cancelling and sending empty the field, which forgets the draft too.
  useEffect(() => {
    const empty = isEmptyDoc(doc) && files.length === 0;
    writeDraft(draftKey, empty ? null : { doc, files });
  }, [draftKey, doc, files]);
  // A second Ctrl+Enter must not send the same comment again.
  const sending = useRef(false);
  const fileRef = useRef<HTMLInputElement>(null);
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  /** A file for the comment being written: pictures go into the text, other files under it. */
  const attach = async (file: File, inline: boolean) => {
    if (!projectId) return null;
    const res = await uploadFile(projectId, { file });
    if (res.status !== 200) return null;
    const stored = res.data;
    if (!inline || !stored.content_type.startsWith('image/'))
      setFiles((fs) => [
        ...fs,
        {
          id: stored.id,
          name: stored.name,
          content_type: stored.content_type,
        },
      ]);
    setComposing(true);
    return { id: stored.id, name: stored.name };
  };
  const uploadToComment = (file: File) => attach(file, true);
  const [dropping, setDropping] = useState(false);
  const who = (id?: string | null) => members.find((m) => m.user_id === id);

  // The server lists them oldest first.
  const filtered = acts.filter((a) =>
    tab === 'all'
      ? true
      : tab === 'comments'
        ? a.type === 'comment'
        : a.type === 'update',
  );
  const shown = newestFirst ? [...filtered].reverse() : filtered;
  const writing = composing || files.length > 0 || !isEmptyDoc(doc);

  // Live: other people's comments appear while the issue is open.
  useActivityStream(cardId);

  /**
   * Shows the comment at once and sends it in the background. The id is chosen here, so the
   * server's copy (from the answer or the live stream) replaces it instead of appearing twice.
   * If sending fails, the comment disappears again and the draft comes back.
   */
  const post = async () => {
    if (sending.current || (isEmptyDoc(doc) && files.length === 0)) return;
    sending.current = true;
    const id = newId();
    const content = {
      content: isEmptyDoc(doc) ? '' : doc,
      files,
      ...(serviceRequest && reply ? { public: true } : {}),
    };
    const draft = { doc, files };
    await qc.cancelQueries({ queryKey: getListCardActivitiesQueryKey(cardId) });
    patchActivities(qc, cardId, (l) =>
      upsertActivity(l, {
        id,
        card_id: cardId,
        type: 'comment',
        content,
        created_by: ctx.me?.id ?? null,
        created_by_type: 'user',
        created_at: new Date().toISOString(),
      }),
    );
    setDoc(null);
    setEditorKey((k) => k + 1);
    setFiles([]);
    setComposing(false);
    try {
      const saved = body(
        await create.mutateAsync({
          id: cardId,
          data: {
            id,
            type: 'comment',
            content,
            // Everybody tagged with `@` in the text is told.
            mentions: mentionedIds(draft.doc),
          },
        }),
      );
      if (saved) patchActivities(qc, cardId, (l) => upsertActivity(l, saved));
    } catch (e) {
      patchActivities(qc, cardId, (l) => l.filter((a) => a.id !== id));
      setDoc(draft.doc);
      setFiles(draft.files);
      setComposing(true);
      setEditorKey((k) => k + 1);
      fail(e);
    }
  };
  const send = async () => {
    try {
      await post();
    } finally {
      sending.current = false;
    }
  };

  return (
    <section aria-label={t('activity')} className="flex flex-col gap-3">
      <h3 className="text-base font-semibold text-foreground">
        {t('activity')}
      </h3>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Tabs
          variant="secondary"
          selectedKey={tab}
          onSelectionChange={(k) => setTab(String(k) as Tab)}
        >
          <Tabs.ListContainer>
            <Tabs.List
              aria-label={t('activity')}
              className="w-fit min-w-0 *:w-auto"
            >
              {(['all', 'comments', 'history'] as Tab[]).map((k) => (
                <Tabs.Tab key={k} id={k}>
                  {t(`tab.${k}`)}
                  <Tabs.Indicator />
                </Tabs.Tab>
              ))}
            </Tabs.List>
          </Tabs.ListContainer>
        </Tabs>
        <Button
          size="sm"
          variant="ghost"
          className="text-muted"
          onPress={() => setNewestFirst((v) => !v)}
          data-testid="activity-order"
        >
          <ArrowDownUp size={14} />
          {newestFirst ? t('newestFirst') : t('oldestFirst')}
        </Button>
      </div>

      {tab !== 'history' && (
        <div className="flex gap-3">
          {ctx.me && <UserAvatar user={ctx.me} />}
          <div className="min-w-0 flex-1">
            {/* The field is there at once; its buttons come when you start writing in it. */}
            {/* Files dropped on the comment (outside its text) go under it. */}
            <div
              className={`flex flex-col gap-2 rounded-xl transition-colors ${dropping ? 'bg-accent/5 ring-2 ring-accent' : ''}`}
              data-testid="add-comment"
              onFocusCapture={() => setComposing(true)}
              onDragOver={(e) => {
                if (!hasFiles(e)) return;
                e.preventDefault();
                setDropping(true);
              }}
              onDragLeave={(e) => {
                if (!e.currentTarget.contains(e.relatedTarget as Node))
                  setDropping(false);
              }}
              onDrop={(e) => {
                setDropping(false);
                if (!hasFiles(e)) return;
                e.stopPropagation();
                if (e.defaultPrevented) return;
                e.preventDefault();
                for (const file of Array.from(e.dataTransfer.files))
                  void attach(file, false).catch(fail);
              }}
            >
              {!writing && (
                <button
                  type="button"
                  onClick={() => setComposing(true)}
                  className="w-full cursor-text rounded-xl border border-border bg-surface px-4 py-2.5 text-left text-sm text-muted transition-colors hover:border-field-border-hover"
                >
                  {t('commentPlaceholder')}
                </button>
              )}
              {writing && serviceRequest && (
                <fieldset
                  aria-label={tr('commentKind')}
                  className="flex gap-1 self-start rounded-lg bg-default p-0.5 text-xs"
                  data-testid="comment-kind"
                >
                  {([false, true] as const).map((v) => (
                    <button
                      key={String(v)}
                      type="button"
                      aria-pressed={reply === v}
                      data-testid={
                        v ? 'comment-kind-reply' : 'comment-kind-internal'
                      }
                      onClick={() => {
                        setReply(v);
                        setComposing(true);
                      }}
                      className={`rounded-md px-2.5 py-1 font-medium transition-colors ${
                        reply === v
                          ? v
                            ? 'bg-accent text-accent-foreground'
                            : 'bg-warning/20 text-foreground'
                          : 'text-muted hover:text-foreground'
                      }`}
                    >
                      {v ? tr('replyToCustomer') : tr('internalNote')}
                    </button>
                  ))}
                </fieldset>
              )}
              {writing && (
                <RichEditor
                  key={editorKey}
                  label={t('comment')}
                  value={doc}
                  onChange={setDoc}
                  testId="comment-editor"
                  people={people}
                  uploadImage={uploadToComment}
                  compact
                  onSubmit={send}
                  // oxlint-disable-next-line jsx-a11y/no-autofocus -- only after the reader asked to write
                  autoFocus={composing}
                />
              )}
              {composing && isEmptyDoc(doc) && (
                <ReplyChips
                  cardId={cardId}
                  onPick={(text) => {
                    setDoc(toDoc(text));
                    setEditorKey((k) => k + 1);
                  }}
                />
              )}
              {files.length > 0 && (
                <ul className="flex flex-wrap gap-1">
                  {files.map((f) => (
                    <Chip key={f.id} size="sm">
                      <Chip.Label>{f.name}</Chip.Label>
                    </Chip>
                  ))}
                </ul>
              )}
              {writing && (
                <div className="flex items-center gap-2">
                  <Button
                    size="sm"
                    onPress={send}
                    isPending={create.isPending}
                    data-testid="post-comment"
                  >
                    {serviceRequest && reply ? tr('send') : t('save')}
                  </Button>
                  <Button
                    size="sm"
                    variant="tertiary"
                    onPress={() => {
                      setComposing(false);
                      setDoc(null);
                      setEditorKey((k) => k + 1);
                    }}
                  >
                    {t('cancel')}
                  </Button>
                  <span className="text-xs text-muted max-sm:hidden">
                    {t('sendShortcut')}
                  </span>
                  <ToneCheck
                    doc={doc}
                    onUse={(d) => {
                      setDoc(d);
                      setEditorKey((k) => k + 1);
                    }}
                  />
                  <input
                    ref={fileRef}
                    type="file"
                    className="hidden"
                    data-testid="file-input"
                    multiple
                    onChange={(e) => {
                      const list = Array.from(e.target.files ?? []);
                      e.target.value = '';
                      for (const file of list)
                        void attach(file, false).catch(fail);
                    }}
                  />
                  <Button
                    size="sm"
                    variant="ghost"
                    className="ml-auto"
                    onPress={() => fileRef.current?.click()}
                  >
                    <Paperclip size={14} />
                    {t('attach')}
                  </Button>
                </div>
              )}
            </div>
          </div>
        </div>
      )}

      {tab !== 'history' &&
        acts.filter((a) => a.type === 'comment').length > SUMMARY_FROM && (
          <ThreadSummary cardId={cardId} />
        )}

      <ol className="flex flex-col gap-5" data-testid="activities">
        {shown.map((a) => (
          <ActivityItem
            key={a.id}
            a={a}
            author={who(a.created_by)}
            serviceRequest={serviceRequest}
            locale={locale}
            members={members}
            // Only authors reword their comments; project admins may delete (the server checks too).
            canEdit={a.type === 'comment' && a.created_by === ctx.me?.id}
            canDelete={a.created_by === ctx.me?.id || moderator}
            onSave={async (content) => {
              // Shown at once; put back if the server refuses.
              const edited = {
                ...a,
                content: { ...(a.content as object), content },
              };
              patchActivities(qc, cardId, (l) => upsertActivity(l, edited));
              try {
                const saved = body(
                  await update.mutateAsync({
                    id: a.id,
                    data: { content: edited.content },
                  }),
                );
                if (saved)
                  patchActivities(qc, cardId, (l) => upsertActivity(l, saved));
                return true;
              } catch (e) {
                patchActivities(qc, cardId, (l) => upsertActivity(l, a));
                fail(e);
                return false;
              }
            }}
            onDelete={async () => {
              patchActivities(qc, cardId, (l) =>
                l.filter((x) => x.id !== a.id),
              );
              try {
                await del.mutateAsync({ id: a.id });
              } catch (e) {
                patchActivities(qc, cardId, (l) => upsertActivity(l, a));
                fail(e);
              }
            }}
          />
        ))}
      </ol>
    </section>
  );
}

function ActivityItem({
  a,
  author,
  serviceRequest,
  locale,
  members,
  canEdit,
  canDelete,
  onSave,
  onDelete,
}: {
  a: ActivityOut;
  author?: Member;
  serviceRequest: boolean;
  locale: string;
  members: Member[];
  canEdit: boolean;
  canDelete: boolean;
  /** Saves the edited comment text; resolves to whether it worked. */
  onSave: (content: unknown) => Promise<boolean>;
  onDelete: () => void;
}) {
  const people = usePeople();
  const t = useTranslations('issue');
  // Slugs of asset fields: their values are objects, shown as links rather than ids.
  const assetSlugs = new Set(
    useWorkspaceCtx()
      .cardTypes.flatMap((ct) => ct.fields)
      .filter((f) => f.type === 'asset')
      .map((f) => f.slug),
  );
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState<unknown>(null);
  const [saving, setSaving] = useState(false);
  const saveEdit = async () => {
    if (saving || isEmptyDoc(draft)) return;
    setSaving(true);
    const done = await onSave(draft);
    setSaving(false);
    if (done) setEditing(false);
  };
  const tr = useTranslations('serviceRequest');
  const c = a.content as Record<string, unknown>;
  // A customer's comment (portal or mail) names its author itself: they are no project member.
  const customer =
    typeof c.via === 'string' && c.author && typeof c.author === 'object'
      ? (c.author as { name?: string; email?: string })
      : null;
  const name = customer
    ? customer.name || customer.email || t('someone')
    : author
      ? fullName(author)
      : a.created_by_type === 'system'
        ? t('system')
        : t('someone');
  const kind =
    a.type !== 'comment' || !serviceRequest
      ? null
      : customer
        ? 'customer'
        : c.public === true
          ? 'reply'
          : 'internal';
  return (
    <li className="flex gap-3" data-type={a.type}>
      {author ? (
        <UserAvatar user={author} />
      ) : (
        <div className="size-8 shrink-0 rounded-full bg-default-hover" />
      )}
      <div className="min-w-0 flex-1">
        <p className="mb-1 text-xs text-muted">
          <span className="text-sm font-semibold text-foreground">{name}</span>{' '}
          · {relativeTime(a.created_at, locale)}
          {a.type === 'update' && <span> · {t('changedFields')}</span>}
          {kind && (
            <Chip
              size="sm"
              variant="soft"
              color={
                kind === 'internal'
                  ? 'warning'
                  : kind === 'reply'
                    ? 'accent'
                    : 'success'
              }
              className="ml-2 align-middle"
              data-testid={`comment-${kind}`}
            >
              <Chip.Label>{tr(`kind.${kind}`)}</Chip.Label>
            </Chip>
          )}
        </p>
        {a.type === 'comment' && editing && (
          <div className="flex flex-col gap-2" data-testid="comment-edit">
            <RichEditor
              label={t('comment')}
              value={draft}
              onChange={setDraft}
              testId="comment-edit-editor"
              compact
              onSubmit={saveEdit}
              people={people}
            />
            <div className="flex gap-2">
              <Button
                size="sm"
                isPending={saving}
                isDisabled={isEmptyDoc(draft)}
                data-testid="comment-edit-save"
                onPress={saveEdit}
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
        )}
        {a.type === 'comment' && !editing && (
          <div>
            {typeof c.content === 'string' ? (
              <p className="whitespace-pre-wrap break-words text-sm">
                {c.content}
              </p>
            ) : c.content && typeof c.content === 'object' ? (
              <RichView value={c.content} />
            ) : null}
            <Attachments files={c.files} />
          </div>
        )}
        {a.type === 'task' && (
          <p className="text-sm">☐ {String(c.title ?? '')}</p>
        )}
        {a.type === 'update' && isLinkChange(c.link) && (
          <p className="text-sm text-muted">
            {t(c.link.action === 'added' ? 'linkAdded' : 'linkRemoved', {
              relation: t(`relation.${linkRelation(c.link)}`),
              key: c.link.key,
            })}
          </p>
        )}
        {a.type === 'update' && (
          <ul className="text-sm text-muted">
            {(Array.isArray(c.changes) ? (c.changes as Change[]) : []).map(
              (x) => (
                <li key={x.field}>
                  <span className="font-medium">
                    {x.system ? t(`historyField.${x.field}`) : x.field}
                  </span>
                  :{' '}
                  {assetSlugs.has(x.field) ? (
                    <span className="inline-flex flex-wrap items-center gap-1">
                      <span className="line-through">
                        <AssetValue ids={asStrings(x.from)} />
                      </span>
                      →
                      <AssetValue ids={asStrings(x.to)} />
                    </span>
                  ) : (
                    <>
                      <span className="line-through">
                        {show(x.from, members)}
                      </span>{' '}
                      → {show(x.to, members)}
                    </>
                  )}
                </li>
              ),
            )}
          </ul>
        )}
        {a.type !== 'update' && !editing && (
          <div className="mt-1 flex gap-3 text-xs font-medium text-muted">
            {canEdit && (
              <button
                type="button"
                className="rounded hover:text-foreground hover:underline"
                data-testid="edit-comment"
                onClick={() => {
                  // Plain text from before the editor existed becomes a document in the editor.
                  setDraft(c.content);
                  setEditing(true);
                }}
              >
                {t('commentEdit')}
              </button>
            )}
            {canDelete && (
              <button
                type="button"
                className="rounded hover:text-danger hover:underline"
                data-testid="delete-comment"
                onClick={onDelete}
              >
                {t('commentDelete')}
              </button>
            )}
          </div>
        )}
      </div>
    </li>
  );
}

type Change = {
  field: string;
  from: unknown;
  to: unknown;
  /** Not a field of the issue (its status, sprint …): the name is translated. */
  system?: boolean;
};

type LinkChange = {
  action: string;
  type: string;
  direction: string;
  key: string;
};
const isLinkChange = (v: unknown): v is LinkChange =>
  !!v &&
  typeof v === 'object' &&
  typeof (v as LinkChange).key === 'string' &&
  typeof (v as LinkChange).type === 'string';
const INWARD: Record<string, string> = {
  blocks: 'is_blocked_by',
  duplicates: 'is_duplicated_by',
  clones: 'is_cloned_by',
};
/** History entry -> the relationship key used in the `issue.relation` messages. */
const linkRelation = (l: LinkChange) =>
  l.type !== 'relates' && l.direction === 'inward' ? INWARD[l.type] : l.type;

function show(v: unknown, members: Member[]): string {
  if (v === null || v === undefined || v === '') return '—';
  // A rich text (a list of blocks): its words, shortened.
  if (Array.isArray(v) && v.length > 0 && v.every(isElement)) {
    const words = plainText(v).replace(/\s+/g, ' ').trim();
    if (!words) return '—';
    return words.length > 80 ? `${words.slice(0, 79)}…` : words;
  }
  const one = (x: unknown) => {
    const m =
      typeof x === 'string'
        ? members.find((mm) => mm.user_id === x)
        : undefined;
    return m ? fullName(m) : typeof x === 'object' ? '…' : String(x);
  };
  return Array.isArray(v) ? v.map(one).join(', ') : one(v);
}

function Attachments({ files }: { files: unknown }) {
  if (!Array.isArray(files) || files.length === 0) return null;
  return (
    <ul className="mt-1 flex flex-wrap gap-2">
      {(files as { id: string; name: string }[]).map((f) => (
        <li key={f.id}>
          <Button
            onPress={() => downloadFile(f.id, f.name)}
            variant="tertiary"
            size="sm"
          >
            <Paperclip size={12} />
            {f.name}
          </Button>
        </li>
      ))}
    </ul>
  );
}
