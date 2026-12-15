'use client';

import { useLocale, useTranslations } from 'next-intl';
import { useSearchParams } from 'next/navigation';
import { Suspense } from 'react';
import { useListAppContributions } from '../../api/generated/extensions/extensions';
import { body } from '../../lib/api';
import { pickText } from '../../lib/extensions';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { AppPanel } from './app-panel';

/** A page an app adds to a project, named in the address and shown with the project around it. */
function View() {
  const t = useTranslations('extensions.panel');
  const locale = useLocale();
  const q = useSearchParams();
  const ctx = useWorkspaceCtx();
  const apps = body(useListAppContributions().data);
  const ws = ctx.workspace;
  if (!apps || !ws) return null;
  const app = apps.find((a) => a.installation_id === q.get('i'));
  const page = app?.pages.find(
    (p) => p.kind === 'projectPage' && p.id === q.get('p'),
  );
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
      <AppPanel
        app={app}
        page={page}
        kind="projectPage"
        place={{
          project: { id: ws.project_id, key: ws.key_prefix, name: ws.name },
        }}
      />
    </main>
  );
}

export function ProjectAppPage() {
  return (
    <Suspense>
      <View />
    </Suspense>
  );
}
