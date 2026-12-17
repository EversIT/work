'use client';

import { Button } from '@heroui/react';
import { useLocale } from 'next-intl';
import { useState } from 'react';
import { useListAppContributions } from '../../api/generated/extensions/extensions';
import type { CardOut, ContributionOut } from '../../api/generated/model';
import { body } from '../../lib/api';
import { pickText } from '../../lib/extensions';
import { issueTitle, issueType } from '../../lib/issue';
import { PanelDialog } from '../ui/panel-dialog';
import { Panel } from '../ui/settings';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { AppPanel } from './app-panel';

/**
 * The panels that apps put on an issue. An app may limit its panel to some issue types (`when.issueTypes`,
 * by the name of the type); what the panel learns about the issue beyond its key depends on the
 * scopes it was granted.
 */
export function IssueAppPanels({ card }: { card: CardOut }) {
  const locale = useLocale();
  const ctx = useWorkspaceCtx();
  const apps = body(useListAppContributions().data);
  const type = issueType(card, ctx.cardTypes);
  const typeName = (type?.name ?? '').toLowerCase();

  const panels = (apps ?? []).flatMap((app) =>
    app.pages
      .filter((p) => p.kind === 'issuePanel')
      .filter((p) => {
        const types = (p.when as { issueTypes?: string[] } | null)?.issueTypes;
        return (
          !types?.length || types.some((x) => x.toLowerCase() === typeName)
        );
      })
      .map((page) => ({ app, page })),
  );
  const ws = ctx.workspace;
  if (!panels.length || !ws) return null;
  return (
    <>
      {panels.map(({ app, page }) => (
        <Panel
          key={`${app.installation_id}/${page.id}`}
          testId={`app-panel-${app.ext_id}`}
        >
          <Panel.Header className="py-3">
            <Panel.Title>{pickText(page.title, locale)}</Panel.Title>
          </Panel.Header>
          <div className="p-3">
            <AppPanel
              app={app}
              page={page}
              kind="issuePanel"
              place={{
                issue: {
                  id: card.id,
                  key: card.key,
                  title: issueTitle(card, ctx.cardTypes),
                  type: type?.name,
                },
                project: {
                  id: ws.project_id,
                  key: ws.key_prefix,
                  name: ws.name,
                },
              }}
            />
          </div>
        </Panel>
      ))}
    </>
  );
}

/**
 * The actions that apps add to an issue: a button each. It opens the page of the app in a panel at
 * the side; the page closes it again with `ui.close`.
 */
export function IssueAppActions({ card }: { card: CardOut }) {
  const locale = useLocale();
  const ctx = useWorkspaceCtx();
  const apps = body(useListAppContributions().data);
  const [open, setOpen] = useState<{
    app: ContributionOut;
    action: ContributionOut['actions'][number];
  } | null>(null);
  const type = issueType(card, ctx.cardTypes);
  const actions = (apps ?? []).flatMap((app) =>
    (app.actions ?? []).map((action) => ({ app, action })),
  );
  const ws = ctx.workspace;
  if (!actions.length || !ws) return null;
  return (
    <div className="flex flex-wrap gap-2" data-testid="app-actions">
      {actions.map(({ app, action }) => (
        <Button
          key={`${app.installation_id}/${action.id}`}
          size="sm"
          variant="secondary"
          onPress={() => setOpen({ app, action })}
          data-testid={`app-action-${app.ext_id}-${action.id}`}
        >
          {pickText(action.title, locale)}
        </Button>
      ))}
      {open && (
        <PanelDialog
          isOpen
          onClose={() => setOpen(null)}
          title={pickText(open.action.title, locale)}
          testId="app-action-dialog"
        >
          <AppPanel
            app={open.app}
            page={{
              kind: 'issueAction',
              id: open.action.id,
              title: open.action.title,
              when: {},
            }}
            kind="issueAction"
            place={{
              issue: {
                id: card.id,
                key: card.key,
                title: issueTitle(card, ctx.cardTypes),
                type: type?.name,
              },
              project: {
                id: ws.project_id,
                key: ws.key_prefix,
                name: ws.name,
              },
            }}
            onClose={() => setOpen(null)}
          />
        </PanelDialog>
      )}
    </div>
  );
}
