'use client';

import { Button, Spinner } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Boxes, Lock, Plus } from 'lucide-react';
import { useTranslations } from 'next-intl';
import Link from 'next/link';
import { useRouter } from 'next/navigation';
import { useState } from 'react';
import {
  createAssetSchema,
  getListAssetSchemasQueryKey,
  useListAssetSchemas,
} from '../../api/generated/assets/assets';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { FormDialog } from '../ui/form-dialog';
import { SimpleSelect, TextAreaInput, TextInput } from '../ui/inputs';
import { EmptyState, GlowPage, SectionTitle } from '../ui/page';
import { useAssetProject } from './asset-api';

/** The start of the Assets app: the object schemas of the organisation. */
export function AssetsHome() {
  const t = useTranslations('assets');
  const te = useTranslations('errors');
  const projectId = useAssetProject();
  const qc = useQueryClient();
  const router = useRouter();
  const list = useListAssetSchemas(projectId ?? '', {
    query: { enabled: !!projectId },
  });
  const schemas = body(list.data) ?? [];
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [access, setAccess] = useState<string | null>('public');

  const create = async (data: FormData) => {
    if (!projectId) return;
    setError(null);
    try {
      const s = body(
        await createAssetSchema(projectId, {
          key: String(data.get('key') ?? ''),
          name: String(data.get('name') ?? ''),
          description: String(data.get('description') ?? ''),
          access_type: access ?? 'public',
        }),
      );
      await qc.invalidateQueries({
        queryKey: getListAssetSchemasQueryKey(projectId),
      });
      setCreating(false);
      if (s) router.push(routes.assetSchema(s.key));
    } catch (e) {
      setError(
        errorKind(e) === 'conflict'
          ? t('keyTaken')
          : (serverMessage(e) ?? te(errorKind(e))),
      );
    }
  };

  return (
    <GlowPage>
      <div className="mx-auto flex w-full max-w-5xl flex-col gap-8 px-6 pt-12 pb-16 md:px-10">
        <header className="flex flex-col items-center gap-3 text-center">
          <span className="flex size-12 items-center justify-center rounded-2xl bg-gradient-to-br from-[#ff991f] to-[#e56910] text-white shadow-lg">
            <Boxes size={22} />
          </span>
          <h1
            className="text-2xl font-bold text-foreground tracking-tight"
            data-testid="assets-title"
          >
            {t('title')}
          </h1>
          <p className="max-w-lg text-muted">{t('subtitle')}</p>
        </header>
        <section>
          <SectionTitle
            count={schemas.length}
            action={
              <Button
                size="sm"
                onPress={() => setCreating(true)}
                data-testid="create-schema"
              >
                <Plus size={14} />
                {t('newSchema')}
              </Button>
            }
          >
            {t('schemas')}
          </SectionTitle>
          {list.isLoading ? (
            <div className="flex justify-center p-8">
              <Spinner aria-label={t('loading')} />
            </div>
          ) : schemas.length === 0 ? (
            <EmptyState testId="no-schemas">{t('noSchemas')}</EmptyState>
          ) : (
            <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
              {schemas.map((s) => (
                <li key={s.id}>
                  <Link
                    href={routes.assetSchema(s.key)}
                    className="flex h-full flex-col gap-1 rounded-2xl border border-border bg-surface p-4 transition hover:border-accent hover:shadow-sm"
                    data-testid={`schema-${s.key}`}
                  >
                    <span className="flex items-center gap-2">
                      <span className="rounded bg-surface-secondary px-1.5 py-0.5 font-mono text-xs">
                        {s.key}
                      </span>
                      <span className="truncate font-semibold">{s.name}</span>
                      {s.access_type === 'private' && (
                        <Lock
                          size={12}
                          className="text-muted"
                          aria-label={t('private')}
                        />
                      )}
                    </span>
                    {s.description && (
                      <span className="line-clamp-2 text-sm text-muted">
                        {s.description}
                      </span>
                    )}
                    <span className="mt-auto text-xs text-muted">
                      {t('counts', {
                        types: s.type_count,
                        objects: s.object_count,
                      })}
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
      <FormDialog
        isOpen={creating}
        onClose={() => setCreating(false)}
        title={t('newSchema')}
        onSubmit={create}
        submitLabel={t('create')}
        error={error}
      >
        <TextInput name="name" label={t('name')} required maxLength={100} />
        <TextInput
          name="key"
          label={t('key')}
          required
          maxLength={10}
          placeholder="IT"
        />
        <TextAreaInput
          name="description"
          label={t('description')}
          maxLength={2000}
        />
        <SimpleSelect
          label={t('access')}
          value={access}
          onChange={setAccess}
          options={[
            { value: 'public', label: t('accessPublic') },
            { value: 'private', label: t('accessPrivate') },
          ]}
        />
      </FormDialog>
    </GlowPage>
  );
}
