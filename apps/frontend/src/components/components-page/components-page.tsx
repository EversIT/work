'use client';

import { Button, Dropdown, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ChevronDown,
  ChevronRight,
  MoreHorizontal,
  Pencil,
  Plus,
  Trash2,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { useState } from 'react';
import type { ComponentOut } from '../../api/generated/model';
import {
  createComponent,
  deleteComponent,
  getListComponentsQueryKey,
  updateComponent,
  useListComponentIssues,
  useListComponents,
} from '../../api/generated/components/components';
import { body, errorKind, serverMessage } from '../../lib/api';
import { fullName } from '../../lib/format';
import { issueTitle } from '../../lib/issue';
import { routes } from '../../lib/routes';
import { UserAvatar } from '../shell/user-avatar';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { confirmAction } from '../ui/confirm-bar';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { GlowPage } from '../ui/page';
import { Panel } from '../ui/settings';

/**
 * The parts of the product issues belong to, each with its lead and how much of it is done. Open
 * one to see its issues.
 */
export function ComponentsPage({ workspaceId }: { workspaceId: string }) {
  const t = useTranslations('components');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const q = useListComponents(workspaceId);
  const rows = body(q.data);
  const [editing, setEditing] = useState<ComponentOut | 'new' | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const canEdit = role !== 'viewer';
  const refresh = () =>
    qc.invalidateQueries({ queryKey: getListComponentsQueryKey(workspaceId) });
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-4xl flex-col gap-6 px-6 py-8 md:px-10"
        data-testid="components-page"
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
              data-testid="component-new"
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
            data-testid="components-empty"
          >
            {t('empty')}
          </p>
        ) : (
          <Panel testId="components-list">
            <ul className="divide-y divide-separator">
              {rows.map((c) => {
                const pct = c.issue_count
                  ? Math.round((c.done_count / c.issue_count) * 100)
                  : 0;
                const isOpen = open === c.id;
                return (
                  <li key={c.id} data-testid={`component-${c.name}`}>
                    <div className="flex items-center gap-3 px-5 py-3">
                      <button
                        type="button"
                        className="flex min-w-0 flex-1 items-center gap-2 text-left"
                        aria-expanded={isOpen}
                        onClick={() => setOpen(isOpen ? null : c.id)}
                      >
                        {isOpen ? (
                          <ChevronDown size={16} className="text-muted" />
                        ) : (
                          <ChevronRight size={16} className="text-muted" />
                        )}
                        <span className="min-w-0">
                          <span className="block truncate text-sm font-medium">
                            {c.name}
                          </span>
                          {c.description && (
                            <span className="block truncate text-xs text-muted">
                              {c.description}
                            </span>
                          )}
                        </span>
                      </button>
                      <span className="hidden w-40 items-center gap-2 text-xs text-muted sm:flex">
                        {c.lead_name ? (
                          <>
                            <UserAvatar
                              user={{
                                first_name: c.lead_name.split(' ')[0],
                                last_name: c.lead_name
                                  .split(' ')
                                  .slice(1)
                                  .join(' '),
                              }}
                            />
                            <span className="truncate">{c.lead_name}</span>
                          </>
                        ) : (
                          t('noLead')
                        )}
                      </span>
                      <span className="w-32 text-right text-xs text-muted">
                        <span className="block">
                          {t('progress', {
                            done: c.done_count,
                            total: c.issue_count,
                          })}
                        </span>
                        <span
                          className="mt-1 block h-1.5 rounded-full bg-muted/20"
                          aria-hidden
                        >
                          <span
                            className="block h-full rounded-full bg-accent"
                            style={{ width: `${pct}%` }}
                          />
                        </span>
                      </span>
                      {canEdit && (
                        <Dropdown>
                          <Dropdown.Trigger
                            className="rounded-md p-1.5 text-muted hover:bg-default"
                            aria-label={t('more')}
                          >
                            <MoreHorizontal size={16} />
                          </Dropdown.Trigger>
                          <Dropdown.Popover>
                            <Dropdown.Menu
                              aria-label={t('more')}
                              onAction={async (key) => {
                                if (key === 'edit') setEditing(c);
                                if (key === 'delete') {
                                  if (
                                    !(await confirmAction(
                                      t('confirmDelete', { name: c.name }),
                                    ))
                                  )
                                    return;
                                  await deleteComponent(c.id);
                                  await refresh();
                                }
                              }}
                            >
                              <Dropdown.Item id="edit" textValue={t('edit')}>
                                <span className="flex items-center gap-2">
                                  <Pencil size={14} />
                                  {t('edit')}
                                </span>
                              </Dropdown.Item>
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
                            </Dropdown.Menu>
                          </Dropdown.Popover>
                        </Dropdown>
                      )}
                    </div>
                    {isOpen && <Issues id={c.id} />}
                  </li>
                );
              })}
            </ul>
          </Panel>
        )}
      </div>
      {editing && (
        <ComponentDialog
          workspaceId={workspaceId}
          component={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
        />
      )}
    </GlowPage>
  );
}

function Issues({ id }: { id: string }) {
  const t = useTranslations('components');
  const ctx = useWorkspaceCtx();
  const data = body(useListComponentIssues(id).data);
  const wsKey = ctx.workspace?.key_prefix ?? '';
  if (!data)
    return (
      <div className="px-12 pb-3">
        <Spinner size="sm" />
      </div>
    );
  if (data.issues.length === 0)
    return <p className="px-12 pb-3 text-xs text-muted">{t('noIssues')}</p>;
  return (
    <ul
      className="bg-surface-secondary/50 px-12 py-2"
      data-testid="component-issues"
    >
      {data.issues.map((c) => (
        <li key={c.id} className="flex items-center gap-2 py-1 text-sm">
          <Link
            href={routes.issue(wsKey, c.key)}
            className="w-20 shrink-0 text-xs font-medium text-muted hover:underline"
          >
            {c.key}
          </Link>
          <span
            className={`truncate ${data.done.includes(c.id) ? 'text-muted line-through' : ''}`}
          >
            {issueTitle(c, ctx.cardTypes)}
          </span>
        </li>
      ))}
    </ul>
  );
}

function ComponentDialog({
  workspaceId,
  component,
  onClose,
}: {
  workspaceId: string;
  component: ComponentOut | null;
  onClose: () => void;
}) {
  const t = useTranslations('components');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const [lead, setLead] = useState<string | null>(component?.lead_id ?? null);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={
        component ? t('editTitle', { name: component.name }) : t('newTitle')
      }
      submitLabel={component ? undefined : t('create')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setError(null);
        setPending(true);
        try {
          const data = {
            name: String(f.get('name') ?? '').trim(),
            description: String(f.get('description') ?? '').trim(),
            lead_id: lead,
            clear_lead: !lead,
          };
          if (component) await updateComponent(component.id, data);
          else await createComponent(workspaceId, data);
          await qc.invalidateQueries({
            queryKey: getListComponentsQueryKey(workspaceId),
          });
          onClose();
        } catch (e) {
          setError(
            errorKind(e) === 'conflict'
              ? t('nameTaken')
              : (serverMessage(e) ?? te(errorKind(e))),
          );
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput
        label={t('name')}
        name="name"
        defaultValue={component?.name}
        required
        maxLength={100}
      />
      <TextInput
        label={t('description')}
        name="description"
        defaultValue={component?.description}
        maxLength={2000}
      />
      <SimpleSelect
        label={t('lead')}
        value={lead ?? '__none'}
        onChange={(v) => setLead(!v || v === '__none' ? null : v)}
        options={[
          { value: '__none', label: t('noLead') },
          ...ctx.members.map((m) => ({ value: m.user_id, label: fullName(m) })),
        ]}
        testId="component-lead"
      />
    </FormDialog>
  );
}
