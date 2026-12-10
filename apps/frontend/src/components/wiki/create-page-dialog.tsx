'use client';

import { useQueryClient } from '@tanstack/react-query';
import { useRouter } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import { createWikiPage } from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { FormDialog } from '../ui/form-dialog';
import { TextInput } from '../ui/inputs';
import { refreshWiki } from './wiki-api';

/** Asks for a title, creates the page (below `parentId`) and opens it for editing. */
export function CreatePageDialog({
  workspaceKey,
  spaceId,
  spaceKey,
  parentId,
  isOpen,
  onClose,
}: {
  workspaceKey: string;
  spaceId: string;
  spaceKey: string;
  parentId?: string | null;
  isOpen: boolean;
  onClose: () => void;
}) {
  const t = useTranslations('wiki');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const router = useRouter();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  return (
    <FormDialog
      isOpen={isOpen}
      onClose={onClose}
      title={parentId ? t('newChildPage') : t('newPage')}
      isPending={pending}
      error={error}
      submitLabel={t('create')}
      onSubmit={async (f) => {
        setError(null);
        setPending(true);
        try {
          const page = body(
            await createWikiPage(spaceId, {
              title: String(f.get('title')).trim(),
              parent_id: parentId ?? null,
            }),
          );
          await refreshWiki(qc, spaceId);
          onClose();
          if (page)
            router.push(
              `${routes.wikiPage(workspaceKey, spaceKey, page.id)}?edit=1`,
            );
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput label={t('pageTitle')} name="title" required maxLength={255} />
    </FormDialog>
  );
}
