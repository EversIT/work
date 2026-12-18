'use client';

import { ArchivePage } from '../archive/archive-page';
import { ShortcutsPage } from '../shortcuts/shortcuts-page';
import { DocsPage } from '../docs/docs-page';
import { DashboardsPage } from '../dashboards/dashboards-page';
import { GoalsPage } from '../goals/goals-page';
import { FormsPage } from '../forms/forms-page';
import { ComponentsPage } from '../components-page/components-page';
import { FilesPage } from '../files/files-page';
import { ReleasesPage } from '../releases/releases-page';
import { ReportsPage } from '../reports/reports-page';
import { Spinner } from '@heroui/react';
import { useTranslations } from 'next-intl';
import { useResolveIssue } from '../../api/generated/cards/cards';
import { body } from '../../lib/api';
import { AutomationBuilder } from '../automations/automation-builder';
import { CardPage } from '../cards/card-page';
import { ProjectSettingsShell } from '../settings/project-settings-shell';
import { WorkspaceSettingsShell } from '../settings/workspace-settings-shell';
import { BacklogPage } from '../views/backlog-page';
import { ListPage } from '../views/list-page';
import { useWorkspaceCtx } from './workspace-context';
import { WorkspaceHome } from './workspace-home';

/*
 * The pages are addressed by the workspace key (`/software/projects/ACME/...`); the shell has already
 * turned that into the workspace and offers it through the context. These thin components hand the
 * workspace to the page, so the pages themselves keep working with an id.
 */

export function WorkspaceHomeRoute() {
  const { workspaceId } = useWorkspaceCtx();
  return <WorkspaceHome workspaceId={workspaceId} />;
}

export function ListRoute({ slug }: { slug: string }) {
  const { workspaceId } = useWorkspaceCtx();
  return <ListPage workspaceId={workspaceId} slug={slug} />;
}

export function BacklogRoute({ slug }: { slug: string }) {
  const { workspaceId } = useWorkspaceCtx();
  return <BacklogPage workspaceId={workspaceId} slug={slug} />;
}

export function ShortcutsRoute() {
  const { workspaceId } = useWorkspaceCtx();
  return <ShortcutsPage workspaceId={workspaceId} />;
}

export function DocsRoute() {
  const { workspaceId } = useWorkspaceCtx();
  return <DocsPage workspaceId={workspaceId} />;
}

export function DashboardsRoute() {
  const { workspaceId } = useWorkspaceCtx();
  return <DashboardsPage workspaceId={workspaceId} />;
}

export function GoalsRoute() {
  const { workspaceId } = useWorkspaceCtx();
  return <GoalsPage workspaceId={workspaceId} />;
}

export function FormsRoute({ slug }: { slug: string }) {
  const { workspaceId } = useWorkspaceCtx();
  return <FormsPage workspaceId={workspaceId} slug={slug} />;
}

export function ComponentsRoute() {
  const { workspaceId } = useWorkspaceCtx();
  return <ComponentsPage workspaceId={workspaceId} />;
}

export function FilesRoute({ slug }: { slug: string }) {
  const { workspaceId } = useWorkspaceCtx();
  return <FilesPage workspaceId={workspaceId} slug={slug} />;
}

export function ArchiveRoute({ slug }: { slug: string }) {
  const { workspaceId } = useWorkspaceCtx();
  return <ArchivePage workspaceId={workspaceId} slug={slug} />;
}

export function ReportsRoute({ slug }: { slug: string }) {
  const { workspaceId } = useWorkspaceCtx();
  return <ReportsPage workspaceId={workspaceId} slug={slug} />;
}

export function ReleasesRoute() {
  const { workspaceId } = useWorkspaceCtx();
  return <ReleasesPage workspaceId={workspaceId} />;
}

export function WorkspaceSettingsRoute({ segment }: { segment?: string }) {
  const { workspaceId } = useWorkspaceCtx();
  return <WorkspaceSettingsShell workspaceId={workspaceId} segment={segment} />;
}

export function ProjectSettingsRoute({
  slug,
  segment,
}: {
  slug: string;
  segment?: string;
}) {
  const { workspaceId } = useWorkspaceCtx();
  return (
    <ProjectSettingsShell
      workspaceId={workspaceId}
      slug={slug}
      segment={segment}
    />
  );
}

export function AutomationRoute({
  id,
  listId,
  describe,
  template,
}: {
  id: string;
  listId?: string;
  describe?: string;
  template?: string;
}) {
  const { workspaceId } = useWorkspaceCtx();
  return (
    <AutomationBuilder
      workspaceId={workspaceId}
      id={id}
      listId={listId}
      describe={describe}
      template={template}
    />
  );
}

/** An issue, by its key (`ACME-12`), from `/browse/ACME-12` or `/software/projects/ACME/issues/ACME-12`. */
export function IssueRoute({ issueKey }: { issueKey: string }) {
  const t = useTranslations('issue');
  const { workspaceId } = useWorkspaceCtx();
  const found = useResolveIssue(issueKey, { query: { retry: false } });
  const card = body(found.data);
  if (found.isError)
    return (
      <p className="p-8 text-center text-muted" data-testid="issue-not-found">
        {t('notFound')}
      </p>
    );
  if (!card)
    return (
      <div className="flex justify-center p-12">
        <Spinner aria-label={t('loading')} />
      </div>
    );
  return <CardPage workspaceId={workspaceId} cardId={card.id} />;
}
