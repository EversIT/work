'use client';

import { useLocale } from 'next-intl';
import { useListAppContributions } from '../../api/generated/extensions/extensions';
import type { CardOut } from '../../api/generated/model';
import { body } from '../../lib/api';
import { pickText } from '../../lib/extensions';
import { issueTitle, issueType } from '../../lib/issue';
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
