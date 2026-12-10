'use client';

import { Button, Dropdown, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Check,
  ChevronRight,
  History,
  Lock,
  MoreHorizontal,
  Pencil,
  Plus,
  Trash2,
} from 'lucide-react';
import Link from 'next/link';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { useLocale, useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';
import type { PageOut } from '../../api/generated/model';
import {
  deleteWikiPage,
  getGetWikiPageQueryKey,
  updateWikiPage,
  useGetWikiPage,
} from '../../api/generated/wiki/wiki';
import { body, errorKind } from '../../lib/api';
import { fullName, relativeTime } from '../../lib/format';
import { EMPTY_DOC, isEmptyDoc } from '../../lib/rich';
import { routes } from '../../lib/routes';
import { headings } from '../../lib/wiki';
import { CollabField } from '../rich/lazy';
import { pageTextClass, RichView } from '../rich/rich-view';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { JiraDialog } from '../ui/jira-dialog';
import { CreatePageDialog } from './create-page-dialog';
import { RestrictionsDialog } from './restrictions-dialog';
import { pageEndpoints, refreshWiki, useWikiSpaces } from './wiki-api';
import {
  PageAttachments,
  PageComments,
  PageLabels,
  useAttachUpload,
} from './page-extras';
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
  const q = useGetWikiPage(pageId);
  const page = body(q.data);
  const search = useSearchParams();
  const router = useRouter();
  const editing = search.get('edit') === '1' && !!page?.can_edit;
  // As in Confluence, the address ends in the page's current title (also after a rename).
  const pathname = usePathname();
  const canonical = page ? routes.wikiPage(spaceKey, pageId, page.title) : null;
  useEffect(() => {
    if (canonical && pathname !== canonical) {
      const q = search.toString();
      router.replace(q ? `${canonical}?${q}` : canonical, { scroll: false });
    }
  }, [canonical, pathname, router, search]);
  const setEditing = (on: boolean) => {
    const url = routes.wikiPage(spaceKey, pageId, page?.title);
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
  const outline = headings(page.body);
  return (
    <div className="mx-auto flex w-full max-w-6xl gap-10 px-6 py-6 md:px-10">
      <article className="min-w-0 flex-1" data-testid="wiki-page">
        <Breadcrumbs
          page={page}
          spaceName={space.name}
          spaceKey={spaceKey}
        />
        <Header
          page={page}
          editing={editing}
          setEditing={setEditing}
          spaceKey={spaceKey}
          isHome={space.homepage_id === page.id}
        />
        {editing ? (
          <PageEditor page={page} />
        ) : isEmptyDoc(page.body) ? (
          <p className="py-8 text-muted" data-testid="wiki-page-empty">
            {page.can_edit ? t('emptyEditable') : t('empty')}
          </p>
        ) : (
          <RichView value={page.body} className={pageText} />
        )}
        {!editing && (
          <div className="mt-10 flex flex-col gap-8 border-t border-separator pt-6">
            <PageAttachments page={page} />
            <PageComments page={page} />
          </div>
        )}
      </article>
      {!editing && outline.length > 2 && (
        <aside className="hidden w-56 shrink-0 xl:block">
          <nav
            aria-label={t('onThisPage')}
            className="sticky top-6 flex flex-col gap-1 text-sm"
          >
            <p className="jira-eyebrow pb-1">{t('onThisPage')}</p>
            {outline.map((h, i) => (
              <span
                key={i}
                className="truncate text-muted"
                style={{ paddingLeft: (Math.min(h.level, 4) - 1) * 12 }}
              >
                {h.text}
              </span>
            ))}
          </nav>
        </aside>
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
      className="mb-3 flex min-w-0 flex-wrap items-center gap-1 text-xs text-muted"
      data-testid="wiki-breadcrumbs"
    >
      <Link href={routes.wikiSpace(spaceKey)} className={crumb}>
        {spaceName}
      </Link>
      {page.ancestors.map((a) => (
        <span key={a.id} className="flex min-w-0 items-center gap-1">
          <ChevronRight size={12} className="shrink-0" />
          <Link
            href={routes.wikiPage(spaceKey, a.id, a.title)}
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
}: {
  page: PageOut;
  editing: boolean;
  setEditing: (on: boolean) => void;
  spaceKey: string;
  isHome: boolean;
}) {
  const t = useTranslations('wiki');
  const locale = useLocale();
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const router = useRouter();
  const [dialog, setDialog] = useState<
    'child' | 'restrictions' | 'delete' | null
  >(null);
  const [title, setTitle] = useState(page.title);
  const [titleError, setTitleError] = useState(false);
  const author = ctx.members.find((m) => m.user_id === page.updated_by);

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
    <header className="mb-6 flex flex-col gap-2">
      <div className="flex items-start gap-3">
        {editing ? (
          <input
            aria-label={t('pageTitle')}
            value={title}
            maxLength={255}
            onChange={(e) => setTitle(e.target.value)}
            onBlur={() => void saveTitle()}
            onKeyDown={(e) => {
              if (e.key === 'Enter') e.currentTarget.blur();
            }}
            className={`-mx-1 min-w-0 flex-1 rounded-sm border bg-transparent px-1 text-3xl font-semibold outline-none focus:border-accent ${
              titleError
                ? 'border-danger'
                : 'border-transparent hover:border-border'
            }`}
            data-testid="wiki-title-input"
          />
        ) : (
          <h1
            className="min-w-0 flex-1 break-words text-3xl font-semibold"
            data-testid="wiki-title"
          >
            {page.title}
          </h1>
        )}
        <div className="flex shrink-0 items-center gap-1">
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
              className="flex size-8 items-center justify-center rounded-sm text-muted hover:bg-default"
              data-testid="wiki-more"
            >
              <MoreHorizontal size={18} />
            </Dropdown.Trigger>
            <Dropdown.Popover>
              <Dropdown.Menu
                aria-label={t('more')}
                onAction={(key) => {
                  if (key === 'history')
                    router.push(
                      routes.wikiHistory(spaceKey, page.id),
                    );
                  else setDialog(key as 'child' | 'restrictions' | 'delete');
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
      <p className="flex flex-wrap items-center gap-2 text-xs text-muted">
        {page.restricted && (
          <span
            className="flex items-center gap-1"
            data-testid="wiki-restricted"
          >
            <Lock size={12} />
            {t('restricted')}
          </span>
        )}
        <span data-testid="wiki-meta">
          {t('meta', {
            version: page.version,
            when: relativeTime(page.updated_at, locale),
            who: author ? fullName(author) : '—',
          })}
        </span>
      </p>
      <PageLabels page={page} />
      {dialog === 'child' && (
        <CreatePageDialog
          spaceId={page.space_id}
          spaceKey={spaceKey}
          parentId={page.id}
          isOpen
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === 'restrictions' && (
        <RestrictionsDialog page={page} onClose={() => setDialog(null)} />
      )}
      {dialog === 'delete' && (
        <JiraDialog
          isOpen
          onClose={() => setDialog(null)}
          title={t('deleteTitle')}
          size="sm"
          footer={
            <>
              <Button variant="tertiary" onPress={() => setDialog(null)}>
                {t('cancel')}
              </Button>
              <Button
                variant="danger"
                data-testid="wiki-delete-confirm"
                onPress={async () => {
                  await deleteWikiPage(page.id);
                  setDialog(null);
                  await refreshWiki(qc, page.space_id);
                  const parent = page.ancestors.at(-1);
                  router.push(
                    parent
                      ? routes.wikiPage(spaceKey, parent.id, parent.title)
                      : routes.wikiSpace(spaceKey),
                  );
                }}
              >
                {t('delete')}
              </Button>
            </>
          }
        >
          <p className="text-sm">{t('deleteText', { title: page.title })}</p>
        </JiraDialog>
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
            });
        }}
      />
    </div>
  );
}
