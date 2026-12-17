'use client';

import {
  Button,
  Checkbox,
  Dropdown,
  Label,
  Spinner,
  toast,
} from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ClipboardList,
  Link2,
  MoreHorizontal,
  Pencil,
  Plus,
  Power,
  Trash2,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { usePathname, useRouter, useSearchParams } from 'next/navigation';
import { useState } from 'react';
import { useListFields } from '../../api/generated/fields/fields';
import {
  createForm,
  deleteForm,
  getListFormsQueryKey,
  submitForm,
  updateForm,
  useGetForm,
  useListForms,
} from '../../api/generated/forms/forms';
import { useGetListBySlug } from '../../api/generated/lists/lists';
import type { FormOut, Question } from '../../api/generated/model';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { FieldInput } from '../cards/field-input';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { confirmAction } from '../ui/confirm-bar';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { GlowPage } from '../ui/page';
import { Panel } from '../ui/settings';

/**
 * The intake forms of a board: anybody who can see the board fills one in and an issue is
 * created from the answers. Admins build the forms; `?form=<id>` opens one straight away, which
 * is the link to share.
 */
export function FormsPage({
  workspaceId,
  slug,
}: {
  workspaceId: string;
  slug: string;
}) {
  const t = useTranslations('forms');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const router = useRouter();
  const pathname = usePathname();
  const params = useSearchParams();
  const list = body(useGetListBySlug(workspaceId, slug).data);
  const rows = body(
    useListForms(list?.id ?? '', { query: { enabled: !!list } }).data,
  );
  const [editing, setEditing] = useState<FormOut | 'new' | null>(null);
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const canManage = role === 'admin' || role === 'owner';
  const filling = params.get('form');
  const refresh = () =>
    qc.invalidateQueries({ queryKey: getListFormsQueryKey(list?.id ?? '') });
  const link = (id: string) =>
    `${window.location.origin}${pathname}?form=${id}`;
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-4xl flex-col gap-6 px-6 py-8 md:px-10"
        data-testid="forms-page"
      >
        <header className="flex items-start gap-3">
          <div className="flex-1">
            <h1 className="text-2xl font-bold tracking-tight">{t('title')}</h1>
            <p className="mt-1 text-sm text-muted">{t('intro')}</p>
          </div>
          {canManage && list && (
            <Button
              size="sm"
              onPress={() => setEditing('new')}
              data-testid="form-new"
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
          <div
            className="flex flex-col items-center gap-2 rounded-xl border border-dashed border-separator py-14 text-center"
            data-testid="forms-empty"
          >
            <ClipboardList size={22} className="text-muted" />
            <p className="text-sm text-muted">
              {canManage ? t('emptyAdmin') : t('empty')}
            </p>
          </div>
        ) : (
          <Panel testId="forms-list">
            <ul className="divide-y divide-separator">
              {rows.map((f) => (
                <li
                  key={f.id}
                  className="flex items-center gap-3 px-5 py-3"
                  data-testid={`form-${f.name}`}
                >
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium">
                      {f.name}
                      {!f.enabled && (
                        <span className="ml-2 rounded bg-default px-1.5 py-0.5 text-[11px] font-normal text-muted">
                          {t('off')}
                        </span>
                      )}
                    </p>
                    <p className="truncate text-xs text-muted">
                      {f.intro ||
                        t('questions', { count: f.questions.length + 1 })}
                      {canManage && ` · ${t('sent', { count: f.submissions })}`}
                    </p>
                  </div>
                  <Button
                    size="sm"
                    variant="secondary"
                    isDisabled={!f.enabled}
                    onPress={() => router.push(`${pathname}?form=${f.id}`)}
                    data-testid={`form-open-${f.name}`}
                  >
                    {t('fill')}
                  </Button>
                  {canManage && (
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
                            if (key === 'copy') {
                              await navigator.clipboard?.writeText(link(f.id));
                              toast.success(t('copied'));
                            } else if (key === 'edit') setEditing(f);
                            else if (key === 'toggle') {
                              await updateForm(f.id, { enabled: !f.enabled });
                              await refresh();
                            } else if (key === 'delete') {
                              if (
                                !(await confirmAction(
                                  t('confirmDelete', { name: f.name }),
                                ))
                              )
                                return;
                              await deleteForm(f.id);
                              await refresh();
                            }
                          }}
                        >
                          <Dropdown.Item id="copy" textValue={t('copyLink')}>
                            <span className="flex items-center gap-2">
                              <Link2 size={14} />
                              {t('copyLink')}
                            </span>
                          </Dropdown.Item>
                          <Dropdown.Item id="edit" textValue={t('edit')}>
                            <span className="flex items-center gap-2">
                              <Pencil size={14} />
                              {t('edit')}
                            </span>
                          </Dropdown.Item>
                          <Dropdown.Item id="toggle" textValue={t('toggle')}>
                            <span className="flex items-center gap-2">
                              <Power size={14} />
                              {f.enabled ? t('switchOff') : t('switchOn')}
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
                </li>
              ))}
            </ul>
          </Panel>
        )}
      </div>
      {filling && (
        <FillDialog
          id={filling}
          onClose={() => router.replace(pathname)}
          onDone={() => void refresh()}
        />
      )}
      {editing && list && (
        <FormEditor
          workspaceId={workspaceId}
          listId={list.id}
          defaultType={list.default_card_type_id ?? null}
          form={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
        />
      )}
    </GlowPage>
  );
}

/** The form as the person sending it sees it. */
function FillDialog({
  id,
  onClose,
  onDone,
}: {
  id: string;
  onClose: () => void;
  onDone: () => void;
}) {
  const t = useTranslations('forms');
  const te = useTranslations('errors');
  const ctx = useWorkspaceCtx();
  const view = body(useGetForm(id).data);
  const [values, setValues] = useState<Record<string, unknown>>({});
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [sent, setSent] = useState<string | null>(null);
  const empty = (v: unknown) =>
    v === undefined ||
    v === null ||
    (typeof v === 'string' && !v.trim()) ||
    (Array.isArray(v) && v.length === 0);
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={view?.name ?? t('title')}
      submitLabel={sent ? t('close') : t('send')}
      isPending={pending}
      error={error}
      onSubmit={async () => {
        if (sent) return onClose();
        if (!view) return;
        const missing = view.questions.find(
          (q) => q.required && empty(values[q.field.slug]),
        );
        if (missing) {
          setError(t('required', { name: missing.label }));
          return;
        }
        setError(null);
        setPending(true);
        try {
          const res = await submitForm(id, { answers: values });
          if (res.status !== 200) throw new Error('submit');
          setSent(res.data.key);
          onDone();
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      {!view ? (
        <Spinner />
      ) : sent ? (
        <p className="text-sm" data-testid="form-sent">
          {t('thanks')}{' '}
          <Link
            href={routes.issue(ctx.workspace?.key_prefix ?? '', sent)}
            className="font-medium text-accent hover:underline"
          >
            {sent}
          </Link>
        </p>
      ) : (
        <>
          {view.intro && <p className="text-sm text-muted">{view.intro}</p>}
          {view.questions.map((q) => (
            <div key={q.field.id}>
              <FieldInput
                field={q.field}
                value={values[q.field.slug]}
                members={ctx.members}
                onChange={(v) =>
                  setValues((d) => ({ ...d, [q.field.slug]: v }))
                }
                label={q.required ? `${q.label} *` : q.label}
              />
              {q.help && <p className="mt-1 text-xs text-muted">{q.help}</p>}
            </div>
          ))}
        </>
      )}
    </FormDialog>
  );
}

type Draft = Record<string, { required: boolean; label: string; help: string }>;

/** Build or change a form: its name, the issue type it creates and which fields it asks about. */
function FormEditor({
  workspaceId,
  listId,
  defaultType,
  form,
  onClose,
}: {
  workspaceId: string;
  listId: string;
  defaultType: string | null;
  form: FormOut | null;
  onClose: () => void;
}) {
  const t = useTranslations('forms');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const allFields = body(useListFields(workspaceId).data) ?? [];
  const [type, setType] = useState<string | null>(
    form?.card_type_id ?? defaultType ?? ctx.cardTypes[0]?.id ?? null,
  );
  const [draft, setDraft] = useState<Draft>(() =>
    Object.fromEntries(
      (form?.questions ?? []).map((q: Question) => [
        q.slug,
        { required: !!q.required, label: q.label ?? '', help: q.help ?? '' },
      ]),
    ),
  );
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const fields = allFields.filter(
    (f) => !f.is_title && (f.card_type_id === type || f.card_type_id === null),
  );
  const patch = (slug: string, p: Partial<Draft[string]>) =>
    setDraft((d) => ({ ...d, [slug]: { ...d[slug], ...p } }));
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      size="lg"
      title={form ? t('editTitle', { name: form.name }) : t('newTitle')}
      submitLabel={form ? undefined : t('create')}
      isPending={pending}
      error={error}
      onSubmit={async (f) => {
        setError(null);
        setPending(true);
        try {
          const questions: Question[] = fields
            .filter((x) => draft[x.slug])
            .map((x) => ({
              slug: x.slug,
              required: draft[x.slug].required,
              label: draft[x.slug].label.trim() || null,
              help: draft[x.slug].help.trim() || null,
            }));
          const data = {
            name: String(f.get('name') ?? '').trim(),
            intro: String(f.get('intro') ?? '').trim(),
            card_type_id: type,
            questions,
          };
          if (form) await updateForm(form.id, data);
          else await createForm(listId, data);
          await qc.invalidateQueries({
            queryKey: getListFormsQueryKey(listId),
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
        defaultValue={form?.name}
        required
        maxLength={100}
      />
      <TextInput
        label={t('introLabel')}
        name="intro"
        defaultValue={form?.intro}
        maxLength={2000}
      />
      <SimpleSelect
        label={t('issueType')}
        value={type}
        onChange={(v) => {
          setType(v);
          setDraft({});
        }}
        options={ctx.cardTypes.map((c) => ({ value: c.id, label: c.name }))}
        testId="form-type"
      />
      <div>
        <p className="mb-1 text-sm font-medium">{t('askAbout')}</p>
        <p className="mb-2 text-xs text-muted">{t('askHelp')}</p>
        <ul className="flex flex-col gap-2">
          {fields.map((fl) => {
            const on = !!draft[fl.slug];
            return (
              <li
                key={fl.id}
                className="rounded-lg border border-separator p-2.5"
              >
                <Checkbox
                  isSelected={on}
                  onChange={(v) =>
                    setDraft((d) => {
                      const n = { ...d };
                      if (v)
                        n[fl.slug] = { required: false, label: '', help: '' };
                      else delete n[fl.slug];
                      return n;
                    })
                  }
                >
                  <Checkbox.Content>
                    <Checkbox.Control>
                      <Checkbox.Indicator />
                    </Checkbox.Control>
                    <Label>{fl.name}</Label>
                  </Checkbox.Content>
                </Checkbox>
                {on && (
                  <div className="mt-2 grid gap-2 pl-6 sm:grid-cols-2">
                    <TextInput
                      label={t('label')}
                      value={draft[fl.slug].label}
                      onChange={(v) => patch(fl.slug, { label: v })}
                      placeholder={fl.name}
                      maxLength={300}
                    />
                    <TextInput
                      label={t('help')}
                      value={draft[fl.slug].help}
                      onChange={(v) => patch(fl.slug, { help: v })}
                      maxLength={300}
                    />
                    <Checkbox
                      isSelected={draft[fl.slug].required}
                      onChange={(v) => patch(fl.slug, { required: v })}
                    >
                      <Checkbox.Content>
                        <Checkbox.Control>
                          <Checkbox.Indicator />
                        </Checkbox.Control>
                        <Label>{t('requiredField')}</Label>
                      </Checkbox.Content>
                    </Checkbox>
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      </div>
    </FormDialog>
  );
}
