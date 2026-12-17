'use client';

import { Button, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { ExternalLink, Pencil, Plus, X } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  createShortcut,
  deleteShortcut,
  getListShortcutsQueryKey,
  updateShortcut,
  useListShortcuts,
} from '../../api/generated/shortcuts/shortcuts';
import type { ShortcutOut } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { hostOf } from '../../lib/shortcuts';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { FormDialog } from '../ui/form-dialog';
import { TextInput } from '../ui/inputs';
import { GlowPage } from '../ui/page';
import { Panel } from '../ui/settings';

/** Named links to the places the team works in outside the app, shown in the side navigation. */
export function ShortcutsPage({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('shortcuts');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const rows = body(useListShortcuts(workspaceId).data);
  const [editing, setEditing] = useState<ShortcutOut | 'new' | null>(null);
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const canEdit = role !== 'viewer';
  const refresh = () =>
    qc.invalidateQueries({ queryKey: getListShortcutsQueryKey(workspaceId) });
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-3xl flex-col gap-6 px-6 py-8 md:px-10"
        data-testid="shortcuts-page"
      >
        <header className="flex items-start gap-3">
          <div className="flex-1">
            <h1 className="text-2xl font-bold tracking-tight">{t('title')}</h1>
            <p className="mt-1 text-sm text-muted">{t('intro')}</p>
          </div>
          {canEdit && (
            <Button
              size="sm"
              onPress={() => setEditing('new')}
              data-testid="shortcut-new"
            >
              <Plus size={14} />
              {t('new')}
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
            data-testid="shortcuts-empty"
          >
            {t('empty')}
          </p>
        ) : (
          <Panel testId="shortcuts-list">
            <ul className="divide-y divide-separator">
              {rows.map((s) => (
                <li key={s.id} className="flex items-center gap-3 px-5 py-3">
                  <ExternalLink size={16} className="shrink-0 text-muted" />
                  <a
                    href={s.url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="min-w-0 flex-1"
                  >
                    <span className="block truncate text-sm font-medium hover:underline">
                      {s.name}
                    </span>
                    <span className="block truncate text-xs text-muted">
                      {hostOf(s.url)}
                    </span>
                  </a>
                  {canEdit && (
                    <>
                      <button
                        type="button"
                        aria-label={t('edit', { name: s.name })}
                        className="rounded p-1.5 text-muted hover:bg-default"
                        onClick={() => setEditing(s)}
                      >
                        <Pencil size={14} />
                      </button>
                      <button
                        type="button"
                        aria-label={t('remove', { name: s.name })}
                        className="rounded p-1.5 text-muted hover:bg-default"
                        onClick={async () => {
                          await deleteShortcut(s.id);
                          await refresh();
                        }}
                      >
                        <X size={14} />
                      </button>
                    </>
                  )}
                </li>
              ))}
            </ul>
          </Panel>
        )}
      </div>
      {editing && (
        <ShortcutDialog
          workspaceId={workspaceId}
          shortcut={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
        />
      )}
    </GlowPage>
  );
}

function ShortcutDialog({
  workspaceId,
  shortcut,
  onClose,
}: {
  workspaceId: string;
  shortcut: ShortcutOut | null;
  onClose: () => void;
}) {
  const t = useTranslations('shortcuts');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      size="sm"
      title={shortcut ? t('edit', { name: shortcut.name }) : t('newTitle')}
      submitLabel={shortcut ? undefined : t('create')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setPending(true);
        setError(null);
        try {
          const data = {
            name: String(f.get('name') ?? '').trim(),
            url: String(f.get('url') ?? '').trim(),
          };
          if (shortcut) await updateShortcut(shortcut.id, data);
          else await createShortcut(workspaceId, data);
          await qc.invalidateQueries({
            queryKey: getListShortcutsQueryKey(workspaceId),
          });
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
        defaultValue={shortcut?.name}
        required
        maxLength={60}
      />
      <TextInput
        label={t('url')}
        name="url"
        type="url"
        defaultValue={shortcut?.url}
        placeholder="https://"
        required
        maxLength={2000}
      />
    </FormDialog>
  );
}
