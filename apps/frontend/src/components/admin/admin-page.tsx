'use client';

import {
  Activity,
  ArchiveRestore,
  Bot,
  Building2,
  LayoutDashboard,
  Library,
  Puzzle,
  Store,
  Palette,
  ScrollText,
  Server,
  ShieldCheck,
  Users as UsersIcon,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { notFound } from 'next/navigation';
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
  const section = (segment ?? 'overview') as Section;
  if (!SECTIONS.includes(section)) notFound();
  const t = useTranslations('admin');
  const locale = useLocale();
  const brand = useBranding();
  const me = useCurrentUser();
  const apps = body(useListAppContributions().data);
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
    { label: t('group.setup'), items: [item('appearance'), item('ai')] },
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
              href: routes.appPage(app.installation_id, 'admin', pg.id),
              icon: Puzzle,
              label: pickText(pg.title, locale),
              testId: `admin-app-${app.ext_id}-${pg.id}`,
            })),
        ),
      ],
    },
  ];
  return (
    <div data-testid="admin-page">
      <SettingsShell
        back={{ href: routes.home(), label: t('back'), testId: 'admin-back' }}
        identity={{
          initials: brand.title.slice(0, 1).toUpperCase(),
          name: brand.title,
          caption: t('title'),
        }}
        groups={groups}
        activeId={section}
        trail={`${t('title')} / ${t(`tab.${section}`)}`}
        page={{
          icon: section === 'overview' ? Activity : ICON[section],
          title: t(`tab.${section}`),
          description: t(`intro.${section}`),
        }}
      >
        {section === 'overview' && <Overview />}
        {section === 'users' && <Users meId={me.id} />}
        {section === 'permissions' && <Permissions />}
        {section === 'projects' && <Projects />}
        {section === 'ai' && <AiSettings />}
        {section === 'appearance' && <Appearance />}
        {section === 'system' && <System />}
        {section === 'backups' && <Backups />}
        {section === 'audit' && <AuditLog />}
        {section === 'apps' && <Apps />}
        {section === 'marketplace' && <Marketplace />}
        {section === 'repositories' && <Repositories />}
      </SettingsShell>
    </div>
  );
}
