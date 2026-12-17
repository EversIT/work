'use client';

import { Label, Radio, RadioGroup, toast } from '@heroui/react';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import { uninstallExtensionApp } from '../../../api/generated/extensions/extensions';
import type { AppOut } from '../../../api/generated/model';
import { errorKind, serverMessage } from '../../../lib/api';
import { FormDialog } from '../../ui/form-dialog';

type Choice = 'keep' | 'delete';

/** Size for people: whole KiB, at least one. */
export const kib = (bytes: number) => Math.max(1, Math.round(bytes / 1024));

/**
 * Removing an app that keeps something: in work's storage, or that wants to hear it goes so it can clean up
 * data of its own. The administrator says what happens to the data. The app's manifest only decides what is
 * chosen to begin with (`dataOnUninstall`); `ask` leaves it to the administrator. Nothing is deleted unless
 * "delete" is chosen here.
 */
export function RemoveApp({
  app,
  onClose,
  onRemoved,
}: {
  app: AppOut;
  onClose: () => void;
  onRemoved: () => Promise<void>;
}) {
  const t = useTranslations('extensions.apps');
  const te = useTranslations('errors');
  const preset =
    app.data_on_uninstall === 'keep' || app.data_on_uninstall === 'delete'
      ? app.data_on_uninstall
      : null;
  const [choice, setChoice] = useState<Choice | null>(preset);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async () => {
    if (!choice) {
      setError(t('chooseData'));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await uninstallExtensionApp(app.id, { delete_data: choice === 'delete' });
      toast.success(t('removed', { name: app.name }));
      await onRemoved();
      onClose();
    } catch (e) {
      setError(serverMessage(e) ?? te(errorKind(e)));
    } finally {
      setBusy(false);
    }
  };

  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={t('removeTitle', { name: app.name })}
      submitLabel={t('remove')}
      isPending={busy}
      error={error}
      danger
      onSubmit={submit}
    >
      <div className="flex flex-col gap-3" data-testid="remove-app">
        <p className="text-sm text-muted">{t('removeHelp')}</p>
        <RadioGroup
          aria-label={t('dataChoice')}
          value={choice ?? ''}
          onChange={(v) => setChoice(v as Choice)}
          className="gap-3"
          data-testid="remove-data-choice"
        >
          {(['keep', 'delete'] as const).map((v) => (
            <Radio
              key={v}
              value={v}
              className="rounded-xl border border-separator transition-colors data-[selected=true]:border-accent data-[selected=true]:bg-accent-soft"
              data-testid={`remove-data-${v}`}
            >
              <Radio.Content className="w-full items-start p-3">
                <Radio.Control>
                  <Radio.Indicator />
                </Radio.Control>
                <span className="flex flex-col gap-1">
                  <Label>{t(v === 'keep' ? 'keepData' : 'deleteData')}</Label>
                  <span className="text-xs text-muted">
                    {t(v === 'keep' ? 'keepDataHelp' : 'deleteDataHelp')}
                  </span>
                </span>
              </Radio.Content>
            </Radio>
          ))}
        </RadioGroup>
        {app.stored_entries > 0 && (
          <p className="text-xs text-muted" data-testid="remove-stored">
            {t('stored', {
              count: app.stored_entries,
              size: kib(app.stored_bytes),
            })}
          </p>
        )}
        {app.tells_on_uninstall && (
          <p className="text-xs text-muted">{t('toldOnRemove')}</p>
        )}
      </div>
    </FormDialog>
  );
}
