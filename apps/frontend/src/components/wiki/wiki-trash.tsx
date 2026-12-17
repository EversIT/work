'use client';

import { Button, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { RotateCcw } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import {
  restoreWikiPage,
  useListWikiTrash,
} from '../../api/generated/wiki/wiki';
import { body, errorKind } from '../../lib/api';
import { formatDate } from '../../lib/format';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { refreshWiki, useWikiSpaces } from './wiki-api';

/** Deleted pages of a space; space admins bring them back with everything below them. */
export function WikiTrash({ spaceKey }: { spaceKey: string }) {
  const t = useTranslations('wiki');
  const locale = useLocale();
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const { space } = useWikiSpaces(ctx.workspaceId, spaceKey);
  const q = useListWikiTrash(space?.id ?? '', {
    query: { enabled: !!space, retry: false },
  });
  const items = body(q.data);
  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-4 px-6 py-6 md:px-10">
      <h1 className="text-2xl font-bold text-foreground">{t('trash')}</h1>
      {q.isError ? (
        <p className="text-muted" data-testid="wiki-trash-forbidden">
          {errorKind(q.error) === 'forbidden'
            ? t('trashAdminsOnly')
            : t('failed')}
        </p>
      ) : !items ? (
        <Spinner aria-label={t('loading')} />
      ) : items.length === 0 ? (
        <p className="text-muted">{t('trashEmpty')}</p>
      ) : (
        <ul className="flex flex-col" data-testid="wiki-trash">
          {items.map((p) => (
            <li
              key={p.id}
              className="flex items-center gap-3 border-b border-separator py-2"
            >
              <span className="min-w-0 flex-1 truncate">{p.title}</span>
              <span className="text-xs text-muted">
                {formatDate(p.deleted_at, locale, true)}
              </span>
              <Button
                size="sm"
                variant="secondary"
                onPress={async () => {
                  await restoreWikiPage(p.id);
                  await refreshWiki(qc, space?.id);
                }}
                data-testid={`wiki-restore-${p.title}`}
              >
                <RotateCcw size={14} />
                {t('restore')}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
