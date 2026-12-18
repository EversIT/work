'use client';

import { Button, Dropdown, Spinner, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Check,
  ChevronRight,
  Clock,
  History,
  LayoutTemplate,
  Lock,
  MessageSquare,
  MoreHorizontal,
  Paperclip,
  Pencil,
  Plus,
  Trash2,
  FolderPlus,
} from 'lucide-react';
import Link from 'next/link';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { useLocale, useTranslations } from 'next-intl';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { PageOut } from '../../api/generated/model';
import {
  createWikiPageTemplate,
  deleteWikiPage,
  deleteWikiPageTemplate,
  getGetWikiPageQueryKey,
  getListWikiPageTemplatesQueryKey,
  restoreWikiPage,
  updateWikiPage,
} from '../../api/generated/wiki/wiki';
import { body, errorKind } from '../../lib/api';
import { fullName, relativeTime } from '../../lib/format';
import { EMPTY_DOC, isEmptyDoc, plainText } from '../../lib/rich';
import { rememberVisit } from '../../lib/recent';
import { routes } from '../../lib/routes';
import { imagesIn } from '../../lib/issue-files';
import { headings } from '../../lib/wiki';
import { FileViewer } from '../cards/issue-files';
import { ImageOpenContext } from '../editor/shared';
import { CollabField } from '../rich/lazy';
import { pageTextClass, RichView } from '../rich/rich-view';
import { WikiSpaceProvider } from './properties-report';
import { UserAvatar } from '../shell/user-avatar';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { useCreatePage } from './create-page';
import { FolderView } from './folder-view';
import { PagePresence } from './page-presence';
import { PageReactions, StarButton } from './reactions';
import { RestrictionsDialog } from './restrictions-dialog';
import { SpaceAvatar } from './space-avatar';
import {
  pageEndpoints,
  refreshWiki,
  usePageAt,
  useWikiSpaces,
} from './wiki-api';
import {
  PageAttachments,
  PageFileCards,
  PageLabels,
  useAttachUpload,
} from './page-extras';
import {
  CommentsColumn,
  SelectionCommentButton,
  PageComments,
  useCommentMarks,
  usePageComments,
  type Draft,
} from './inline-comments';
import { TemplatePicker } from './template-picker';
import { SidePanel } from '../ui/side-panel';
import { usePeople } from '../rich/use-people';

export const pageText = pageTextClass;

/**
 * A wiki page. Reading is the default; "Edit" opens the live editor, in which everyone editing
 * the page at the same time sees the others' carets. Changes are saved as you type.
 */
export function WikiPage({
  spaceKey,
  pageId,
}: {
  spaceKey: string;
  pageId: string;
}) {
  const t = useTranslations('wiki');
  const ctx = useWorkspaceCtx();
  const { space } = useWikiSpaces(ctx.workspaceId, spaceKey);
  const q = usePageAt(space?.id, pageId);
  const page = q.page;
  const number = page?.number;
  const search = useSearchParams();
  const router = useRouter();
  const editing = search.get('edit') === '1' && !!page?.can_edit;
  // The address ends in the page's current title (also after a rename).
  const pathname = usePathname();
  const canonical = page
    ? routes.wikiPage(spaceKey, page.number, page.title)
    : null;
  useEffect(() => {
    if (canonical && pathname !== canonical) {
      // The query as it is now (`?edit=1` may have been set a moment ago), not as last rendered.
      router.replace(`${canonical}${window.location.search}`, {
        scroll: false,
      });
    }
  }, [canonical, pathname, router]);
  const pageTitle = page?.title;
  const spaceName = space?.name;
  useEffect(() => {
    if (pageTitle && spaceName)
      rememberVisit({
        app: 'wiki',
        href: routes.wikiPage(spaceKey, number ?? pageId, pageTitle),
        title: pageTitle,
        caption: spaceName,
        mark: spaceKey,
      });
  }, [pageTitle, spaceName, spaceKey, number, pageId]);
  const setEditing = (on: boolean) => {
    const url = routes.wikiPage(spaceKey, number ?? pageId, page?.title);
    router.replace(on ? `${url}?edit=1` : url, { scroll: false });
  };

  if (!page || !space) {
    return q.isError ? (
      <p
        className="p-12 text-center text-muted"
        data-testid="wiki-page-missing"
      >
        {errorKind(q.error) === 'notFound' ? t('pageMissing') : t('failed')}
      </p>
    ) : (
      <div className="flex justify-center p-12">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  }
  if (page.kind === 'folder')
    return (
      <FolderView page={page} spaceKey={spaceKey} spaceName={space.name} />
    );
  return (
    <PageLayout
      page={page}
      spaceName={space.name}
      spaceKey={spaceKey}
      isHome={space.homepage_id === page.id}
      editing={editing}
      setEditing={setEditing}
    />
  );
}

/**
 * The page over the whole width and, beside it while reading, its outline.
 * comments about the page are below it; comments on a passage (select text, "Comment") open at the
 * side; the files are under "Attachments" in the page's menu.
 */
function PageLayout({
  page,
  spaceName,
  spaceKey,
  isHome,
  editing,
  setEditing,
}: {
  page: PageOut;
  spaceName: string;
  spaceKey: string;
  isHome: boolean;
  editing: boolean;
  setEditing: (on: boolean) => void;
}) {
  const t = useTranslations('wiki');
  const search = useSearchParams();
  const router = useRouter();
  const outline = headings(page.body);
  const viewRef = useRef<HTMLDivElement>(null);
  const { comments, reload } = usePageComments(page.id);
  const threads = useMemo(
    () => (comments ?? []).filter((c) => !c.parent_id),
    [comments],
  );
  const [draft, setDraft] = useState<Draft | null>(null);
  const [active, setActive] = useState<string | null>(null);
  const [panel, setPanel] = useState<'comments' | 'attachments' | null>(null);
  const positions = useCommentMarks(
    viewRef,
    threads,
    active,
    (id) => {
      setActive(id);
      setPanel('comments');
    },
    !editing,
  );
  // A click on a picture of the page shows it large, with the others a step away.
  const images = useMemo(() => pageImages(page.body), [page.body]);
  const [viewing, setViewing] = useState<number | null>(null);
  const openImage = useCallback(
    (fileId: string) => {
      const at = images.findIndex((i) => i.id === fileId);
      if (at >= 0) setViewing(at);
    },
    [images],
  );
  // A page just made starts with the choice of a template, where its text will be.
  const choosing =
    editing && search.get('new') === '1' && isEmptyDoc(page.body);
  const startWriting = () =>
    router.replace(
      `${routes.wikiPage(spaceKey, page.number, page.title)}?edit=1`,
      {
        scroll: false,
      },
    );
  return (
    <div className="flex w-full gap-10 px-6 pt-8 pb-16 md:px-10">
      <WikiSpaceProvider
        value={{ spaceId: page.space_id, spaceKey, pageId: page.id }}
      >
        <article className="min-w-0 flex-1" data-testid="wiki-page">
          <Breadcrumbs page={page} spaceName={spaceName} spaceKey={spaceKey} />
          <Header
            page={page}
            editing={editing}
            setEditing={setEditing}
            spaceKey={spaceKey}
            isHome={isHome}
            onPanel={setPanel}
          />
          {choosing ? (
            <TemplatePicker page={page} onDone={startWriting} />
          ) : editing ? (
            <PageEditor page={page} />
          ) : isEmptyDoc(page.body) ? (
            <p className="py-8 text-muted" data-testid="wiki-page-empty">
              {page.can_edit ? t('emptyEditable') : t('empty')}
            </p>
          ) : (
            <div ref={viewRef}>
              <ImageOpenContext.Provider value={openImage}>
                <RichView value={page.body} className={pageText} />
              </ImageOpenContext.Provider>
            </div>
          )}
          {!editing && <PageFileCards page={page} />}
          {!editing && viewing !== null && images[viewing] && (
            <FileViewer files={images} index={viewing} onIndex={setViewing} />
          )}
          {!editing && page.can_edit && (
            <SelectionCommentButton
              rootRef={viewRef}
              onComment={(d) => {
                setDraft(d);
                setActive(null);
                setPanel('comments');
              }}
            />
          )}
          {/* What belongs to the page as a whole sits below it, with the comments. */}
          {!editing && (
            <footer className="mt-8 flex flex-col gap-3">
              <PageReactions pageId={page.id} />
              <PageLabels page={page} />
            </footer>
          )}
          {!editing && (
            <PageComments page={page} comments={comments} reload={reload} />
          )}
        </article>
      </WikiSpaceProvider>
      {!editing && outline.length >= 2 && (
        <aside className="hidden w-64 shrink-0 lg:block">
          <div className="sticky top-6 max-h-[calc(100dvh-6rem)] overflow-y-auto pr-1 pb-6">
            <Outline items={outline} />
          </div>
        </aside>
      )}
      {!editing && (
        <>
          <SidePanel
            isOpen={panel === 'comments'}
            onClose={() => setPanel(null)}
            title={t('inlineComments')}
            size="sm"
            focusField={!!draft}
          >
            <CommentsColumn
              page={page}
              // Those on passages; the others are below the page.
              comments={comments?.filter((c) => c.parent_id || c.quote)}
              reload={reload}
              positions={positions}
              draft={draft}
              onDraftDone={() => setDraft(null)}
              active={active}
              setActive={setActive}
              rootRef={viewRef}
            />
          </SidePanel>
          <SidePanel
            isOpen={panel === 'attachments'}
            onClose={() => setPanel(null)}
            title={t('attachments')}
          >
            <PageAttachments page={page} />
          </SidePanel>
        </>
      )}
    </div>
  );
}

function Breadcrumbs({
  page,
  spaceName,
  spaceKey,
}: {
  page: PageOut;
  spaceName: string;
  spaceKey: string;
}) {
  const t = useTranslations('wiki');
  const crumb = 'truncate hover:text-foreground hover:underline';
  return (
    <nav
      aria-label={t('breadcrumbs')}
      className="mb-5 flex min-w-0 flex-wrap items-center gap-1.5 text-sm text-muted"
      data-testid="wiki-breadcrumbs"
    >
      <Link
        href={routes.wikiSpace(spaceKey)}
        className="flex min-w-0 items-center gap-2 rounded-lg py-0.5 pr-1.5 hover:text-foreground"
      >
        <SpaceAvatar
          spaceKey={spaceKey}
          className="size-5 rounded-md text-[7px]"
        />
        <span className="truncate">{spaceName}</span>
      </Link>
      {page.ancestors.map((a) => (
        <span key={a.id} className="flex min-w-0 items-center gap-1">
          <ChevronRight size={14} className="shrink-0 opacity-60" />
          <Link
            href={routes.wikiPage(spaceKey, a.number, a.title)}
            className={crumb}
          >
            {a.title}
          </Link>
        </span>
      ))}
    </nav>
  );
}

function Header({
  page,
  editing,
  setEditing,
  spaceKey,
  isHome,
  onPanel,
}: {
  page: PageOut;
  editing: boolean;
  setEditing: (on: boolean) => void;
  spaceKey: string;
  isHome: boolean;
  onPanel: (panel: 'comments' | 'attachments') => void;
}) {
  const t = useTranslations('wiki');
  const locale = useLocale();
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const router = useRouter();
  const tc = useTranslations('common');
  const [dialog, setDialog] = useState<'restrictions' | null>(null);
  const [title, setTitle] = useState(page.title);
  const [titleError, setTitleError] = useState(false);
  const createPage = useCreatePage(page.space_id, spaceKey);
  const titleRef = useRef<HTMLInputElement>(null);
  const search = useSearchParams();
  const isNew = search.get('new') === '1';

  // A page just created opens with its made-up title selected: typing replaces it.
  // Only while it still has the made-up title: once named, the page is drawn again under its new
  // address, and the title must not be selected a second time.
  const unnamed = page.title === t('untitledPage');
  useEffect(() => {
    if (!isNew || !editing || !unnamed) return;
    titleRef.current?.focus();
    titleRef.current?.select();
  }, [isNew, editing, unnamed]);

  // Straight to the trash, no question first: the notice offers to take it back.
  const moveToTrash = async () => {
    await deleteWikiPage(page.id);
    await refreshWiki(qc, page.space_id);
    const parent = page.ancestors.at(-1);
    router.push(
      parent
        ? routes.wikiPage(spaceKey, parent.number, parent.title)
        : routes.wikiSpace(spaceKey),
    );
    toast(t('movedToTrash', { title: page.title }), {
      timeout: 8000,
      actionProps: {
        children: tc('undo'),
        variant: 'tertiary',
        onPress: async () => {
          await restoreWikiPage(page.id);
          await refreshWiki(qc, page.space_id);
          router.push(routes.wikiPage(spaceKey, page.number, page.title));
        },
      },
    });
  };
  const author = ctx.members.find((m) => m.user_id === page.updated_by);

  // The page as it is becomes a template of its space; the notice can take it back.
  const saveAsTemplate = async () => {
    const id = crypto.randomUUID();
    const templates = getListWikiPageTemplatesQueryKey(page.space_id);
    try {
      await createWikiPageTemplate(page.space_id, {
        id,
        name: page.title,
        body: page.body as never,
      });
    } catch {
      toast.danger(t('failed'));
      return;
    }
    await qc.invalidateQueries({ queryKey: templates });
    toast(t('savedAsTemplate', { name: page.title }), {
      timeout: 8000,
      actionProps: {
        children: tc('undo'),
        variant: 'tertiary',
        onPress: async () => {
          await deleteWikiPageTemplate(id);
          await qc.invalidateQueries({ queryKey: templates });
        },
      },
    });
  };

  const saveTitle = async () => {
    const next = title.trim();
    if (!next || next === page.title) {
      setTitle(page.title);
      return;
    }
    try {
      await updateWikiPage(page.id, { title: next });
      setTitleError(false);
      await refreshWiki(qc, page.space_id);
    } catch {
      setTitleError(true);
    }
  };

  return (
    <header className="mb-8 flex flex-col gap-3">
      <div className="flex items-start gap-3">
        {editing ? (
          <input
            ref={titleRef}
            aria-label={t('pageTitle')}
            value={title}
            maxLength={255}
            onChange={(e) => setTitle(e.target.value)}
            onBlur={() => void saveTitle()}
            onKeyDown={(e) => {
              if (e.key === 'Enter') e.currentTarget.blur();
            }}
            className={`-mx-1 min-w-0 flex-1 rounded-lg border bg-transparent px-1 text-4xl leading-tight font-bold tracking-tight outline-none focus:border-accent ${
              titleError
                ? 'border-danger'
                : 'border-transparent hover:border-border'
            }`}
            data-testid="wiki-title-input"
          />
        ) : (
          <h1
            className="min-w-0 flex-1 break-words text-4xl leading-tight font-bold tracking-tight"
            data-testid="wiki-title"
          >
            {page.title}
          </h1>
        )}
        <div className="flex shrink-0 items-center gap-1">
          <PagePresence pageId={page.id} editing={editing} />
          <StarButton pageId={page.id} />
          {page.can_edit &&
            (editing ? (
              <Button
                size="sm"
                onPress={() => setEditing(false)}
                data-testid="wiki-done"
              >
                <Check size={14} />
                {t('done')}
              </Button>
            ) : (
              <Button
                size="sm"
                variant="secondary"
                onPress={() => setEditing(true)}
                data-testid="wiki-edit"
              >
                <Pencil size={14} />
                {t('edit')}
              </Button>
            ))}
          <Dropdown>
            <Dropdown.Trigger
              aria-label={t('more')}
              className="flex size-8 items-center justify-center rounded-lg text-muted hover:bg-default"
              data-testid="wiki-more"
            >
              <MoreHorizontal size={18} />
            </Dropdown.Trigger>
            <Dropdown.Popover>
              <Dropdown.Menu
                aria-label={t('more')}
                onAction={(key) => {
                  if (key === 'history')
                    router.push(routes.wikiHistory(spaceKey, page.number));
                  else if (key === 'child') void createPage.create(page.id);
                  else if (key === 'folder')
                    void createPage.create(page.id, 'folder');
                  else if (key === 'delete') void moveToTrash();
                  else if (key === 'restrictions') setDialog('restrictions');
                  else if (key === 'template') void saveAsTemplate();
                  else if (key === 'attachments' || key === 'comments')
                    onPanel(key);
                }}
              >
                {[
                  page.can_edit && (
                    <Dropdown.Item
                      key="child"
                      id="child"
                      textValue={t('newChildPage')}
                    >
                      <Plus size={14} />
                      {t('newChildPage')}
                    </Dropdown.Item>
                  ),
                  page.can_edit && (
                    <Dropdown.Item
                      key="folder"
                      id="folder"
                      textValue={t('newFolder')}
                    >
                      <FolderPlus size={14} />
                      {t('newFolder')}
                    </Dropdown.Item>
                  ),
                  !editing && (
                    <Dropdown.Item
                      key="attachments"
                      id="attachments"
                      textValue={t('attachments')}
                    >
                      <Paperclip size={14} />
                      {t('attachments')}
                    </Dropdown.Item>
                  ),
                  !editing && (
                    <Dropdown.Item
                      key="comments"
                      id="comments"
                      textValue={t('inlineComments')}
                    >
                      <MessageSquare size={14} />
                      {t('inlineComments')}
                    </Dropdown.Item>
                  ),
                  <Dropdown.Item
                    key="history"
                    id="history"
                    textValue={t('history')}
                  >
                    <History size={14} />
                    {t('history')}
                  </Dropdown.Item>,
                  page.can_edit && (
                    <Dropdown.Item
                      key="template"
                      id="template"
                      textValue={t('saveAsTemplate')}
                    >
                      <LayoutTemplate size={14} />
                      {t('saveAsTemplate')}
                    </Dropdown.Item>
                  ),
                  page.can_edit && (
                    <Dropdown.Item
                      key="restrictions"
                      id="restrictions"
                      textValue={t('restrictions')}
                    >
                      <Lock size={14} />
                      {t('restrictions')}
                    </Dropdown.Item>
                  ),
                  page.can_edit && !isHome && (
                    <Dropdown.Item
                      key="delete"
                      id="delete"
                      textValue={t('delete')}
                      variant="danger"
                    >
                      <Trash2 size={14} />
                      {t('delete')}
                    </Dropdown.Item>
                  ),
                ].filter(Boolean)}
              </Dropdown.Menu>
            </Dropdown.Popover>
          </Dropdown>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted">
        {author && (
          <span className="flex items-center gap-2 font-medium text-foreground">
            <UserAvatar user={author} />
            {fullName(author)}
          </span>
        )}
        <span
          data-testid="wiki-meta"
          title={t('meta', {
            version: page.version,
            when: relativeTime(page.updated_at, locale),
            who: author ? fullName(author) : '—',
          })}
        >
          {t('updated', { when: relativeTime(page.updated_at, locale) })}
        </span>
        <span className="rounded-full bg-default px-2 py-0.5 text-xs font-medium">
          {t('version', { version: page.version })}
        </span>
        <span className="flex items-center gap-1 text-xs">
          <Clock size={12} />
          {t('readTime', { minutes: readMinutes(page.body) })}
        </span>
        {page.restricted && (
          <span
            className="flex items-center gap-1 rounded-full bg-warning-soft px-2 py-0.5 text-xs font-medium text-warning"
            data-testid="wiki-restricted"
          >
            <Lock size={12} />
            {t('restricted')}
          </span>
        )}
      </div>
      {dialog === 'restrictions' && (
        <RestrictionsDialog page={page} onClose={() => setDialog(null)} />
      )}
    </header>
  );
}

/** The live editor of the page body; everything typed is saved a moment later. */
function PageEditor({ page }: { page: PageOut }) {
  const t = useTranslations('wiki');
  const qc = useQueryClient();
  const people = usePeople();
  const uploadImage = useAttachUpload(page);
  return (
    <div data-testid="wiki-editor">
      <CollabField
        page
        label={t('content')}
        endpoints={pageEndpoints(page.id)}
        docKey={`page:${page.id}`}
        value={page.body}
        people={people}
        uploadImage={uploadImage}
        canWrite
        onSave={async (doc) => {
          // `keep_collab`: this save belongs to the live session, so it stays open.
          const saved = body(
            await updateWikiPage(page.id, {
              body: doc ?? EMPTY_DOC,
              keep_collab: true,
            }),
          );
          if (saved)
            qc.setQueryData(getGetWikiPageQueryKey(page.id), {
              status: 200,
              data: saved,
              headers: new Headers(),
            });
        }}
      />
    </div>
  );
}

/** The page's pictures and diagrams, each once, named so a download keeps its ending. */
function pageImages(doc: unknown) {
  const seen = new Set<string>();
  return imagesIn(doc)
    .filter((i) => !seen.has(i.id) && !!seen.add(i.id))
    .map((i) =>
      i.diagram && !/\.png$/i.test(i.name)
        ? { ...i, name: `${i.name}.png` }
        : i,
    );
}

/** About how long the page takes to read, at 200 words a minute. */
function readMinutes(doc: unknown): number {
  const words = plainText(doc).split(/\s+/).filter(Boolean).length;
  return Math.max(1, Math.round(words / 200));
}

/** The headings of the rendered page, in order (the outline lists the same ones). */
function headingElements(): HTMLElement[] {
  return Array.from(
    document.querySelectorAll<HTMLElement>(
      '[data-testid="wiki-page"] .rich-prose :is(.rich-h1, .rich-h2, .rich-h3, .rich-h4, .rich-h5, .rich-h6)',
    ),
  ).filter(
    // Those of the text itself, in its columns too; not what sits in a table, quote or callout.
    (el) =>
      el.textContent?.trim() &&
      !el.parentElement?.closest('table, blockquote, details, [data-panel]'),
  );
}

/** "On this page": jumps to a heading, and marks the section being read. */
function Outline({ items }: { items: { level: number; text: string }[] }) {
  const t = useTranslations('wiki');
  const [active, setActive] = useState(0);
  useEffect(() => {
    const update = () => {
      const els = headingElements();
      let current = 0;
      els.forEach((el, i) => {
        if (el.getBoundingClientRect().top < 140) current = i;
      });
      setActive(current);
    };
    update();
    document.addEventListener('scroll', update, {
      capture: true,
      passive: true,
    });
    return () =>
      document.removeEventListener('scroll', update, { capture: true });
  }, [items]);
  const top = Math.min(...items.map((h) => h.level));
  return (
    <nav
      aria-label={t('onThisPage')}
      className="flex flex-col gap-0.5 text-sm"
      data-testid="wiki-outline"
    >
      <p className="pb-2 text-xs font-semibold uppercase tracking-wider text-muted">
        {t('onThisPage')}
      </p>
      <div className="flex flex-col border-l border-border">
        {items.map((h, i) => (
          <button
            key={i}
            type="button"
            onClick={() =>
              headingElements()[i]?.scrollIntoView({
                behavior: 'smooth',
                block: 'start',
              })
            }
            aria-current={i === active ? 'location' : undefined}
            className={`-ml-px truncate border-l-2 py-1 pr-2 text-left transition ${
              i === active
                ? 'border-accent font-medium text-accent'
                : 'border-transparent text-muted hover:border-border hover:text-foreground'
            }`}
            style={{ paddingLeft: 12 + Math.min(h.level - top, 3) * 12 }}
          >
            {h.text}
          </button>
        ))}
      </div>
    </nav>
  );
}
