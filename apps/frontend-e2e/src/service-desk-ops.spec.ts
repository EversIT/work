import { expect, test } from '@playwright/test';
import { register, workspaceKey, startWorkspace } from './helpers';

test('a service desk takes a request in the portal, and the agent answers the customer', async ({
  page,
}) => {
  await register(page);
  await startWorkspace(page);
  await page.getByLabel('Project name').fill('Help');
  await page.getByRole('button', { name: 'Create project' }).click();
  await page.getByTestId('create-first-project').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Board name').fill('IT Support');
  await dialog.getByTestId('list-template').click();
  await page
    .getByRole('option', {
      name: 'Service desk (requests by portal and e-mail)',
    })
    .click();
  await dialog.getByRole('button', { name: 'Create' }).click();
  await expect(page.getByTestId('list-title')).toBeVisible();
  const key = workspaceKey(page);

  // Its settings have a service desk section.
  await page.goto(
    page.url().replace(/\/boards\/([^/?]+).*$/, '/boards/$1/settings'),
  );
  await page.getByTestId('ptab-service-desk').click();
  await expect(
    page.getByText('everyone', { exact: false }).first(),
  ).toBeVisible();

  // The portal is reached from the user menu, not from the app switcher.
  await page.getByTestId('user-menu').click();
  await page.getByTestId('service-portal-link').click();
  await expect(page.getByTestId('portal-title')).toBeVisible();
  await page
    .getByTestId('portal-desk')
    .filter({ hasText: 'IT Support' })
    .click();
  const form = page.getByTestId('portal-request-form');
  await form.getByLabel('Summary').fill('Printer is broken');
  await form.getByLabel('Description').fill('It jams on every page.');
  await page.getByTestId('portal-send').click();
  await expect(page.getByTestId('portal-request-key')).toHaveText(`${key}-1`);
  await expect(page.getByTestId('portal-request-status')).toContainText(
    /Waiting for support/i,
  );
  await expect(page.getByTestId('portal-request-description')).toContainText(
    'It jams on every page.',
  );

  // As an agent, open it in the board and reply to the customer.
  await page.getByTestId('portal-open-in-board').click();
  await expect(page.getByTestId('service-request')).toBeVisible();
  await page.getByTestId('add-comment').click();
  await page.getByTestId('comment-kind-reply').click();
  await page
    .getByTestId('comment-editor')
    .getByRole('textbox')
    .fill('We are on our way.');
  await page.getByTestId('post-comment').click();
  await expect(page.getByTestId('comment-reply')).toBeVisible();

  // The reply shows in the portal; internal notes would not.
  await page.goto(`/servicedesk/requests/${key}-1`);
  await expect(page.getByTestId('portal-comments')).toContainText(
    'We are on our way.',
  );
});

test('operations: an alert is acknowledged and becomes an incident; integrations get a key', async ({
  page,
}) => {
  await register(page);
  await startWorkspace(page);
  await page.getByLabel('Project name').fill('Ops');
  await page.getByRole('button', { name: 'Create project' }).click();
  await expect(page.getByTestId('workspace-title')).toHaveText('Ops');
  const key = workspaceKey(page);

  await page.goto(`/software/projects/${key}/operations/alerts`);
  await page.getByTestId('create-alert').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Message').fill('Checkout is down');
  await dialog.getByRole('button', { name: 'Create' }).click();
  // A new alert opens at once.
  await expect(page).toHaveURL(/\/operations\/alerts\/1$/);
  await expect(page.getByTestId('alert-message')).toHaveText(
    'Checkout is down',
  );
  await page.getByTestId('alert-ack').click();
  await expect(page.getByTestId('alert-unack')).toBeVisible();
  await page.getByTestId('declare-incident').click();
  await expect(page).toHaveURL(/\/operations\/incidents\/1/);

  // The on-call page and the settings open; a new integration shows its key once.
  await page.goto(`/software/projects/${key}/operations/on-call`);
  await expect(page.locator('main')).toBeVisible();
  await page.goto(`/software/projects/${key}/operations/settings/integrations`);
  await page.getByTestId('create-integration').click();
  const create = page.getByRole('dialog');
  await create.getByLabel('Name').fill('Prometheus');
  await create.getByRole('button', { name: /Create|Save/ }).click();
  await expect(page.getByTestId('integration-key-value')).toContainText('ops_');
});
