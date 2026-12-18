import { expect, test, type Page } from '@playwright/test';
import {
  createWorkspaceSpaceList,
  fillSignUp,
  finishSignUp,
  login,
  newUser,
  register,
} from './helpers';

/** A page just created opens for editing with its title selected: typing names it. */
async function newPage(page: Page, title: string) {
  const input = page.getByTestId('wiki-title-input');
  await expect(input).toHaveValue('Untitled page');
  await expect(input).toBeFocused();
  await page.keyboard.type(title);
  await page.keyboard.press('Enter');
  await expect(page.getByTestId(`wiki-node-${title}`)).toBeVisible();
  // It starts with the choice of a template; these tests write on a blank page.
  await page.getByTestId('wiki-template-blank').click();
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
  // A new space opens on its overview; its home page is one click away.
  await page.getByTestId('wiki-open-home').click();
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
  await page.getByTestId('wiki-publish').click();
  const article = page.getByTestId('wiki-page');
  await expect(article.locator('h3')).toHaveText('Install');
  await expect(article).toContainText('Clone the repository');
  await expect(page.getByTestId('wiki-node-Setup guide')).toBeVisible();
  // Its address is short: the space, the page's number and its title.
  await expect(page).toHaveURL(/\/wiki\/spaces\/ED\/pages\/2\/Setup\+guide$/);
  const url = page.url();

  // A child page: the tree opens the way to it and the breadcrumbs lead back.
  await page.getByTestId('wiki-more').click();
  await page.getByRole('menuitem', { name: 'Create child page' }).click();
  await newPage(page, 'Troubleshooting');
  await page.getByTestId('wiki-publish').click();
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
  await expect(
    page.getByText('“Setup guide” was moved to the trash.'),
  ).toBeVisible();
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
  // A new space opens on its overview; its home page is one click away.
  await page.getByTestId('wiki-open-home').click();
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
  await page.keyboard.type('Read this first.');
  await page.keyboard.press('Enter');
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
  await page.getByTestId('wiki-publish').click();
  await expect(
    page.getByTestId('wiki-page').locator('article img, img').first(),
  ).toHaveAttribute('src', /^blob:/);
  // The picture is one of the page's attachments, listed from the page's menu.
  await page.getByTestId('wiki-more').click();
  await page.getByRole('menuitem', { name: 'Attachments' }).click();
  await expect(page.getByTestId('wiki-attachments')).toContainText(
    'diagram.png',
  );

  const files = page.getByRole('dialog', { name: 'Attachments' });
  await files.getByRole('button', { name: 'Close' }).click();
  await expect(files).toBeHidden();

  // A comment about the whole page is written below it.
  await page.getByTestId('wiki-write-comment').click();
  await page.getByTestId('wiki-composer').getByRole('textbox').click();
  await page.keyboard.type('Nice page.');
  await page.getByTestId('wiki-post-comment').click();
  await expect(page.getByTestId('wiki-page-thread')).toContainText(
    'Nice page.',
  );

  // A comment on a passage: select it, press "Comment" and write; a mention picked after @.
  await page
    .getByTestId('rich-view')
    .getByText('Read this first.')
    .selectText();
  await page.getByTestId('wiki-comment-selection').click();
  const draft = page.getByTestId('wiki-comment-draft');
  await expect(draft).toContainText('Read this first.');
  await expect(draft.getByRole('textbox')).toBeFocused();
  // With a pause after `@`, as people type: the search must still take the letters.
  await page.keyboard.type('Thanks @');
  await page.waitForTimeout(400);
  await page.keyboard.type('Eve', { delay: 80 });
  await expect(page.getByTestId('mention-option').first()).toHaveText(
    `${user.first} ${user.last}`,
  );
  await page.keyboard.press('Enter');
  await page.keyboard.type('for the diagram.');
  await draft.getByTestId('wiki-post-comment').click();
  const thread = page.getByTestId('wiki-thread');
  await expect(thread).toHaveCount(1);
  await expect(thread).toContainText('Read this first.');
  const comment = thread.getByTestId('wiki-comment').first();
  await expect(comment).toContainText(
    `Thanks @${user.first} ${user.last} for the diagram.`,
  );

  // A reply in the thread.
  await thread.getByTestId('wiki-reply').click();
  await thread.getByTestId('wiki-composer').getByRole('textbox').click();
  await page.keyboard.type('You are welcome.');
  await thread.getByTestId('wiki-post-comment').click();
  await expect(thread.getByTestId('wiki-comment')).toHaveCount(2);

  // Resolved threads step aside and come back on request.
  await thread.getByTestId('wiki-resolve').click();
  await expect(page.getByTestId('wiki-thread')).toHaveCount(0);
  await page.getByTestId('wiki-show-resolved').click();
  await expect(page.getByTestId('wiki-thread')).toHaveCount(1);
  await page.getByTestId('wiki-thread').getByTestId('wiki-resolve').click();
  await expect(page.getByTestId('wiki-show-resolved')).toBeHidden();

  // Deleting the first comment keeps its place for the reply.
  await comment.getByTestId('wiki-delete-comment').first().click();
  await expect(comment).toContainText('This comment was deleted.');
  await expect(thread.getByTestId('wiki-comment').nth(1)).toContainText(
    'You are welcome.',
  );
});

test('a new page starts from a template, and a page becomes a template of its space', async ({
  page,
}) => {
  await register(page);
  await createWorkspaceSpaceList(page);
  await page.getByTestId('app-switcher').click();
  await page.getByTestId('wiki-link').click();
  await page.getByTestId('wiki-new-space').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Name').fill('Team');
  await dialog.getByRole('button', { name: 'Create' }).click();
  // A new space opens on its overview; its home page is one click away.
  await page.getByTestId('wiki-open-home').click();
  await expect(page.getByTestId('wiki-title')).toHaveText('Team');

  // A built-in template fills the new page, which is then written live.
  await page.getByTestId('wiki-new-page').click();
  await expect(page.getByTestId('wiki-title-input')).toBeFocused();
  await page.keyboard.type('Weekly sync');
  await page.keyboard.press('Enter');
  await page.getByTestId('wiki-template-notes').click();
  const editor = page.getByTestId('wiki-editor');
  await expect(editor).toContainText('Attendees');
  await expect(editor).toContainText('Action items');
  await expect(page.getByTestId('collab-status')).toContainText('Live');
  await page.getByTestId('wiki-publish').click();
  await expect(page.getByTestId('rich-view')).toContainText('Agenda');

  // Saved as a template, it is offered for the next new page of the space.
  await page.getByTestId('wiki-more').click();
  await page.getByRole('menuitem', { name: 'Save as template' }).click();
  await expect(
    page.getByText('“Weekly sync” is now a template of this space.'),
  ).toBeVisible();
  await page.getByTestId('wiki-new-page').click();
  await page.getByTestId('wiki-template-Weekly sync').click();
  await expect(page.getByTestId('wiki-editor')).toContainText('Attendees');
});

test('a guest invited to one wiki space works there and sees no projects', async ({
  browser,
}) => {
  const owner = await (await browser.newContext()).newPage();
  const guest = await (await browser.newContext()).newPage();
  await register(owner);
  await createWorkspaceSpaceList(owner);

  // A private space, and a guest invited into it only.
  await owner.getByTestId('app-switcher').click();
  await owner.getByTestId('wiki-link').click();
  await owner.getByTestId('wiki-new-space').click();
  const dialog = owner.getByRole('dialog');
  await dialog.getByLabel('Name').fill('Partner Docs');
  await dialog.getByRole('button', { name: 'Create' }).click();
  // A new space opens on its overview; its home page is one click away.
  await owner.getByTestId('wiki-open-home').click();
  await expect(owner.getByTestId('wiki-title')).toHaveText('Partner Docs');
  await owner.getByTestId('wiki-space-settings-link').click();
  await owner.getByTestId('wiki-settings-permissions').click();
  await owner.getByTestId('wiki-visibility-private').click();
  await owner.getByTestId('wiki-invite-guest').click();
  await owner
    .getByRole('dialog')
    .getByRole('button', { name: 'Create invite' })
    .click();
  const link = await owner.getByTestId('invite-link').inputValue();

  const gu = newUser();
  await guest.goto(link);
  await guest.getByRole('link', { name: /Register/ }).click();
  await fillSignUp(guest, gu);
  await finishSignUp(guest, gu, guest.getByTestId('accept-invite'));
  await guest.getByTestId('accept-invite').click();

  // The guest lands in the space, may write there, and the app list offers only Home and the wiki.
  await guest.getByTestId('wiki-open-home').click();
  await expect(guest.getByTestId('wiki-title')).toHaveText('Partner Docs');
  await guest.getByTestId('app-switcher').click();
  await expect(guest.getByTestId('wiki-link')).toBeVisible();
  await expect(guest.getByTestId('projects-app')).toHaveCount(0);
  await guest.keyboard.press('Escape');
  await guest.getByTestId('wiki-new-page').click();
  await newPage(guest, 'Guest notes');
  await expect(guest.getByTestId('wiki-node-Guest notes')).toBeVisible();
});

test('a page properties report collects the facts of labelled pages and stays current', async ({
  page,
}) => {
  await register(page);
  await createWorkspaceSpaceList(page);
  await page.getByTestId('app-switcher').click();
  await page.getByTestId('wiki-link').click();
  await page.getByTestId('wiki-new-space').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Name').fill('Services');
  await dialog.getByRole('button', { name: 'Create' }).click();
  // A new space opens on its overview; its home page is one click away.
  await page.getByTestId('wiki-open-home').click();
  await expect(page.getByTestId('wiki-title')).toHaveText('Services');

  // A page with its facts in a two-column table, labelled "service".
  await page.getByTestId('wiki-new-page').click();
  await newPage(page, 'Billing');
  const text = page
    .getByTestId('wiki-editor')
    .locator('[contenteditable="true"]')
    .first();
  await text.click();
  await page.keyboard.type('/table');
  await page.keyboard.press('Enter');
  await expect(page.getByTestId('wiki-editor').locator('table')).toBeVisible();
  await page.keyboard.type('Owner');
  await page.keyboard.press('Tab');
  await page.keyboard.type('Ada');
  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.getByTestId('wiki-publish').click();
  await page.getByTestId('wiki-add-label').click();
  await page.getByTestId('wiki-label-input').fill('service');
  await page.keyboard.press('Enter');
  await expect(page.getByTestId('wiki-label-service')).toBeVisible();

  // Another page reports on every page with the label.
  await page.getByTestId('wiki-new-page').click();
  await newPage(page, 'Overview');
  await page
    .getByTestId('wiki-editor')
    .locator('[contenteditable="true"]')
    .first()
    .click();
  await page.keyboard.type('/report');
  await page.keyboard.press('Enter');
  await page.getByTestId('properties-report-label').fill('service');
  await page.getByTestId('properties-report-label').press('Enter');
  const report = page.getByTestId('properties-report-service');
  await expect(
    report.getByRole('columnheader', { name: 'Owner' }),
  ).toBeVisible();
  await expect(
    report.getByRole('row', { name: /Billing\s+Ada/ }),
  ).toBeVisible();
  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.getByTestId('wiki-publish').click();
  await expect(report.getByRole('link', { name: 'Billing' })).toBeVisible();
  await report.getByRole('link', { name: 'Billing' }).click();
  await expect(page.getByTestId('wiki-page')).toContainText('Ada');
});

test('what is written stays a draft that can be continued, published or thrown away', async ({
  page,
}) => {
  await register(page);
  await createWorkspaceSpaceList(page);
  await page.getByTestId('app-switcher').click();
  await page.getByTestId('wiki-link').click();
  await page.getByTestId('wiki-new-space').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Name').fill('Drafts');
  await dialog.getByRole('button', { name: 'Create' }).click();
  await page.getByTestId('wiki-open-home').click();
  await expect(page.getByTestId('wiki-title')).toHaveText('Drafts');
  await page.getByTestId('wiki-new-page').click();
  await newPage(page, 'Plan');
  const editor = page
    .getByTestId('wiki-editor')
    .getByRole('textbox', { name: 'Page content' });
  await editor.click();
  await page.keyboard.type('First published text');
  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.getByTestId('wiki-publish').click();
  await expect(page.getByTestId('wiki-page')).toContainText('First published');
  await expect(page.getByTestId('wiki-draft-banner')).toBeHidden();

  // Writing more and closing the editor keeps a draft; the page still shows what was published.
  await page.getByTestId('wiki-edit').click();
  await expect(page.getByTestId('collab-status')).toContainText('Live');
  await editor.click();
  await page.keyboard.press('Control+End');
  await page.keyboard.type(' and a draft');
  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.getByTestId('wiki-close').click();
  await expect(page.getByTestId('wiki-draft-banner')).toBeVisible();
  await expect(page.getByTestId('wiki-page')).not.toContainText('and a draft');

  // The draft is still there after a reload and continues where it was left.
  await page.reload();
  await expect(page.getByTestId('wiki-draft-banner')).toBeVisible();
  await page.getByTestId('wiki-draft-continue').click();
  await expect(page.getByTestId('collab-status')).toContainText('Live');
  await expect(page.getByTestId('wiki-editor')).toContainText('and a draft');

  // Publishing makes it the page; a second draft can be thrown away.
  await page.getByTestId('wiki-publish').click();
  await expect(page.getByTestId('wiki-page')).toContainText('and a draft');
  await expect(page.getByTestId('wiki-draft-banner')).toBeHidden();
  await page.getByTestId('wiki-edit').click();
  await expect(page.getByTestId('collab-status')).toContainText('Live');
  await editor.click();
  await page.keyboard.press('Control+End');
  await page.keyboard.type(' regret');
  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.getByTestId('wiki-close').click();
  await page.getByTestId('wiki-draft-discard').click();
  await page.getByTestId('wiki-draft-discard-confirm').click();
  await expect(page.getByTestId('wiki-draft-banner')).toBeHidden();
  await expect(page.getByTestId('wiki-page')).not.toContainText('regret');
});
