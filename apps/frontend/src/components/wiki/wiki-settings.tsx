'use client';

import { Button, Chip } from '@heroui/react';
import {
  FolderTree,
  Globe,
  LayoutTemplate,
  Lock,
  Settings,
} from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import Link from 'next/link';
import { notFound } from 'next/navigation';
import { useState } from 'react';
import { routes } from '../../lib/routes';
import { builtInTemplates } from '../../lib/wiki-templates';
import { SettingsShell, type NavGroup } from '../settings/settings-shell';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { Panel, Stagger, nth } from '../ui/settings';
import { CreateWikiSpaceDialog } from './create-wiki-space-dialog';
import { SpaceAvatar } from './space-avatar';
import { useWikiSpaces } from './wiki-api';
import { WIKI_SECTIONS } from '../../lib/sections';

const SECTIONS = WIKI_SECTIONS;
type Section = (typeof SECTIONS)[number];
const ICON = { spaces: FolderTree, templates: LayoutTemplate } as const;

/**
 * The wiki's own settings, behind the gear while you are in the wiki but in no space: its spaces
 * with the way to each one's settings, and the templates every space starts with.
 */
export function WikiSettings({ segment }: { segment?: string }) {
  const section = (segment ?? 'spaces') as Section;
  if (!SECTIONS.includes(section)) notFound();
  const t = useTranslations('wikiSettings');
  const ta = useTranslations('apps');
  const ctx = useWorkspaceCtx();
  const item = (s: Section) => ({
    id: s,
    href: routes.wikiSettings(s === 'spaces' ? undefined : s),
    icon: ICON[s],
    label: t(`nav.${s}`),
    testId: `wiki-settings-${s}`,
  });
  const groups: NavGroup[] = [
    { label: ta('wiki.name'), items: [item('spaces'), item('templates')] },
  ];
  return (
    <SettingsShell
      scope="wiki"
      back={{
        href: routes.wiki(),
        label: t('backToWiki'),
        testId: 'back-to-wiki',
      }}
      identity={{
        initials: 'W',
        name: ctx.workspace?.name ?? '…',
        caption: ta('wiki.settings'),
      }}
      groups={groups}
      activeId={section}
      trail={`${ta('wiki.name')} / ${ta('wiki.settings')}`}
      page={{
        icon: ICON[section],
        title: t(`page.${section}.title`),
        description: t(`page.${section}.description`),
      }}
    >
      {section === 'spaces' ? <Spaces /> : <BuiltIn />}
    </SettingsShell>
  );
}

function Spaces() {
  const t = useTranslations('wikiSettings');
  const ctx = useWorkspaceCtx();
  const { spaces } = useWikiSpaces(ctx.workspaceId);
  const [creating, setCreating] = useState(false);
  return (
    <Panel testId="wiki-settings-space-list">
      <Panel.Header>
        <div>
          <Panel.Title>{t('spaces')}</Panel.Title>
          <Panel.Description>
            {t('spacesCount', { count: spaces.length })}
          </Panel.Description>
        </div>
        <Button size="sm" onPress={() => setCreating(true)}>
          {t('newSpace')}
        </Button>
      </Panel.Header>
      <Stagger as="ul" className="divide-y divide-separator">
        {spaces.map((s, i) => (
          <li
            key={s.id}
            style={nth(i)}
            className="flex items-center gap-3 px-5 py-3"
          >
            <SpaceAvatar spaceKey={s.key} className="size-9 text-xs" />
            <div className="min-w-0 flex-1">
              <Link
                href={routes.wikiSpace(s.key)}
                className="truncate text-sm font-medium hover:underline"
              >
                {s.name}
              </Link>
              <p className="truncate text-xs text-muted">
                {s.description || s.key}
              </p>
            </div>
            <Chip size="sm">
              {s.access_type === 'private' ? (
                <Lock size={12} />
              ) : (
                <Globe size={12} />
              )}
              <Chip.Label>
                {t(
                  `access.${s.access_type === 'private' ? 'private' : 'public'}.short`,
                )}
              </Chip.Label>
            </Chip>
            {s.can_admin && (
              <Link
                href={routes.wikiSpaceSettings(s.key)}
                aria-label={t('openSettings', { name: s.name })}
                className="flex size-8 items-center justify-center rounded-lg text-muted hover:bg-default hover:text-foreground"
              >
                <Settings size={16} />
              </Link>
            )}
          </li>
        ))}
      </Stagger>
      <CreateWikiSpaceDialog
        workspaceId={ctx.workspaceId}
        isOpen={creating}
        onClose={() => setCreating(false)}
      />
    </Panel>
  );
}

function BuiltIn() {
  const t = useTranslations('wikiSettings');
  const locale = useLocale();
  return (
    <Panel>
      <Panel.Header>
        <div>
          <Panel.Title>{t('builtInTemplates')}</Panel.Title>
          <Panel.Description>{t('builtInTemplatesHelp')}</Panel.Description>
        </div>
      </Panel.Header>
      <ul className="divide-y divide-separator">
        {builtInTemplates(locale).map((tpl) => (
          <li key={tpl.id} className="px-5 py-3">
            <p className="text-sm font-medium">{tpl.name}</p>
            <p className="text-xs text-muted">{tpl.description}</p>
          </li>
        ))}
      </ul>
    </Panel>
  );
}
