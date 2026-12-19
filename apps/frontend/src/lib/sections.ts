/**
 * The sections of the settings pages, as their addresses name them (`/settings/<section>`).
 * Here rather than in the pages' (client) components, so the server can list them too: the
 * static build of the demo renders one page per section.
 */

export const ACCOUNT_SECTIONS = [
  'overview',
  'profile',
  'appearance',
  'notifications',
  'security',
  'sessions',
  'api-tokens',
] as const;

export const ADMIN_SECTIONS = [
  'overview',
  'users',
  'permissions',
  'projects',
  'ai',
  'diagrams',
  'appearance',
  'system',
  'backups',
  'audit',
  'apps',
  'marketplace',
  'repositories',
] as const;

export const WORKSPACE_SECTIONS = [
  'details',
  'people',
  'issue-types',
  'spaces',
  'automations',
] as const;

export const PROJECT_SECTIONS = [
  'details',
  'access',
  'workflow',
  'fields',
  'automations',
  'service-desk',
] as const;

export const WIKI_SECTIONS = ['spaces', 'templates'] as const;

export const WIKI_SPACE_SECTIONS = [
  'details',
  'permissions',
  'templates',
] as const;

export const OPS_SECTIONS = [
  'teams',
  'schedules',
  'escalations',
  'integrations',
] as const;
