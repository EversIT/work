'use client';

import {
  Activity,
  ArchiveRestore,
  Bot,
  Building2,
  LayoutDashboard,
  Library,
  Puzzle,
  Shapes,
  Store,
  Palette,
  ScrollText,
  Server,
  ShieldCheck,
  Users as UsersIcon,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { notFound, useSearchParams } from 'next/navigation';
import { AppPanel } from '../apps/app-panel';
import { useListAppContributions } from '../../api/generated/extensions/extensions';
import { body } from '../../lib/api';
import { pickText } from '../../lib/extensions';
import { useCurrentUser } from '../../lib/hooks';
import { routes } from '../../lib/routes';
import { SettingsShell, type NavGroup } from '../settings/settings-shell';
import { useBranding } from '../brand';
import { AiSettings } from './ai-settings';
import { Appearance } from './appearance';
import { AuditLog } from './audit-log';
import { Backups } from './backups';
import { DiagramSettings } from './diagram-settings';
import { Apps } from './extensions/apps';
import { Marketplace } from './extensions/marketplace';
import { Repositories } from './extensions/repositories';
import { Overview } from './overview';
import { Permissions } from './permissions';
import { Projects } from './projects';
import { System } from './system';
import { Users } from './users';
import { ADMIN_SECTIONS } from '../../lib/sections';

const SECTIONS = ADMIN_SECTIONS;
type Section = (typeof SECTIONS)[number];
const ICON = {
  overview: LayoutDashboard,
  users: UsersIcon,
  permissions: ShieldCheck,
  projects: Building2,
  ai: Bot,
  diagrams: Shapes,
  appearance: Palette,
  system: Server,
  backups: ArchiveRestore,
  audit: ScrollText,
  apps: Puzzle,
  marketplace: Store,
  repositories: Library,
} as const;

/**
 * The instance administration, in the same frame as every other settings area: sections on the
 * left, each with its own address (`/admin/users`, …). The backend answers 404 for everybody who
 * is not an administrator, and so does this page.
 */
export function AdminPage({ segment }: { segment?: string }) {
  // `/admin/app?i=&p=`: a page an installed app adds, shown inside the administration so the
  // sidebar stays.
  const appPage = segment === 'app';
  const section = (appPage ? 'apps' : (segment ?? 'overview')) as Section;
  if (!appPage && !SECTIONS.includes(section)) notFound();
  const q = useSearchParams();
  const t = useTranslations('admin');
  const locale = useLocale();
  const brand = useBranding();
  const me = useCurrentUser();
  const apps = body(useListAppContributions().data);
  const openApp = appPage
    ? apps?.find((a) => a.installation_id === q.get('i'))
    : undefined;
  const openPage = openApp?.pages.find(
    (pg) => pg.kind === 'adminPage' && pg.id === q.get('p'),
  );
  if (!me) return null;
  if (!me.is_instance_admin) {
    return (
      <p className="p-8 text-muted" data-testid="admin-denied">
        {t('denied')}
      </p>
    );
  }
  const item = (s: Section) => ({
    id: s,
    href: routes.admin(s === 'overview' ? undefined : s),
    icon: ICON[s],
    label: t(`tab.${s}`),
    testId: `admin-tab-${s}`,
  });
  const groups: NavGroup[] = [
    {
      label: t('group.instance'),
      items: [item('overview'), item('system'), item('backups'), item('audit')],
    },
    {
      label: t('group.people'),
      items: [item('users'), item('permissions'), item('projects')],
    },
    {
      label: t('group.setup'),
      items: [item('appearance'), item('ai'), item('diagrams')],
    },
    {
      label: t('group.apps'),
      items: [
        item('apps'),
        item('marketplace'),
        item('repositories'),
        // The administration pages the installed apps bring.
        ...(apps ?? []).flatMap((app) =>
          app.pages
            .filter((pg) => pg.kind === 'adminPage')
            .map((pg) => ({
              id: `app-${app.installation_id}-${pg.id}`,
              href: routes.adminApp(app.installation_id, pg.id),
              icon: Puzzle,
              label: pickText(pg.title, locale),
              testId: `admin-app-${app.ext_id}-${pg.id}`,
            })),
        ),
      ],
    },
  ];
  return (
    <div className="h-full" data-testid="admin-page">
      <SettingsShell
        scope="admin"
        back={{ href: routes.home(), label: t('back'), testId: 'admin-back' }}
        identity={{
          initials: brand.title.slice(0, 1).toUpperCase(),
          name: brand.title,
          caption: t('title'),
        }}
        groups={groups}
        activeId={
          appPage && openApp && openPage
            ? `app-${openApp.installation_id}-${openPage.id}`
            : section
        }
        trail={`${t('title')} / ${
          appPage
            ? openPage
              ? pickText(openPage.title, locale)
              : t('tab.apps')
            : t(`tab.${section}`)
        }`}
        ready={!appPage || !!apps}
        page={{
          wide: !appPage && section === 'marketplace',
          icon: section === 'overview' ? Activity : ICON[section],
          title:
            appPage && openPage
              ? pickText(openPage.title, locale)
              : t(`tab.${section}`),
          description:
            appPage && openApp ? openApp.name : t(`intro.${section}`),
        }}
      >
        {appPage && openApp && openPage && (
          <AppPanel app={openApp} page={openPage} kind="adminPage" />
        )}
        {appPage && apps && !openPage && (
          <p className="text-sm text-muted" data-testid="app-page-missing">
            {t('appPageMissing')}
          </p>
        )}
        {!appPage && section === 'overview' && <Overview />}
        {!appPage && section === 'users' && <Users meId={me.id} />}
        {!appPage && section === 'permissions' && <Permissions />}
        {!appPage && section === 'projects' && <Projects />}
        {!appPage && section === 'ai' && <AiSettings />}
        {!appPage && section === 'diagrams' && <DiagramSettings />}
        {!appPage && section === 'appearance' && <Appearance />}
        {!appPage && section === 'system' && <System />}
        {!appPage && section === 'backups' && <Backups />}
        {!appPage && section === 'audit' && <AuditLog />}
        {!appPage && section === 'apps' && <Apps />}
        {!appPage && section === 'marketplace' && <Marketplace />}
        {!appPage && section === 'repositories' && <Repositories />}
      </SettingsShell>
    </div>
  );
}
