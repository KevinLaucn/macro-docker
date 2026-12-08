import { expect, test } from '@playwright/test';

test.use({ actionTimeout: 8000 });

test.beforeEach(async ({ page }) => {
  await page.routeWebSocket('**', (socket) => socket.close());
  await page.route('**/__macro_dev/**', (route) => route.abort());
  await page.route('https://**', (route) => route.abort());
});

const fixture =
  '/src/features/email-compose/browser-test/recipient-hotkeys.html?dialog&composer=';

test('reply all opens centered and closing saves a draft that can be reopened', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.goto(fixture + 'reply-all');
  const dialog = page.getByRole('dialog', { name: 'Reply composer' });
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Open reply' })).toBeVisible({
    timeout: 60_000,
  });
  await page.getByRole('button', { name: 'Open reply' }).click();
  await expect(dialog).toBeVisible();
  await expect(
    dialog.getByText('me@example.com', { exact: true })
  ).toBeVisible();
  await expect(
    dialog.getByRole('button', { name: /^Replying to/ })
  ).toHaveCount(0);
  const editor = dialog.locator('[contenteditable="true"]');
  await expect(editor).toBeVisible();
  expect((await editor.boundingBox())?.height).toBeGreaterThanOrEqual(440);
  await expect(
    dialog.getByText('teammate@example.com', { exact: true })
  ).toBeVisible();
  await expect
    .poll(async () => {
      const rect = await dialog.boundingBox();
      return (
        rect &&
        Math.abs(
          rect.x + rect.width / 2 - (page.viewportSize()?.width ?? 0) / 2
        )
      );
    })
    .toBeLessThan(2);
  await editor.click();
  await editor.pressSequentially('Reply draft from the dialog');
  await expect(editor).toContainText('Reply draft from the dialog');
  await dialog.getByRole('button', { name: 'Close reply' }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByTestId('reply-saved')).toHaveText('true');
  await page.getByRole('button', { name: 'Open reply' }).click();
  await expect(editor).toContainText('Reply draft from the dialog');
});

test('forward sends once and undo restores the body in the reply window', async ({
  page,
}) => {
  await page.goto(fixture + 'forward');
  await page.getByRole('button', { name: 'Open reply' }).click();
  const dialog = page.getByRole('dialog', { name: 'Reply composer' });
  const to = dialog.getByRole('combobox').first();
  await to.fill('forward@example.com');
  await to.press('Enter');
  await expect(
    dialog.getByText('forward@example.com', { exact: true })
  ).toBeVisible();
  const editor = dialog.locator('[contenteditable="true"]');
  await editor.locator('p').first().click();
  await expect(editor).toBeFocused();
  await page.keyboard.type('Body to recover after undo');
  await expect(editor).toContainText('Body to recover after undo');
  await dialog.getByRole('button', { name: 'Send email', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByTestId('forwarded')).toHaveText('true');
  await page.getByRole('button', { name: 'Undo', exact: true }).click();
  await expect(editor).toContainText('Body to recover after undo');
  await expect(page.getByTestId('reply-send-count')).toHaveText('1');
});

test('reply fills a narrow viewport with a mouse as well as on touch', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 720 });
  await page.goto(fixture + 'reply');
  await page.getByRole('button', { name: 'Open reply' }).click();
  const dialog = page.getByRole('dialog', { name: 'Reply composer' });
  await expect(dialog).toBeVisible();
  await expect
    .poll(async () => {
      const rect = await dialog.boundingBox();
      return rect && [Math.round(rect.width), Math.round(rect.height)];
    })
    .toEqual([390, 720]);
});
