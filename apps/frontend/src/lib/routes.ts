/**
 * Every address of the app, in one place. A workspace is identified by its key (`ACME`, the prefix
 * of its issue keys), never by an id, so a link can be read and typed:
 * `/software/projects/ACME/summary`, `/browse/ACME-12`.
 */
/** The path the app is served under (`/demo`), or nothing. Needed for links built by hand. */
export const BASE_PATH = process.env.NEXT_PUBLIC_BASE_PATH ?? '';

/** Where a project of the given key lives (`/software/projects/ACME`). */
const project = (key: string) => `/software/projects/${key}`;

/** A page title as it appears at the end of a wiki address: cosmetic, the id finds the page. */
export function titleSlug(title: string | undefined): string {
  return (title ?? '')
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .trim()
    .replace(/[^A-Za-z0-9]+/g, '+')
    .replace(/^\+|\+$/g, '')
    .slice(0, 80);
}

/**
 * The addresses of the app (`/software/projects/ACME/boards/team`,
 * `/browse/ACME-12`, `/wiki/spaces/ENG/pages/<id>/Title`).
 */
export const routes = {
  home: () => '/',
  /** One's tasks: own to-do lists and the checklist items given to one. */
  tasks: () => '/tasks',
  /** A page an app contributes (`kind`: `user` or `admin`). */
  appPage: (installation: string, kind: 'user' | 'admin', page: string) =>
    `/apps?${new URLSearchParams({ i: installation, k: kind, p: page })}`,
  /** A page an app adds to a project, shown inside it. */
  projectApp: (key: string, slug: string, installation: string, page: string) =>
    `${project(key)}/boards/${slug}/apps?${new URLSearchParams({ i: installation, p: page })}`,
  /** A workspace (a project): its boards and the issues assigned to you. */
  workspace: (key: string) => `${project(key)}/summary`,
  /** A board or list inside a workspace. */
  project: (key: string, slug: string) => `${project(key)}/boards/${slug}`,
  backlog: (key: string, slug: string) =>
    `${project(key)}/boards/${slug}/backlog`,
  /** Named links to places outside the app. */
  shortcuts: (key: string, slug: string) =>
    `${project(key)}/boards/${slug}/shortcuts`,
  /** The wiki spaces and pages that belong to the project. */
  docs: (key: string, slug: string) => `${project(key)}/boards/${slug}/docs`,
  /** Pages of widgets that put questions to the issues. */
  dashboards: (key: string, slug: string, id?: string) =>
    `${project(key)}/boards/${slug}/dashboards${id ? `?${new URLSearchParams({ d: id })}` : ''}`,
  /** The issue search shown inside a board, so its sidebar stays. */
  boardIssues: (key: string, slug: string, query?: string, filter?: string) => {
    const p = new URLSearchParams();
    if (query) p.set('jql', query);
    if (filter) p.set('filter', filter);
    return `${project(key)}/boards/${slug}/issues${p.size ? `?${p}` : ''}`;
  },
  /** What the project is trying to reach. */
  goals: (key: string, slug: string) => `${project(key)}/boards/${slug}/goals`,
  /** The intake forms of a board. */
  forms: (key: string, slug: string) => `${project(key)}/boards/${slug}/forms`,
  /** The parts of the product issues belong to. */
  components: (key: string, slug: string) =>
    `${project(key)}/boards/${slug}/components`,
  /** Every file attached to an issue of a board. */
  files: (key: string, slug: string) => `${project(key)}/boards/${slug}/files`,
  /** The issues put away on a board. */
  archive: (key: string, slug: string) =>
    `${project(key)}/boards/${slug}/archive`,
  /** How work flows through a board: times, throughput, sprints. */
  reports: (key: string, slug: string) =>
    `${project(key)}/boards/${slug}/reports`,
  /** The releases of the project, shown inside one of its boards. */
  releases: (key: string, slug: string) =>
    `${project(key)}/boards/${slug}/releases`,
  projectSettings: (key: string, slug: string, section?: string) =>
    `${project(key)}/boards/${slug}/settings${section ? `/${section}` : ''}`,
  workspaceSettings: (key: string, section?: string) =>
    `${project(key)}/settings${section ? `/${section}` : ''}`,
  /** An issue reached from its workspace. */
  issue: (key: string, issueKey: string) =>
    `${project(key)}/issues/${issueKey}`,
  /** Issue search with the query language, optionally with a query or a saved filter. */
  issues: (key: string, query?: string, filter?: string) => {
    const p = new URLSearchParams();
    if (query) p.set('jql', query);
    if (filter) p.set('filter', filter);
    return `${project(key)}/issues${p.size ? `?${p}` : ''}`;
  },
  /** The short address of an issue; what people share. */
  browse: (issueKey: string) => `/browse/${issueKey}`,
  /** All wiki spaces and the search. */
  /** The instance administration, or one of its sections. */
  /** A page an installed app adds to the administration; the sidebar stays. */
  adminApp: (installation: string, page: string) =>
    `/admin/app?${new URLSearchParams({ i: installation, p: page })}`,
  admin: (section?: string) => (section ? `/admin/${section}` : '/admin'),
  wiki: () => '/wiki/spaces',
  /** Assets: the object schemas of the organisation. */
  assets: () => '/assets',
  /** An object schema, optionally with a query. */
  assetSchema: (key: string, query?: string) =>
    `/assets/schemas/${key}${query ? `?aql=${encodeURIComponent(query)}` : ''}`,
  /** An asset object by its key (`IT-12`). */
  assetObject: (key: string) => `/assets/objects/${key}`,
  /** The service desk portal: the desks the user may raise requests with, and their requests. */
  portal: () => '/servicedesk',
  /** One desk of the portal (by its board id): raise a request, see your requests there. */
  portalDesk: (id: string) => `/servicedesk/${id}`,
  /** A request as its reporter sees it in the portal. */
  portalRequest: (key: string) => `/servicedesk/requests/${key}`,
  /** A wiki space; it opens on its home page. */
  wikiSpace: (space: string) => `/wiki/spaces/${space}/overview`,
  /** A page by its number in the space; the title at the end is only for people to read. */
  wikiPage: (space: string, page: number | string, title?: string) => {
    const t = titleSlug(title);
    return `/wiki/spaces/${space}/pages/${page}${t ? `/${t}` : ''}`;
  },
  wikiHistory: (space: string, page: number | string) =>
    `/wiki/spaces/${space}/history/${page}`,
  /** A page shared with a link; opens without a login. */
  sharedPage: (token: string) => `/shared?token=${encodeURIComponent(token)}`,
  wikiTrash: (space: string) => `/wiki/spaces/${space}/trash`,
  /** Settings of one wiki space. */
  wikiSpaceSettings: (space: string, section?: string) =>
    `/wiki/spaces/${space}/settings${section ? `/${section}` : ''}`,
  /** Settings of the wiki as a whole. */
  wikiSettings: (section?: string) =>
    `/wiki/settings${section ? `/${section}` : ''}`,
  /** Operations of a workspace: alerts, incidents, who is on call, and their set-up. */
  opsAlerts: (key: string) => `${project(key)}/operations/alerts`,
  opsAlert: (key: string, n: number | string) =>
    `${project(key)}/operations/alerts/${n}`,
  opsIncidents: (key: string) => `${project(key)}/operations/incidents`,
  opsIncident: (key: string, n: number | string) =>
    `${project(key)}/operations/incidents/${n}`,
  opsOnCall: (key: string) => `${project(key)}/operations/on-call`,
  opsSettings: (key: string, section?: string) =>
    `${project(key)}/operations/settings${section ? `/${section}` : ''}`,
  automation: (
    key: string,
    id: string,
    listId?: string,
    describe?: string,
    template?: string,
  ) => {
    const q = new URLSearchParams();
    if (listId) q.set('list', listId);
    if (describe) q.set('describe', describe);
    if (template) q.set('template', template);
    const query = q.toString();
    return `${project(key)}/settings/automations/rule/${id}${query ? `?${query}` : ''}`;
  },
};

/** The query parameter that opens an issue over a board or backlog (`?selectedIssue=ACME-12`). */
export const SELECTED_ISSUE = 'selectedIssue';

/** `ACME-12` -> `{ key: 'ACME', number: 12 }`, or null when it is not an issue key. */
export function parseIssueKey(
  value: string,
): { key: string; number: number } | null {
  const m = /^([A-Za-z][A-Za-z0-9]{1,9})-([1-9][0-9]{0,8})$/.exec(value);
  return m ? { key: m[1].toUpperCase(), number: Number(m[2]) } : null;
}
