'use client';

import { Button, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ArrowLeft,
  ChevronDown,
  ChevronRight,
  FileText,
  Lock,
  Newspaper,
  Plus,
  Trash2,
} from 'lucide-react';
import Link from 'next/link';
import { useParams } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useState, type DragEvent } from 'react';
import type { PageBrief } from '../../api/generated/model';
import {
  moveWikiPage,
  useGetWikiPage,
  useListWikiPages,
} from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { CreatePageDialog } from './create-page-dialog';
import { SpaceAvatar } from './space-avatar';
import { refreshWiki, useWikiSpaces } from './wiki-api';

type Where = { workspaceKey: string; spaceKey: string; spaceId: string };

/**
 * The page tree of a wiki space, as in Confluence: it loads one level at a time, opens the way to
 * the page you are on, and pages can be dragged to a new place (onto a page: below it; onto the
 * top edge of a page: before it).
 */
export function WikiSidebar({ onNavigate }: { onNavigate?: () => void }) {
  const t = useTranslations('wiki');
  const ctx = useWorkspaceCtx();
  const params = useParams<{ spaceKey?: string; pageId?: string }>();
  const workspaceKey = ctx.workspace?.key_prefix ?? '';
  const { space } = useWikiSpaces(ctx.workspaceId, params.spaceKey);
  const page = body(
    useGetWikiPage(params.pageId ?? '', {
      query: { enabled: !!params.pageId },
    }).data,
  );
  const [creating, setCreating] = useState(false);
  if (!space)
    return (
      <div className="h-full bg-surface-secondary" data-testid="wiki-sidebar" />
    );
  const where = { workspaceKey, spaceKey: space.key, spaceId: space.id };
  // The way down to the current page stays open.
  const path = new Set([
    ...(page?.ancestors.map((a) => a.id) ?? []),
    ...(page ? [page.id] : []),
  ]);
  return (
    <div
      className="flex h-full flex-col gap-1 bg-surface-secondary/60 px-3 py-4"
      data-testid="wiki-sidebar"
    >
      <Link
        href={routes.wiki()}
        onClick={onNavigate}
        className="flex h-8 items-center gap-2 rounded-lg px-2 text-xs font-medium text-muted hover:bg-default hover:text-foreground"
        data-testid="back-to-wiki"
      >
        <ArrowLeft size={14} />
        {t('allSpaces')}
      </Link>
      <div className="my-2 flex items-center gap-3 rounded-xl border border-border bg-surface p-2.5 shadow-xs">
        <SpaceAvatar spaceKey={space.key} className="size-10 text-xs" />
        <div className="min-w-0 flex-1">
          <p
            className="truncate text-sm font-semibold"
            data-testid="wiki-space-name"
          >
            {space.name}
          </p>
          <p className="text-xs text-muted">
            {space.access_type === 'private' ? t('private') : t('space')}
          </p>
        </div>
      </div>
      <Link
        href={routes.wikiTrash(space.key)}
        onClick={onNavigate}
        className="flex h-8 items-center gap-2 rounded-lg px-2 text-sm text-muted hover:bg-default hover:text-foreground"
        data-testid="wiki-trash-link"
      >
        <Trash2 size={14} />
        {t('trash')}
      </Link>
      <div className="flex items-center justify-between px-2 pt-3 pb-1">
        <p className="text-xs font-semibold uppercase tracking-wider text-muted">{t('pages')}</p>
        <Button
          isIconOnly
          size="sm"
          variant="ghost"
          aria-label={t('newPage')}
          onPress={() => setCreating(true)}
          data-testid="wiki-new-page"
        >
          <Plus size={16} />
        </Button>
      </div>
      <nav
        aria-label={t('pages')}
        className="-mx-1 min-h-0 flex-1 overflow-y-auto"
        data-testid="wiki-tree"
      >
        <Level
          where={where}
          parentId={null}
          depth={0}
          path={path}
          current={params.pageId}
          onNavigate={onNavigate}
        />
      </nav>
      {creating && (
        <CreatePageDialog
          spaceId={space.id}
          spaceKey={space.key}
          isOpen
          onClose={() => setCreating(false)}
        />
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
  const Icon = page.kind === 'blog' ? Newspaper : FileText;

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
        className={`group relative flex h-8 items-center gap-1 rounded-lg pr-2 text-sm transition-colors ${
          active
            ? 'bg-accent-soft font-medium text-accent before:absolute before:inset-y-1.5 before:-left-0.5 before:w-0.5 before:rounded-full before:bg-accent'
            : 'text-foreground/85 hover:bg-default hover:text-foreground'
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
        <Link
          href={routes.wikiPage(where.spaceKey, page.id, page.title)}
          onClick={onNavigate}
          className="flex min-w-0 flex-1 items-center gap-1.5"
          aria-current={active ? 'page' : undefined}
        >
          <Icon size={14} className={`shrink-0 ${active ? 'text-accent' : 'text-muted'}`} />
          <span className="truncate">{page.title}</span>
          {page.restricted && (
            <Lock
              size={12}
              className="shrink-0 text-muted"
              aria-label={t('restricted')}
            />
          )}
        </Link>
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
