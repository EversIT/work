'use client';

import { Button, Input, Label, Spinner, Switch, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Copy, Globe } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import type { PageOut } from '../../api/generated/model';
import {
  disableWikiPageShare,
  enableWikiPageShare,
  getGetWikiPageShareQueryKey,
  useGetWikiPageShare,
} from '../../api/generated/wiki/wiki';
import { body, serverMessage } from '../../lib/api';
import { BASE_PATH, routes } from '../../lib/routes';
import { PanelDialog } from '../ui/panel-dialog';

/** The address anybody can open; the token is the secret of the link. */
export const shareUrl = (token: string) =>
  `${window.location.origin}${BASE_PATH}${routes.sharedPage(token)}`;

/**
 * "Share" of a page, like Confluence Cloud: one switch turns the public link on and off. Anybody
 * with the link reads the published page without an account.
 */
export function SharePanel({
  page,
  onClose,
}: {
  page: PageOut;
  onClose: () => void;
}) {
  const t = useTranslations('wiki');
  const qc = useQueryClient();
  const share = body(useGetWikiPageShare(page.id).data);
  const [pending, setPending] = useState(false);
  const token = share?.token ?? null;

  const set = async (on: boolean) => {
    setPending(true);
    try {
      if (on) await enableWikiPageShare(page.id);
      else await disableWikiPageShare(page.id);
      await qc.invalidateQueries({
        queryKey: getGetWikiPageShareQueryKey(page.id),
      });
    } catch (e) {
      toast.danger(serverMessage(e) ?? t('failed'));
    } finally {
      setPending(false);
    }
  };

  return (
    <PanelDialog
      isOpen
      onClose={onClose}
      title={t('shareTitle', { title: page.title })}
      size="md"
      testId="wiki-share"
      footer={
        <Button variant="tertiary" onPress={onClose}>
          {t('close')}
        </Button>
      }
    >
      {!share ? (
        <div className="flex justify-center py-8">
          <Spinner size="sm" />
        </div>
      ) : (
        <div className="flex flex-col gap-4">
          <div className="flex items-start gap-3 rounded-xl border border-border p-4">
            <Globe size={18} className="mt-0.5 shrink-0 text-muted" />
            <div className="min-w-0 flex-1">
              <Switch
                isSelected={token !== null}
                isDisabled={pending}
                onChange={(v) => void set(v)}
                data-testid="wiki-share-switch"
              >
                <Switch.Content>
                  <Switch.Control>
                    <Switch.Thumb />
                  </Switch.Control>
                  <Label>{t('shareAnyone')}</Label>
                </Switch.Content>
              </Switch>
              <p className="mt-2 text-sm text-muted">
                {token ? t('shareOnHint') : t('shareOffHint')}
              </p>
            </div>
          </div>
          {token && (
            <div className="flex items-center gap-2">
              <Input
                fullWidth
                readOnly
                aria-label={t('shareLink')}
                value={shareUrl(token)}
                onFocus={(e) => e.currentTarget.select()}
                data-testid="wiki-share-link"
              />
              <Button
                variant="secondary"
                onPress={() =>
                  navigator.clipboard
                    ?.writeText(shareUrl(token))
                    .then(() => toast.success(t('shareCopied')))
                }
                data-testid="wiki-share-copy"
              >
                <Copy size={14} />
                {t('shareCopy')}
              </Button>
            </div>
          )}
          <p className="text-xs text-muted">{t('shareScope')}</p>
        </div>
      )}
    </PanelDialog>
  );
}
