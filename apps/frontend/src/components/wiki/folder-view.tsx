'use client';

import { Button, Dropdown } from '@heroui/react';
import {
  ChevronRight,
  FilePlus2,
  FileText,
  Folder,
  FolderPlus,
  MoreHorizontal,
  Trash2,
} from 'lucide-react';
import Link from 'next/link';
import { useSearchParams } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useEffect, useRef, useState } from 'react';
import type { PageOut } from '../../api/generated/model';
import {
  useListFolderViewers,
  useListWikiPages,
} from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useCreatePage } from './create-page';
import { usePageActions } from './page-actions';
import { PagePresence } from './page-presence';
import { StarButton } from './reactions';
import { ItemPresence } from './item-presence';

/**
 * A folder: a name and what is in it. It has no text of its own; it gathers pages (and further
 * folders) in the tree, and can be renamed, filled and moved to the trash.
 */
export function FolderView({
  page,
  spaceKey,
  spaceName,
}: {
  page: PageOut;
  spaceKey: string;
  spaceName: string;
}) {
  const t = useTranslations('wiki');
  const actions = usePageActions(page.space_id, spaceKey);
  const createPage = useCreatePage(page.space_id, spaceKey);
  const items = body(
    useListWikiPages(page.space_id, { parent_id: page.id }).data,
  );
  // Who is on the entries (or below them): asked again every few seconds while the folder shows.
  const viewers =
    body(
      useListFolderViewers(
        page.space_id,
        { parent_id: page.id },
        {
          query: {
            refetchInterval: 15_000,
            refetchIntervalInBackground: false,
          },
        },
      ).data,
    ) ?? [];
  const isNew = useSearchParams().get('new') === '1';
  // What is typed, until it is saved; then the page's own title shows again.
  const [typed, setTyped] = useState<string | null>(null);
  const title = typed ?? page.title;
  const ref = useRef<HTMLInputElement>(null);
  // A folder just made opens with its made-up name selected: typing replaces it.
  const unnamed = page.title === t('untitledFolder');
  useEffect(() => {
    if (!isNew || !unnamed || !page.can_edit) return;
    ref.current?.focus();
    ref.current?.select();
  }, [isNew, unnamed, page.can_edit]);
  const brief = { id: page.id, number: page.number, title: page.title };
  const save = async () => {
    await actions.rename(brief, title);
    setTyped(null);
  };

  return (
    <div
      className="mx-auto flex w-full max-w-4xl flex-col gap-6 px-6 py-10 md:px-10"
      data-testid="wiki-folder"
    >
      <nav
        aria-label={t('breadcrumbs')}
        className="flex flex-wrap items-center gap-1 text-sm text-muted"
      >
        <Link href={routes.wikiSpace(spaceKey)} className="hover:text-accent">
          {spaceName}
        </Link>
        {page.ancestors.map((a) => (
          <span key={a.id} className="flex items-center gap-1">
            <ChevronRight size={12} aria-hidden />
            <Link
              href={routes.wikiPage(spaceKey, a.number, a.title)}
              className="hover:text-accent"
            >
              {a.title}
            </Link>
          </span>
        ))}
      </nav>
      <div className="flex items-center gap-3">
        <span className="flex size-11 shrink-0 items-center justify-center rounded-xl bg-accent-soft text-accent">
          <Folder size={22} />
        </span>
        <input
          ref={ref}
          value={title}
          maxLength={255}
          readOnly={!page.can_edit}
          aria-label={t('folderName')}
          onChange={(e) => setTyped(e.target.value)}
          onBlur={() => void save()}
          onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()}
          className="min-w-0 flex-1 rounded-lg border border-transparent bg-transparent px-1 text-3xl font-bold tracking-tight outline-none hover:border-separator focus:border-accent"
          data-testid="wiki-folder-title"
        />
        <PagePresence pageId={page.id} editing={false} />
        <StarButton pageId={page.id} />
        {page.can_edit && (
          <div className="flex items-center gap-1">
            <Button
              variant="secondary"
              size="sm"
              isDisabled={createPage.pending}
              onPress={() => void createPage.create(page.id)}
              data-testid="wiki-folder-new-page"
            >
              <FilePlus2 size={14} />
              {t('newPage')}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              isDisabled={createPage.pending}
              onPress={() => void createPage.create(page.id, 'folder')}
              data-testid="wiki-folder-new-folder"
            >
              <FolderPlus size={14} />
              {t('newFolder')}
            </Button>
            <Dropdown>
              <Dropdown.Trigger
                aria-label={t('more')}
                className="flex size-8 items-center justify-center rounded-lg text-muted hover:bg-default"
              >
                <MoreHorizontal size={18} />
              </Dropdown.Trigger>
              <Dropdown.Popover>
                <Dropdown.Menu
                  aria-label={t('more')}
                  onAction={() =>
                    void actions.trash(
                      { ...brief, parent: page.ancestors.at(-1) ?? null },
                      true,
                    )
                  }
                >
                  <Dropdown.Item
                    id="trash"
                    textValue={t('delete')}
                    variant="danger"
                  >
                    <Trash2 size={14} />
                    {t('delete')}
                  </Dropdown.Item>
                </Dropdown.Menu>
              </Dropdown.Popover>
            </Dropdown>
          </div>
        )}
      </div>
      {!items ? null : items.length === 0 ? (
        <p className="rounded-xl border border-dashed border-separator px-4 py-8 text-center text-muted">
          {t('folderEmpty')}
        </p>
      ) : (
        <ul
          className="grid gap-2 sm:grid-cols-2"
          data-testid="wiki-folder-items"
        >
          {items.map((p) => {
            const Icon = p.kind === 'folder' ? Folder : FileText;
            return (
              <li key={p.id}>
                <Link
                  href={routes.wikiPage(spaceKey, p.number, p.title)}
                  className="flex items-center gap-3 rounded-xl border border-separator bg-surface p-3 transition hover:border-accent/40 hover:shadow-md"
                >
                  <Icon size={18} className="shrink-0 text-muted" />
                  <span className="min-w-0 flex-1 truncate font-medium">
                    {p.title}
                  </span>
                  <ItemPresence
                    viewers={viewers.filter((v) => v.item_id === p.id)}
                  />
                </Link>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
