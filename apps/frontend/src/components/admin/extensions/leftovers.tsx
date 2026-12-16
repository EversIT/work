'use client';

import { Button, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Trash2 } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  deleteExtensionLeftovers,
  getListExtensionLeftoversQueryKey,
  useListExtensionLeftovers,
} from '../../../api/generated/extensions/extensions';
import { body, errorKind, serverMessage } from '../../../lib/api';
import { formatDate } from '../../../lib/format';
import { confirmAction } from '../../ui/confirm-bar';
import { Panel } from '../../ui/settings';
import { kib } from './remove-app';

/**
 * What apps that were removed left in work's storage, because their data was kept. Nothing else would
 * ever delete it. Only shown when there is something.
 */
export function Leftovers() {
  const t = useTranslations('extensions.leftovers');
  const te = useTranslations('errors');
  const locale = useLocale();
  const qc = useQueryClient();
  const list = body(useListExtensionLeftovers().data);
  const [busy, setBusy] = useState<string | null>(null);
  if (!list || list.length === 0) return null;

  const remove = async (extId: string) => {
    const ok = await confirmAction(t('confirm', { id: extId }), {
      action: t('delete'),
    });
    if (!ok) return;
    setBusy(extId);
    try {
      await deleteExtensionLeftovers(extId);
      toast.success(t('deleted', { id: extId }));
      await qc.invalidateQueries({
        queryKey: getListExtensionLeftoversQueryKey(),
      });
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    } finally {
      setBusy(null);
    }
  };

  return (
    <Panel testId="apps-leftovers">
      <Panel.Header>
        <div>
          <Panel.Title>{t('title')}</Panel.Title>
          <Panel.Description>{t('help')}</Panel.Description>
        </div>
      </Panel.Header>
      <ul className="divide-y divide-separator">
        {list.map((l) => (
          <li
            key={l.ext_id}
            className="flex flex-wrap items-center gap-3 px-5 py-3"
            data-testid={`leftover-${l.ext_id}`}
          >
            <div className="min-w-0 flex-1">
              <p className="truncate text-sm font-medium">{l.ext_id}</p>
              <p className="text-xs text-muted">
                {t('what', {
                  count: l.entries,
                  size: kib(l.bytes),
                  date: formatDate(l.last_written, locale),
                })}
              </p>
            </div>
            <Button
              size="sm"
              variant="danger-soft"
              isDisabled={busy === l.ext_id}
              onPress={() => void remove(l.ext_id)}
              data-testid={`leftover-delete-${l.ext_id}`}
            >
              <Trash2 size={14} />
              {t('delete')}
            </Button>
          </li>
        ))}
      </ul>
    </Panel>
  );
}
