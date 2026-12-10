import { expect, test, type Page } from '@playwright/test';
import { createWorkspaceSpaceList, login, register } from './helpers';

/** A page just created opens for editing with its title selected: typing names it. */
async function newPage(page: Page, title: string) {
  const input = page.getByTestId('wiki-title-input');
  await expect(input).toHaveValue('Untitled page');
  await expect(input).toBeFocused();
  await page.keyboard.type(title);
  await page.keyboard.press('Enter');
  await expect(page.getByTestId(`wiki-node-${title}`)).toBeVisible();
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
  // The wiki is its own app, reached through the app switcher at the top right.
  await page.getByTestId('app-switcher').click();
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
  // No question first; the notice could take it back.
  await expect(page.getByText('“Setup guide” was moved to the trash.')).toBeVisible();
  await expect(page.getByTestId('wiki-node-Setup guide')).toHaveCount(0);
  await page.getByTestId('wiki-trash-link').click();
  await page.getByTestId('wiki-restore-Setup guide').click();
  await expect(page.getByTestId('wiki-trash')).toHaveCount(0);
  await page.goto(url);
  await expect(page.getByTestId('wiki-title')).toHaveText('Setup guide');
  await expect(page.getByTestId('wiki-node-Troubleshooting')).toBeVisible();
});

// A real 1x1 PNG, so the browser can draw it.
const PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
  'base64',
);

test('pages get labels, images, attachments and comments with mentions', async ({
  page,
}) => {
  const user = await register(page);
  await createWorkspaceSpaceList(page);
  // The wiki is its own app, reached through the app switcher at the top right.
  await page.getByTestId('app-switcher').click();
  await page.getByTestId('wiki-link').click();
  await page.getByTestId('wiki-new-space').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Name').fill('Handbook');
  await dialog.getByRole('button', { name: 'Create' }).click();
  await expect(page.getByTestId('wiki-title')).toHaveText('Handbook');

  // Labels are normalised and lead to all pages carrying them.
  await page.getByTestId('wiki-add-label').click();
  await page.getByTestId('wiki-label-input').fill('How To');
  await page.keyboard.press('Enter');
  await expect(page.getByTestId('wiki-label-how-to')).toBeVisible();
  await page.getByTestId('wiki-label-how-to').click();
  await expect(page.getByTestId('wiki-label-filter')).toContainText('how-to');
  await expect(page.getByTestId('wiki-hit-Handbook')).toBeVisible();
  await page.getByTestId('wiki-hit-Handbook').click();

  // An image inserted from the toolbar is uploaded, attached and shown in the page.
  await page.getByTestId('wiki-edit').click();
  await expect(page.getByTestId('collab-status')).toContainText('Live');
  await page
    .getByTestId('wiki-editor')
    .getByRole('textbox', { name: 'Page content' })
    .click();
  await page.getByTestId('rich-image-input').setInputFiles({
    name: 'diagram.png',
    mimeType: 'image/png',
    buffer: PNG,
  });
  await expect(
    page.getByTestId('wiki-editor').locator('img.rich-image'),
  ).toHaveAttribute('src', /^blob:/);
  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.getByTestId('wiki-done').click();
  await expect(
    page.getByTestId('wiki-page').locator('article img, img').first(),
  ).toHaveAttribute('src', /^blob:/);
  await expect(page.getByTestId('wiki-attachments')).toContainText(
    'diagram.png',
  );

  // A comment with a mention picked after @, and a reply to it.
  const composer = page.getByTestId('wiki-composer').last();
  await composer.getByRole('textbox').click();
  // With a pause after `@`, as people type: the search must still take the letters.
  await page.keyboard.type('Thanks @');
  await page.waitForTimeout(400);
  await page.keyboard.type('Eve', { delay: 80 });
  await expect(page.getByTestId('mention-option').first()).toHaveText(
    `${user.first} ${user.last}`,
  );
  await page.keyboard.press('Enter');
  await page.keyboard.type('for the diagram.');
  await page.getByTestId('wiki-post-comment').last().click();
  const comment = page.getByTestId('wiki-comment').first();
  await expect(comment).toContainText(
    `Thanks @${user.first} ${user.last} for the diagram.`,
  );
  await comment.getByTestId('wiki-reply').click();
  await page.getByTestId('wiki-composer').first().getByRole('textbox').click();
  await page.keyboard.type('You are welcome.');
  await page.getByTestId('wiki-post-comment').first().click();
  await expect(page.getByTestId('wiki-comment')).toHaveCount(2);

  // Deleting the first comment keeps its place for the reply.
  await comment.getByTestId('wiki-delete-comment').first().click();
  await expect(comment).toContainText('This comment was deleted.');
  await expect(page.getByTestId('wiki-comment').nth(1)).toContainText(
    'You are welcome.',
  );
});
