'use client';

import { Label, Switch } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useRouter } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import { createWikiSpace } from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { isSpaceKey, suggestKey } from '../../lib/wiki';
import { FormDialog } from '../ui/form-dialog';
import { TextInput } from '../ui/inputs';
import { refreshWiki } from './wiki-api';

export function CreateWikiSpaceDialog({
  workspaceId,
  workspaceKey,
  isOpen,
  onClose,
}: {
  workspaceId: string;
  workspaceKey: string;
  isOpen: boolean;
  onClose: () => void;
}) {
  const t = useTranslations('wiki');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const router = useRouter();
  const [name, setName] = useState('');
  // The key follows the name until it is typed by hand.
  const [key, setKey] = useState<string | null>(null);
  const [priv, setPriv] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const shownKey = key ?? (name.trim() ? suggestKey(name) : '');

  return (
    <FormDialog
      isOpen={isOpen}
      onClose={onClose}
      title={t('newSpace')}
      isPending={pending}
      error={error}
      submitLabel={t('create')}
      onSubmit={async () => {
        setError(null);
        if (!isSpaceKey(shownKey)) {
          setError(t('keyHint'));
          return;
        }
        setPending(true);
        try {
          const created = body(
            await createWikiSpace(workspaceId, {
              key: shownKey,
              name: name.trim(),
              access_type: priv ? 'private' : 'public',
            }),
          );
          await refreshWiki(qc);
          onClose();
          if (created) router.push(routes.wikiSpace(workspaceKey, created.key));
        } catch (e) {
          setError(
            errorKind(e) === 'conflict'
              ? t('keyTaken')
              : (serverMessage(e) ?? te(errorKind(e))),
          );
        } finally {
          setPending(false);
        }
      }}
    >
      <TextInput
        label={t('spaceName')}
        name="name"
        required
        maxLength={100}
        value={name}
        onChange={setName}
      />
      <div>
        <TextInput
          label={t('spaceKey')}
          name="key"
          required
          maxLength={10}
          value={shownKey}
          onChange={(v) => setKey(v.toUpperCase().replace(/[^A-Z0-9]/g, ''))}
        />
        <p className="mt-1 text-xs text-muted">{t('keyHint')}</p>
      </div>
      <Switch
        className="flex flex-row items-center gap-2"
        isSelected={priv}
        onChange={setPriv}
      >
        <Switch.Control>
          <Switch.Thumb />
        </Switch.Control>
        <Switch.Content>
          <Label>{t('privateSpace')}</Label>
        </Switch.Content>
      </Switch>
    </FormDialog>
  );
}
