import { expect, test } from '@playwright/test';
import { createWorkspaceSpaceList, register, startWorkspace } from './helpers';

test('the bar shows the app you are in, its gear leads to its settings, and the app switcher lists every app per workspace', async ({
  page,
}) => {
  await register(page);
  await createWorkspaceSpaceList(page, { ws: 'Acme', list: 'Backlog' });

  // In Boards: its mark and name; the gear leads to the workspace's settings.
  await expect(page.getByTestId('app-title')).toContainText('Boards');
  await expect(page.getByTestId('workspace-settings-link')).toHaveAttribute(
    'href',
    /\/software\/projects\/[A-Z0-9]+\/settings$/,
  );

  // The wiki is its own app, with its own settings.
  await page.getByTestId('app-switcher').click();
  await page.getByTestId('wiki-link').click();
  await expect(page.getByTestId('wiki-home')).toContainText('Wiki');
  await expect(page.getByTestId('app-settings-link')).toHaveAttribute(
    'href',
    '/wiki/settings',
  );
  await page.getByTestId('app-settings-link').click();
  await expect(
    page.getByRole('heading', { name: 'Spaces', level: 1 }),
  ).toBeVisible();

  // A second workspace, made from the app switcher.
  await page.getByTestId('app-switcher').click();
  await page.getByTestId('workspace-create').click();
  await startWorkspace(page);
  await page.getByLabel('Project name').fill('Beta');
  await page.getByRole('button', { name: 'Create project' }).click();
  await expect(page.getByTestId('workspace-title')).toHaveText('Beta');

  // With two workspaces, every app is listed once per workspace
  // Alt+Shift+W opens it from anywhere.
  await expect(page.getByTestId('current-workspace')).toContainText('Beta');
  await page.keyboard.press('Alt+Shift+W');
  await expect(page.getByRole('menuitem', { name: /^Wiki/ })).toHaveCount(2);
  await page.getByRole('menuitem', { name: /Wiki.*Acme/ }).click();
  await expect(page).toHaveURL(/\/wiki\/spaces$/);
  await expect(page.getByTestId('current-workspace')).toContainText('Acme');
  // And over to Beta's projects.
  await page.getByTestId('app-switcher').click();
  await page.getByRole('menuitem', { name: /Boards.*Beta/ }).click();
  await expect(page.getByTestId('workspace-title')).toHaveText('Beta');

  // Home holds both, and what happened in them.
  await page.getByTestId('app-switcher').click();
  await page.getByTestId('home-app').click();
  await expect(page.getByTestId('home-title')).toHaveText('Home');
  await expect(page.getByTestId('home-membership')).toHaveCount(2);
  await expect(page.getByTestId('home-app-projects')).toBeVisible();
  await expect(page.getByTestId('home-app-wiki')).toBeVisible();
});
