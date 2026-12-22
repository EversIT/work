import { defineConfig } from 'vitepress';

// The pages are the markdown files in `src/`.
//   DOCS_BASE      path the site is served under (default `/`; GitHub Pages project sites need `/<repo>/`)
//   DOCS_DEMO_URL  address of a demo (the frontend image started with DEMO_MODE=true); without it the
//                  navigation has no "Live demo" link
//   DOCS_DEMO_PATH path of the static demo published with the docs (`demo/`, see the docs workflow);
//                  links the demo and sends addresses it was not built with to its start page
const base = process.env.DOCS_BASE ?? '/';
const demoPath = process.env.DOCS_DEMO_PATH ?? '';
// VitePress puts `base` in front of a link that starts with `/` on its own.
const demo = process.env.DOCS_DEMO_URL || (demoPath ? `/${demoPath}` : '');

/**
 * The host serves the site's 404 page for any missing address, the demo's too. A demo address it
 * was not built with (something made in the demo after its last built number) goes to the start of
 * the demo in that language, which says so. Only runs below the demo's path, so docs pages are left
 * alone.
 */
const demoMissing = (root: string) => `(function () {
  var root = ${JSON.stringify(root)};
  var path = location.pathname;
  if (path.indexOf(root) !== 0 || /[?&]missing=/.test(location.search)) return;
  var start = path.indexOf(root + 'de/') === 0 ? root + 'de/' : root;
  if (path === start) return;
  location.replace(start + '?missing=' + encodeURIComponent(path.slice(start.length)));
})();`;

/**
 * The pages are grouped by who reads them. A page is in one section and shows that section's sidebar, so a person
 * who uses work and a person who runs it each see a short list of what is theirs. The pages are flat files in
 * `src/`, so the sidebar of a section is given to each of its pages.
 */
type Item = { text: string; link: string };
type Group = { text: string; collapsed?: boolean; items: Item[] };

const use: Group[] = [
  {
    text: 'Start here',
    items: [
      { text: 'Get started', link: '/getting-started' },
      { text: 'How work is organised', link: '/concepts' },
    ],
  },
  {
    text: 'Plan and track',
    items: [
      { text: 'Boards, backlog and sprints', link: '/projects' },
      { text: 'Working with issues', link: '/issues' },
      { text: 'Searching with queries', link: '/queries' },
    ],
  },
  {
    text: 'Write and support',
    items: [
      { text: 'Wiki', link: '/wiki' },
      { text: 'Service desks', link: '/service-desk' },
      { text: 'Assets', link: '/asset-management' },
      { text: 'Operations', link: '/operations' },
    ],
  },
  {
    text: 'Automate and stay informed',
    items: [
      { text: 'Automations', link: '/automations' },
      { text: 'Notifications', link: '/notifications' },
      { text: 'AI assistant and MCP', link: '/ai' },
    ],
  },
  { text: 'You', items: [{ text: 'Your account', link: '/account' }] },
];

const run: Group[] = [
  {
    text: 'Set up',
    items: [
      { text: 'Install with Docker', link: '/install' },
      { text: 'Install without Docker', link: '/install-native' },
      { text: 'Run on Kubernetes', link: '/kubernetes' },
      { text: 'Configuration', link: '/CONFIGURATION' },
      { text: 'People and access', link: '/access' },
    ],
  },
  {
    text: 'Look after it',
    items: [
      { text: 'Upgrade and backup', link: '/operate' },
      { text: 'How work works', link: '/how-it-works' },
      { text: 'Apps and the marketplace', link: '/apps' },
      { text: 'Data migration', link: '/DATA-MIGRATION' },
    ],
  },
  {
    text: 'Security and privacy',
    items: [
      { text: 'Security model', link: '/SECURITY-MODEL' },
      { text: 'Privacy and the GDPR', link: '/privacy' },
    ],
  },
];

const build: Group[] = [
  {
    text: 'Connect',
    items: [
      { text: 'Using the API', link: '/api' },
      { text: 'Build an app', link: '/build-apps' },
    ],
  },
  {
    text: 'Contribute',
    items: [
      { text: 'Development', link: '/DEVELOPMENT' },
      { text: 'Architecture', link: '/ARCHITECTURE' },
    ],
  },
];

const links = (groups: Group[]) =>
  groups.flatMap((g) => g.items.map((i) => i.link));
const sidebar = Object.fromEntries([
  ...links(use).map((l) => [l, use]),
  ...links(run).map((l) => [l, run]),
  ...links(build).map((l) => [l, build]),
]);
// The top bar marks the section the page is in.
const matcher = (groups: Group[]) => `^(${links(groups).join('|')})`;
const useMatch = matcher(use);
const runMatch = matcher(run);
const buildMatch = matcher(build);

export default defineConfig({
  title: 'work',
  description:
    'Self-hosted work management: projects, boards, sprints, automations and a documented API.',
  lang: 'en-US',
  base,
  srcDir: './src',
  outDir: '../../dist/apps/docs',
  cleanUrls: true,
  lastUpdated: true,
  markdown: {
    config: (md) => {
      // A paragraph that begins with "Next:" ends a page with where to go next, and is drawn as a box.
      md.core.ruler.push('next-steps', (state) => {
        const t = state.tokens;
        for (let i = 0; i + 1 < t.length; i++) {
          if (
            t[i].type === 'paragraph_open' &&
            t[i + 1].type === 'inline' &&
            /^(\*\*)?Next( steps)?:?(\*\*)?:?\s/i.test(t[i + 1].content)
          ) {
            t[i].attrJoin('class', 'next-steps');
          }
        }
        return true;
      });
    },
  },
  head: [
    ['link', { rel: 'icon', href: `${base}logo.svg`, type: 'image/svg+xml' }],
    ...(demoPath
      ? ([['script', {}, demoMissing(`${base}${demoPath}`)]] as [
          string,
          Record<string, string>,
          string,
        ][])
      : []),
  ],
  themeConfig: {
    logo: '/logo.svg',
    nav: [
      { text: 'Use', link: '/getting-started', activeMatch: useMatch },
      { text: 'Run', link: '/install', activeMatch: runMatch },
      { text: 'Build', link: '/build-apps', activeMatch: buildMatch },
      ...(demo ? [{ text: 'Live demo', link: demo, target: '_blank' }] : []),
      { text: 'Changelog', link: 'https://github.com/EversIT/work/releases' },
    ],
    sidebar,
    outline: { level: [2, 3], label: 'On this page' },
    socialLinks: [{ icon: 'github', link: 'https://github.com/EversIT/work' }],
    editLink: {
      pattern: 'https://github.com/EversIT/work/edit/main/apps/docs/src/:path',
      text: 'Edit this page on GitHub',
    },
    search: { provider: 'local' },
    footer: { message: 'Released under the MIT license.' },
  },
});
