'use client';

import { Alert, Button } from '@heroui/react';
import { useTranslations } from 'next-intl';
import { useState } from 'react';
import { useCurrentUser } from '../lib/hooks';

/** The guide and the script that move an installation of work to Saman. */
export const MIGRATE_URL =
  'https://github.com/usesaman/backend/tree/main/migrate';

const DISMISSED = 'work.movedDismissed';

function dismissed() {
  try {
    return localStorage.getItem(DISMISSED) === '1';
  } catch {
    return false;
  }
}

/**
 * Tells administrators that work is now called Saman, lives in a new repository and that a script
 * moves this installation over. This release is the last one published as work.
 */
export function MovedBanner() {
  const t = useTranslations('moved');
  const me = useCurrentUser();
  const [closed, setClosed] = useState(false);
  if (!me?.is_instance_admin || closed || dismissed()) return null;
  return (
    <Alert
      status="warning"
      className="items-center rounded-none py-1.5"
      data-testid="moved-banner"
    >
      <Alert.Content>
        <Alert.Description className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <span>{t('text')}</span>
          <a
            href={MIGRATE_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="font-medium underline"
          >
            {t('migrate')}
          </a>
        </Alert.Description>
      </Alert.Content>
      <Button
        size="sm"
        variant="ghost"
        onPress={() => {
          try {
            localStorage.setItem(DISMISSED, '1');
          } catch {
            // storage may be unavailable; the banner then shows again next time
          }
          setClosed(true);
        }}
        data-testid="moved-dismiss"
      >
        {t('dismiss')}
      </Button>
    </Alert>
  );
}
