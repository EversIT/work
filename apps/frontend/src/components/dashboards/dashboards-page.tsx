'use client';

import { Button, Dropdown, Spinner, toast } from '@heroui/react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  LayoutDashboard,
  MoreHorizontal,
  Pencil,
  Plus,
  Trash2,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { useState } from 'react';
import {
  createDashboard,
  deleteDashboard,
  getListDashboardsQueryKey,
  updateDashboard,
  useListDashboards,
} from '../../api/generated/dashboards/dashboards';
import { useListGoals } from '../../api/generated/goals/goals';
import { issueStats, queryIssues } from '../../api/generated/query/query';
import type { DashboardOut, Widget } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import {
  GROUPS,
  WIDGET_KINDS,
  barShare,
  scopedQuery,
  starterWidgets,
} from '../../lib/dashboards';
import { goalProgress } from '../../lib/goals';
import { issueTitle } from '../../lib/issue';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { confirmAction } from '../ui/confirm-bar';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { GlowPage } from '../ui/page';
import { Panel } from '../ui/settings';

/**
 * Pages of widgets that put a question to the issues in the query language: a count, a breakdown,
 * a short list, the goals. Shared with the whole project; the numbers are asked for when shown.
 */
export function DashboardsPage({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('dashboards');
  const te = useTranslations('errors');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const list = useListDashboards(workspaceId);
  const rows = body(list.data);
  const [starting, setStarting] = useState(false);
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  // The open dashboard is named in the address (`?d=`), so the sidebar can link to it.
  const picked = useSearchParams().get('d');
  const router = useRouter();
  const pathname = usePathname();
  const setPicked = (id: string | null) =>
    router.replace(
      id ? `${pathname}?${new URLSearchParams({ d: id })}` : pathname,
    );
  const [naming, setNaming] = useState<'new' | 'rename' | null>(null);
  const [widget, setWidget] = useState<{
    dashboard: string;
    at: number | null;
    w: Widget;
  } | null>(null);
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const canEdit = !!role && role !== 'viewer';
  const current = rows?.find((d) => d.id === picked) ?? rows?.[0] ?? null;
  const canDelete =
    !!current &&
    (current.owner_id === ctx.me?.id || role === 'admin' || role === 'owner');
  const refresh = () =>
    qc.invalidateQueries({ queryKey: getListDashboardsQueryKey(workspaceId) });
  const save = async (d: DashboardOut, widgets: Widget[]) => {
    await updateDashboard(d.id, { widgets });
    await refresh();
  };
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-6xl flex-col gap-6 px-6 py-8 md:px-10"
        data-testid="dashboards-page"
      >
        <header className="flex flex-wrap items-start gap-3">
          <div className="min-w-0 flex-1">
            <h1 className="text-2xl font-bold tracking-tight">{t('title')}</h1>
            <p className="mt-1 text-sm text-muted">{t('intro')}</p>
          </div>
          {rows && rows.length > 0 && (
            <div className="w-56">
              <SimpleSelect
                label={t('dashboard')}
                value={current?.id ?? null}
                onChange={(v) => setPicked(v)}
                options={rows.map((d) => ({ value: d.id, label: d.name }))}
                testId="dashboard-select"
              />
            </div>
          )}
          {canEdit && (
            <Button
              size="sm"
              variant="secondary"
              onPress={() => setNaming('new')}
              data-testid="dashboard-new"
            >
              <Plus size={14} />
              {t('new')}
            </Button>
          )}
          {canEdit && current && (
            <>
              <Button
                size="sm"
                onPress={() =>
                  setWidget({
                    dashboard: current.id,
                    at: null,
                    w: {
                      id: '',
                      kind: 'count',
                      title: '',
                      query: '',
                      wide: false,
                    },
                  })
                }
                data-testid="widget-new"
              >
                <Plus size={14} />
                {t('addWidget')}
              </Button>
              <Dropdown>
                <Dropdown.Trigger
                  className="rounded-md p-2 text-muted hover:bg-default"
                  aria-label={t('more')}
                >
                  <MoreHorizontal size={16} />
                </Dropdown.Trigger>
                <Dropdown.Popover>
                  <Dropdown.Menu
                    aria-label={t('more')}
                    onAction={async (key) => {
                      if (key === 'rename') setNaming('rename');
                      if (key === 'delete') {
                        if (
                          !(await confirmAction(
                            t('confirmDelete', { name: current.name }),
                          ))
                        )
                          return;
                        try {
                          await deleteDashboard(current.id);
                          setPicked(null);
                          await refresh();
                        } catch (e) {
                          fail(e);
                        }
                      }
                    }}
                  >
                    <Dropdown.Item id="rename" textValue={t('rename')}>
                      <span className="flex items-center gap-2">
                        <Pencil size={14} />
                        {t('rename')}
                      </span>
                    </Dropdown.Item>
                    {canDelete ? (
                      <Dropdown.Item
                        id="delete"
                        textValue={t('delete')}
                        variant="danger"
                      >
                        <span className="flex items-center gap-2">
                          <Trash2 size={14} />
                          {t('delete')}
                        </span>
                      </Dropdown.Item>
                    ) : null}
                  </Dropdown.Menu>
                </Dropdown.Popover>
              </Dropdown>
            </>
          )}
        </header>
        {list.isError ? (
          <p className="text-sm text-danger">
            {serverMessage(list.error) ?? te(errorKind(list.error))}
          </p>
        ) : !rows ? (
          <div className="flex justify-center py-16">
            <Spinner />
          </div>
        ) : !current ? (
          <div
            className="flex flex-col items-center gap-3 rounded-xl border border-dashed border-separator py-14 text-center"
            data-testid="dashboards-empty"
          >
            <LayoutDashboard size={22} className="text-muted" />
            <p className="text-sm text-muted">
              {canEdit ? t('emptyAdmin') : t('empty')}
            </p>
            {canEdit && (
              <Button
                size="sm"
                isPending={starting}
                onPress={async () => {
                  setStarting(true);
                  try {
                    const d = body(
                      await createDashboard(workspaceId, {
                        name: t('starterName'),
                        widgets: starterWidgets({
                          open: t('starter.open'),
                          byStatus: t('starter.byStatus'),
                          byComponent: t('starter.byComponent'),
                          recent: t('starter.recent'),
                          goals: t('starter.goals'),
                        }),
                      }),
                    );
                    await refresh();
                    if (d) setPicked(d.id);
                  } catch (e) {
                    fail(e);
                  } finally {
                    setStarting(false);
                  }
                }}
                data-testid="dashboard-starter"
              >
                {t('starter.create')}
              </Button>
            )}
          </div>
        ) : current.widgets.length === 0 ? (
          <p className="rounded-xl border border-dashed border-separator py-14 text-center text-sm text-muted">
            {t('noWidgets')}
          </p>
        ) : (
          <div className="grid gap-4 md:grid-cols-2" data-testid="widgets">
            {current.widgets.map((w, i) => (
              <section
                key={w.id}
                className={w.wide ? 'md:col-span-2' : undefined}
                data-testid={`widget-${w.title}`}
              >
                <Panel>
                  <div className="flex items-center gap-2 border-b border-separator px-4 py-2.5">
                    <h2 className="min-w-0 flex-1 truncate text-sm font-semibold">
                      {w.title}
                    </h2>
                    {canEdit && (
                      <Dropdown>
                        <Dropdown.Trigger
                          className="rounded-md p-1 text-muted hover:bg-default"
                          aria-label={t('more')}
                        >
                          <MoreHorizontal size={14} />
                        </Dropdown.Trigger>
                        <Dropdown.Popover>
                          <Dropdown.Menu
                            aria-label={t('more')}
                            onAction={async (key) => {
                              if (key === 'edit')
                                setWidget({ dashboard: current.id, at: i, w });
                              if (key === 'remove')
                                await save(
                                  current,
                                  current.widgets.filter((_, j) => j !== i),
                                ).catch(fail);
                            }}
                          >
                            <Dropdown.Item id="edit" textValue={t('edit')}>
                              {t('edit')}
                            </Dropdown.Item>
                            <Dropdown.Item
                              id="remove"
                              textValue={t('remove')}
                              variant="danger"
                            >
                              {t('remove')}
                            </Dropdown.Item>
                          </Dropdown.Menu>
                        </Dropdown.Popover>
                      </Dropdown>
                    )}
                  </div>
                  <div className="p-4">
                    <WidgetBody w={w} />
                  </div>
                </Panel>
              </section>
            ))}
          </div>
        )}
      </div>
      {naming && (
        <NameDialog
          key={naming === 'rename' ? current?.id : 'new'}
          workspaceId={workspaceId}
          dashboard={naming === 'rename' ? current : null}
          onClose={() => setNaming(null)}
          onSaved={(id) => {
            if (id) setPicked(id);
          }}
        />
      )}
      {widget && (
        <WidgetDialog
          key={`${widget.dashboard}:${widget.at}`}
          widget={widget.w}
          isNew={widget.at === null}
          onClose={() => setWidget(null)}
          onSave={async (w) => {
            const target = rows?.find((d) => d.id === widget.dashboard);
            if (!target) return;
            const next = [...target.widgets];
            if (widget.at === null) next.push(w);
            else next[widget.at] = w;
            await save(target, next);
          }}
        />
      )}
    </GlowPage>
  );
}

function WidgetBody({ w }: { w: Widget }) {
  const ctx = useWorkspaceCtx();
  const t = useTranslations('dashboards');
  const projectId = ctx.workspace?.project_id ?? '';
  const wsKey = ctx.workspace?.key_prefix ?? '';
  const query = scopedQuery(w.query ?? '', wsKey);
  const goals = useListGoals(ctx.workspaceId, {
    query: { enabled: w.kind === 'goals' },
  });
  const data = useQuery({
    queryKey: ['widget', projectId, w.kind, query, w.group_by],
    enabled: !!projectId && w.kind !== 'goals',
    queryFn: async () => {
      if (w.kind === 'breakdown')
        return {
          stats: body(
            await issueStats(projectId, {
              query,
              group_by: w.group_by ?? 'status',
            }),
          ),
        };
      const limit = w.kind === 'list' ? 8 : 1;
      return {
        found: body(await queryIssues(projectId, { query, limit })),
      };
    },
  });
  if (w.kind === 'goals') {
    const rows = body(goals.data);
    if (goals.isError)
      return <p className="text-sm text-danger">{t('goalsFailed')}</p>;
    if (!rows) return <Spinner size="sm" />;
    if (rows.length === 0)
      return <p className="text-sm text-muted">{t('noGoals')}</p>;
    return (
      <ul className="flex flex-col gap-3">
        {rows.slice(0, 8).map((g) => (
          <li key={g.id} className="text-sm">
            <div className="flex justify-between gap-2">
              <span className="truncate">{g.name}</span>
              <span className="text-xs text-muted">{goalProgress(g)} %</span>
            </div>
            <div className="mt-1 h-1.5 rounded-full bg-muted/20" aria-hidden>
              <div
                className="h-full rounded-full bg-accent"
                style={{ width: `${goalProgress(g)}%` }}
              />
            </div>
          </li>
        ))}
      </ul>
    );
  }
  if (data.isError) return <p className="text-sm text-danger">{t('failed')}</p>;
  if (!data.data) return <Spinner size="sm" />;
  if (w.kind === 'count')
    return (
      <p className="text-4xl font-bold tabular-nums" data-testid="widget-count">
        {data.data.found?.total ?? 0}
      </p>
    );
  if (w.kind === 'list') {
    const issues = data.data.found?.issues ?? [];
    if (issues.length === 0)
      return <p className="text-sm text-muted">{t('noIssues')}</p>;
    return (
      <ul>
        {issues.map((c) => (
          <li key={c.id} className="flex items-center gap-2 py-1 text-sm">
            <Link
              href={routes.issue(wsKey, c.key)}
              className="w-20 shrink-0 text-xs font-medium text-muted hover:underline"
            >
              {c.key}
            </Link>
            <span className="truncate">{issueTitle(c, ctx.cardTypes)}</span>
          </li>
        ))}
      </ul>
    );
  }
  const buckets = data.data.stats?.buckets ?? [];
  if (buckets.length === 0)
    return <p className="text-sm text-muted">{t('noIssues')}</p>;
  const max = Math.max(...buckets.map((b) => b.count));
  return (
    <ul className="flex flex-col gap-2" data-testid="widget-breakdown">
      {buckets.map((b) => (
        <li key={b.label ?? '__none'} className="text-sm">
          <div className="flex justify-between gap-2">
            <span className="truncate">{b.label ?? t('none')}</span>
            <span className="text-xs tabular-nums text-muted">{b.count}</span>
          </div>
          <div className="mt-1 h-2 rounded-full bg-muted/20" aria-hidden>
            <div
              className="h-full rounded-full bg-accent"
              style={{ width: `${barShare(b.count, max)}%` }}
            />
          </div>
        </li>
      ))}
    </ul>
  );
}

function NameDialog({
  workspaceId,
  dashboard,
  onClose,
  onSaved,
}: {
  workspaceId: string;
  dashboard: DashboardOut | null;
  onClose: () => void;
  onSaved: (id: string | null) => void;
}) {
  const t = useTranslations('dashboards');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      size="sm"
      title={dashboard ? t('rename') : t('newTitle')}
      submitLabel={dashboard ? undefined : t('create')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setPending(true);
        setError(null);
        try {
          const name = String(f.get('name') ?? '').trim();
          let id: string | null = null;
          if (dashboard) await updateDashboard(dashboard.id, { name });
          else
            id =
              body(await createDashboard(workspaceId, { name, widgets: [] }))
                ?.id ?? null;
          await qc.invalidateQueries({
            queryKey: getListDashboardsQueryKey(workspaceId),
          });
          onSaved(id);
          onClose();
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput
        label={t('name')}
        name="name"
        defaultValue={dashboard?.name}
        required
        maxLength={100}
      />
    </FormDialog>
  );
}

function WidgetDialog({
  widget,
  isNew,
  onClose,
  onSave,
}: {
  widget: Widget;
  isNew: boolean;
  onClose: () => void;
  onSave: (w: Widget) => Promise<void>;
}) {
  const t = useTranslations('dashboards');
  const tk = useTranslations('dashboards.kind');
  const tg = useTranslations('dashboards.group');
  const te = useTranslations('errors');
  const [kind, setKind] = useState(widget.kind);
  const [group, setGroup] = useState(widget.group_by ?? 'status');
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={isNew ? t('addWidget') : t('edit')}
      submitLabel={isNew ? t('add') : undefined}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setPending(true);
        setError(null);
        try {
          await onSave({
            ...widget,
            kind,
            title: String(f.get('title') ?? '').trim(),
            query: kind === 'goals' ? '' : String(f.get('query') ?? '').trim(),
            group_by: kind === 'breakdown' ? group : null,
          });
          onClose();
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <SimpleSelect
        label={t('kindLabel')}
        value={kind}
        onChange={(v) => v && setKind(v)}
        options={WIDGET_KINDS.map((k) => ({ value: k, label: tk(k) }))}
        testId="widget-kind"
      />
      <TextInput
        label={t('widgetTitle')}
        name="title"
        defaultValue={widget.title}
        required
        maxLength={100}
      />
      {kind !== 'goals' && (
        <TextInput
          label={t('query')}
          name="query"
          defaultValue={widget.query}
          placeholder="statusCategory != Done AND component = API"
          maxLength={2000}
        />
      )}
      {kind === 'breakdown' && (
        <SimpleSelect
          label={t('groupBy')}
          value={group}
          onChange={(v) => v && setGroup(v)}
          options={GROUPS.map((g) => ({ value: g, label: tg(g) }))}
          testId="widget-group"
        />
      )}
    </FormDialog>
  );
}
