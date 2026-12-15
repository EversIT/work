import { expect, test, type Locator, type Page } from '@playwright/test';
import { register } from './helpers';

const MODEL_URL =
  process.env.E2E_AI_MODEL_URL ??
  `http://127.0.0.1:${process.env.E2E_FAKE_MODEL_PORT ?? 8089}`;

// The first account of an instance administers it, and this file runs first and alone (the
// `admin` project in playwright.config.ts), so its user is that administrator on a fresh stack.
const PNG_1X1 = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==',
  'base64',
);

async function testAiConnectionUntilReady(
  page: Page,
  ai: Locator,
  url: string,
) {
  // The model server may still be loading its model, and a test answer takes a few seconds:
  // test again until it answers. The result field still holds the previous answer at first,
  // so each attempt waits for the expected text itself, not just for any text.
  test.setTimeout(120_000);
  await expect(async () => {
    await ai.getByLabel('Server address').fill(url);
    await ai.getByTestId('ai-test').click();
    await expect(ai.getByTestId('ai-test-result')).toHaveText(
      'The model answered.',
      { timeout: 10_000 },
    );
  }).toPass({ intervals: [1_000, 2_000], timeout: 60_000 });
  // The page itself is not needed any more; kept for the callers' signature.
  void page;
}

test('the administrator sees the instance and changes its name, colour and favicon', async ({
  page,
}) => {
  const u = await register(page);
  await page.getByTestId('user-menu').click();
  const admin = page.getByRole('menuitem', { name: 'Administration' });
  test.skip(
    !(await admin.isVisible()),
    'needs a fresh instance: only its first account is an administrator',
  );
  await admin.click();
  await expect(page.getByTestId('admin-page')).toBeVisible();

  // Overview: counts and configuration, no secrets.
  await expect(page.getByTestId('stat-users')).not.toHaveText('0');
  await expect(page.getByTestId('admin-page')).not.toContainText(
    /jwt|password_hash|token_hash/i,
  );

  // Activity over 30 days, and the deployment: version, migrations, services.
  await expect(page.getByTestId('trend-issues_created')).toBeVisible();
  await page.getByTestId('admin-tab-system').click();
  await expect(page).toHaveURL(/\/admin\/system$/);
  await expect(page.getByTestId('check-migrations')).toContainText(
    'migrations applied',
  );
  // The newest few are listed by name; which ones changes with every release.
  await expect(page.getByTestId('admin-migrations')).toContainText(
    'schema migrations applied',
  );

  // Users: the account is listed with its sign-in methods and cannot be turned off by itself.
  await page.getByTestId('admin-tab-users').click();
  await expect(page.getByTestId('admin-users')).toContainText(u.email);
  await page.getByTestId(`user-actions-${u.email}`).click();
  await expect(
    page.getByRole('menuitem', { name: 'Disable account' }),
  ).toHaveAttribute('aria-disabled', 'true');
  await page.keyboard.press('Escape');
  // One person in a side panel: memberships and open sessions.
  await page.getByTestId(`user-open-${u.email}`).click();
  await expect(page.getByTestId('admin-user-memberships')).toContainText(
    'owner',
  );
  await page.keyboard.press('Escape');
  await page.getByTestId('admin-user-search').fill('nobody-with-this-name');
  await expect(page.getByTestId('admin-users')).toContainText('No users found');

  // Appearance: name, description and accent colour; the favicon.
  await page.getByTestId('admin-tab-appearance').click();
  const form = page.getByTestId('admin-appearance');
  await form.getByLabel('Name of this instance').fill('Acme Tracker');
  await form.getByLabel('Description').fill('Where Acme plans its work');
  await form.getByTestId('accent-input').fill('#1f845a');
  await expect(page.getByTestId('theme-preview')).toHaveCSS(
    '--accent',
    '#1f845a',
  );
  await form.getByTestId('save-branding').click();
  await page.getByTestId('favicon-input').setInputFiles({
    name: 'icon.png',
    mimeType: 'image/png',
    buffer: PNG_1X1,
  });
  await expect(page.getByTestId('favicon-preview')).toHaveAttribute(
    'src',
    /\/api\/v1\/branding\/favicon\?v=/,
  );
  // The app switcher follows at once: the new name and the uploaded logo.
  await page.getByTestId('app-switcher').click();
  await expect(page.getByTestId('brand-name')).toHaveText('Acme Tracker');
  await expect(page.getByTestId('brand-logo').locator('img')).toHaveAttribute(
    'src',
    /\/api\/v1\/branding\/favicon\?v=/,
  );
  await page.keyboard.press('Escape');

  await page.reload();
  await expect(page).toHaveTitle('Acme Tracker');
  await expect(page.locator('meta[name="description"]')).toHaveAttribute(
    'content',
    'Where Acme plans its work',
  );
  await expect(page.locator('link[rel="icon"]').first()).toHaveAttribute(
    'href',
    /\/api\/v1\/branding\/favicon\?v=/,
  );
  expect(
    await page.evaluate(() =>
      getComputedStyle(document.documentElement)
        .getPropertyValue('--accent')
        .trim(),
    ),
  ).toBe('#1f845a');
  // The favicon is a real image served with a locked-down policy.
  const icon = await page.request.get('/api/v1/branding/favicon');
  expect(icon.headers()['content-type']).toBe('image/png');
  expect(icon.headers()['content-security-policy']).toContain('sandbox');

  // AI: off until a self-hosted model is entered; the address is tested, saved, and the app's AI
  // features follow it at once.
  await page.getByTestId('admin-tab-ai').click();
  const ai = page.getByTestId('admin-ai');
  await expect(ai.getByTestId('ai-state')).toHaveText('Off');
  await ai.getByLabel('Server address').fill('http://127.0.0.1:1');
  await ai.getByTestId('ai-test').click();
  await expect(ai.getByTestId('ai-test-result')).toContainText('not reachable');
  await testAiConnectionUntilReady(page, ai, MODEL_URL);
  await ai.getByTestId('ai-save').click();
  await expect(ai.getByTestId('ai-state')).toHaveText('On');
  await expect(ai.getByTestId('ai-source')).toContainText('Set here');

  // The audit log recorded it.
  await page.getByTestId('admin-tab-audit').click();
  await expect(page.getByTestId('admin-audit')).toContainText(
    'branding.update',
  );
  await expect(page.getByTestId('admin-audit')).toContainText('ai.set');
  await expect(page.getByTestId('admin-audit')).toContainText(u.email);

  // Apps: nothing is installed and no repository is known; a repository that cannot be read is refused.
  await page.getByTestId('admin-tab-apps').click();
  await expect(page.getByTestId('apps-empty')).toBeVisible();
  await page.getByTestId('admin-tab-marketplace').click();
  await expect(page.getByTestId('marketplace-no-repos')).toBeVisible();
  await page.getByTestId('admin-tab-repositories').click();
  await page.getByTestId('repo-add').click();
  const repoDialog = page.getByRole('dialog');
  await repoDialog
    .getByLabel('Address of the repository')
    .fill('https://127.0.0.1:1/apps');
  await repoDialog.getByRole('button', { name: 'Read repository' }).click();
  await expect(repoDialog).toContainText('Something went wrong');
  await page.keyboard.press('Escape');

  // Put the defaults back for the tests that follow.
  await page.getByTestId('admin-tab-appearance').click();
  await form.getByLabel('Name of this instance').fill('work');
  await form.getByLabel('Description').fill('Open-source work management');
  await form.getByTestId('accent-input').fill('#0c66e4');
  await form.getByTestId('save-branding').click();
  await page.getByRole('button', { name: 'Use the default' }).click();
  await page.reload();
  await expect(page).toHaveTitle('work');
});

test('everybody else gets no admin area', async ({ page }) => {
  await register(page);
  await page.getByTestId('user-menu').click();
  const admin = page.getByRole('menuitem', { name: 'Administration' });
  test.skip(
    await admin.isVisible(),
    'this account is the administrator of a fresh instance',
  );
  await page.keyboard.press('Escape');
  await page.goto('/admin');
  await expect(page.getByTestId('admin-denied')).toBeVisible();
  expect((await page.request.get('/api/v1/admin/users')).status()).toBe(401); // no token in this request at all
});
