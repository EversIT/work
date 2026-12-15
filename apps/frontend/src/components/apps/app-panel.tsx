'use client';

import { useQuery } from '@tanstack/react-query';
import { Spinner } from '@heroui/react';
import { useLocale, useTranslations } from 'next-intl';
import { useTheme } from 'next-themes';
import { useMemo, useSyncExternalStore } from 'react';
import {
  createAppPageAddress,
  deleteAppStorage,
  appApiRequest,
  appCall,
  getAppStorage,
  listAppStorage,
  setAppStorage,
} from '../../api/generated/extensions/extensions';
import type { ContributionOut } from '../../api/generated/model';
import {
  apiRequestHandler,
  appCallHandler,
  storageHandlers,
} from '../../lib/bridge/storage-handlers';
import type { HostContext } from '../../lib/bridge/host';
import { body } from '../../lib/api';
import { useCurrentUser } from '../../lib/hooks';
import { AppFrame } from './app-frame';

export type PageKind =
  'issuePanel' | 'issueAction' | 'projectPage' | 'userPage' | 'adminPage';

/** What the page is shown on, besides who looks at it. Details count only with the matching scope. */
export interface Place {
  issue?: HostContext['issue'];
  project?: HostContext['project'];
}

/** The accent colour as the page around shows it (the instance's branding). */
function useAccent(): string {
  return useSyncExternalStore(
    () => () => undefined,
    () =>
      getComputedStyle(document.documentElement)
        .getPropertyValue('--accent')
        .trim() || '#0c66e4',
    () => '#0c66e4',
  );
}

/**
 * One page of an app: asks the server for its address, then frames it and connects it through the
 * bridge. The scopes and storage are those the administrator granted, read from the server.
 */
export function AppPanel({
  app,
  page,
  kind,
  place,
  onClose,
}: {
  app: ContributionOut;
  page: ContributionOut['pages'][number];
  kind: PageKind;
  place?: Place;
  onClose?: () => void;
}) {
  const t = useTranslations('extensions.panel');
  const locale = useLocale();
  const { resolvedTheme } = useTheme();
  const accent = useAccent();
  const me = useCurrentUser();
  const address = useQuery({
    queryKey: ['app-page-address', app.installation_id, kind, page.id],
    queryFn: async () =>
      body(
        await createAppPageAddress(app.installation_id, {
          kind,
          page_id: page.id,
        }),
      ),
    // A new address on every visit; an open page keeps the one it has.
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const handlers = useMemo(
    () => ({
      ...storageHandlers(app.installation_id, {
        get: (id, input) => getAppStorage(id, input as never),
        set: (id, input) => setAppStorage(id, input as never),
        remove: (id, input) => deleteAppStorage(id, input as never),
        list: (id, input) => listAppStorage(id, input as never),
      }),
      ...apiRequestHandler(app.installation_id, (id, input) =>
        appApiRequest(id, input as never),
      ),
      // Only an app that runs its own server has something to call.
      ...(app.runtime === 'http' || app.runtime === 'wasm'
        ? appCallHandler(app.installation_id, (id, input) =>
            appCall(id, input as never),
          )
        : {}),
    }),
    [app.installation_id, app.runtime],
  );

  const src = address.data?.src;
  if (address.isError)
    return (
      <p role="alert" className="px-4 py-3 text-sm text-muted">
        {t('failed', { name: app.name })}
      </p>
    );
  if (!src || !me)
    return (
      <div className="flex items-center gap-3 px-4 py-3 text-sm text-muted">
        <Spinner size="sm" />
        {t('loading')}
      </div>
    );

  const context: HostContext = {
    app: {
      id: app.ext_id,
      version: app.version,
      installationId: app.installation_id,
    },
    placement: { type: kind, id: page.id },
    locale,
    theme: { mode: resolvedTheme === 'dark' ? 'dark' : 'light', accent },
    user: {
      id: me.id,
      displayName: `${me.first_name} ${me.last_name}`.trim() || me.email,
      email: me.email,
    },
    ...place,
  };
  return (
    <AppFrame
      src={src}
      title={app.name}
      appName={app.name}
      scopes={app.scopes}
      context={context}
      maxHeight={page.height ?? undefined}
      handlers={handlers}
      onClose={onClose}
    />
  );
}
