'use client';

import { toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useRouter } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import { createWikiPage } from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { refreshWiki } from './wiki-api';

/**
 * "New page" without asking for a title first: the page is created at once (below `parentId`) as
 * "Untitled page" and opens for editing with its title selected, so typing names it.
 */
export function useCreatePage(spaceId: string, spaceKey: string) {
  const t = useTranslations('wiki');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const router = useRouter();
  const [pending, setPending] = useState(false);
  const create = async (parentId?: string | null) => {
    if (pending) return;
    setPending(true);
    try {
      const page = body(
        await createWikiPage(spaceId, {
          title: t('untitledPage'),
          parent_id: parentId ?? null,
        }),
      );
      await refreshWiki(qc, spaceId);
      if (page)
        router.push(`${routes.wikiPage(spaceKey, page.number)}?edit=1&new=1`);
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    } finally {
      setPending(false);
    }
  };
  return { create, pending };
}
