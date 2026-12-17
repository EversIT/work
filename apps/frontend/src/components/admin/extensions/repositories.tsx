'use client';

import { Button, Checkbox, Chip, Label, Switch, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { KeyRound, Plus, RefreshCw, Trash2 } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useState } from 'react';
import {
  addExtensionRepository,
  confirmExtensionRepositoryKeys,
  deleteExtensionRepository,
  getExtensionCatalogQueryKey,
  getListExtensionRepositoriesQueryKey,
  previewExtensionRepository,
  refreshExtensionRepository,
  setExtensionRepositoryEnabled,
  useListExtensionRepositories,
} from '../../../api/generated/extensions/extensions';
import type {
  KeyOut,
  PreviewOut,
  RepositoryOut,
} from '../../../api/generated/model';
import { body, errorKind, serverMessage } from '../../../lib/api';
import { formatDate } from '../../../lib/format';
import { confirmAction } from '../../ui/confirm-bar';
import { FormDialog } from '../../ui/form-dialog';
import { TextInput } from '../../ui/inputs';
import { Panel } from '../../ui/settings';

const STATUS_COLOR = {
  ok: 'success',
  key_changed: 'warning',
  error: 'danger',
} as const;

/** The fingerprints of keys, to be compared with what the maintainer publishes elsewhere. */
function Keys({ keys }: { keys: KeyOut[] }) {
  return (
    <ul className="flex flex-col gap-2" data-testid="repo-keys">
      {keys.map((k) => (
        <li key={k.id} className="rounded-lg border border-separator px-3 py-2">
          <p className="text-xs text-muted">{k.id}</p>
          <code
            className="break-all font-mono text-sm text-foreground"
            data-testid="repo-fingerprint"
          >
            {k.fingerprint}
          </code>
        </li>
      ))}
    </ul>
  );
}

/**
 * Where apps come from. Adding a repository means trusting its keys: the administrator reads the
 * fingerprints and confirms them, and a repository that later offers other keys waits for the same
 * confirmation before anything is installed from it.
 */
export function Repositories() {
  const t = useTranslations('extensions');
  const repos = body(useListExtensionRepositories().data);
  const [adding, setAdding] = useState(false);
  if (!repos) return null;
  return (
    <div className="flex flex-col gap-6" data-testid="admin-repositories">
      <Panel>
        <Panel.Header>
          <div>
            <Panel.Title>{t('repos.title')}</Panel.Title>
            <Panel.Description>{t('repos.help')}</Panel.Description>
          </div>
          <Button
            size="sm"
            onPress={() => setAdding(true)}
            data-testid="repo-add"
          >
            <Plus size={14} />
            {t('repos.add')}
          </Button>
        </Panel.Header>
        {repos.length === 0 ? (
          <p className="px-5 py-4 text-sm text-muted">{t('repos.none')}</p>
        ) : (
          <ul className="divide-y divide-separator">
            {repos.map((r) => (
              <RepositoryRow key={r.id} repo={r} />
            ))}
          </ul>
        )}
      </Panel>
      {adding && <AddDialog onClose={() => setAdding(false)} />}
    </div>
  );
}

function useChanged() {
  const qc = useQueryClient();
  return async () => {
    await Promise.all([
      qc.invalidateQueries({
        queryKey: getListExtensionRepositoriesQueryKey(),
      }),
      qc.invalidateQueries({ queryKey: getExtensionCatalogQueryKey() }),
    ]);
  };
}

function RepositoryRow({ repo }: { repo: RepositoryOut }) {
  const t = useTranslations('extensions');
  const te = useTranslations('errors');
  const locale = useLocale();
  const changed = useChanged();
  const [busy, setBusy] = useState(false);
  const [showKeys, setShowKeys] = useState(false);
  const status = repo.status as keyof typeof STATUS_COLOR;
  const maintainer = (repo.maintainer as { name?: string }).name;

  const run = async (fn: () => Promise<unknown>, done?: string) => {
    setBusy(true);
    try {
      await fn();
      if (done) toast.success(done);
      await changed();
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    } finally {
      setBusy(false);
    }
  };
  const remove = async () => {
    const ok = await confirmAction(
      t('repos.confirmRemove', { name: repo.name }),
      {
        action: t('repos.remove'),
      },
    );
    if (ok) await run(() => deleteExtensionRepository(repo.id));
  };

  return (
    <li data-testid={`repo-${repo.id}`} className="px-5 py-4">
      <div className="flex flex-wrap items-center gap-3">
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium text-foreground">{repo.name}</p>
          <p className="break-all text-xs text-muted">{repo.url}</p>
          <p className="text-xs text-muted">
            {maintainer ? `${t('repos.by', { name: maintainer })} · ` : ''}
            {t('repos.apps', { count: repo.app_count })} ·{' '}
            {t('repos.read', {
              when: formatDate(repo.fetched_at, locale, true),
            })}
          </p>
        </div>
        <Chip
          size="sm"
          variant="soft"
          color={STATUS_COLOR[status] ?? 'default'}
          data-testid="repo-status"
        >
          <Chip.Label>
            {t(`repos.status.${status in STATUS_COLOR ? status : 'error'}`)}
          </Chip.Label>
        </Chip>
        <Switch
          className="flex flex-row items-center gap-2"
          isSelected={repo.enabled}
          isDisabled={busy}
          onChange={(v) =>
            void run(() =>
              setExtensionRepositoryEnabled(repo.id, { enabled: v }),
            )
          }
          aria-label={t('repos.enable', { name: repo.name })}
        >
          <Switch.Control>
            <Switch.Thumb />
          </Switch.Control>
          <Switch.Content>
            <Label>{t('repos.use')}</Label>
          </Switch.Content>
        </Switch>
        <Button
          size="sm"
          variant="secondary"
          isDisabled={busy}
          onPress={() => void run(() => refreshExtensionRepository(repo.id))}
          aria-label={t('repos.refresh', { name: repo.name })}
        >
          <RefreshCw size={14} />
        </Button>
        <Button
          size="sm"
          variant="secondary"
          onPress={() => setShowKeys(!showKeys)}
          aria-expanded={showKeys}
        >
          <KeyRound size={14} />
          {t('repos.keys')}
        </Button>
        <Button
          size="sm"
          variant="danger-soft"
          isDisabled={busy}
          onPress={() => void remove()}
          aria-label={t('repos.removeNamed', { name: repo.name })}
          data-testid="repo-remove"
        >
          <Trash2 size={14} />
        </Button>
      </div>

      {status === 'error' && repo.last_error && (
        <p className="mt-3 rounded-lg bg-danger/10 px-3 py-2 text-sm text-foreground">
          {t('repos.error', { message: repo.last_error })}
        </p>
      )}
      {status === 'key_changed' && repo.pending_keys.length > 0 && (
        <div
          className="mt-3 flex flex-col gap-3 rounded-lg border border-warning/50 bg-warning/5 p-4"
          data-testid="repo-key-change"
        >
          <p className="text-sm font-medium text-foreground">
            {t('repos.keyChange.title')}
          </p>
          <p className="text-sm text-muted">{t('repos.keyChange.body')}</p>
          <Keys keys={repo.pending_keys} />
          <div>
            <Button
              size="sm"
              isDisabled={busy}
              onPress={() =>
                void run(
                  () =>
                    confirmExtensionRepositoryKeys(repo.id, {
                      fingerprints: repo.pending_keys.map((k) => k.fingerprint),
                    }),
                  t('repos.keyChange.done'),
                )
              }
              data-testid="repo-trust-keys"
            >
              {t('repos.keyChange.trust')}
            </Button>
          </div>
        </div>
      )}
      {showKeys && (
        <div className="mt-3">
          <p className="mb-2 text-xs text-muted">{t('repos.pinned')}</p>
          <Keys keys={repo.keys} />
        </div>
      )}
    </li>
  );
}

/** Two steps: read the repository and show what would be trusted; add it once that is confirmed. */
function AddDialog({ onClose }: { onClose: () => void }) {
  const t = useTranslations('extensions');
  const te = useTranslations('errors');
  const changed = useChanged();
  const [url, setUrl] = useState('');
  const [preview, setPreview] = useState<PreviewOut | null>(null);
  const [agreed, setAgreed] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fail = (e: unknown) => setError(serverMessage(e) ?? te(errorKind(e)));

  if (!preview) {
    return (
      <FormDialog
        isOpen
        onClose={onClose}
        title={t('repos.add')}
        submitLabel={t('repos.readIt')}
        isPending={pending}
        error={error}
        onSubmit={async () => {
          setError(null);
          setPending(true);
          try {
            const r = await previewExtensionRepository({ url: url.trim() });
            if (r.status === 200) setPreview(r.data);
          } catch (e) {
            fail(e);
          } finally {
            setPending(false);
          }
        }}
      >
        <p className="text-sm text-muted">{t('repos.addHelp')}</p>
        <TextInput
          label={t('repos.url')}
          value={url}
          onChange={setUrl}
          placeholder="https://example.com/apps/repository.json"
          required
        />
      </FormDialog>
    );
  }
  const maintainer =
    (preview.maintainer as { name?: string; contact?: string }) ?? {};
  return (
    <FormDialog
      isOpen
      onClose={onClose}
      title={t('repos.review')}
      submitLabel={t('repos.trustAdd')}
      isPending={pending}
      error={error}
      size="lg"
      onSubmit={async () => {
        if (preview.already_added) return setError(t('repos.alreadyAdded'));
        if (!agreed) return setError(t('repos.mustConfirm'));
        setError(null);
        setPending(true);
        try {
          await addExtensionRepository({
            url: preview.url,
            confirmed_fingerprints: preview.keys.map((k) => k.fingerprint),
          });
          toast.success(t('repos.added', { name: preview.name }));
          await changed();
          onClose();
        } catch (e) {
          fail(e);
          setPending(false);
        }
      }}
    >
      <div data-testid="repo-review" className="flex flex-col gap-3">
        <div>
          <p className="text-sm font-medium text-foreground">{preview.name}</p>
          {preview.description && (
            <p className="text-sm text-muted">{preview.description}</p>
          )}
          <p className="text-xs text-muted">
            {maintainer.name ? t('repos.by', { name: maintainer.name }) : ''}
            {maintainer.contact ? ` · ${maintainer.contact}` : ''}
          </p>
        </div>
        <p className="rounded-lg bg-warning/10 px-3 py-2 text-sm text-foreground">
          {t('repos.notReviewed')}
        </p>
        <div>
          <p className="mb-1 text-sm font-medium text-foreground">
            {t('repos.offers', { count: preview.apps.length })}
          </p>
          <ul className="max-h-40 overflow-auto text-sm text-muted">
            {preview.apps.map((a) => (
              <li key={a.id}>
                <span className="text-foreground">{a.name}</span>: {a.summary}
              </li>
            ))}
          </ul>
        </div>
        <div>
          <p className="mb-1 text-sm font-medium text-foreground">
            {t('repos.keysToTrust')}
          </p>
          <p className="mb-2 text-xs text-muted">{t('repos.compare')}</p>
          <Keys keys={preview.keys} />
        </div>
        {preview.already_added && (
          <p className="text-sm text-danger">{t('repos.alreadyAdded')}</p>
        )}
        <Checkbox
          isSelected={agreed}
          onChange={setAgreed}
          data-testid="repo-confirm-keys"
        >
          <Checkbox.Content>
            <Checkbox.Control>
              <Checkbox.Indicator />
            </Checkbox.Control>
            <Label>{t('repos.confirmKeys')}</Label>
          </Checkbox.Content>
        </Checkbox>
      </div>
    </FormDialog>
  );
}
