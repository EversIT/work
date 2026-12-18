import { expect, test, type Page } from '@playwright/test';
import { createWorkspaceSpaceList, register } from './helpers';

const PNG =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

/** A wiki space of one page, open for editing. */
async function editablePage(page: Page) {
  await register(page);
  await createWorkspaceSpaceList(page);
  // The wiki is its own app, reached through the app switcher at the top right.
  await page.getByTestId('app-switcher').click();
  await page.getByTestId('wiki-link').click();
  await page.getByTestId('wiki-new-space').click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Name').fill('Docs');
  await dialog.getByRole('button', { name: 'Create' }).click();
  // A new space opens on its overview; its home page is one click away.
  await page.getByTestId('wiki-open-home').click();
  await expect(page.getByTestId('wiki-title')).toHaveText('Docs');
  await page.getByTestId('wiki-edit').click();
  await expect(page.getByTestId('collab-status')).toContainText('Live');
  const text = page
    .getByTestId('wiki-editor')
    .getByRole('textbox', { name: 'Page content' });
  await text.click();
  await page.keyboard.type('Intro');
  return text;
}

/** Hands files to the text as the browser does when they are dropped onto it, or pasted. */
async function dispatchFiles(
  page: Page,
  type: 'drop' | 'paste',
  files: { name: string; mime: string; base64: string }[],
) {
  const text = page
    .getByTestId('wiki-editor')
    .getByRole('textbox', { name: 'Page content' });
  await text.evaluate(
    (el, { type, files }) => {
      const data = new DataTransfer();
      for (const f of files) {
        const bytes = Uint8Array.from(atob(f.base64), (c) => c.charCodeAt(0));
        data.items.add(new File([bytes], f.name, { type: f.mime }));
      }
      const r = el.getBoundingClientRect();
      const init = {
        bubbles: true,
        cancelable: true,
        clientX: r.left + 20,
        clientY: r.top + 10,
      };
      if (type === 'drop') {
        el.dispatchEvent(
          new DragEvent('dragover', { ...init, dataTransfer: data }),
        );
        el.dispatchEvent(
          new DragEvent('drop', { ...init, dataTransfer: data }),
        );
      } else {
        el.dispatchEvent(
          new ClipboardEvent('paste', { ...init, clipboardData: data }),
        );
      }
    },
    { type, files },
  );
}

test('images dropped or pasted into a wiki page are uploaded and shown; other files become cards', async ({
  page,
}) => {
  await editablePage(page);
  const images = page.getByTestId('wiki-editor').locator('img.rich-image');

  await dispatchFiles(page, 'drop', [
    { name: 'dropped.png', mime: 'image/png', base64: PNG },
  ]);
  await expect(images).toHaveCount(1);
  await expect(images.first()).toHaveAttribute('src', /^blob:/);

  // A screenshot from the clipboard.
  await dispatchFiles(page, 'paste', [
    { name: 'image.png', mime: 'image/png', base64: PNG },
  ]);
  await expect(images).toHaveCount(2);

  // A file that is not an image is shown as a card in the text.
  await dispatchFiles(page, 'drop', [
    { name: 'notes.txt', mime: 'text/plain', base64: btoa('some notes') },
  ]);
  await expect(
    page.getByTestId('wiki-editor').getByTestId('rich-file'),
  ).toContainText('notes.txt');
  await expect(images).toHaveCount(2);

  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.getByTestId('wiki-publish').click();
  await expect(page.getByTestId('wiki-page').locator('img')).toHaveCount(2);

  // A click shows a picture large, with the other one a step away; Escape closes.
  await page.getByTestId('rich-image-open').first().click();
  const viewer = page.getByTestId('file-viewer');
  await expect(viewer.getByTestId('viewer-image')).toBeVisible();
  await expect(viewer.getByTestId('viewer-count')).toHaveText('1 / 2');
  await page.keyboard.press('ArrowRight');
  await expect(viewer.getByTestId('viewer-count')).toHaveText('2 / 2');
  await page.keyboard.press('Escape');
  await expect(viewer).toBeHidden();

  // All of the page's files are under "Attachments" in its menu.
  await page.getByTestId('wiki-more').click();
  await page.getByRole('menuitem', { name: 'Attachments' }).click();
  await expect(page.getByTestId('wiki-attachments')).toContainText('notes.txt');
  await expect(page.getByTestId('wiki-attachments')).toContainText(
    'dropped.png',
  );
});

// draw.io runs from its own site; set E2E_DRAWIO=1 where that site can be reached.
test('a draw.io diagram is drawn in the page and opens again for editing', async ({
  page,
}) => {
  test.skip(
    !process.env.E2E_DRAWIO,
    'set E2E_DRAWIO=1 to test with the draw.io editor',
  );
  test.setTimeout(120_000);
  await editablePage(page);

  // Drawn from the toolbar: draw.io opens over the page, in the app.
  await page.getByTestId('rich-diagram').click();
  await expect(page.getByTestId('drawio-dialog')).toBeVisible();
  const drawio = page.frameLocator('[data-testid="drawio-frame"]');
  // A shape, then "Save & Exit".
  await drawio
    .locator('.geSidebar a.geItem')
    .first()
    .click({ timeout: 60_000 });
  await drawio
    .getByRole('button', { name: /Save & Exit|Speichern & beenden/ })
    .click();
  await expect(page.getByTestId('drawio-dialog')).toBeHidden({
    timeout: 30_000,
  });

  const block = page.getByTestId('rich-diagram-block');
  await expect(block).toHaveCount(1);
  const first = await block.locator('img').getAttribute('src');
  expect(first).toMatch(/^blob:/);

  // Edited again: draw.io opens with the drawing, and a save puts the new picture in its place.
  await block.hover();
  await page.getByTestId('rich-diagram-edit').click();
  await expect(page.getByTestId('drawio-dialog')).toBeVisible();
  await drawio.locator('.geSidebar a.geItem').nth(1).click({ timeout: 60_000 });
  await drawio
    .getByRole('button', { name: /Save & Exit|Speichern & beenden/ })
    .click();
  await expect(page.getByTestId('drawio-dialog')).toBeHidden({
    timeout: 30_000,
  });
  await expect(block).toHaveCount(1);
  await expect(block.locator('img')).not.toHaveAttribute('src', first ?? '');

  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.screenshot({
    path: process.env.SHOTS
      ? `${process.env.SHOTS}/drawio-page.png`
      : 'drawio-page.png',
  });
});

test('an image is made smaller in the editor, and the page keeps its size', async ({
  page,
}) => {
  await editablePage(page);
  const editor = page.getByTestId('wiki-editor');
  const image = editor.locator('img.rich-image');
  await dispatchFiles(page, 'drop', [
    { name: 'shot.png', mime: 'image/png', base64: PNG },
  ]);
  await expect(image).toHaveAttribute('src', /^blob:/);
  // Without a size of its own it never gets taller than the screen.
  await expect(image).toHaveClass(/max-h-\[70vh\]/);

  await image.click();
  await page.getByTestId('image-size-imageMedium').click();
  const width = Number(await image.getAttribute('width'));
  const text = await editor.evaluate((el) => el.clientWidth);
  expect(width).toBeGreaterThan(0);
  expect(width).toBeLessThanOrEqual(text / 2 + 1);

  await expect(page.getByTestId('collab-status')).toContainText('saved', {
    timeout: 15_000,
  });
  await page.getByTestId('wiki-publish').click();
  await expect(page.getByTestId('wiki-page').locator('img')).toHaveAttribute(
    'width',
    String(width),
  );
});
