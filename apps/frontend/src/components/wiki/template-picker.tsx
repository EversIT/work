'use client';

import { toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Blocks,
  ClipboardList,
  FilePlus2,
  Gavel,
  LayoutTemplate,
  ListChecks,
  RefreshCcw,
  Route,
  X,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useState, type ReactNode } from 'react';
import type { PageOut } from '../../api/generated/model';
import {
  deleteWikiPageTemplate,
  getGetWikiPageQueryKey,
  getListWikiPageTemplatesQueryKey,
  updateWikiPage,
  useListWikiPageTemplates,
} from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import type { Doc } from '../../lib/rich';
import {
  builtInTemplates,
  type BuiltInTemplate,
} from '../../lib/wiki-templates';
import { confirmAction } from '../ui/confirm-bar';
import { useWorkspaceCtx } from '../shell/workspace-context';

const ICONS: Record<BuiltInTemplate['icon'], typeof Gavel> = {
  notes: ClipboardList,
  decision: Gavel,
  howto: Route,
  retro: RefreshCcw,
  requirements: ListChecks,
  architecture: Blocks,
};

/**
 * How a new page starts: empty, or with a template (the built-in ones and the space's own). It
 * sits where the text will be, so no dialog stands between "new page" and writing.
 */
export function TemplatePicker({
  page,
  onDone,
}: {
  page: PageOut;
  onDone: () => void;
}) {
  const t = useTranslations('wiki');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const own = body(useListWikiPageTemplates(page.space_id).data) ?? [];
  const [busy, setBusy] = useState<string | null>(null);

  const apply = async (id: string, doc: Doc) => {
    setBusy(id);
    try {
      const saved = body(await updateWikiPage(page.id, { body: doc }));
      if (saved)
        qc.setQueryData(getGetWikiPageQueryKey(page.id), {
          status: 200,
          data: saved,
          headers: new Headers(),
        });
      onDone();
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    } finally {
      setBusy(null);
    }
  };

  return (
    <section
      aria-label={t('startWith')}
      className="mt-6 flex flex-col gap-6"
      data-testid="wiki-template-picker"
    >
      <p className="text-sm text-muted">{t('startWith')}</p>
      <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <Card
          icon={<FilePlus2 size={18} />}
          tone="bg-default text-foreground"
          name={t('blankPage')}
          description={t('blankPageDesc')}
          onPick={onDone}
          testId="wiki-template-blank"
        />
        {builtInTemplates(locale).map((tpl) => {
          const Icon = ICONS[tpl.icon];
          return (
            <Card
              key={tpl.id}
              icon={<Icon size={18} />}
              tone="bg-accent-soft text-accent"
              name={tpl.name}
              description={tpl.description}
              busy={busy === tpl.id}
              onPick={() => void apply(tpl.id, tpl.body)}
              testId={`wiki-template-${tpl.id}`}
            />
          );
        })}
      </ul>
      {own.length > 0 && (
        <div className="flex flex-col gap-3">
          <h3 className="text-xs font-semibold uppercase tracking-wider text-muted">
            {t('spaceTemplates')}
          </h3>
          <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {own.map((tpl) => (
              <Card
                key={tpl.id}
                icon={<LayoutTemplate size={18} />}
                tone="bg-warning-soft text-warning"
                name={tpl.name}
                description={tpl.description || tpl.created_by_name || ''}
                busy={busy === tpl.id}
                onPick={() => void apply(tpl.id, tpl.body as unknown as Doc)}
                testId={`wiki-template-${tpl.name}`}
                onRemove={
                  tpl.created_by === ctx.me?.id || page.can_admin
                    ? async () => {
                        if (
                          !(await confirmAction(
                            t('confirmDeleteTemplate', { name: tpl.name }),
                          ))
                        )
                          return;
                        await deleteWikiPageTemplate(tpl.id);
                        await qc.invalidateQueries({
                          queryKey: getListWikiPageTemplatesQueryKey(
                            page.space_id,
                          ),
                        });
                      }
                    : undefined
                }
                removeLabel={t('deleteTemplate')}
              />
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}

function Card({
  icon,
  tone,
  name,
  description,
  onPick,
  busy,
  testId,
  onRemove,
  removeLabel,
}: {
  icon: ReactNode;
  tone: string;
  name: string;
  description: string;
  onPick: () => void;
  busy?: boolean;
  testId?: string;
  onRemove?: () => void;
  removeLabel?: string;
}) {
  return (
    <li className="group relative">
      <button
        type="button"
        onClick={onPick}
        disabled={busy}
        className="flex h-full w-full items-start gap-3 rounded-2xl border border-separator bg-surface p-3.5 text-left shadow-xs transition hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-md disabled:opacity-60"
        data-testid={testId}
      >
        <span
          className={`flex size-9 shrink-0 items-center justify-center rounded-xl ${tone}`}
        >
          {icon}
        </span>
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="truncate text-sm font-semibold text-foreground">
            {name}
          </span>
          <span className="line-clamp-2 text-xs text-muted">{description}</span>
        </span>
      </button>
      {onRemove && (
        <button
          type="button"
          aria-label={removeLabel}
          onClick={onRemove}
          className="absolute top-2 right-2 rounded-md p-1 text-muted opacity-0 transition group-hover:opacity-100 hover:bg-default hover:text-danger focus-visible:opacity-100"
        >
          <X size={14} />
        </button>
      )}
    </li>
  );
}
