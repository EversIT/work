import {
  BookOpen,
  Building2,
  KanbanSquare,
  Shield,
  Siren,
  User,
  type LucideIcon,
} from 'lucide-react';

/**
 * What a settings page applies to. Every settings area names its scope, so it is always clear
 * whether a switch changes something for you, a project, the wiki, or the whole instance.
 *   account    only you
 *   admin      the whole instance
 *   workspace  one workspace: its people, issue types, spaces and rules
 *   project    one project (board or list) inside a workspace
 *   wiki       the wiki of a workspace
 *   space      one wiki space
 *   ops        alerts, on-call and incidents of a workspace
 */
export type ScopeId =
  'account' | 'admin' | 'workspace' | 'project' | 'wiki' | 'space' | 'ops';

export type ScopeDef = {
  icon: LucideIcon;
  /** The colour of the scope's mark and strip (gradient, then a soft background and its text). */
  tone: string;
  soft: string;
  edge: string;
};

export const SCOPES: Record<ScopeId, ScopeDef> = {
  account: {
    icon: User,
    tone: 'from-[#9f8fef] to-[#6e5dc6]',
    soft: 'bg-[#6e5dc6]/12 text-[#7d6fd3]',
    edge: 'border-t-[#6e5dc6]',
  },
  admin: {
    icon: Shield,
    tone: 'from-[#ef5c52] to-[#c9372c]',
    soft: 'bg-[#c9372c]/12 text-[#d9493f]',
    edge: 'border-t-[#c9372c]',
  },
  workspace: {
    icon: Building2,
    tone: 'from-[#8993a4] to-[#505f79]',
    soft: 'bg-[#505f79]/14 text-[#8993a4]',
    edge: 'border-t-[#505f79]',
  },
  project: {
    icon: KanbanSquare,
    tone: 'from-[#2684ff] to-[#0052cc]',
    soft: 'bg-[#0c66e4]/12 text-[#388bff]',
    edge: 'border-t-[#0c66e4]',
  },
  wiki: {
    icon: BookOpen,
    tone: 'from-[#36b37e] to-[#00875a]',
    soft: 'bg-[#1f845a]/12 text-[#2eaa73]',
    edge: 'border-t-[#1f845a]',
  },
  space: {
    icon: BookOpen,
    tone: 'from-[#36b37e] to-[#00875a]',
    soft: 'bg-[#1f845a]/12 text-[#2eaa73]',
    edge: 'border-t-[#1f845a]',
  },
  ops: {
    icon: Siren,
    tone: 'from-[#ff991f] to-[#e56910]',
    soft: 'bg-[#e56910]/12 text-[#e8801f]',
    edge: 'border-t-[#e56910]',
  },
};
