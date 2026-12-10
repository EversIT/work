import { expect, test, type Page } from '@playwright/test';
import { createWorkspaceSpaceList, login, register } from './helpers';

async function newPage(page: Page, title: string) {
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Title').fill(title);
  await dialog.getByRole('button', { name: 'Create' }).click();
  await expect(page.getByTestId('wiki-editor')).toBeVisible();
  await expect(page.getByTestId('collab-status')).toContainText('Live');
}

test('a wiki space with pages that are written live, found, versioned and restored', async ({
  page,
  browser,
}) => {
  const user = await register(page);
  await createWorkspaceSpaceList(page);

  // The wiki of the project starts empty; a space is created with a suggested key.
  await page.getByTestId('wiki-link').click();
  await expect(page.getByTestId('wiki-home-title')).toHaveText('Wiki');
  await page.getByTestId('wiki-new-space').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Name').fill('Engineering Docs');
  await expect(dialog.getByLabel('Key')).toHaveValue('ED');
  await dialog.getByRole('button', { name: 'Create' }).click();

  // The space opens on its home page, with the page tree beside it.
  await expect(page.getByTestId('wiki-title')).toHaveText('Engineering Docs');
  await expect(page.getByTestId('wiki-space-name')).toHaveText(
    'Engineering Docs',
  );
  await expect(page.getByTestId('wiki-page-empty')).toBeVisible();

  // A new page opens in the live editor; what is typed is saved without a save button.
  await page.getByTestId('wiki-new-page').click();
  await newPage(page, 'Setup guide');
  const editor = page
    .getByTestId('wiki-editor')
    .getByRole('textbox', { name: 'Page content' });
  await editor.click();
  await page.keyboard.type('## Install');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Clone the repository and run the installer.');
  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.getByTestId('wiki-done').click();
  const article = page.getByTestId('wiki-page');
  await expect(article.locator('h3')).toHaveText('Install');
  await expect(article).toContainText('Clone the repository');
  await expect(page.getByTestId('wiki-node-Setup guide')).toBeVisible();
  const url = page.url();

  // A child page: the tree opens the way to it and the breadcrumbs lead back.
  await page.getByTestId('wiki-more').click();
  await page.getByRole('menuitem', { name: 'Create child page' }).click();
  await newPage(page, 'Troubleshooting');
  await page.getByTestId('wiki-done').click();
  await expect(page.getByTestId('wiki-breadcrumbs')).toContainText(
    'Setup guide',
  );
  await expect(page.getByTestId('wiki-node-Troubleshooting')).toBeVisible();

  // Two editors of one page see each other and each other's text, live.
  await page.goto(`${url}?edit=1`);
  const other = await (await browser.newContext()).newPage();
  await login(other, user);
  await other.waitForURL((u) => !u.pathname.startsWith('/login'));
  await other.goto(`${url}?edit=1`);
  for (const p of [page, other])
    await expect(p.getByTestId('collab-status')).toContainText('Live');
  await page
    .getByTestId('wiki-editor')
    .getByRole('textbox', { name: 'Page content' })
    .click();
  await page.keyboard.press('ControlOrMeta+End');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Ask in the team channel.');
  await expect(
    other
      .getByTestId('wiki-editor')
      .getByRole('textbox', { name: 'Page content' }),
  ).toContainText('Ask in the team channel.');
  await expect(other.getByTestId('collab-peer')).toHaveCount(1);
  await expect(other.getByTestId('collab-caret')).toHaveAttribute(
    'data-name',
    `${user.first} ${user.last}`,
  );
  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await other.close();

  // The search finds the page by a word in its text.
  await page.getByTestId('back-to-wiki').click();
  await page.getByTestId('wiki-search').fill('installer');
  await expect(page.getByTestId('wiki-hit-Setup guide')).toBeVisible();
  await expect(page.getByTestId('wiki-results')).not.toContainText(
    'Troubleshooting',
  );
  await page.getByTestId('wiki-hit-Setup guide').click();

  // The history shows what the version holds.
  await page.getByTestId('wiki-more').click();
  await page.getByRole('menuitem', { name: 'Page history' }).click();
  await expect(page.getByTestId('wiki-versions')).toContainText('Version 1');
  await expect(
    page.getByTestId('wiki-diff').locator('[data-change="added"]').first(),
  ).toBeVisible();

  // A deleted page goes to the trash with its child and comes back.
  await page.goto(url);
  await page.getByTestId('wiki-more').click();
  await page.getByRole('menuitem', { name: 'Move to trash' }).click();
  await page.getByTestId('wiki-delete-confirm').click();
  await expect(page.getByTestId('wiki-node-Setup guide')).toHaveCount(0);
  await page.getByTestId('wiki-trash-link').click();
  await page.getByTestId('wiki-restore-Setup guide').click();
  await expect(page.getByTestId('wiki-trash')).toHaveCount(0);
  await page.goto(url);
  await expect(page.getByTestId('wiki-title')).toHaveText('Setup guide');
  await expect(page.getByTestId('wiki-node-Troubleshooting')).toBeVisible();
});
