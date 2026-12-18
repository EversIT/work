// Takes the screenshots of the documentation from the demo, so they show made-up data only.
// Run the demo first (DEMO_MODE=true), then:  node scripts/docs-screenshots.mjs [url]
// REQUEST_NUMBER is the issue number of the first service desk request in the demo data.
import { chromium } from 'playwright';

const BASE = process.argv[2] ?? 'http://localhost:3000';
const OUT = 'apps/docs/src/public/screenshots';
const PROJECT = '/software/projects/ACME';
const BOARD = `${PROJECT}/boards/platform`;

/** File name, address and the text that shows the page is there. */
const SHOTS = [
  ['board', BOARD, 'Sprint 2', { height: 560 }],
  ['board-dark', BOARD, 'Sprint 2', { height: 560, dark: true }],
  ['backlog', `${BOARD}/backlog`, 'Create sprint'],
  ['issue', `${PROJECT}/issues/ACME-4`, 'Activity'],
  ['ops-alerts', `${PROJECT}/operations/alerts`, 'Checkout API error rate'],
  ['ops-oncall', `${PROJECT}/operations/on-call`, 'SRE primary'],
  ['ops-incident', `${PROJECT}/operations/incidents/1`, 'Checkout failing'],
  [
    'servicedesk-agent',
    `${PROJECT}/issues/ACME-__REQUEST__`,
    'Great, thank you!',
  ],
  [
    'servicedesk-portal',
    `/servicedesk/requests/ACME-__REQUEST__`,
    'Great, thank you!',
  ],
  ['backups', `/admin/backups`, 'Restore from a file'],
];

const request = process.env.REQUEST_NUMBER ?? '28';
const browser = await chromium.launch({
  channel: 'chrome',
  args: ['--lang=en-US'],
});
for (const [name, path, text, { height = 900, dark = false } = {}] of SHOTS) {
  const context = await browser.newContext({
    viewport: { width: 1440, height },
    locale: 'en-US',
    timezoneId: 'Europe/Berlin',
    colorScheme: dark ? 'dark' : 'light',
    reducedMotion: 'reduce',
  });
  if (dark)
    await context.addInitScript(() => localStorage.setItem('theme', 'dark'));
  const page = await context.newPage();
  await page.goto(BASE + path.replace('__REQUEST__', request));
  await page
    .getByText(text)
    .first()
    .waitFor({ timeout: 60_000 })
    .catch(async (error) => {
      await page.screenshot({ path: 'tmp-docs-failed.png' });
      console.error(name, page.url());
      throw error;
    });
  // The development server's badge and the demo notice are no part of the app.
  await page.addStyleTag({
    content:
      'nextjs-portal, [data-testid="demo-banner"] { display: none !important }',
  });
  await page.waitForLoadState('networkidle');
  // The portal as the customer sees it: they have no board to open.
  if (name === 'servicedesk-portal')
    await page
      .getByRole('link', { name: 'Open in board' })
      .or(page.getByRole('button', { name: 'Open in board' }))
      .evaluate((el) => el.remove());
  // The agent's view is about the conversation with the customer, further down.
  if (name === 'servicedesk-agent')
    await page
      .getByText('Great, thank you!')
      .evaluate((el) => el.scrollIntoView({ block: 'center' }));
  await page.waitForTimeout(1500);
  await page.screenshot({ path: `${OUT}/${name}.png` });
  console.log(name);
  await context.close();
}
await browser.close();
