'use client';

import { ChevronDown, type LucideIcon } from 'lucide-react';
import {
  BackLink,
  InitialsAvatar,
  NavItem as Item,
  SidebarHeader,
} from '../ui/nav';
import { SCOPES, type ScopeId } from '../../lib/settings-scopes';
import { PageHeader, SettingsSkeleton } from '../ui/settings';
import { OtherSettings, ScopeChip, ScopeNote } from './scope';

export type NavItem = {
  id: string;
  href: string;
  icon: LucideIcon;
  label: string;
  testId: string;
};
export type NavGroup = { label: string; items: NavItem[] };

function NavLink({
  item,
  active,
  suffix = '',
}: {
  item: NavItem;
  active: boolean;
  suffix?: string;
}) {
  return (
    <Item
      href={item.href}
      active={active}
      icon={item.icon}
      testId={`${item.testId}${suffix}`}
      compact={!!suffix}
    >
      {item.label}
    </Item>
  );
}

/**
 * The frame of every settings area (project, workspace, account):
 * a sidebar of grouped sections on the left, and on the right a page that says what it is for.
 * Choosing a section re-plays a short entrance, so the change reads as navigation.
 */
export function SettingsShell({
  scope,
  back,
  identity,
  groups,
  activeId,
  trail,
  page,
  ready = true,
  children,
}: {
  /** What these settings apply to; named at the top and coloured throughout. */
  scope: ScopeId;
  back: { href: string; label: string; testId: string };
  identity: {
    initials: string;
    name: string;
    caption: string;
    /** A mark of its own (a logo) instead of the initials. */
    avatar?: React.ReactNode;
  };
  groups: NavGroup[];
  activeId: string;
  /** Breadcrumb above the page title. */
  trail: string;
  page: {
    icon: LucideIcon;
    title: string;
    description: string;
    /** For a page of tiles, which needs more room than a form. */
    wide?: boolean;
  };
  ready?: boolean;
  children: React.ReactNode;
}) {
  const all = groups.flatMap((g) => g.items);
  return (
    <div className="flex h-full">
      <aside
        className={`hidden h-full w-64 shrink-0 flex-col gap-3 overflow-y-auto rounded-l-xl border-r border-t-2 border-separator bg-surface-secondary/50 p-3 md:flex ${SCOPES[scope].edge}`}
        data-scope={scope}
      >
        <BackLink href={back.href} testId={back.testId}>
          {back.label}
        </BackLink>
        <ScopeChip scope={scope} className="self-start" />
        <SidebarHeader
          avatar={
            identity.avatar ?? <InitialsAvatar initials={identity.initials} />
          }
          title={identity.name}
          caption={identity.caption}
        />
        <ScopeNote scope={scope} />
        <nav aria-label={identity.caption} className="flex flex-col gap-4 pt-1">
          {groups.map((g) => (
            // A tree: every group can be folded; the one holding the open page starts open.
            <details key={g.label} open className="group/section">
              <summary className="flex h-7 cursor-pointer list-none items-center justify-between rounded-lg px-2.5 text-[11px] font-semibold uppercase tracking-wider text-muted/80 hover:bg-default [&::-webkit-details-marker]:hidden">
                {g.label}
                <ChevronDown
                  size={14}
                  className="transition-transform group-open/section:rotate-180"
                />
              </summary>
              <div className="flex flex-col gap-0.5 pt-0.5">
                {g.items.map((item) => (
                  <NavLink
                    key={item.id}
                    item={item}
                    active={item.id === activeId}
                  />
                ))}
              </div>
            </details>
          ))}
        </nav>
        <OtherSettings current={scope} />
      </aside>

      <main className="min-w-0 flex-1 overflow-y-auto px-4 py-6 md:px-10 md:py-8">
        {/* Small screens: the same sections as a strip that scrolls sideways. */}
        <nav
          aria-label={identity.caption}
          className="sticky top-0 z-20 -mx-4 mb-4 flex gap-1 overflow-x-auto border-b border-separator bg-surface px-4 py-1.5 md:hidden"
        >
          {all.map((item) => (
            <NavLink
              key={item.id}
              item={item}
              active={item.id === activeId}
              suffix="-mobile"
            />
          ))}
        </nav>

        <div className={`mx-auto ${page.wide ? 'max-w-5xl' : 'max-w-3xl'}`}>
          {!ready ? (
            <SettingsSkeleton />
          ) : (
            <div key={activeId}>
              <p className="mb-3 flex items-center gap-2 text-xs text-muted">
                <ScopeChip scope={scope} />
                {trail}
              </p>
              <PageHeader
                icon={page.icon}
                title={page.title}
                description={page.description}
              />
              {children}
            </div>
          )}
        </div>
      </main>
    </div>
  );
}
