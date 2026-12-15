'use client';

import { useLocale, useTranslations } from 'next-intl';
import { useSearchParams } from 'next/navigation';
import { Suspense } from 'react';
import { useListAppContributions } from '../../api/generated/extensions/extensions';
import { body } from '../../lib/api';
import { pickText } from '../../lib/extensions';
import { AppPanel } from './app-panel';

/** A whole page of an app (a person's page, or an administration page), named in the address. */
function View() {
  const t = useTranslations('extensions.panel');
  const locale = useLocale();
  const q = useSearchParams();
  const apps = body(useListAppContributions().data);
  if (!apps) return null;
  const kind = q.get('k') === 'admin' ? 'adminPage' : 'userPage';
  const app = apps.find((a) => a.installation_id === q.get('i'));
  const page = app?.pages.find((p) => p.kind === kind && p.id === q.get('p'));
  if (!app || !page)
    return (
      <p className="p-6 text-sm text-muted" data-testid="app-page-missing">
        {t('missing')}
      </p>
    );
  return (
    <main className="mx-auto flex w-full max-w-6xl flex-col gap-4 p-6">
      <h1 className="text-xl font-semibold text-foreground">
        {pickText(page.title, locale)}
      </h1>
      <AppPanel app={app} page={page} kind={kind} />
    </main>
  );
}

export function AppPageView() {
  return (
    <Suspense>
      <View />
    </Suspense>
  );
}
