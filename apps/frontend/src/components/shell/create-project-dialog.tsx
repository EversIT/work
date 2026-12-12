'use client';

import { routes } from '../../lib/routes';
import { Label, Switch, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useTranslations } from 'next-intl';
import { useRouter } from 'next/navigation';
import { useState } from 'react';
import { importBoard, useCreateList } from '../../api/generated/lists/lists';
import type { ImportedBoard } from '../../lib/import/types';
import { BoardImport, toImportBody } from './board-import';
import { createSpace } from '../../api/generated/spaces/spaces';
import { errorKind, serverMessage } from '../../lib/api';
import { useCardTypes } from '../../lib/hooks';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextInput } from '../ui/inputs';
import { useWorkspaceCtx } from './workspace-context';

const NEW_SPACE = '__new';

/**
 * Creates a project in one step, like Jira Cloud. Spaces (the folders projects are grouped in)
 * never have to exist beforehand: with none yet a "General" one is created on the fly, and the
 * "Space" field only appears once there is something to choose.
 */
export function CreateProjectDialog({
  workspaceId,
  onClose,
}: {
  workspaceId: string;
  onClose: () => void;
}) {
  const t = useTranslations('shell');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const router = useRouter();
  const ctx = useWorkspaceCtx();
  const create = useCreateList();
  const cardTypes = useCardTypes(workspaceId);
  const [priv, setPriv] = useState(false);
  const [cardType, setCardType] = useState<string | null>(null);
  const [methodology, setMethodology] = useState<string | null>('kanban');
  const [space, setSpace] = useState<string | null>(
    ctx.spaces[0]?.id ?? NEW_SPACE,
  );
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Start empty, or bring a board over from another tool.
  const [mode, setMode] = useState<'new' | 'import'>('new');
  const [imported, setImported] = useState<ImportedBoard | null>(null);
  const [name, setName] = useState('');
  const ti = useTranslations('boardImport');
  const hasSpaces = ctx.spaces.length > 0;

  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={t('newProject')}
      isPending={pending || create.isPending}
      error={error}
      submitLabel={mode === 'import' ? ti('createAndImport') : t('create')}
      onSubmit={async (f) => {
        setError(null);
        if (mode === 'import' && !imported) {
          setError(ti('chooseFile'));
          return;
        }
        setPending(true);
        try {
          let spaceId = space && space !== NEW_SPACE ? space : null;
          if (!spaceId) {
            const name = hasSpaces
              ? String(f.get('spaceName') ?? '').trim()
              : t('defaultSpace');
            const made = await createSpace(workspaceId, {
              name: name || t('defaultSpace'),
              access_type: 'public',
            });
            spaceId = made.status === 200 ? made.data.id : null;
          }
          if (!spaceId) throw new Error('space');
          const res = await create.mutateAsync({
            id: spaceId,
            data: {
              name: String(f.get('name')),
              access_type: priv ? 'private' : 'public',
              default_card_type_id: cardType,
              // A service desk is a kanban board of its own type: a queue of requests.
              methodology: methodology === 'scrum' ? 'scrum' : 'kanban',
              type:
                methodology === 'service_desk'
                  ? 'service_desk'
                  : 'default_list',
            },
          });
          if (res.status === 200 && mode === 'import' && imported) {
            const done = await importBoard(
              res.data.id,
              await toImportBody(imported, true),
            );
            if (done.status === 200)
              toast.success(ti('imported', { cards: done.data.cards }));
          }
          await qc.invalidateQueries();
          onClose();
          if (res.status === 200)
            router.push(
              routes.project(ctx.workspace?.key_prefix ?? '', res.data.slug),
            );
        } catch (e) {
          setError(serverMessage(e) ?? te(errorKind(e)));
        } finally {
          setPending(false);
        }
      }}
    >
      <fieldset
        className="m-0 grid min-w-0 grid-cols-2 border-0 gap-1 rounded-xl bg-surface-secondary p-1 text-sm"
        aria-label={ti('start')}
      >
        {(['new', 'import'] as const).map((m) => (
          <button
            key={m}
            type="button"
            aria-pressed={mode === m}
            onClick={() => setMode(m)}
            data-testid={`project-start-${m}`}
            className={`rounded-lg px-3 py-2 font-medium transition-colors ${mode === m ? 'bg-surface text-foreground shadow-xs' : 'text-muted hover:text-foreground'}`}
          >
            {ti(m === 'new' ? 'startNew' : 'startImport')}
          </button>
        ))}
      </fieldset>
      {mode === 'import' && (
        <BoardImport
          onBoard={(b) => {
            setImported(b);
            if (b?.name && !name) setName(b.name);
          }}
        />
      )}
      <TextInput
        label={t('projectName')}
        name="name"
        required
        maxLength={100}
        value={name}
        onChange={setName}
      />
      <SimpleSelect
        label={t('template')}
        value={methodology}
        onChange={setMethodology}
        options={[
          { value: 'kanban', label: t('kanban') },
          { value: 'scrum', label: t('scrum') },
          { value: 'service_desk', label: t('serviceDesk') },
        ]}
        testId="list-template"
      />
      {hasSpaces && (
        <SimpleSelect
          label={t('space')}
          value={space}
          onChange={setSpace}
          options={[
            ...ctx.spaces.map((s) => ({ value: s.id, label: s.name })),
            { value: NEW_SPACE, label: t('newSpaceOption') },
          ]}
          testId="project-space"
        />
      )}
      {hasSpaces && space === NEW_SPACE && (
        <TextInput
          label={t('spaceName')}
          name="spaceName"
          required
          maxLength={100}
        />
      )}
      {cardTypes.length > 1 && (
        <SimpleSelect
          label={t('cardType')}
          value={cardType}
          onChange={setCardType}
          options={cardTypes.map((c) => ({ value: c.id, label: c.name }))}
        />
      )}
      <Switch
        className="flex flex-row items-center gap-2"
        isSelected={priv}
        onChange={setPriv}
      >
        <Switch.Control>
          <Switch.Thumb />
        </Switch.Control>
        <Switch.Content>
          <Label>{t('privateList')}</Label>
        </Switch.Content>
      </Switch>
    </FormDialog>
  );
}
