'use client';

import { Button, Spinner, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Archive, RotateCcw } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useGetListBySlug } from '../../api/generated/lists/lists';
import {
  getListArchivedIssuesQueryKey,
  useListArchivedIssues,
} from '../../api/generated/lists/lists';
import { restoreCard } from '../../api/generated/cards/cards';
import { body, errorKind, serverMessage } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { invalidateCards } from '../../lib/query';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { GlowPage } from '../ui/page';
import { Panel } from '../ui/settings';

/**
 * The issues put away on a board. They are hidden everywhere else but not gone: restoring one
 * brings it back to its column with its sub-issues.
 */
export function ArchivePage({
  workspaceId,
  slug,
}: {
  workspaceId: string;
  slug: string;
}) {
  const t = useTranslations('archive');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const ctx = useWorkspaceCtx();
  const list = body(useGetListBySlug(workspaceId, slug).data);
  const q = useListArchivedIssues(list?.id ?? '', {
    query: { enabled: !!list },
  });
  const rows = body(q.data);
  const role = ctx.members.find((m) => m.user_id === ctx.me?.id)?.role;
  const canRestore = role !== 'viewer';
  return (
    <GlowPage>
      <div
        className="mx-auto flex w-full max-w-4xl flex-col gap-6 px-6 py-8 md:px-10"
        data-testid="archive-page"
      >
        <header>
          <h1 className="text-2xl font-bold tracking-tight">{t('title')}</h1>
          <p className="mt-1 text-sm text-muted">{t('intro')}</p>
        </header>
        {!rows ? (
          <div className="flex justify-center py-16">
            <Spinner />
          </div>
        ) : rows.length === 0 ? (
          <div
            className="flex flex-col items-center gap-2 rounded-xl border border-dashed border-separator py-14 text-center"
            data-testid="archive-empty"
          >
            <Archive size={22} className="text-muted" />
            <p className="text-sm text-muted">{t('empty')}</p>
          </div>
        ) : (
          <Panel testId="archive-list">
            <ul className="divide-y divide-separator">
              {rows.map((r) => (
                <li
                  key={r.card_id}
                  className="flex items-center gap-3 px-5 py-3"
                  data-testid={`archived-${r.key}`}
                >
                  <span className="w-20 shrink-0 text-xs font-medium text-muted">
                    {r.key}
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium">{r.title}</p>
                    <p className="truncate text-xs text-muted">
                      {t('meta', {
                        stage: r.stage,
                        date: formatDate(r.archived_at, locale, true),
                        who: r.archived_by ?? t('someone'),
                      })}
                    </p>
                  </div>
                  {canRestore && (
                    <Button
                      size="sm"
                      variant="secondary"
                      data-testid={`restore-${r.key}`}
                      onPress={async () => {
                        try {
                          await restoreCard(r.card_id);
                          await invalidateCards(qc);
                          await qc.invalidateQueries({
                            queryKey: getListArchivedIssuesQueryKey(
                              list?.id ?? '',
                            ),
                          });
                          toast.success(t('restored', { key: r.key }));
                        } catch (e) {
                          toast.danger(serverMessage(e) ?? te(errorKind(e)));
                        }
                      }}
                    >
                      <RotateCcw size={14} />
                      {t('restore')}
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          </Panel>
        )}
      </div>
    </GlowPage>
  );
}
