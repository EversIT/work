'use client';

import { Button, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { ImagePlus, Trash2 } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useRef } from 'react';
import {
  getListAvatarsQueryKey,
  getListLogosQueryKey,
  useDeleteLogo,
  usePutLogo,
} from '../../api/generated/logos/logos';
import { errorKind, serverMessage } from '../../lib/api';
import { useLogo } from '../../lib/logos';

/**
 * A board's, group's or wiki space's own logo: shows the current one (or what is shown without),
 * and lets an admin of it upload another or remove it. PNG, JPEG, WebP or a plain SVG, at most 256 KB.
 */
export function LogoField({
  workspaceId,
  kind,
  id,
  fallback,
  canEdit,
}: {
  /** Not for a profile picture. */
  workspaceId?: string;
  kind: 'list' | 'space' | 'wiki_space' | 'user';
  id: string;
  /** What is shown while there is no logo: the initials mark the thing has anyway. */
  fallback: React.ReactNode;
  canEdit: boolean;
}) {
  const t = useTranslations('logo');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const input = useRef<HTMLInputElement>(null);
  const logo = useLogo(workspaceId, kind, id);
  const put = usePutLogo();
  const del = useDeleteLogo();
  const refresh = () =>
    qc.invalidateQueries({
      queryKey:
        kind === 'user'
          ? getListAvatarsQueryKey()
          : getListLogosQueryKey(workspaceId ?? ''),
    });
  // A person's picture is not called a logo.
  const word = <
    K extends 'current' | 'upload' | 'replace' | 'saved' | 'removed' | 'tooBig',
  >(
    k: K,
  ) => (kind === 'user' ? (`picture.${k}` as const) : k);
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));

  return (
    <div className="flex items-center gap-4" data-testid="logo-field">
      <span className="flex size-14 shrink-0 items-center justify-center overflow-hidden rounded-xl">
        {logo ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={logo}
            alt={t(word('current'))}
            className="size-full object-contain"
            data-testid="logo-preview"
          />
        ) : (
          fallback
        )}
      </span>
      <input
        ref={input}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/svg+xml"
        className="hidden"
        data-testid="logo-input"
        onChange={async (e) => {
          const file = e.target.files?.[0];
          e.target.value = '';
          if (!file) return;
          if (file.size > 256 * 1024) {
            toast.danger(t(word('tooBig')));
            return;
          }
          try {
            await put.mutateAsync({ kind, id, data: file });
            await refresh();
            toast.success(t(word('saved')));
          } catch (err) {
            fail(err);
          }
        }}
      />
      {canEdit && (
        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            variant="secondary"
            onPress={() => input.current?.click()}
            isPending={put.isPending}
            data-testid="logo-upload"
          >
            <ImagePlus size={14} />
            {logo ? t(word('replace')) : t(word('upload'))}
          </Button>
          {logo && (
            <Button
              size="sm"
              variant="tertiary"
              onPress={async () => {
                try {
                  await del.mutateAsync({ kind, id });
                  await refresh();
                  toast.success(t(word('removed')));
                } catch (err) {
                  fail(err);
                }
              }}
              data-testid="logo-remove"
            >
              <Trash2 size={14} />
              {t('remove')}
            </Button>
          )}
          {kind !== 'user' && (
            <p className="w-full text-xs text-muted">{t('hint')}</p>
          )}
        </div>
      )}
    </div>
  );
}
