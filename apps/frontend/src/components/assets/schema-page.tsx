'use client';

import {
  Button,
  Checkbox,
  Label,
  Spinner,
  Table,
  Tabs,
  toast,
} from '@heroui/react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Box, Plus, Trash2 } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { useMemo, useState } from 'react';
import {
  createAssetAttribute,
  createAssetObject,
  createAssetType,
  deleteAssetAttribute,
  deleteAssetSchema,
  deleteAssetType,
  getListAssetTypesQueryKey,
  queryAssetObjects,
  removeAssetSchemaGrant,
  setAssetSchemaGrant,
  updateAssetSchema,
  useGetAqlCatalog,
  useGetAssetSchemaByKey,
  useListAssetAttributes,
  useListAssetSchemaGrants,
  useListAssetTypes,
} from '../../api/generated/assets/assets';
import type {
  AttributeOut,
  ObjectTypeOut,
  SchemaOut,
} from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { relativeTime } from '../../lib/format';
import { routes } from '../../lib/routes';
import { QueryEditor } from '../query/query-editor';
import { confirmAction } from '../ui/confirm-bar';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextAreaInput, TextInput } from '../ui/inputs';
import { EmptyState, SectionTitle } from '../ui/page';
import { quoted, useAssetProject } from './asset-api';
import { AttributeInput, AttributeValue } from './attribute-field';

const PAGE = 50;
const ATTRIBUTE_TYPES = [
  'text',
  'textarea',
  'number',
  'boolean',
  'date',
  'datetime',
  'url',
  'email',
  'ipaddress',
  'select',
  'status',
  'user',
  'reference',
  'issue',
];

/** Types in tree order with their depth, children below their parent. */
function tree(
  types: ObjectTypeOut[],
): { type: ObjectTypeOut; depth: number }[] {
  const out: { type: ObjectTypeOut; depth: number }[] = [];
  const walk = (parent: string | null, depth: number) => {
    for (const t of types.filter((x) => (x.parent_id ?? null) === parent)) {
      out.push({ type: t, depth });
      walk(t.id, depth + 1);
    }
  };
  walk(null, 0);
  return out;
}

export function SchemaPage({ schemaKey }: { schemaKey: string }) {
  const t = useTranslations('assets');
  const projectId = useAssetProject();
  const schema = body(
    useGetAssetSchemaByKey(projectId ?? '', schemaKey, {
      query: { enabled: !!projectId },
    }).data,
  );
  const [tab, setTab] = useState<string>('objects');
  if (!projectId || !schema)
    return (
      <div className="flex justify-center p-12">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  const admin = schema.role === 'admin';
  return (
    <div className="flex flex-col gap-4 px-6 py-4">
      <nav aria-label="breadcrumb" className="text-xs text-muted">
        <Link href={routes.assets()} className="hover:underline">
          {t('title')}
        </Link>{' '}
        / <span>{schema.name}</span>
      </nav>
      <div className="flex flex-wrap items-center gap-3">
        <span className="rounded bg-surface-secondary px-1.5 py-0.5 font-mono text-sm">
          {schema.key}
        </span>
        <h1
          className="text-2xl font-bold tracking-tight"
          data-testid="schema-title"
        >
          {schema.name}
        </h1>
        <span className="text-xs text-muted">{t(`role.${schema.role}`)}</span>
      </div>
      {admin ? (
        <Tabs selectedKey={tab} onSelectionChange={(k) => setTab(String(k))}>
          <Tabs.ListContainer>
            <Tabs.List aria-label={schema.name}>
              <Tabs.Tab id="objects">
                {t('objects')}
                <Tabs.Indicator />
              </Tabs.Tab>
              <Tabs.Tab id="settings" data-testid="schema-settings-tab">
                {t('schemaSettings')}
                <Tabs.Indicator />
              </Tabs.Tab>
            </Tabs.List>
          </Tabs.ListContainer>
          <Tabs.Panel id="objects">
            <Objects schema={schema} projectId={projectId} />
          </Tabs.Panel>
          <Tabs.Panel id="settings">
            <Settings schema={schema} projectId={projectId} />
          </Tabs.Panel>
        </Tabs>
      ) : (
        <Objects schema={schema} projectId={projectId} />
      )}
    </div>
  );
}

// ---- objects -------------------------------------------------------------------------------------

function Objects({
  schema,
  projectId,
}: {
  schema: SchemaOut;
  projectId: string;
}) {
  const t = useTranslations('assets');
  const te = useTranslations('errors');
  const locale = useLocale();
  const router = useRouter();
  const pathname = usePathname();
  const params = useSearchParams();
  const qc = useQueryClient();
  const types = body(useListAssetTypes(schema.id).data) ?? [];
  const catalog = body(useGetAqlCatalog(projectId).data);
  const users = catalog?.users ?? [];
  const typeId = params.get('type');
  const selected = types.find((x) => x.id === typeId);
  const query =
    params.get('aql') ??
    (selected
      ? `objectType = ${quoted(selected.name)} ORDER BY name`
      : 'ORDER BY name');
  const [edited, setEdited] = useState<{ base: string; text: string } | null>(
    null,
  );
  const draft = edited?.base === query ? edited.text : query;
  const [page, setPage] = useState({ query, start: 0 });
  const start = page.query === query ? page.start : 0;
  const attrs =
    body(
      useListAssetAttributes(selected?.id ?? '', {
        query: { enabled: !!selected },
      }).data,
    ) ?? [];
  const [creating, setCreating] = useState(false);

  const results = useQuery({
    queryKey: ['asset-query', projectId, schema.id, query, start],
    queryFn: async () =>
      body(
        await queryAssetObjects(projectId, {
          query,
          schema_id: schema.id,
          start_at: start,
          limit: PAGE,
        }),
      ),
    placeholderData: (prev) => prev,
    retry: false,
  });
  const go = (next: { aql?: string | null; type?: string | null }) => {
    const p = new URLSearchParams(params.toString());
    for (const [k, v] of Object.entries(next)) {
      if (v) p.set(k, v);
      else p.delete(k);
    }
    setEdited(null);
    router.replace(`${pathname}?${p}`);
  };
  const failure = results.error
    ? (serverMessage(results.error) ?? te(errorKind(results.error)))
    : null;
  const columns = attrs.filter((a) => a.type !== 'textarea').slice(0, 4);
  const columnIds = columns.map((a) => a.id).join(',');
  const canEdit = schema.role !== 'viewer';

  return (
    <div className="flex flex-col gap-6 pt-3 lg:flex-row">
      <aside
        className="flex w-full shrink-0 flex-col gap-1 lg:w-60"
        data-testid="type-tree"
      >
        <SectionTitle count={types.length}>{t('objectTypes')}</SectionTitle>
        <button
          type="button"
          onClick={() => go({ type: null, aql: null })}
          className={`rounded-md px-2 py-1 text-left text-sm ${!typeId ? 'bg-accent-soft' : 'hover:bg-default/60'}`}
        >
          {t('allObjects')}
        </button>
        {tree(types).map(({ type, depth }) => (
          <button
            type="button"
            key={type.id}
            onClick={() => go({ type: type.id, aql: null })}
            style={{ paddingLeft: `${0.5 + depth}rem` }}
            className={`flex items-center justify-between gap-2 rounded-md py-1 pr-2 text-left text-sm ${type.id === typeId ? 'bg-accent-soft' : 'hover:bg-default/60'}`}
            data-testid={`type-${type.name}`}
          >
            <span className="flex min-w-0 items-center gap-1.5">
              <Box size={14} className="shrink-0 text-muted" />
              <span className="truncate">{type.name}</span>
            </span>
            <span className="text-xs text-muted">{type.object_count}</span>
          </button>
        ))}
        {types.length === 0 && (
          <p className="text-xs text-muted">{t('noTypes')}</p>
        )}
      </aside>
      <main className="flex min-w-0 flex-1 flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-lg font-semibold">
            {selected?.name ?? t('allObjects')}
          </h2>
          {selected && canEdit && (
            <Button
              size="sm"
              onPress={() => setCreating(true)}
              data-testid="create-object"
            >
              <Plus size={14} />
              {t('newObject')}
            </Button>
          )}
        </div>
        <QueryEditor
          projectId={projectId}
          language="assets"
          value={draft}
          onChange={(text) => setEdited({ base: query, text })}
          onSubmit={(q) => go({ aql: q.trim() || 'ORDER BY name' })}
          submitLabel={t('search')}
          placeholder={t('aqlPlaceholder')}
          examples={[
            'objectType = Server AND Status = Active',
            '"Operating system" = Linux ORDER BY name',
            'objectType in objectTypeAndChildren(Hardware)',
            'Owner = currentUser()',
            '"Runs on" = IT-12',
            'text ~ "web" AND updated >= -7d',
          ]}
          testId="aql-editor"
        />
        {failure ? (
          <p className="text-sm text-danger" data-testid="aql-error">
            {failure}
          </p>
        ) : !results.data ? (
          <div className="flex justify-center p-8">
            <Spinner aria-label={t('loading')} />
          </div>
        ) : results.data.objects.length === 0 ? (
          <EmptyState testId="no-objects">{t('noObjects')}</EmptyState>
        ) : (
          <>
            <p className="text-sm text-muted" data-testid="object-count">
              {t('count', {
                from: start + 1,
                to: start + results.data.objects.length,
                total: results.data.total,
              })}
            </p>
            <Table>
              <Table.ScrollContainer>
                <Table.Content
                  aria-label={t('objects')}
                  onRowAction={(key) => {
                    const o = results.data?.objects.find((x) => x.id === key);
                    if (o) router.push(routes.assetObject(o.key));
                  }}
                >
                  <Table.Header>
                    <Table.Column id="key">{t('key')}</Table.Column>
                    <Table.Column isRowHeader id="name">
                      {t('name')}
                    </Table.Column>
                    {columns.map((a) => (
                      <Table.Column key={a.id} id={a.id}>
                        {a.name}
                      </Table.Column>
                    ))}
                    <Table.Column id="updated">{t('updated')}</Table.Column>
                  </Table.Header>
                  <Table.Body
                    items={results.data.objects}
                    // The rows are cached per object; they must render again when the columns
                    // change (another type, while the previous objects are still shown).
                    dependencies={[columnIds]}
                  >
                    {(o) => (
                      <Table.Row id={o.id}>
                        <Table.Cell>
                          <Link
                            href={routes.assetObject(o.key)}
                            className="whitespace-nowrap text-accent hover:underline"
                            data-testid={`object-${o.key}`}
                          >
                            {o.key}
                          </Link>
                        </Table.Cell>
                        <Table.Cell>{o.name}</Table.Cell>
                        {columns.map((a) => (
                          <Table.Cell key={a.id}>
                            <AttributeValue
                              attr={a}
                              value={(o.data as Record<string, unknown>)[a.id]}
                              projectId={projectId}
                              users={users}
                            />
                          </Table.Cell>
                        ))}
                        <Table.Cell>
                          <span className="whitespace-nowrap text-xs text-muted">
                            {relativeTime(o.updated_at, locale)}
                          </span>
                        </Table.Cell>
                      </Table.Row>
                    )}
                  </Table.Body>
                </Table.Content>
              </Table.ScrollContainer>
            </Table>
            {results.data.total > PAGE && (
              <div className="flex justify-end gap-2">
                <Button
                  size="sm"
                  variant="tertiary"
                  isDisabled={start === 0}
                  onPress={() =>
                    setPage({ query, start: Math.max(0, start - PAGE) })
                  }
                >
                  {t('previous')}
                </Button>
                <Button
                  size="sm"
                  variant="tertiary"
                  isDisabled={start + PAGE >= results.data.total}
                  onPress={() => setPage({ query, start: start + PAGE })}
                >
                  {t('next')}
                </Button>
              </div>
            )}
          </>
        )}
      </main>
      {selected && (
        <ObjectDialog
          isOpen={creating}
          onClose={() => setCreating(false)}
          title={t('newObjectOf', { type: selected.name })}
          attrs={attrs}
          projectId={projectId}
          users={users}
          onSave={async (name, data) => {
            const o = body(
              await createAssetObject(selected.id, { name, data }),
            );
            await qc.invalidateQueries({
              queryKey: ['asset-query', projectId],
            });
            // The counts in the type tree.
            await qc.invalidateQueries({
              queryKey: getListAssetTypesQueryKey(schema.id),
            });
            setCreating(false);
            toast.success(t('created', { key: o?.key ?? '' }));
          }}
        />
      )}
    </div>
  );
}

/** Name and attributes of a new or changed object. */
export function ObjectDialog({
  isOpen,
  onClose,
  title,
  attrs,
  projectId,
  users,
  initial,
  onSave,
}: {
  isOpen: boolean;
  onClose: () => void;
  title: string;
  attrs: AttributeOut[];
  projectId: string;
  users: { id: string; name: string; email: string }[];
  initial?: { name: string; data: Record<string, unknown> };
  onSave: (name: string, data: Record<string, unknown>) => Promise<void>;
}) {
  const t = useTranslations('assets');
  const te = useTranslations('errors');
  const [name, setName] = useState(initial?.name ?? '');
  const [data, setData] = useState<Record<string, unknown>>(
    initial?.data ?? {},
  );
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen={isOpen}
      onClose={onClose}
      title={title}
      isPending={pending}
      error={error}
      onSubmit={async () => {
        setPending(true);
        setError(null);
        try {
          await onSave(name, data);
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput
        label={t('name')}
        value={name}
        onChange={setName}
        required
        maxLength={255}
      />
      {attrs.map((a) => (
        <AttributeInput
          key={a.id}
          attr={a}
          value={data[a.id]}
          projectId={projectId}
          users={users}
          onChange={(v) => setData((d) => ({ ...d, [a.id]: v }))}
        />
      ))}
    </FormDialog>
  );
}

// ---- settings ------------------------------------------------------------------------------------

function Settings({
  schema,
  projectId,
}: {
  schema: SchemaOut;
  projectId: string;
}) {
  const t = useTranslations('assets');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const router = useRouter();
  const typesQ = useListAssetTypes(schema.id);
  const types = useMemo(() => body(typesQ.data) ?? [], [typesQ.data]);
  const [typeId, setTypeId] = useState<string | null>(null);
  const selected = types.find((x) => x.id === typeId) ?? types[0];
  const attrsQ = useListAssetAttributes(selected?.id ?? '', {
    query: { enabled: !!selected },
  });
  const attrs = body(attrsQ.data) ?? [];
  const grants = body(useListAssetSchemaGrants(schema.id).data) ?? [];
  const catalog = body(useGetAqlCatalog(projectId).data);
  const [newType, setNewType] = useState(false);
  const [newAttr, setNewAttr] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [parent, setParent] = useState<string | null>('__none');
  const [attrType, setAttrType] = useState<string | null>('text');
  const [refType, setRefType] = useState<string | null>(null);
  const [required, setRequired] = useState(false);
  const [multiple, setMultiple] = useState(false);
  const [grantUser, setGrantUser] = useState<string | null>(null);
  const [grantRole, setGrantRole] = useState<string | null>('viewer');

  const fail = (e: unknown) => setError(serverMessage(e) ?? te(errorKind(e)));
  const toastFail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));
  const reload = () =>
    Promise.all([
      typesQ.refetch(),
      // Not refetch(): it would also run while no type is chosen.
      qc.invalidateQueries({
        predicate: (q) =>
          typeof q.queryKey[0] === 'string' &&
          q.queryKey[0].startsWith('/api/v1/assets/types/'),
      }),
      qc.invalidateQueries({
        queryKey: [`/api/v1/projects/${projectId}/assets`],
      }),
      qc.invalidateQueries({
        queryKey: [`/api/v1/assets/schemas/${schema.id}/grants`],
      }),
    ]);

  return (
    <div className="flex flex-col gap-8 pt-3">
      <section className="flex flex-col gap-3">
        <SectionTitle
          count={types.length}
          action={
            <Button
              size="sm"
              onPress={() => {
                setError(null);
                setNewType(true);
              }}
              data-testid="new-type"
            >
              <Plus size={14} />
              {t('newType')}
            </Button>
          }
        >
          {t('objectTypes')}
        </SectionTitle>
        {types.length === 0 ? (
          <EmptyState>{t('noTypes')}</EmptyState>
        ) : (
          <div className="flex flex-col gap-4 lg:flex-row">
            <ul className="flex w-full flex-col gap-0.5 lg:w-60">
              {tree(types).map(({ type, depth }) => (
                <li key={type.id} className="group flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() => setTypeId(type.id)}
                    style={{ paddingLeft: `${0.5 + depth}rem` }}
                    className={`flex-1 rounded-md py-1 pr-2 text-left text-sm ${type.id === selected?.id ? 'bg-accent-soft' : 'hover:bg-default/60'}`}
                    data-testid={`settings-type-${type.name}`}
                  >
                    {type.name}
                  </button>
                  <Button
                    isIconOnly
                    size="sm"
                    variant="ghost"
                    aria-label={t('deleteType', { name: type.name })}
                    className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                    onPress={async () => {
                      if (
                        !(await confirmAction(
                          t('confirmDeleteType', { name: type.name }),
                          { action: t('delete') },
                        ))
                      )
                        return;
                      try {
                        await deleteAssetType(type.id);
                        await reload();
                      } catch (e) {
                        toastFail(e);
                      }
                    }}
                  >
                    <Trash2 size={14} />
                  </Button>
                </li>
              ))}
            </ul>
            {selected && (
              <div className="flex min-w-0 flex-1 flex-col gap-2">
                <div className="flex items-center justify-between">
                  <h3 className="font-semibold">
                    {t('attributesOf', { type: selected.name })}
                  </h3>
                  <Button
                    size="sm"
                    variant="secondary"
                    onPress={() => {
                      setError(null);
                      setNewAttr(true);
                    }}
                    data-testid="new-attribute"
                  >
                    <Plus size={14} />
                    {t('newAttribute')}
                  </Button>
                </div>
                <ul
                  className="flex flex-col divide-y divide-separator rounded-xl border border-border"
                  data-testid="attribute-list"
                >
                  <li className="flex items-center gap-3 px-3 py-2 text-sm text-muted">
                    <span className="flex-1">{t('name')}</span>
                    <span>{t('attrType.text')}</span>
                  </li>
                  {attrs.map((a) => {
                    const inherited = a.object_type_id !== selected.id;
                    return (
                      <li
                        key={a.id}
                        className="flex items-center gap-3 px-3 py-2 text-sm"
                      >
                        <span className="flex-1">
                          {a.name}
                          {a.required && (
                            <span className="text-danger"> *</span>
                          )}
                          {inherited && (
                            <span className="ml-2 text-xs text-muted">
                              {t('inheritedFrom', {
                                type:
                                  types.find((x) => x.id === a.object_type_id)
                                    ?.name ?? '',
                              })}
                            </span>
                          )}
                          {a.options.length > 0 && (
                            <span className="ml-2 text-xs text-muted">
                              {a.options.join(', ')}
                            </span>
                          )}
                          {a.reference_type_id && (
                            <span className="ml-2 text-xs text-muted">
                              →{' '}
                              {types.find((x) => x.id === a.reference_type_id)
                                ?.name ?? t('otherSchema')}
                            </span>
                          )}
                        </span>
                        <span className="text-muted">
                          {t(`attrType.${a.type}`)}
                          {a.multiple ? ` · ${t('multiple')}` : ''}
                        </span>
                        {!inherited && (
                          <Button
                            isIconOnly
                            size="sm"
                            variant="ghost"
                            aria-label={t('deleteAttribute', { name: a.name })}
                            onPress={async () => {
                              if (
                                !(await confirmAction(
                                  t('confirmDeleteAttribute', { name: a.name }),
                                  { action: t('delete') },
                                ))
                              )
                                return;
                              try {
                                await deleteAssetAttribute(a.id);
                                await reload();
                              } catch (e) {
                                toastFail(e);
                              }
                            }}
                          >
                            <Trash2 size={14} />
                          </Button>
                        )}
                      </li>
                    );
                  })}
                </ul>
              </div>
            )}
          </div>
        )}
      </section>

      <section className="flex max-w-2xl flex-col gap-3">
        <SectionTitle>{t('access')}</SectionTitle>
        <SimpleSelect
          label={t('access')}
          value={schema.access_type}
          onChange={async (v) => {
            if (!v) return;
            try {
              await updateAssetSchema(schema.id, { access_type: v });
              await reload();
            } catch (e) {
              toastFail(e);
            }
          }}
          options={[
            { value: 'public', label: t('accessPublic') },
            { value: 'private', label: t('accessPrivate') },
          ]}
        />
        <ul
          className="flex flex-col divide-y divide-separator rounded-xl border border-border"
          data-testid="grant-list"
        >
          {grants.map((g) => (
            <li
              key={g.user_id}
              className="flex items-center gap-3 px-3 py-2 text-sm"
            >
              <span className="flex-1">
                {g.name} <span className="text-xs text-muted">{g.email}</span>
              </span>
              <span className="text-muted">{t(`role.${g.role}`)}</span>
              <Button
                isIconOnly
                size="sm"
                variant="ghost"
                aria-label={t('removeGrant', { name: g.name })}
                onPress={async () => {
                  try {
                    await removeAssetSchemaGrant(schema.id, g.user_id);
                    await reload();
                  } catch (e) {
                    toastFail(e);
                  }
                }}
              >
                <Trash2 size={14} />
              </Button>
            </li>
          ))}
        </ul>
        <div className="flex flex-wrap items-end gap-2">
          <div className="min-w-48 flex-1">
            <SimpleSelect
              label={t('person')}
              value={grantUser}
              onChange={setGrantUser}
              options={(catalog?.users ?? []).map((u) => ({
                value: u.id,
                label: `${u.name} (${u.email})`,
              }))}
              placeholder={t('choose')}
            />
          </div>
          <div className="w-36">
            <SimpleSelect
              label={t('roleLabel')}
              value={grantRole}
              onChange={setGrantRole}
              options={['viewer', 'editor', 'admin'].map((r) => ({
                value: r,
                label: t(`role.${r}`),
              }))}
            />
          </div>
          <Button
            variant="secondary"
            isDisabled={!grantUser || !grantRole}
            onPress={async () => {
              if (!grantUser || !grantRole) return;
              try {
                await setAssetSchemaGrant(schema.id, grantUser, {
                  role: grantRole,
                });
                setGrantUser(null);
                await reload();
              } catch (e) {
                toastFail(e);
              }
            }}
          >
            {t('addGrant')}
          </Button>
        </div>
      </section>

      <section className="flex max-w-2xl flex-col gap-3">
        <SectionTitle>{t('dangerZone')}</SectionTitle>
        <Button
          variant="danger"
          className="self-start"
          onPress={async () => {
            if (
              !(await confirmAction(
                t('confirmDeleteSchema', { name: schema.name }),
                { action: t('delete') },
              ))
            )
              return;
            try {
              await deleteAssetSchema(schema.id);
              await qc.invalidateQueries({
                queryKey: [`/api/v1/projects/${projectId}/assets/schemas`],
              });
              router.push(routes.assets());
            } catch (e) {
              toastFail(e);
            }
          }}
        >
          {t('deleteSchema')}
        </Button>
      </section>

      <FormDialog
        isOpen={newType}
        onClose={() => setNewType(false)}
        title={t('newType')}
        error={error}
        onSubmit={async (data) => {
          try {
            const list = body(
              await createAssetType(schema.id, {
                name: String(data.get('name') ?? ''),
                description: String(data.get('description') ?? ''),
                parent_id: parent && parent !== '__none' ? parent : undefined,
              }),
            );
            await reload();
            setNewType(false);
            const made = list?.find(
              (x) => x.name === String(data.get('name') ?? '').trim(),
            );
            if (made) setTypeId(made.id);
          } catch (e) {
            fail(e);
          }
        }}
      >
        <TextInput name="name" label={t('name')} required maxLength={100} />
        <TextAreaInput
          name="description"
          label={t('description')}
          maxLength={2000}
        />
        <SimpleSelect
          label={t('parentType')}
          value={parent}
          onChange={setParent}
          options={[
            { value: '__none', label: t('noParent') },
            ...types.map((x) => ({ value: x.id, label: x.name })),
          ]}
        />
      </FormDialog>

      <FormDialog
        isOpen={newAttr}
        onClose={() => setNewAttr(false)}
        title={t('newAttribute')}
        error={error}
        onSubmit={async (data) => {
          if (!selected || !attrType) return;
          const options = String(data.get('options') ?? '')
            .split('\n')
            .map((x) => x.trim())
            .filter(Boolean);
          try {
            await createAssetAttribute(selected.id, {
              name: String(data.get('name') ?? ''),
              type: attrType,
              required,
              multiple,
              options: ['select', 'status'].includes(attrType)
                ? options
                : undefined,
              reference_type_id:
                attrType === 'reference' ? (refType ?? undefined) : undefined,
            });
            await reload();
            setNewAttr(false);
            setRequired(false);
            setMultiple(false);
          } catch (e) {
            fail(e);
          }
        }}
      >
        <TextInput name="name" label={t('name')} required maxLength={100} />
        <SimpleSelect
          label={t('attrType.label')}
          value={attrType}
          onChange={setAttrType}
          options={ATTRIBUTE_TYPES.map((x) => ({
            value: x,
            label: t(`attrType.${x}`),
          }))}
          testId="attribute-type"
        />
        {(attrType === 'select' || attrType === 'status') && (
          <TextAreaInput
            name="options"
            label={t('optionsOnePerLine')}
            maxLength={20000}
          />
        )}
        {attrType === 'reference' && (
          <SimpleSelect
            label={t('referenceType')}
            value={refType}
            onChange={setRefType}
            options={types.map((x) => ({ value: x.id, label: x.name }))}
            placeholder={t('anyType')}
          />
        )}
        <Checkbox
          isSelected={required}
          onChange={setRequired}
          className="flex flex-row items-center gap-2"
        >
          <Checkbox.Control>
            <Checkbox.Indicator />
          </Checkbox.Control>
          <Checkbox.Content>
            <Label>{t('required')}</Label>
          </Checkbox.Content>
        </Checkbox>
        {['select', 'user', 'reference', 'issue'].includes(attrType ?? '') && (
          <Checkbox
            isSelected={multiple}
            onChange={setMultiple}
            className="flex flex-row items-center gap-2"
          >
            <Checkbox.Control>
              <Checkbox.Indicator />
            </Checkbox.Control>
            <Checkbox.Content>
              <Label>{t('multipleValues')}</Label>
            </Checkbox.Content>
          </Checkbox>
        )}
      </FormDialog>
    </div>
  );
}
