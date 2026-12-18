/**
 * The addresses the static build of the demo renders (`STATIC_EXPORT=1`, see
 * `docs/DEVELOPMENT.md`): every page of the made-up data. A static site has no server to render a
 * page for an address it was not built with, so each dynamic route lists its values here. In
 * every other build the lists are empty and the routes render on request as usual.
 *
 * There is room for what visitors create (see `ROOM`); an address past it ends on the host's
 * 404 page, which sends it to the demo's start page (see `apps/docs/.vitepress/config.mts`).
 */
import {
  ACCOUNT_SECTIONS,
  ADMIN_SECTIONS,
  OPS_SECTIONS,
  PROJECT_SECTIONS,
  WIKI_SECTIONS,
  WIKI_SPACE_SECTIONS,
  WORKSPACE_SECTIONS,
} from '../lib/sections';
import { titleSlug } from '../lib/routes';
import { demoAssetKeys } from './assets';
import { lists, requesters, seedCards, workspace } from './seed';
import { demoWikiPages, demoWikiSpaceKeys } from './wiki';

export const STATIC_EXPORT = process.env.STATIC_EXPORT === '1';

type Params = Record<string, string | string[]>;

/**
 * `make()` in the static build, no `generateStaticParams` at all otherwise: even an empty list
 * makes Next treat the route as static (SSG), and the request-time APIs of the root layout then
 * fail at runtime with `DYNAMIC_SERVER_USAGE`.
 */
const only = <T extends Params>(
  make: () => T[],
): (() => Promise<T[]>) | undefined =>
  STATIC_EXPORT ? async () => make() : undefined;

/** An optional catch-all: the bare address and one per section. */
const sections = (list: readonly string[]) => [
  { section: [] as string[] },
  ...list.map((s) => ({ section: [s] })),
];

const KEY = workspace.key_prefix;
/**
 * Room for what visitors create: a page reads its data in the browser, so the page built for
 * `ACME-30` shows an issue made in the demo once it gets that number. Every page weighs a few
 * hundred kilobytes, so the room is small.
 */
const ROOM = { issues: 15, objects: 12, pages: 10, ops: 12 };
const upTo = (n: number) => Array.from({ length: n }, (_, i) => i + 1);
const keys = () =>
  upTo(seedCards().length + ROOM.issues).map((n) => `${KEY}-${n}`);

/** Every page number of every space, with room for new pages. */
const wikiNumbers = () =>
  demoWikiSpaceKeys().flatMap((spaceKey) => {
    const n = demoWikiPages().filter((p) => p.spaceKey === spaceKey).length;
    return upTo(n + ROOM.pages).map((x) => ({ spaceKey, pageId: String(x) }));
  });

export const staticParams = {
  account: only(() => sections(ACCOUNT_SECTIONS)),
  admin: only(() => sections([...ADMIN_SECTIONS, 'app'])),
  wikiSettings: only(() => sections(WIKI_SECTIONS)),
  browse: only(() => keys().map((issueKey) => ({ issueKey }))),
  assetSchemas: only(() =>
    demoAssetKeys().schemas.map((schemaKey) => ({ schemaKey })),
  ),
  assetObjects: only(() => {
    const [schema] = demoAssetKeys().schemas;
    return upTo(demoAssetKeys().objects.length + ROOM.objects).map((n) => ({
      objectKey: `${schema}-${n}`,
    }));
  }),
  serviceDesk: only(() =>
    lists
      .filter((l) => l.type === 'service_desk')
      .map((l) => ({ deskId: l.id })),
  ),
  // The seeded requests, and room for those a visitor raises.
  serviceRequest: only(() => [
    ...Object.keys(requesters).map((n) => ({ requestKey: `${KEY}-${n}` })),
    ...upTo(ROOM.issues).map((n) => ({
      requestKey: `${KEY}-${seedCards().length + n}`,
    })),
  ]),
  wikiSpace: only(() => demoWikiSpaceKeys().map((spaceKey) => ({ spaceKey }))),
  wikiSpaceSettings: only(() =>
    demoWikiSpaceKeys().flatMap((spaceKey) =>
      sections(WIKI_SPACE_SECTIONS).map((s) => ({ spaceKey, ...s })),
    ),
  ),
  wikiHistory: only(() => [
    ...wikiNumbers(),
    ...demoWikiPages().map((p) => ({ spaceKey: p.spaceKey, pageId: p.id })),
  ]),
  wikiPage: only(() => [
    ...wikiNumbers().map((p) => ({ ...p, title: [] as string[] })),
    // The addresses links to the made-up pages have: by number or id, with the title.
    ...demoWikiPages().flatMap((p) =>
      [String(p.number), p.id].flatMap((pageId) => [
        ...(pageId === p.id
          ? [{ spaceKey: p.spaceKey, pageId, title: [] as string[] }]
          : []),
        ...(titleSlug(p.title)
          ? [{ spaceKey: p.spaceKey, pageId, title: [titleSlug(p.title)] }]
          : []),
      ]),
    ),
  ]),
  workspace: only(() => [{ key: KEY }]),
  workspaceSettings: only(() =>
    sections(WORKSPACE_SECTIONS).map((s) => ({ key: KEY, ...s })),
  ),
  opsSettings: only(() =>
    sections(OPS_SECTIONS).map((s) => ({ key: KEY, ...s })),
  ),
  board: only(() => lists.map((l) => ({ key: KEY, slug: l.slug }))),
  boardSettings: only(() =>
    lists.flatMap((l) =>
      sections(PROJECT_SECTIONS).map((s) => ({ key: KEY, slug: l.slug, ...s })),
    ),
  ),
  issue: only(() => keys().map((issueKey) => ({ key: KEY, issueKey }))),
  // Alerts and incidents by number, with room for new ones.
  opsNumber: only(() =>
    upTo(ROOM.ops).map((n) => ({ key: KEY, number: String(n) })),
  ),
};
