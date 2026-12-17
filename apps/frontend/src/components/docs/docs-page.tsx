'use client';

import { Button, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { BookOpen, FileText, Plus, X } from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { useState } from 'react';
import {
  addDoc,
  getListDocsQueryKey,
  removeDoc,
  useListDocs,
} from '../../api/generated/docs/docs';
import { searchWiki, useListWikiSpaces } from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { AsyncPicker } from '../ui/async-picker';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect } from '../ui/inputs';
import { GlowPage } from '../ui/page';
import { Panel } from '../ui/settings';

/**
 * The wiki spaces and pages that belong to the project, one click from its board. A link grants
 * nothing: everybody only sees what they may open in the wiki anyway.
 */
export function DocsPage({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('docs');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const rows = body(useListDocs(workspaceId).data);
  const [adding, setAdding] = useState(false);
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const canEdit = role !== 'viewer';
  const refresh = () =>
    qc.invalidateQueries({ queryKey: getListDocsQueryKey(workspaceId) });
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-3xl flex-col gap-6 px-6 py-8 md:px-10"
        data-testid="docs-page"
      >
        <header className="flex items-start gap-3">
          <div className="flex-1">
            <h1 className="text-2xl font-bold tracking-tight">{t('title')}</h1>
            <p className="mt-1 text-sm text-muted">{t('intro')}</p>
          </div>
          {canEdit && (
            <Button
              size="sm"
              onPress={() => setAdding(true)}
              data-testid="doc-add"
            >
              <Plus size={14} />
              {t('add')}
            </Button>
          )}
        </header>
        {!rows ? (
          <div className="flex justify-center py-16">
            <Spinner />
          </div>
        ) : rows.length === 0 ? (
          <p
            className="rounded-xl border border-dashed border-separator py-14 text-center text-sm text-muted"
            data-testid="docs-empty"
          >
            {t('empty')}
          </p>
        ) : (
          <Panel testId="docs-list">
            <ul className="divide-y divide-separator">
              {rows.map((d) => (
                <li key={d.id} className="flex items-center gap-3 px-5 py-3">
                  {d.page_id ? (
                    <FileText size={16} className="shrink-0 text-muted" />
                  ) : (
                    <BookOpen size={16} className="shrink-0 text-muted" />
                  )}
                  <Link
                    href={
                      d.page_number
                        ? routes.wikiPage(
                            d.space_key,
                            d.page_number,
                            d.page_title ?? undefined,
                          )
                        : routes.wikiSpace(d.space_key)
                    }
                    className="min-w-0 flex-1"
                  >
                    <span className="block truncate text-sm font-medium hover:underline">
                      {d.page_title ?? d.space_name}
                    </span>
                    <span className="block truncate text-xs text-muted">
                      {d.page_id ? d.space_name : t('wholeSpace')} ·{' '}
                      {d.space_key}
                    </span>
                  </Link>
                  {canEdit && (
                    <button
                      type="button"
                      aria-label={t('remove', {
                        name: d.page_title ?? d.space_name,
                      })}
                      className="rounded p-1.5 text-muted hover:bg-default"
                      onClick={async () => {
                        await removeDoc(d.id);
                        await refresh();
                      }}
                    >
                      <X size={14} />
                    </button>
                  )}
                </li>
              ))}
            </ul>
          </Panel>
        )}
      </div>
      {adding && (
        <AddDialog
          workspaceId={workspaceId}
          onClose={() => setAdding(false)}
          onAdded={refresh}
        />
      )}
    </GlowPage>
  );
}

function AddDialog({
  workspaceId,
  onClose,
  onAdded,
}: {
  workspaceId: string;
  onClose: () => void;
  onAdded: () => Promise<unknown>;
}) {
  const t = useTranslations('docs');
  const te = useTranslations('errors');
  const spaces = body(useListWikiSpaces(workspaceId).data) ?? [];
  const [space, setSpace] = useState<string | null>(null);
  const [page, setPage] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const chosen = space ?? spaces[0]?.id ?? null;
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      size="sm"
      title={t('add')}
      submitLabel={t('link')}
      isPending={pending}
      error={error}
      onSubmit={async () => {
        if (!chosen) return setError(t('noSpaces'));
        setPending(true);
        setError(null);
        try {
          const res = await addDoc(workspaceId, {
            space_id: chosen,
            page_id: page[0] ?? null,
          });
          if (res.status === 409)
            throw Object.assign(new Error('conflict'), { status: 409 });
          await onAdded();
          onClose();
        } catch (e) {
          setError(
            errorKind(e) === 'conflict'
              ? t('already')
              : (serverMessage(e) ?? te(errorKind(e))),
          );
        } finally {
          setPending(false);
        }
      }}
    >
      <SimpleSelect
        label={t('space')}
        value={chosen}
        onChange={(v) => {
          setSpace(v);
          setPage([]);
        }}
        options={spaces.map((s) => ({
          value: s.id,
          label: `${s.name} (${s.key})`,
        }))}
        testId="doc-space"
      />
      <div>
        <AsyncPicker
          key={chosen ?? 'none'}
          label={t('page')}
          value={page}
          onChange={(ids) => setPage(ids.slice(-1))}
          queryKey={`docs-${chosen}`}
          search={async (text) =>
            (
              body(
                await searchWiki(workspaceId, {
                  title: text,
                  space_id: chosen ?? undefined,
                }),
              ) ?? []
            )
              .filter((h) => h.kind !== 'folder')
              .map((h) => ({ id: h.id, label: h.title }))
          }
          resolve={async (ids) =>
            (
              body(
                await searchWiki(workspaceId, {
                  title: '',
                  space_id: chosen ?? undefined,
                }),
              ) ?? []
            )
              .filter((h) => ids.includes(h.id))
              .map((h) => ({ id: h.id, label: h.title }))
          }
          testId="doc-page"
        />
        <p className="mt-1 text-xs text-muted">{t('pageHelp')}</p>
      </div>
    </FormDialog>
  );
}
