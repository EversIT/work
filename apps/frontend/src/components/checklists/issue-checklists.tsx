'use client';

import { toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Plus } from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  createCardChecklist,
  getListCardChecklistsQueryKey,
  useListCardChecklists,
} from '../../api/generated/checklists/checklists';
import { body, errorKind, serverMessage } from '../../lib/api';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { ChecklistCard, NewChecklist } from './checklist-card';

/** The checklists of an issue, under its description (as Jira's checklist apps put them). */
export function IssueChecklists({
  cardId,
  canWrite,
}: {
  cardId: string;
  canWrite: boolean;
}) {
  const t = useTranslations('checklists');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const lists = body(useListCardChecklists(cardId).data) ?? [];
  const refresh = () =>
    Promise.all([
      qc.invalidateQueries({ queryKey: getListCardChecklistsQueryKey(cardId) }),
      // The count on the board's card, and one's tasks.
      qc.invalidateQueries({ queryKey: ['cards'] }),
      qc.invalidateQueries({ queryKey: ['/api/v1/me/tasks'] }),
    ]);
  if (lists.length === 0 && !canWrite) return null;
  return (
    <section aria-label={t('checklists')} data-testid="issue-checklists">
      <div className="mb-2 flex items-center justify-between">
        <h3 className="text-base font-semibold">{t('checklists')}</h3>
        {canWrite && (
          <NewChecklist
            label={`+ ${t('newChecklist')}`}
            onCreate={async (title) => {
              try {
                await createCardChecklist(cardId, { title });
              } catch (e) {
                toast.danger(serverMessage(e) ?? te(errorKind(e)));
              }
              await refresh();
            }}
          />
        )}
      </div>
      <div className="flex flex-col gap-3">
        {lists.map((l) => (
          <ChecklistCard
            key={l.id}
            list={l}
            people={ctx.members}
            canWrite={canWrite}
            onChanged={refresh}
          />
        ))}
      </div>
      {lists.length === 0 && (
        <p className="flex items-center gap-1.5 text-sm text-muted">
          <Plus size={14} />
          {t('emptyIssue')}
        </p>
      )}
    </section>
  );
}
