import {
  BookOpen,
  Boxes,
  House,
  KanbanSquare,
  type LucideIcon,
} from 'lucide-react';
import { routes } from './routes';

/**
 * The apps of the instance, as in Atlassian's app switcher: each has its own mark, colour, start
 * page and settings. The shell (top bar, switcher, colours) is built from this list only, so a new
 * app is one entry here plus its pages.
 */
export type AppId = 'home' | 'projects' | 'wiki' | 'assets';

/** What an app needs to know to build its links. */
export type AppPlace = {
  /** Key of the workspace you are in (`ACME`), if any. */
  workspaceKey?: string;
  /** Key of the wiki space you are in (`ENG`), if any. */
  spaceKey?: string;
};

export type AppDef = {
  id: AppId;
  icon: LucideIcon;
  /** Gradient of the app's mark (Tailwind classes). */
  tone: string;
  /** Test id of its entry in the switcher; kept stable for the tests. */
  testId: string;
  /** Does the address belong to this app? */
  match: (pathname: string) => boolean;
  /** Its start page. */
  href: (at: AppPlace) => string;
  /** Where its gear leads. */
  settings: (at: AppPlace) => string;
};

export const APPS: readonly AppDef[] = [
  {
    id: 'home',
    icon: House,
    tone: 'from-[#9f8fef] to-[#6e5dc6]',
    testId: 'home-app',
    // Everything that belongs to no app (your account, notifications, the administration).
    match: () => false,
    href: () => routes.home(),
    settings: () => '/settings',
  },
  {
    id: 'projects',
    icon: KanbanSquare,
    tone: 'from-[#2684ff] to-[#0052cc]',
    testId: 'projects-app',
    match: (p) =>
      p.startsWith('/software') ||
      p.startsWith('/browse') ||
      p.startsWith('/tasks'),
    href: (at) =>
      at.workspaceKey ? routes.workspace(at.workspaceKey) : routes.home(),
    settings: (at) =>
      at.workspaceKey ? routes.workspaceSettings(at.workspaceKey) : '/settings',
  },
  {
    id: 'wiki',
    icon: BookOpen,
    tone: 'from-[#36b37e] to-[#00875a]',
    testId: 'wiki-link',
    match: (p) => p.startsWith('/wiki'),
    href: () => routes.wiki(),
    settings: (at) =>
      at.spaceKey
        ? routes.wikiSpaceSettings(at.spaceKey)
        : routes.wikiSettings(),
  },
  {
    id: 'assets',
    icon: Boxes,
    tone: 'from-[#ff991f] to-[#e56910]',
    testId: 'assets-app',
    match: (p) => p.startsWith('/assets'),
    href: () => routes.assets(),
    settings: () => routes.assets(),
  },
];

/** The app an address belongs to; Home for everything outside the apps. */
export function appOf(pathname: string): AppDef {
  return APPS.find((a) => a.match(pathname)) ?? APPS[0];
}

export function appById(id: AppId): AppDef {
  return APPS.find((a) => a.id === id) ?? APPS[0];
}
