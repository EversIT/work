import { expect, test } from '@playwright/test';
import {
  createIssue,
  createWorkspaceSpaceList,
  login,
  register,
  workspaceKey,
} from './helpers';

test('an author edits their own comment', async ({ page }) => {
  await register(page);
  await createWorkspaceSpaceList(page);
  await createIssue(page, 'Talk about it');
  await page.goto(`/browse/${workspaceKey(page)}-1`);

  await page.getByTestId('add-comment').click();
  await page
    .getByTestId('comment-editor')
    .locator('[contenteditable="true"]')
    .fill('First thoughts');
  await page.getByTestId('post-comment').click();
  const comments = page.getByTestId('activities');
  await expect(comments).toContainText('First thoughts');

  await comments.getByTestId('edit-comment').click();
  const editor = comments.getByTestId('comment-edit-editor');
  await expect(editor).toContainText('First thoughts');
  await editor.locator('[contenteditable="true"]').fill('Second thoughts');
  await comments.getByTestId('comment-edit-save').click();
  await expect(comments.getByTestId('comment-edit')).toBeHidden();
  await expect(comments).toContainText('Second thoughts');
  await expect(comments).not.toContainText('First thoughts');

  // It is stored, not only shown.
  await page.reload();
  await expect(page.getByTestId('activities')).toContainText('Second thoughts');
});

test('comments appear and disappear live for everybody who has the issue open', async ({
  page,
  browser,
}) => {
  const u = await register(page);
  await createWorkspaceSpaceList(page);
  await createIssue(page, 'Live talk');
  const url = `/browse/${workspaceKey(page)}-1`;
  await page.goto(url);
  // A second browser on the same issue, signed in on its own; it never reloads below.
  const other = await (await browser.newContext()).newPage();
  await login(other, u);
  await expect(other).not.toHaveURL(/\/login/);
  await other.goto(url);
  // The issue is open there (its activity list is still empty, so it has no height).
  await expect(other.getByTestId('add-comment')).toBeVisible();

  await page.getByTestId('add-comment').click();
  await page
    .getByTestId('comment-editor')
    .locator('[contenteditable="true"]')
    .fill('Seen at once');
  await page.getByTestId('post-comment').click();
  // Shown right away in the writing tab, and pushed to the other.
  await expect(page.getByTestId('activities')).toContainText('Seen at once');
  await expect(other.getByTestId('activities')).toContainText('Seen at once');
  await expect(
    page.getByTestId('activities').getByText('Seen at once'),
  ).toHaveCount(1);

  await page.getByTestId('activities').getByTestId('delete-comment').click();
  await expect(other.getByTestId('activities')).not.toContainText(
    'Seen at once',
  );
});
