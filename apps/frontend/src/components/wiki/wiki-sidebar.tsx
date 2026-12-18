'use client';

import { Button, Dropdown, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ChevronDown,
  ChevronRight,
  FilePlus2,
  FileText,
  Folder,
  FolderOpen,
  FolderPlus,
  Link2,
  Lock,
  MoreHorizontal,
  Newspaper,
  Pencil,
  Plus,
  Search,
  Settings,
  Trash2,
  X,
} from 'lucide-react';
import Link from 'next/link';
import { useParams, usePathname } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useEffect, useRef, useState, type DragEvent } from 'react';
import type { PageBrief } from '../../api/generated/model';
import {
  moveWikiPage,
  useListWikiPages,
  useSearchWiki,
} from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useSidebarIcons } from '../shell/resizable-sidebar';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { useCreatePage } from './create-page';
import { usePageActions } from './page-actions';
import { SpaceAvatar } from './space-avatar';
import { BackLink, NavItem, SidebarHeader } from '../ui/nav';
import { refreshWiki, usePageAt, useWikiSpaces } from './wiki-api';

type Where = {
  workspaceKey: string;
  workspaceId: string;
  spaceKey: string;
  spaceId: string;
  homeId?: string | null;
};

/**
 * The page tree of a wiki space: it loads one level at a time, opens the way to
 * the page you are on, and pages can be dragged to a new place (onto a page: below it; onto the
 * top edge of a page: before it).
 */
export function WikiSidebar({ onNavigate }: { onNavigate?: () => void }) {
  const t = useTranslations('wiki');
  const ctx = useWorkspaceCtx();
  const params = useParams<{ spaceKey?: string; pageId?: string }>();
  const workspaceKey = ctx.workspace?.key_prefix ?? '';
  const { space } = useWikiSpaces(ctx.workspaceId, params.spaceKey);
  const { page } = usePageAt(space?.id, params.pageId);
  const createPage = useCreatePage(space?.id ?? '', space?.key ?? '');
  const pathname = usePathname();
  const [filter, setFilter] = useState('');
  // The narrow rail of icons: the navigation stays, the page tree needs room and goes.
  const icons = useSidebarIcons();
  if (!space) return <div className="h-full" data-testid="wiki-sidebar" />;
  const where = {
    workspaceKey,
    workspaceId: ctx.workspaceId,
    spaceKey: space.key,
    spaceId: space.id,
    homeId: space.homepage_id,
  };
  // The way down to the current page stays open.
  const path = new Set([
    ...(page?.ancestors.map((a) => a.id) ?? []),
    ...(page ? [page.id] : []),
  ]);
  return (
    <div
      className="flex h-full flex-col gap-1 px-2 py-2"
      data-testid="wiki-sidebar"
    >
      <BackLink href={routes.wiki()} onClick={onNavigate} testId="back-to-wiki">
        {t('allSpaces')}
      </BackLink>
      <div className="my-2">
        <SidebarHeader
          avatar={
            <SpaceAvatar spaceKey={space.key} className="size-10 text-xs" />
          }
          title={space.name}
          titleTestId="wiki-space-name"
          caption={space.access_type === 'private' ? t('private') : t('space')}
        />
      </div>
      <NavItem
        href={routes.wikiSpace(space.key)}
        active={pathname.endsWith('/overview')}
        icon={Newspaper}
        onClick={onNavigate}
        testId="wiki-overview-link"
      >
        {t('overview')}
      </NavItem>
      <NavItem
        href={routes.wikiTrash(space.key)}
        active={pathname.endsWith('/trash')}
        icon={Trash2}
        onClick={onNavigate}
        testId="wiki-trash-link"
      >
        {t('trash')}
      </NavItem>
      <NavItem
        href={routes.wikiSpaceSettings(space.key)}
        active={pathname.includes('/settings')}
        icon={Settings}
        onClick={onNavigate}
        testId="wiki-space-settings-link"
      >
        {t('spaceSettings')}
      </NavItem>
      {icons ? (
        <div className="flex min-h-0 flex-1 flex-col gap-1 pt-3">
          <Button
            isIconOnly
            size="sm"
            variant="ghost"
            aria-label={t('newPage')}
            isPending={createPage.pending}
            onPress={() => void createPage.create()}
            data-testid="wiki-new-page"
          >
            <Plus size={16} />
          </Button>
          <RailPages where={where} current={page?.id} onNavigate={onNavigate} />
        </div>
      ) : (
        <>
          <div className="flex items-center justify-between px-2 pt-3 pb-1">
            <p className="text-[11px] font-semibold uppercase tracking-wider text-muted/80">
              {t('pages')}
            </p>
            <div className="flex items-center">
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('newFolder')}
                isDisabled={createPage.pending}
                onPress={() => void createPage.create(null, 'folder')}
                data-testid="wiki-new-folder"
              >
                <FolderPlus size={16} />
              </Button>
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('newPage')}
                isPending={createPage.pending}
                onPress={() => void createPage.create()}
                data-testid="wiki-new-page"
              >
                <Plus size={16} />
              </Button>
            </div>
          </div>
          <TitleFilter value={filter} onChange={setFilter} />
          <nav
            aria-label={t('pages')}
            className="-mx-1 min-h-0 flex-1 overflow-y-auto overflow-x-hidden"
            data-testid="wiki-tree"
          >
            {filter.trim() ? (
              <FilterResults
                where={where}
                text={filter.trim()}
                current={page?.id}
                onNavigate={onNavigate}
              />
            ) : (
              <Level
                where={where}
                parentId={null}
                depth={0}
                path={path}
                current={page?.id}
                onNavigate={onNavigate}
              />
            )}
          </nav>
        </>
      )}
    </div>
  );
}

function Level({
  where,
  parentId,
  depth,
  path,
  current,
  onNavigate,
}: {
  where: Where;
  parentId: string | null;
  depth: number;
  path: Set<string>;
  current?: string;
  onNavigate?: () => void;
}) {
  const t = useTranslations('wiki');
  const q = useListWikiPages(
    where.spaceId,
    parentId ? { parent_id: parentId } : undefined,
  );
  const pages = body(q.data);
  if (!pages)
    return q.isPending ? (
      <div className="flex py-1" style={{ paddingLeft: depth * 16 + 12 }}>
        <Spinner size="sm" aria-label={t('loading')} />
      </div>
    ) : null;
  return (
    <ul role={depth === 0 ? 'tree' : 'group'} aria-label={t('pages')}>
      {pages.map((p) => (
        <Node
          key={p.id}
          page={p}
          where={where}
          depth={depth}
          path={path}
          current={current}
          onNavigate={onNavigate}
        />
      ))}
    </ul>
  );
}

/** The top pages of the space as bare icons (the title is the tooltip), for the narrow rail. */
function RailPages({
  where,
  current,
  onNavigate,
}: {
  where: Where;
  current?: string;
  onNavigate?: () => void;
}) {
  const q = useListWikiPages(where.spaceId, undefined);
  const pages = body(q.data);
  if (!pages) return null;
  return (
    <nav
      aria-label="pages"
      className="flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto overflow-x-hidden"
      data-testid="wiki-rail-pages"
    >
      {pages.map((p) => (
        <NavItem
          key={p.id}
          href={routes.wikiPage(where.spaceKey, p.number, p.title)}
          active={current === p.id}
          icon={p.kind === 'folder' ? Folder : FileText}
          onClick={onNavigate}
        >
          {p.title}
        </NavItem>
      ))}
    </nav>
  );
}

const DRAG_TYPE = 'application/x-work-page';

function Node({
  page,
  where,
  depth,
  path,
  current,
  onNavigate,
}: {
  page: PageBrief;
  where: Where;
  depth: number;
  path: Set<string>;
  current?: string;
  onNavigate?: () => void;
}) {
  const t = useTranslations('wiki');
  const qc = useQueryClient();
  // The way to the current page, and the page's own children, are open unless closed by hand.
  const onPath = path.has(page.id);
  const [toggled, setOpen] = useState<boolean | null>(null);
  const open = toggled ?? onPath;
  const [drop, setDrop] = useState<'before' | 'into' | null>(null);
  const active = page.id === current;
  const Icon =
    page.kind === 'folder'
      ? open
        ? FolderOpen
        : Folder
      : page.kind === 'blog'
        ? Newspaper
        : FileText;
  const actions = usePageActions(where.spaceId, where.spaceKey);
  const createPage = useCreatePage(where.spaceId, where.spaceKey);
  const [renaming, setRenaming] = useState(false);
  const renameRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (renaming) renameRef.current?.focus();
  }, [renaming]);
  const [draft, setDraft] = useState(page.title);
  const brief = { id: page.id, number: page.number, title: page.title };
  const finishRename = async (save: boolean) => {
    setRenaming(false);
    if (save && !(await actions.rename(brief, draft))) setDraft(page.title);
  };
  const isHome = page.id === where.homeId;

  const zone = (e: DragEvent<HTMLElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    return e.clientY - r.top < r.height / 3 ? 'before' : 'into';
  };
  const onDrop = async (e: DragEvent<HTMLElement>) => {
    e.preventDefault();
    const moved = e.dataTransfer.getData(DRAG_TYPE);
    const where_ = zone(e);
    setDrop(null);
    if (!moved || moved === page.id) return;
    try {
      await moveWikiPage(
        moved,
        where_ === 'before'
          ? { parent_id: page.parent_id ?? null, before_id: page.id }
          : { parent_id: page.id },
      );
      if (where_ === 'into') setOpen(true);
    } finally {
      await refreshWiki(qc, where.spaceId);
    }
  };

  return (
    <li
      role="treeitem"
      aria-expanded={page.has_children ? open : undefined}
      aria-selected={active}
    >
      <div
        draggable
        onDragStart={(e) => {
          e.dataTransfer.setData(DRAG_TYPE, page.id);
          e.dataTransfer.effectAllowed = 'move';
        }}
        onDragOver={(e) => {
          if (!e.dataTransfer.types.includes(DRAG_TYPE)) return;
          e.preventDefault();
          setDrop(zone(e));
        }}
        onDragLeave={() => setDrop(null)}
        onDrop={(e) => void onDrop(e)}
        className={`group relative flex h-8 items-center gap-1 rounded-lg pr-2 text-[13px] transition-colors ${
          active
            ? 'bg-accent-soft font-medium text-foreground'
            : 'text-foreground/80 hover:bg-default/70 hover:text-foreground'
        } ${drop === 'into' ? 'ring-2 ring-accent' : ''}`}
        style={{ paddingLeft: depth * 16 + 4 }}
        data-testid={`wiki-node-${page.title}`}
      >
        {drop === 'before' && (
          <span className="absolute inset-x-1 top-0 h-0.5 rounded bg-accent" />
        )}
        {page.has_children ? (
          <button
            type="button"
            aria-label={open ? t('collapse') : t('expand')}
            onClick={() => setOpen(!open)}
            className="flex size-5 shrink-0 items-center justify-center rounded-md text-muted hover:bg-default-hover"
          >
            {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
          </button>
        ) : (
          <span className="size-5 shrink-0" />
        )}
        {renaming ? (
          <span className="flex min-w-0 flex-1 items-center gap-1.5">
            <Icon size={14} className="shrink-0 text-muted" />
            <input
              ref={renameRef}
              value={draft}
              maxLength={255}
              aria-label={t('rename')}
              onChange={(e) => setDraft(e.target.value)}
              onFocus={(e) => e.currentTarget.select()}
              onBlur={() => void finishRename(true)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void finishRename(true);
                if (e.key === 'Escape') {
                  setDraft(page.title);
                  void finishRename(false);
                }
              }}
              className="h-6 min-w-0 flex-1 rounded border border-accent bg-surface px-1.5 text-[13px] outline-none"
              data-testid="wiki-node-rename"
            />
          </span>
        ) : (
          <Link
            href={routes.wikiPage(where.spaceKey, page.number, page.title)}
            onClick={onNavigate}
            className="flex min-w-0 flex-1 items-center gap-1.5"
            aria-current={active ? 'page' : undefined}
          >
            <Icon
              size={14}
              className={`shrink-0 ${active ? 'text-accent' : 'text-muted'}`}
            />
            <span className="truncate">{page.title}</span>
            {page.restricted && (
              <Lock
                size={12}
                className="shrink-0 text-muted"
                aria-label={t('restricted')}
              />
            )}
          </Link>
        )}
        {!renaming && (
          <span className="flex shrink-0 items-center opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
            <Dropdown>
              <Dropdown.Trigger
                aria-label={t('addBelow', { title: page.title })}
                className="flex size-6 items-center justify-center rounded-md text-muted hover:bg-default-hover"
                data-testid="wiki-node-add"
              >
                <Plus size={14} />
              </Dropdown.Trigger>
              <Dropdown.Popover>
                <Dropdown.Menu
                  aria-label={t('addBelow', { title: page.title })}
                  onAction={(key) => {
                    setOpen(true);
                    void createPage.create(
                      page.id,
                      key === 'folder' ? 'folder' : 'page',
                    );
                  }}
                >
                  <Dropdown.Item id="page" textValue={t('newPage')}>
                    <FilePlus2 size={14} />
                    {t('newPage')}
                  </Dropdown.Item>
                  <Dropdown.Item id="folder" textValue={t('newFolder')}>
                    <FolderPlus size={14} />
                    {t('newFolder')}
                  </Dropdown.Item>
                </Dropdown.Menu>
              </Dropdown.Popover>
            </Dropdown>
            <Dropdown>
              <Dropdown.Trigger
                aria-label={t('actionsFor', { title: page.title })}
                className="flex size-6 items-center justify-center rounded-md text-muted hover:bg-default-hover"
                data-testid="wiki-node-more"
              >
                <MoreHorizontal size={14} />
              </Dropdown.Trigger>
              <Dropdown.Popover>
                <Dropdown.Menu
                  aria-label={t('actionsFor', { title: page.title })}
                  onAction={(key) => {
                    if (key === 'rename') {
                      setDraft(page.title);
                      setRenaming(true);
                    } else if (key === 'link') void actions.copyLink(brief);
                    else if (key === 'trash')
                      void actions.trash(
                        {
                          ...brief,
                          parent: null,
                        },
                        page.id === current,
                      );
                  }}
                >
                  {[
                    <Dropdown.Item
                      key="rename"
                      id="rename"
                      textValue={t('rename')}
                    >
                      <Pencil size={14} />
                      {t('rename')}
                    </Dropdown.Item>,
                    <Dropdown.Item
                      key="link"
                      id="link"
                      textValue={t('copyLink')}
                    >
                      <Link2 size={14} />
                      {t('copyLink')}
                    </Dropdown.Item>,
                    !isHome && (
                      <Dropdown.Item
                        key="trash"
                        id="trash"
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
          </span>
        )}
      </div>
      {open && page.has_children && (
        <Level
          where={where}
          parentId={page.id}
          depth={depth + 1}
          path={path}
          current={current}
          onNavigate={onNavigate}
        />
      )}
    </li>
  );
}

/** Narrows the tree to the pages and folders whose title contains the text. */
function TitleFilter({
  value,
  onChange,
}: {
  value: string;
  onChange: (v: string) => void;
}) {
  const t = useTranslations('wiki');
  return (
    <label className="relative mb-1 flex h-8 items-center">
      <Search
        size={14}
        className="pointer-events-none absolute left-2.5 text-muted"
      />
      <input
        type="search"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        maxLength={200}
        placeholder={t('filterByTitle')}
        aria-label={t('filterByTitle')}
        className="h-8 w-full rounded-lg border border-separator bg-transparent pr-7 pl-8 text-[13px] outline-none focus:border-accent [&::-webkit-search-cancel-button]:hidden"
        data-testid="wiki-tree-filter"
      />
      {value && (
        <button
          type="button"
          aria-label={t('clearTitleFilter')}
          onClick={() => onChange('')}
          className="absolute right-1.5 flex size-5 items-center justify-center rounded text-muted hover:bg-default-hover"
        >
          <X size={12} />
        </button>
      )}
    </label>
  );
}

/** The matches as a flat list: the tree loads one level at a time, so it cannot be filtered in place. */
function FilterResults({
  where,
  text,
  current,
  onNavigate,
}: {
  where: Where;
  text: string;
  current?: string;
  onNavigate?: () => void;
}) {
  const t = useTranslations('wiki');
  const [debounced, setDebounced] = useState(text);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(text), 200);
    return () => clearTimeout(id);
  }, [text]);
  const q = useSearchWiki(where.workspaceId, {
    title: debounced,
    space_id: where.spaceId,
  });
  const hits = body(q.data);
  if (!hits)
    return q.isPending ? (
      <div className="flex px-3 py-2">
        <Spinner size="sm" aria-label={t('loading')} />
      </div>
    ) : null;
  if (hits.length === 0)
    return <p className="px-3 py-2 text-sm text-muted">{t('noResults')}</p>;
  return (
    <ul aria-label={t('results')} data-testid="wiki-tree-results">
      {hits.map((h) => {
        const Icon = h.kind === 'folder' ? Folder : FileText;
        return (
          <li key={h.id}>
            <Link
              href={routes.wikiPage(where.spaceKey, h.number, h.title)}
              onClick={onNavigate}
              className={`flex h-8 items-center gap-1.5 rounded-lg px-3 text-[13px] hover:bg-default/70 ${
                h.id === current ? 'bg-accent-soft font-medium' : ''
              }`}
            >
              <Icon size={14} className="shrink-0 text-muted" />
              <span className="truncate">{h.title}</span>
            </Link>
          </li>
        );
      })}
    </ul>
  );
}
