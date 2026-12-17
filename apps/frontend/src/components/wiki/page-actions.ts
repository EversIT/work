'use client';

import { toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useRouter } from 'next/navigation';
import { useTranslations } from 'next-intl';
import {
  deleteWikiPage,
  restoreWikiPage,
  updateWikiPage,
} from '../../api/generated/wiki/wiki';
import { errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { refreshWiki } from './wiki-api';

type PageLike = {
  id: string;
  number: number;
  title: string;
  /** Where to go once it is gone: its parent, or the space. */
  parent?: { number: number; title: string } | null;
};

/** Page actions the tree and the folder view share. Each reports a failure as a notice. */
export function usePageActions(spaceId: string, spaceKey: string) {
  const t = useTranslations('wiki');
  const tc = useTranslations('common');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const router = useRouter();
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));

  const rename = async (page: PageLike, title: string) => {
    const next = title.trim();
    if (!next || next === page.title) return true;
    try {
      await updateWikiPage(page.id, { title: next });
      await refreshWiki(qc, spaceId);
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  };

  // Straight to the trash, no question first: the notice offers to take it back.
  const trash = async (page: PageLike, leave = false) => {
    try {
      await deleteWikiPage(page.id);
      await refreshWiki(qc, spaceId);
    } catch (e) {
      fail(e);
      return;
    }
    if (leave)
      router.push(
        page.parent
          ? routes.wikiPage(spaceKey, page.parent.number, page.parent.title)
          : routes.wikiSpace(spaceKey),
      );
    toast(t('movedToTrash', { title: page.title }), {
      timeout: 8000,
      actionProps: {
        children: tc('undo'),
        variant: 'tertiary',
        onPress: async () => {
          await restoreWikiPage(page.id);
          await refreshWiki(qc, spaceId);
        },
      },
    });
  };

  const copyLink = async (page: PageLike) => {
    try {
      await navigator.clipboard.writeText(
        `${window.location.origin}${routes.wikiPage(spaceKey, page.number, page.title)}`,
      );
      toast(t('linkCopied'));
    } catch {
      toast.danger(t('linkNotCopied'));
    }
  };

  return { rename, trash, copyLink };
}
