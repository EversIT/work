'use client';

import { Button, Popover } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { LayoutDashboard, Plus, Search, Star } from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { useState, type FormEvent } from 'react';
import {
  createDashboard,
  getListDashboardsQueryKey,
  useListDashboards,
} from '../../api/generated/dashboards/dashboards';
import { useListSavedFilters } from '../../api/generated/query/query';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { NavItem, NavLabel } from '../ui/nav';
import { TextInput } from '../ui/inputs';
import { useSidebarIcons } from './resizable-sidebar';
import { useWorkspaceCtx } from './workspace-context';

/** How many entries of one kind the sidebar lists before it leaves the rest to their page. */
const SHOWN = 8;

const ADD_CLASS =
  'flex size-6 items-center justify-center rounded-md text-muted hover:bg-default hover:text-foreground';

/** The first `SHOWN` entries, and the open one even when it comes later. */
function shown<T extends { id: string }>(all: T[], openId?: string | null) {
  const first = all.slice(0, SHOWN);
  const open = all.find((x) => x.id === openId);
  return open && !first.includes(open) ? [...first, open] : first;
}

type SectionProps = { slug: string; onNavigate?: () => void };

/** The project's dashboards, each with its own entry, and a button to add one. */
export function DashboardNav({ slug, onNavigate }: SectionProps) {
  const t = useTranslations('nav');
  const icons = useSidebarIcons();
  const ctx = useWorkspaceCtx();
  const pathname = usePathname().replace(/\/$/, '');
  const search = useSearchParams();
  const wsKey = ctx.workspace?.key_prefix ?? '';
  const rows = body(useListDashboards(ctx.workspaceId).data) ?? [];
  const home = routes.dashboards(wsKey, slug);
  const onPage = pathname === home;
  const openId = onPage
    ? (rows.find((d) => d.id === search.get('d')) ?? rows[0])?.id
    : null;
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const canEdit = !!role && role !== 'viewer';
  const overview = icons || rows.length === 0 || rows.length > SHOWN;

  return (
    <nav aria-label={t('dashboards')} className="flex flex-col gap-0.5">
      <NavLabel
        action={
          canEdit ? (
            <NewDashboard slug={slug} onNavigate={onNavigate} />
          ) : undefined
        }
      >
        {t('dashboards')}
      </NavLabel>
      {!icons &&
        shown(rows, openId).map((d) => (
          <NavItem
            key={d.id}
            href={routes.dashboards(wsKey, slug, d.id)}
            active={d.id === openId}
            icon={LayoutDashboard}
            onClick={onNavigate}
            testId={`nav-dashboard-${d.name}`}
          >
            {d.name}
          </NavItem>
        ))}
      {overview && (
        <NavItem
          href={home}
          active={onPage && (icons || rows.length === 0)}
          icon={LayoutDashboard}
          onClick={onNavigate}
          testId="nav-dashboards"
        >
          {rows.length > SHOWN && !icons ? t('allDashboards') : t('dashboards')}
        </NavItem>
      )}
    </nav>
  );
}

/** "+": a name in a popover, no dialog. */
function NewDashboard({ slug, onNavigate }: SectionProps) {
  const t = useTranslations('dashboards');
  const te = useTranslations('errors');
  const ctx = useWorkspaceCtx();
  const router = useRouter();
  const qc = useQueryClient();
  const wsKey = ctx.workspace?.key_prefix ?? '';
  const [open, setOpen] = useState(false);
  const [name, setName] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);

  const create = async (e: FormEvent) => {
    e.preventDefault();
    if (pending || !name.trim()) return;
    setPending(true);
    setError(null);
    try {
      const made = body(
        await createDashboard(ctx.workspaceId, {
          name: name.trim(),
          widgets: [],
        }),
      );
      await qc.invalidateQueries({
        queryKey: getListDashboardsQueryKey(ctx.workspaceId),
      });
      setOpen(false);
      setName('');
      if (made) router.push(routes.dashboards(wsKey, slug, made.id));
      onNavigate?.();
    } catch (err) {
      setError(serverMessage(err) ?? te(errorKind(err)));
    } finally {
      setPending(false);
    }
  };

  return (
    <Popover isOpen={open} onOpenChange={setOpen}>
      <Popover.Trigger
        className={ADD_CLASS}
        aria-label={t('new')}
        data-testid="nav-dashboard-new"
      >
        <Plus size={14} />
      </Popover.Trigger>
      <Popover.Content className="w-64" placement="bottom start">
        <Popover.Dialog aria-label={t('newTitle')}>
          <form className="flex flex-col gap-2" onSubmit={create}>
            <TextInput
              label={t('name')}
              value={name}
              onChange={setName}
              required
              maxLength={100}
              // The popover was opened to type the name.
              // oxlint-disable-next-line jsx-a11y/no-autofocus
              autoFocus
            />
            {error && <p className="text-xs text-danger">{error}</p>}
            <Button size="sm" type="submit" isPending={pending}>
              {t('create')}
            </Button>
          </form>
        </Popover.Dialog>
      </Popover.Content>
    </Popover>
  );
}

/** One's own saved queries and the starred ones; "+" starts a new search. */
export function QueryNav({ slug, onNavigate }: SectionProps) {
  const t = useTranslations('nav');
  const icons = useSidebarIcons();
  const ctx = useWorkspaceCtx();
  const pathname = usePathname().replace(/\/$/, '');
  const search = useSearchParams();
  const wsKey = ctx.workspace?.key_prefix ?? '';
  const projectId = ctx.workspace?.project_id;
  const filters =
    body(
      useListSavedFilters(projectId ?? '', { query: { enabled: !!projectId } })
        .data,
    ) ?? [];
  // Starred ones first.
  const own = filters
    .filter((f) => f.mine || f.favourite)
    .sort((a, b) => Number(b.favourite) - Number(a.favourite));
  const home = routes.boardIssues(wsKey, slug);
  const onPage = pathname === home;
  const openId = onPage ? search.get('filter') : null;
  const listed = icons ? [] : shown(own, openId);

  return (
    <nav aria-label={t('queries')} className="flex flex-col gap-0.5">
      <NavLabel
        action={
          <Link
            href={home}
            onClick={onNavigate}
            className={ADD_CLASS}
            aria-label={t('newQuery')}
            data-testid="nav-query-new"
          >
            <Plus size={14} />
          </Link>
        }
      >
        {t('queries')}
      </NavLabel>
      {listed.map((f) => (
        <NavItem
          key={f.id}
          href={routes.boardIssues(wsKey, slug, f.query, f.id)}
          active={f.id === openId}
          icon={f.favourite ? Star : Search}
          onClick={onNavigate}
          testId={`nav-query-${f.name}`}
        >
          {f.name}
        </NavItem>
      ))}
      <NavItem
        href={home}
        active={onPage && !listed.some((f) => f.id === openId)}
        icon={Search}
        onClick={onNavigate}
        testId="nav-queries"
      >
        {t('allQueries')}
      </NavItem>
    </nav>
  );
}
