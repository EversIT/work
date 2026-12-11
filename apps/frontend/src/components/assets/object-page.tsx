'use client';

import { Button, Spinner, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Pencil, Trash2 } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useState } from 'react';
import {
  deleteAssetObject,
  updateAssetObject,
  useGetAqlCatalog,
  useGetAssetObjectByKey,
  useGetAssetObjectHistory,
} from '../../api/generated/assets/assets';
import type { ReferenceOut } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { relativeTime } from '../../lib/format';
import { routes } from '../../lib/routes';
import { confirmAction } from '../ui/confirm-bar';
import { EmptyState, SectionTitle } from '../ui/page';
import { useAssetProject } from './asset-api';
import { AttributeValue } from './attribute-field';
import { ObjectDialog } from './schema-page';

function References({
  title,
  refs,
  testId,
}: {
  title: string;
  refs: ReferenceOut[];
  testId: string;
}) {
  return (
    <section data-testid={testId}>
      <SectionTitle count={refs.length}>{title}</SectionTitle>
      {refs.length === 0 ? (
        <p className="text-sm text-muted">—</p>
      ) : (
        <ul className="flex flex-col gap-1 text-sm">
          {refs.map((r) => (
            <li
              key={`${r.attribute_id}:${r.id}`}
              className="flex items-center gap-2"
            >
              <span className="w-32 shrink-0 truncate text-muted">
                {r.attribute_name}
              </span>
              <Link
                href={routes.assetObject(r.key)}
                className="text-accent hover:underline"
              >
                {r.key}
              </Link>
              <span className="truncate">{r.name}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** Shows a history value: a short text, or the JSON of a list. */
const shown = (v: unknown) =>
  v === null || v === undefined
    ? '—'
    : typeof v === 'string'
      ? v
      : JSON.stringify(v);

export function ObjectPage({ objectKey }: { objectKey: string }) {
  const t = useTranslations('assets');
  const te = useTranslations('errors');
  const locale = useLocale();
  const router = useRouter();
  const qc = useQueryClient();
  const projectId = useAssetProject();
  const detailQ = useGetAssetObjectByKey(projectId ?? '', objectKey, {
    query: { enabled: !!projectId },
  });
  const d = body(detailQ.data);
  const history =
    body(
      useGetAssetObjectHistory(d?.object.id ?? '', { query: { enabled: !!d } })
        .data,
    ) ?? [];
  const users =
    body(
      useGetAqlCatalog(projectId ?? '', { query: { enabled: !!projectId } })
        .data,
    )?.users ?? [];
  const [editing, setEditing] = useState(false);

  if (detailQ.isError)
    return (
      <EmptyState testId="object-missing">{t('objectMissing')}</EmptyState>
    );
  if (!projectId || !d)
    return (
      <div className="flex justify-center p-12">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  const o = d.object;
  const data = o.data as Record<string, unknown>;
  const canEdit = d.schema.role !== 'viewer';
  const reload = () =>
    Promise.all([
      detailQ.refetch(),
      qc.invalidateQueries({
        queryKey: [`/api/v1/assets/objects/${o.id}/history`],
      }),
      qc.invalidateQueries({ queryKey: ['asset-query', projectId] }),
    ]);

  return (
    <div className="mx-auto flex w-full max-w-5xl flex-col gap-6 px-6 py-4">
      <nav aria-label="breadcrumb" className="text-xs text-muted">
        <Link href={routes.assets()} className="hover:underline">
          {t('title')}
        </Link>{' '}
        /{' '}
        <Link
          href={routes.assetSchema(d.schema.key)}
          className="hover:underline"
        >
          {d.schema.name}
        </Link>{' '}
        / <span>{d.object_type}</span>
      </nav>
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <p className="font-mono text-sm text-muted" data-testid="object-key">
            {o.key} · {d.object_type}
          </p>
          <h1
            className="text-2xl font-bold tracking-tight"
            data-testid="object-name"
          >
            {o.name}
          </h1>
        </div>
        {canEdit && (
          <div className="flex gap-2">
            <Button
              size="sm"
              variant="secondary"
              onPress={() => setEditing(true)}
              data-testid="edit-object"
            >
              <Pencil size={14} />
              {t('edit')}
            </Button>
            <Button
              size="sm"
              variant="danger"
              onPress={async () => {
                if (
                  !(await confirmAction(
                    t('confirmDeleteObject', { key: o.key }),
                    { action: t('delete') },
                  ))
                )
                  return;
                try {
                  await deleteAssetObject(o.id);
                  await qc.invalidateQueries({
                    queryKey: ['asset-query', projectId],
                  });
                  router.push(routes.assetSchema(d.schema.key));
                } catch (e) {
                  toast.danger(serverMessage(e) ?? te(errorKind(e)));
                }
              }}
            >
              <Trash2 size={14} />
              {t('delete')}
            </Button>
          </div>
        )}
      </header>

      <section>
        <SectionTitle>{t('attributes')}</SectionTitle>
        <dl
          className="grid grid-cols-1 gap-x-6 gap-y-2 rounded-2xl border border-border p-4 sm:grid-cols-[12rem_1fr]"
          data-testid="object-attributes"
        >
          {d.attributes.map((a) => (
            <div key={a.id} className="contents">
              <dt className="text-sm text-muted">{a.name}</dt>
              <dd className="text-sm">
                <AttributeValue
                  attr={a}
                  value={data[a.id]}
                  projectId={projectId}
                  users={users}
                />
              </dd>
            </div>
          ))}
          {d.attributes.length === 0 && (
            <p className="text-sm text-muted">{t('noAttributes')}</p>
          )}
        </dl>
      </section>

      <div className="grid gap-6 md:grid-cols-2">
        <References title={t('outbound')} refs={d.outbound} testId="outbound" />
        <References title={t('inbound')} refs={d.inbound} testId="inbound" />
      </div>

      <section data-testid="linked-issues">
        <SectionTitle count={d.issues.length}>{t('linkedIssues')}</SectionTitle>
        {d.issues.length === 0 ? (
          <p className="text-sm text-muted">{t('noLinkedIssues')}</p>
        ) : (
          <ul className="flex flex-col gap-1 text-sm">
            {d.issues.map((i) => (
              <li key={i.id} className="flex items-center gap-2">
                <Link
                  href={routes.browse(i.key)}
                  className="text-accent hover:underline"
                >
                  {i.key}
                </Link>
                <span className="truncate">{i.title}</span>
                <span className="text-xs text-muted">{i.field_name}</span>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section data-testid="object-history">
        <SectionTitle count={history.length}>{t('history')}</SectionTitle>
        <ul className="flex flex-col gap-1 text-sm">
          {history.map((h) => (
            <li key={h.id} className="flex flex-wrap items-baseline gap-2">
              <span className="text-xs text-muted">
                {relativeTime(h.changed_at, locale)}
              </span>
              <span>{h.changed_by_name ?? t('someone')}</span>
              {h.field === 'created' ? (
                <span>{t('historyCreated')}</span>
              ) : (
                <span>
                  {t('historyChanged', { field: h.field })}{' '}
                  <span className="text-muted line-through">
                    {shown(h.from_value)}
                  </span>{' '}
                  → <span>{shown(h.to_value)}</span>
                </span>
              )}
            </li>
          ))}
        </ul>
      </section>

      {editing && (
        <ObjectDialog
          isOpen
          onClose={() => setEditing(false)}
          title={t('editObject', { key: o.key })}
          attrs={d.attributes}
          projectId={projectId}
          users={users}
          initial={{ name: o.name, data }}
          onSave={async (name, next) => {
            // Cleared values go as null; the rest as they are.
            const patch: Record<string, unknown> = {};
            for (const a of d.attributes) patch[a.id] = next[a.id] ?? null;
            await updateAssetObject(o.id, { name, data: patch });
            await reload();
            setEditing(false);
          }}
        />
      )}
    </div>
  );
}
