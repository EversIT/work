'use client';

import { Alert, Button } from '@heroui/react';
import { useTranslations } from 'next-intl';
import { createContext, useContext, useState } from 'react';
import { useGetVersion } from '../api/generated/admin/admin';
import { body } from '../lib/api';
import { dismissUpdate, updateDismissed } from '../lib/version';

const FrontendVersion = createContext('dev');

/** The version of this frontend, read on the server when the page was made. */
export function VersionProvider({
  version,
  children,
}: {
  version: string;
  children: React.ReactNode;
}) {
  return (
    <FrontendVersion.Provider value={version}>
      {children}
    </FrontendVersion.Provider>
  );
}

export function useFrontendVersion() {
  return useContext(FrontendVersion);
}

/** The backend's version and, for administrators, a newer release if there is one. */
export function useVersionInfo() {
  return body(
    useGetVersion({ query: { staleTime: 60 * 60 * 1000, retry: false } }).data,
  );
}

/** Upgrade guide in the documentation. */
export const UPGRADE_DOCS = 'https://eversit.github.io/work/operate';

/**
 * Tells administrators that a newer release exists, until they close it for that version.
 * Nobody else sees it: the server only reports updates to administrators.
 */
export function UpdateBanner() {
  const t = useTranslations('version');
  const info = useVersionInfo();
  const update = info?.update;
  const [closed, setClosed] = useState(false);
  if (!update || closed || updateDismissed(update.version)) return null;
  return (
    <Alert
      status="accent"
      className="items-center rounded-none border-b border-accent/20 bg-accent-soft py-1.5 text-accent-soft-foreground"
      data-testid="update-banner"
    >
      <Alert.Content>
        <Alert.Description className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <span>
            {t('available', { latest: update.version, current: info.version })}
          </span>
          <a
            href={update.url}
            target="_blank"
            rel="noopener noreferrer"
            className="font-medium underline"
          >
            {t('releaseNotes')}
          </a>
          <a
            href={UPGRADE_DOCS}
            target="_blank"
            rel="noopener noreferrer"
            className="font-medium underline"
          >
            {t('howToUpgrade')}
          </a>
        </Alert.Description>
      </Alert.Content>
      <Button
        size="sm"
        variant="ghost"
        onPress={() => {
          dismissUpdate(update.version);
          setClosed(true);
        }}
        data-testid="update-dismiss"
      >
        {t('dismiss')}
      </Button>
    </Alert>
  );
}
