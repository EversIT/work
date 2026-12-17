'use client';

import {
  Button,
  Label,
  Spinner,
  Switch,
  Table,
  toast,
  Checkbox,
} from '@heroui/react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Plus, Star, Trash2, Users } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { useState } from 'react';
import {
  createSavedFilter,
  deleteSavedFilter,
  favouriteSavedFilter,
  getListSavedFiltersQueryKey,
  queryIssues,
  unfavouriteSavedFilter,
  updateSavedFilter,
  useListSavedFilters,
} from '../../api/generated/query/query';
import type {
  CardOut,
  QueryCatalogOut,
  SavedFilterOut,
} from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { asStrings } from '../../lib/cards';
import { relativeTime } from '../../lib/format';
import { routes } from '../../lib/routes';
import {
  IssueTypeIcon,
  Lozenge,
  PriorityIcon,
  statusColor,
} from '../issue/issue-ui';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { confirmAction } from '../ui/confirm-bar';
import { FormDialog } from '../ui/form-dialog';
import { TextAreaInput, TextInput } from '../ui/inputs';
import { EmptyState, SectionTitle } from '../ui/page';
import { QueryEditor, useQueryCatalog } from './query-editor';

const PAGE = 50;

/** The parameter the query travels in (`/issues/?jql=...`). */
export const QUERY_PARAM = 'jql';

/**
 * Issue search: a query over every project of the organisation, its
 * results, and the saved filters of the caller and the ones shared with them.
 */
export function IssueSearch() {
  const t = useTranslations('query');
  const te = useTranslations('errors');
  const ctx = useWorkspaceCtx();
  const projectId = ctx.workspace?.project_id;
  const router = useRouter();
  const pathname = usePathname();
  const params = useSearchParams();
  const qc = useQueryClient();
  const catalog = useQueryCatalog(projectId);

  const jql = params.get(QUERY_PARAM);
  const filterId = params.get('filter');
  const filters =
    body(
      useListSavedFilters(projectId ?? '', { query: { enabled: !!projectId } })
        .data,
    ) ?? [];
  const filter = filters.find((f) => f.id === filterId);
  // A link that names only a saved filter runs that filter's query.
  const query = jql ?? filter?.query ?? '';

  // What is typed follows the address until the user edits it.
  const [edited, setEdited] = useState<{ base: string; text: string } | null>(
    null,
  );
  const draft = edited?.base === query ? edited.text : query;
  const setDraft = (text: string) => setEdited({ base: query, text });
  const [pageState, setPageState] = useState({ query, start: 0 });
  const start = pageState.query === query ? pageState.start : 0;
  const [saving, setSaving] = useState(false);
  const [creating, setCreating] = useState(false);

  const results = useQuery({
    queryKey: ['issue-query', projectId, query, start],
    enabled: !!projectId,
    queryFn: async () =>
      body(
        await queryIssues(projectId as string, {
          query,
          start_at: start,
          limit: PAGE,
        }),
      ),
    placeholderData: (prev) => prev,
    retry: false,
  });

  const go = (q: string, id?: string | null) => {
    const p = new URLSearchParams();
    if (q.trim()) p.set(QUERY_PARAM, q.trim());
    if (id) p.set('filter', id);
    router.replace(`${pathname}${p.size ? `?${p}` : ''}`);
  };
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  const reloadFilters = () =>
    qc.invalidateQueries({
      queryKey: getListSavedFiltersQueryKey(projectId ?? ''),
    });

  const save = async (data: FormData) => {
    if (!projectId || creating) return;
    setCreating(true);
    try {
      const created = body(
        await createSavedFilter(projectId, {
          name: String(data.get('name') ?? ''),
          description: String(data.get('description') ?? '') || undefined,
          query: draft,
          shared: data.get('shared') === 'on',
        }),
      );
      await reloadFilters();
      setSaving(false);
      if (created) go(created.query, created.id);
      toast.success(t('saved'));
    } catch (e) {
      fail(e);
    } finally {
      setCreating(false);
    }
  };
  const update = async (patch: { query?: string; shared?: boolean }) => {
    if (!filter) return;
    try {
      await updateSavedFilter(filter.id, patch);
      await reloadFilters();
      if (patch.query !== undefined) go(patch.query, filter.id);
      toast.success(t('saved'));
    } catch (e) {
      fail(e);
    }
  };
  const remove = async (f: SavedFilterOut) => {
    if (
      !(await confirmAction(t('confirmDelete', { name: f.name }), {
        action: t('delete'),
      }))
    )
      return;
    try {
      await deleteSavedFilter(f.id);
      await reloadFilters();
      if (f.id === filterId) go(query);
    } catch (e) {
      fail(e);
    }
  };
  const star = async (f: SavedFilterOut) => {
    try {
      await (f.favourite
        ? unfavouriteSavedFilter(f.id)
        : favouriteSavedFilter(f.id));
      await reloadFilters();
    } catch (e) {
      fail(e);
    }
  };

  const data = results.data;
  const failure = results.error
    ? (serverMessage(results.error) ?? te(errorKind(results.error)))
    : null;
  const changed = !!filter && draft.trim() !== filter.query.trim();

  return (
    <div className="flex flex-col gap-6 px-6 py-4 lg:flex-row">
      <FilterSidebar
        filters={filters}
        activeId={filterId}
        onOpen={(f) => {
          setEdited(null);
          go(f.query, f.id);
        }}
        onNew={() => {
          setEdited(null);
          go('');
        }}
        onStar={star}
        onDelete={remove}
      />
      <main className="flex min-w-0 flex-1 flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h1
              className="text-2xl font-bold tracking-tight text-foreground"
              data-testid="issue-search-title"
            >
              {filter?.name ?? t('title')}
            </h1>
            {filter?.description && (
              <p className="text-sm text-muted">{filter.description}</p>
            )}
            {filter && !filter.mine && (
              <p className="text-xs text-muted">
                {t('sharedBy', { name: filter.owner_name })}
              </p>
            )}
          </div>
          <div className="flex items-center gap-2">
            {filter?.mine && (
              <Switch
                isSelected={filter.shared}
                onChange={(v) => update({ shared: v })}
                data-testid="filter-shared"
              >
                <Switch.Content>
                  <Switch.Control>
                    <Switch.Thumb />
                  </Switch.Control>
                  <Label>{t('shareWithProject')}</Label>
                </Switch.Content>
              </Switch>
            )}
            {filter?.mine && changed && (
              <Button
                size="sm"
                variant="secondary"
                onPress={() => update({ query: draft })}
                data-testid="filter-update"
              >
                {t('save')}
              </Button>
            )}
            <Button
              size="sm"
              variant="tertiary"
              isDisabled={!draft.trim()}
              onPress={() => setSaving(true)}
              data-testid="filter-save-as"
            >
              {t('saveAs')}
            </Button>
          </div>
        </div>
        <QueryEditor
          projectId={projectId}
          value={draft}
          onChange={setDraft}
          onSubmit={(q) =>
            go(q, filter && q.trim() === filter.query.trim() ? filter.id : null)
          }
          submitLabel={t('search')}
        />
        {failure ? (
          <p className="text-sm text-danger" data-testid="issue-search-error">
            {failure}
          </p>
        ) : !data ? (
          <div className="flex justify-center p-8">
            <Spinner aria-label={t('loading')} />
          </div>
        ) : (
          <Results
            issues={data.issues}
            total={data.total}
            start={start}
            catalog={catalog}
            onPage={(s) => setPageState({ query, start: s })}
            busy={results.isFetching}
          />
        )}
      </main>
      <FormDialog
        isOpen={saving}
        onClose={() => setSaving(false)}
        title={t('saveFilter')}
        onSubmit={save}
        isPending={creating}
      >
        <TextInput name="name" label={t('name')} required maxLength={100} />
        <TextAreaInput
          name="description"
          label={t('description')}
          maxLength={1000}
        />
        <Checkbox name="shared" data-testid="filter-shared-new">
          <Checkbox.Content>
            <Checkbox.Control>
              <Checkbox.Indicator />
            </Checkbox.Control>
            <Label>{t('shareWithProject')}</Label>
          </Checkbox.Content>
        </Checkbox>
        <code className="rounded bg-surface-secondary p-2 font-mono text-xs">
          {draft}
        </code>
      </FormDialog>
    </div>
  );
}

function FilterSidebar({
  filters,
  activeId,
  onOpen,
  onNew,
  onStar,
  onDelete,
}: {
  filters: SavedFilterOut[];
  activeId: string | null;
  onOpen: (f: SavedFilterOut) => void;
  onNew: () => void;
  onStar: (f: SavedFilterOut) => void;
  onDelete: (f: SavedFilterOut) => void;
}) {
  const t = useTranslations('query');
  const groups: [string, SavedFilterOut[]][] = [
    [t('favourites'), filters.filter((f) => f.favourite)],
    [t('myFilters'), filters.filter((f) => f.mine && !f.favourite)],
    [t('sharedFilters'), filters.filter((f) => !f.mine && !f.favourite)],
  ];
  return (
    <aside
      className="flex w-full shrink-0 flex-col gap-4 lg:w-60"
      data-testid="filter-sidebar"
    >
      <Button
        size="sm"
        variant="secondary"
        onPress={onNew}
        data-testid="filter-new"
      >
        <Plus size={14} />
        {t('newSearch')}
      </Button>
      {groups.map(([title, list]) =>
        list.length ? (
          <section key={title}>
            <SectionTitle count={list.length}>{title}</SectionTitle>
            <ul className="flex flex-col gap-0.5">
              {list.map((f) => (
                <li
                  key={f.id}
                  className={`group flex items-center gap-1 rounded-md pr-1 ${
                    f.id === activeId ? 'bg-accent-soft' : 'hover:bg-default/60'
                  }`}
                >
                  <button
                    type="button"
                    className="flex min-w-0 flex-1 items-center gap-1.5 px-2 py-1 text-left text-sm"
                    onClick={() => onOpen(f)}
                    data-testid={`filter-${f.name}`}
                  >
                    <span className="truncate">{f.name}</span>
                    {f.shared && (
                      <Users
                        size={12}
                        className="shrink-0 text-muted"
                        aria-label={t('shared')}
                      />
                    )}
                  </button>
                  <Button
                    isIconOnly
                    size="sm"
                    variant="ghost"
                    aria-label={f.favourite ? t('unfavourite') : t('favourite')}
                    aria-pressed={f.favourite}
                    onPress={() => onStar(f)}
                  >
                    <Star
                      size={14}
                      className={
                        f.favourite
                          ? 'fill-amber-400 text-amber-500'
                          : 'text-muted'
                      }
                    />
                  </Button>
                  {f.mine && (
                    <Button
                      isIconOnly
                      size="sm"
                      variant="ghost"
                      className="md:opacity-0 md:group-hover:opacity-100 md:focus-visible:opacity-100"
                      aria-label={t('delete')}
                      onPress={() => onDelete(f)}
                    >
                      <Trash2 size={14} />
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          </section>
        ) : null,
      )}
      {filters.length === 0 && (
        <p className="text-xs text-muted">{t('noFilters')}</p>
      )}
    </aside>
  );
}

function Results({
  issues,
  total,
  start,
  catalog,
  onPage,
  busy,
}: {
  issues: CardOut[];
  total: number;
  start: number;
  catalog?: QueryCatalogOut;
  onPage: (start: number) => void;
  busy: boolean;
}) {
  const t = useTranslations('query');
  const locale = useLocale();
  const router = useRouter();
  if (!issues.length && start === 0)
    return (
      <EmptyState testId="issue-search-empty">{t('noResults')}</EmptyState>
    );
  const typeOf = (c: CardOut) =>
    catalog?.issue_types.find((x) => x.id === c.card_type_id);
  const statusOf = (c: CardOut) =>
    c.lists
      .map((l) => catalog?.statuses.find((s) => s.id === l.list_stage_id))
      .find((s) => !!s);
  const text = (c: CardOut, slug?: string | null) => {
    const v = slug ? c.data[slug] : c.data.title;
    return typeof v === 'string' && v ? v : '—';
  };
  const people = (c: CardOut) => {
    const slug = typeOf(c)?.assignee_field;
    return slug
      ? asStrings(c.data[slug])
          .map((id) => catalog?.users.find((u) => u.id === id)?.name)
          .filter(Boolean)
          .join(', ')
      : '';
  };
  return (
    <div className={`flex flex-col gap-2 ${busy ? 'opacity-70' : ''}`}>
      <p className="text-sm text-muted" data-testid="issue-search-count">
        {t('count', {
          from: start + 1,
          to: start + issues.length,
          total,
        })}
      </p>
      <Table>
        <Table.ScrollContainer>
          <Table.Content
            aria-label={t('results')}
            onRowAction={(key) => {
              const c = issues.find((i) => i.id === key);
              if (c) router.push(routes.browse(c.key));
            }}
          >
            <Table.Header>
              <Table.Column id="type">{t('col.type')}</Table.Column>
              <Table.Column id="key">{t('col.key')}</Table.Column>
              <Table.Column isRowHeader id="summary">
                {t('col.summary')}
              </Table.Column>
              <Table.Column id="status">{t('col.status')}</Table.Column>
              <Table.Column id="assignee">{t('col.assignee')}</Table.Column>
              <Table.Column id="priority">{t('col.priority')}</Table.Column>
              <Table.Column id="updated">{t('col.updated')}</Table.Column>
            </Table.Header>
            <Table.Body items={issues}>
              {(c) => {
                const type = typeOf(c);
                const status = statusOf(c);
                return (
                  <Table.Row id={c.id}>
                    <Table.Cell>
                      <IssueTypeIcon
                        icon={type?.icon}
                        color={type?.color}
                        title={type?.name}
                      />
                    </Table.Cell>
                    <Table.Cell>
                      <Link
                        href={routes.browse(c.key)}
                        className="whitespace-nowrap text-accent hover:underline"
                        data-testid={`result-${c.key}`}
                      >
                        {c.key}
                      </Link>
                    </Table.Cell>
                    <Table.Cell>{text(c, type?.title_field)}</Table.Cell>
                    <Table.Cell>
                      {status && (
                        <Lozenge color={statusColor(status, status.first)}>
                          {status.name}
                        </Lozenge>
                      )}
                    </Table.Cell>
                    <Table.Cell>{people(c)}</Table.Cell>
                    <Table.Cell>
                      <PriorityIcon value={c.data.priority} />
                    </Table.Cell>
                    <Table.Cell>
                      <span className="whitespace-nowrap text-xs text-muted">
                        {relativeTime(c.updated_at, locale)}
                      </span>
                    </Table.Cell>
                  </Table.Row>
                );
              }}
            </Table.Body>
          </Table.Content>
        </Table.ScrollContainer>
      </Table>
      {total > PAGE && (
        <div className="flex items-center justify-end gap-2">
          <Button
            size="sm"
            variant="tertiary"
            isDisabled={start === 0}
            onPress={() => onPage(Math.max(0, start - PAGE))}
          >
            {t('previous')}
          </Button>
          <Button
            size="sm"
            variant="tertiary"
            isDisabled={start + PAGE >= total}
            onPress={() => onPage(start + PAGE)}
            data-testid="issue-search-next"
          >
            {t('next')}
          </Button>
        </div>
      )}
    </div>
  );
}
