import { expect, test } from '@playwright/test';

test('search, judge, reload, and repeat', async ({ page }) => {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push(e.message));
  await page.goto('/lab/#/search');
  await page.getByLabel('Strategies to try').selectOption('500');
  await page.getByRole('button', { name: 'Start the search' }).click();
  await expect(page.getByRole('heading', { name: /All 500 attempts/ })).toBeVisible({
    timeout: 30_000,
  });
  const name = await page.getByRole('heading', { level: 1 }).textContent();
  await page.goto('/lab/#/notebook');
  await page.reload();
  await page
    .getByRole('link', { name: name! })
    .or(page.getByRole('button', { name: name! }))
    .first()
    .click();
  await page.getByRole('button', { name: 'Repeat it' }).click();
  await expect(page.getByText(/same/i).first()).toBeVisible({ timeout: 30_000 });
  expect(problems).toEqual([]);
});

test('a written strategy is tested and stays in the notebook', async ({ page }) => {
  await page.goto('/lab/');
  await page.getByRole('button', { name: 'Test this strategy' }).click();
  await expect(page.getByRole('heading', { name: 'Rejected' })).toBeVisible();
  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download the report' }).click();
  expect((await download).suggestedFilename()).toMatch(/\.html$/);
  await page.goto('/lab/#/notebook');
  await expect(page.getByText('Rejected').first()).toBeVisible();
});

test('pairs are scanned without the locked years', async ({ page }) => {
  await page.goto('/lab/#/data');
  await page.getByRole('button', { name: 'Pairs' }).click();
  await expect(page.getByText('BRENT / GASOLINE')).toBeVisible({ timeout: 20_000 });
});
