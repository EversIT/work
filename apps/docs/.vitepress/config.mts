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
      { text: 'Install', link: '/install' },
      { text: 'Configuration', link: '/CONFIGURATION' },
      { text: 'Upgrade', link: '/operate' },
      ...(demo ? [{ text: 'Live demo', link: demo, target: '_blank' }] : []),
      { text: 'Changelog', link: 'https://github.com/EversIT/work/releases' },
    ],
    sidebar: [
      {
        text: 'Set up',
        items: [
          { text: 'Install with Docker', link: '/install' },
          { text: 'Run on Kubernetes', link: '/kubernetes' },
          { text: 'Configuration', link: '/CONFIGURATION' },
          { text: 'People and access', link: '/access' },
          { text: 'AI assistant and MCP', link: '/ai' },
          { text: 'Data migration', link: '/DATA-MIGRATION' },
        ],
      },
      {
        text: 'Run',
        items: [
          { text: 'Upgrade and backup', link: '/operate' },
          { text: 'Security model', link: '/SECURITY-MODEL' },
          { text: 'Privacy and the GDPR', link: '/privacy' },
        ],
      },
      {
        text: 'Use',
        items: [
          { text: 'Searching with queries', link: '/queries' },
          { text: 'Wiki', link: '/wiki' },
          { text: 'Assets', link: '/asset-management' },
          { text: 'Operations', link: '/operations' },
          { text: 'Using the API', link: '/api' },
        ],
      },
      {
        text: 'Contributing',
        collapsed: true,
        items: [
          { text: 'Development', link: '/DEVELOPMENT' },
          { text: 'Architecture', link: '/ARCHITECTURE' },
        ],
      },
    ],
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
