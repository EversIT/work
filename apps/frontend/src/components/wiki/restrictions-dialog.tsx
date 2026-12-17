'use client';

import { Button, Checkbox, Label, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import type { PageOut } from '../../api/generated/model';
import {
  putWikiPageRestrictions,
  useGetWikiPageRestrictions,
} from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { fullName } from '../../lib/format';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { PanelDialog } from '../ui/panel-dialog';
import { refreshWiki } from './wiki-api';

/**
 * Who may see and who may change a page. Nobody ticked means no restriction. A view restriction
 * also hides everything below the page; the person setting it always stays on the list.
 */
export function RestrictionsDialog({
  page,
  onClose,
}: {
  page: PageOut;
  onClose: () => void;
}) {
  const t = useTranslations('wiki');
  const te = useTranslations('errors');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const current = body(useGetWikiPageRestrictions(page.id).data);
  // Until something is ticked, the lists are the stored ones.
  const [viewEdits, setView] = useState<Set<string> | null>(null);
  const [editEdits, setEdit] = useState<Set<string> | null>(null);
  const view = viewEdits ?? (current ? new Set(current.view) : null);
  const edit = editEdits ?? (current ? new Set(current.edit) : null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const toggle = (
    set: Set<string> | null,
    put: (s: Set<string>) => void,
    id: string,
    on: boolean,
  ) => {
    const next = new Set(set);
    if (on) next.add(id);
    else next.delete(id);
    put(next);
  };

  return (
    <PanelDialog
      isOpen
      onClose={onClose}
      title={t('restrictionsTitle', { title: page.title })}
      size="md"
      footer={
        <>
          <Button variant="tertiary" onPress={onClose}>
            {t('cancel')}
          </Button>
          <Button
            isPending={pending}
            isDisabled={!view || !edit}
            data-testid="wiki-restrictions-save"
            onPress={async () => {
              if (!view || !edit) return;
              setPending(true);
              setError(null);
              try {
                await putWikiPageRestrictions(page.id, {
                  view: [...view],
                  edit: [...edit],
                });
                await refreshWiki(qc, page.space_id);
                onClose();
              } catch (e) {
                setError(serverMessage(e) ?? te(errorKind(e)));
              } finally {
                setPending(false);
              }
            }}
          >
            {t('save')}
          </Button>
        </>
      }
    >
      <p className="mb-3 text-sm text-muted">{t('restrictionsHint')}</p>
      {error && <p className="mb-2 text-sm text-danger">{error}</p>}
      {!view || !edit ? (
        <div className="flex justify-center p-6">
          <Spinner aria-label={t('loading')} />
        </div>
      ) : (
        <table className="w-full text-sm" data-testid="wiki-restrictions">
          <thead>
            <tr className="text-left text-xs text-muted">
              <th className="py-1 font-medium">{t('person')}</th>
              <th className="w-24 py-1 text-center font-medium">
                {t('canView')}
              </th>
              <th className="w-24 py-1 text-center font-medium">
                {t('canEdit')}
              </th>
            </tr>
          </thead>
          <tbody>
            {ctx.members.map((m) => (
              <tr key={m.user_id} className="border-t border-separator">
                <td className="py-1.5">{fullName(m)}</td>
                <td className="text-center">
                  <Checkbox
                    aria-label={`${t('canView')}: ${fullName(m)}`}
                    isSelected={view.has(m.user_id)}
                    onChange={(on) => toggle(view, setView, m.user_id, on)}
                    className="justify-center"
                  >
                    <Checkbox.Content>
                      <Checkbox.Control>
                        <Checkbox.Indicator />
                      </Checkbox.Control>
                      <Label className="sr-only">{t('canView')}</Label>
                    </Checkbox.Content>
                  </Checkbox>
                </td>
                <td className="text-center">
                  <Checkbox
                    aria-label={`${t('canEdit')}: ${fullName(m)}`}
                    isSelected={edit.has(m.user_id)}
                    onChange={(on) => toggle(edit, setEdit, m.user_id, on)}
                    className="justify-center"
                  >
                    <Checkbox.Content>
                      <Checkbox.Control>
                        <Checkbox.Indicator />
                      </Checkbox.Control>
                      <Label className="sr-only">{t('canEdit')}</Label>
                    </Checkbox.Content>
                  </Checkbox>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </PanelDialog>
  );
}
