'use client';

import { Drawer, Spinner, toast, useOverlayState } from '@heroui/react';
import { useParams, usePathname } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useEffect } from 'react';
import { preloadEditors } from '../rich/lazy';
import { useAllWorkspaces, useWorkspaceByKey } from '../../lib/hooks';
import { parseIssueKey } from '../../lib/routes';
import { appOf } from '../../lib/apps';
import { useRememberedWorkspace } from '../../lib/current-workspace';
import { isDemo } from '../../demo';
import { CreateIssueProvider } from './create-issue-context';
import { CreateProjectProvider } from './create-project-context';
import { MobileNav } from './mobile-nav';
import { ResizableSidebar } from './resizable-sidebar';
import { SideNav } from './side-nav';
import { OpsSideNav } from '../ops/ops-side-nav';
import { TopNav } from './top-nav';
import { WorkspaceProvider } from './workspace-context';
import { UpdateBanner } from '../version';
import { WikiSidebar } from '../wiki/wiki-sidebar';
import { useSpaceWorkspace } from '../wiki/wiki-api';

/**
 * Jira Cloud layout: a top bar everywhere, and a project sidebar only inside a project. Pages
 * outside a project (all projects, issues, settings) use the full width.
 */
export function AppShell({ children }: { children: React.ReactNode }) {
  const tDemo = useTranslations('demo');
  // The editor code is split off; fetch it once the page is idle (see `rich/lazy.tsx`).
  useEffect(preloadEditors, []);
  // The static demo was sent here from an address it was not built with (see `demo/static-params.ts`).
  useEffect(() => {
    if (process.env.NEXT_PUBLIC_STATIC_EXPORT !== '1') return;
    const url = new URL(window.location.href);
    if (!url.searchParams.has('missing')) return;
    url.searchParams.delete('missing');
    window.history.replaceState(null, '', url);
    toast(tDemo('missing'), { timeout: 8000 });
  }, [tDemo]);
  const params = useParams<{
    key?: string;
    issueKey?: string;
    slug?: string;
    spaceKey?: string;
  }>();
  const pathname = usePathname();
  const drawer = useOverlayState();
  const t = useTranslations('demo');
  const t2 = useTranslations('home');
  // Addresses name the workspace by its key (`/software/projects/ACME/...`, `/browse/ACME-1`); pages outside a
  // workspace keep the one you were last in, or the one just switched to.
  const remembered = useRememberedWorkspace();
  const keyParam =
    params.key ??
    (params.issueKey ? parseIssueKey(params.issueKey)?.key : undefined);
  const byKey = useWorkspaceByKey(keyParam);
  // Wiki addresses name only the space (`/wiki/spaces/ENG/...`), as in Confluence.
  const bySpace = useSpaceWorkspace(
    keyParam ? undefined : params.spaceKey,
    remembered,
  );
  const resolved = keyParam ? byKey : params.spaceKey ? bySpace : null;
  // The wiki directory names no workspace either: the last one, or else the first there is.
  const all = useAllWorkspaces();
  const inWiki = pathname.startsWith('/wiki');
  // Assets belong to the organisation; any workspace of it will do as the place to be.
  const needsWorkspace = inWiki || pathname.startsWith('/assets');
  const fallback = needsWorkspace ? all.workspaces[0]?.id : undefined;
  const workspaceId = resolved
    ? resolved.workspace?.id
    : (remembered ?? fallback);
  // Project settings bring their own sidebar.
  const inProject =
    /^\/software\/projects\/[^/]+\/boards\//.test(pathname) &&
    !pathname.includes('/settings');
  // A workspace's operations (alerts, incidents, on call) have their own sidebar.
  const inOps = /^\/software\/projects\/[^/]+\/operations(\/|$)/.test(pathname);
  // Inside a wiki space the page tree takes the place of the project sidebar.
  // Its settings bring their own sidebar, as a project's do.
  const inWikiSpace =
    /^\/wiki\/spaces\/[^/]+/.test(pathname) &&
    !/^\/wiki\/spaces\/[^/]+\/settings(\/|$)/.test(pathname);
  // The app the page belongs to colours it (see `lib/apps.ts`): on <html>, so menus and panels
  // in portals follow too. See `data-app` in global.css.
  const app = appOf(pathname).id;
  useEffect(() => {
    document.documentElement.dataset.app = app;
    return () => {
      delete document.documentElement.dataset.app;
    };
  }, [app]);

  /** The sheet the content lies on: rounded, lifted a little off the ground. */
  const sheet =
    'min-h-0 min-w-0 flex-1 rounded-xl border border-separator bg-surface shadow-[0_1px_2px_rgb(9_30_66/0.06)]';

  const chrome = (inner: React.ReactNode, hasMenu = false) => (
    // The app's ground; the content lies on a rounded sheet on it (see `sheet`). As high as the
    // window and no higher: the bars stay where they are, only the sheet scrolls.
    <div className="flex h-dvh flex-col overflow-hidden bg-(--ground) text-foreground">
      {isDemo() && (
        <p
          className="bg-(--brand) px-3 py-1 text-center text-xs text-(--brand-foreground)"
          data-testid="demo-banner"
        >
          {t('banner')}
        </p>
      )}
      {!isDemo() && <UpdateBanner />}
      <TopNav onMenu={drawer.open} showMenu={hasMenu || inWikiSpace || inOps} />
      {inner}
    </div>
  );

  if (resolved && !resolved.workspace) {
    return chrome(
      <main className={`${sheet} mx-2 mb-2 overflow-y-auto`}>
        {resolved.failed ? (
          <p
            className="p-12 text-center text-muted"
            data-testid="workspace-not-found"
          >
            {t2('notFound')}
          </p>
        ) : (
          <div className="flex justify-center p-12">
            <Spinner aria-label={t2('loading')} />
          </div>
        )}
      </main>,
    );
  }
  if (!workspaceId && needsWorkspace) {
    // The wiki lives in a workspace; wait for one, or say there is none.
    return chrome(
      <main className={`${sheet} mx-2 mb-2 overflow-y-auto`}>
        {all.loading ? (
          <div className="flex justify-center p-12">
            <Spinner aria-label={t2('loading')} />
          </div>
        ) : (
          <p
            className="p-12 text-center text-muted"
            data-testid="workspace-not-found"
          >
            {t2('notFound')}
          </p>
        )}
      </main>,
    );
  }
  if (!workspaceId) {
    return chrome(
      <div className="flex min-h-0 flex-1 px-2 pb-2">
        <main className={`${sheet} overflow-y-auto`}>{children}</main>
      </div>,
    );
  }
  return (
    <WorkspaceProvider
      key={workspaceId}
      workspaceId={workspaceId}
      initial={keyParam ? byKey.workspace : undefined}
    >
      <CreateIssueProvider workspaceId={workspaceId}>
        <CreateProjectProvider workspaceId={workspaceId}>
          {chrome(
            <div className="flex min-h-0 flex-1 px-2 pb-2">
              {/* One sidebar for the project, operations or wiki space: it slides shut on pages
                  without one (all projects, settings), so the content glides over. */}
              <ResizableSidebar open={inProject || inOps || inWikiSpace}>
                {inWikiSpace ? (
                  <WikiSidebar />
                ) : inOps ? (
                  <OpsSideNav />
                ) : (
                  <SideNav />
                )}
              </ResizableSidebar>
              <Drawer state={drawer}>
                <Drawer.Backdrop>
                  <Drawer.Content placement="left">
                    <Drawer.Dialog className="w-[85vw] max-w-80">
                      <Drawer.Body className="p-0">
                        {inWikiSpace ? (
                          <WikiSidebar onNavigate={drawer.close} />
                        ) : inOps ? (
                          <OpsSideNav onNavigate={drawer.close} />
                        ) : (
                          <MobileNav
                            inProject={inProject}
                            onNavigate={drawer.close}
                          />
                        )}
                      </Drawer.Body>
                    </Drawer.Dialog>
                  </Drawer.Content>
                </Drawer.Backdrop>
              </Drawer>
              <main className={`${sheet} overflow-y-auto`}>
                {/* A new page fades in, instead of replacing the old one with a jump. */}
                <div key={pathname} className="page-enter h-full">
                  {children}
                </div>
              </main>
            </div>,
            true,
          )}
        </CreateProjectProvider>
      </CreateIssueProvider>
    </WorkspaceProvider>
  );
}
