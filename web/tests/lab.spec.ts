import { join } from 'node:path';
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
  await expect(page.getByText('Repeated. Every number matches.')).toBeVisible({ timeout: 30_000 });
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

test('removing an experiment does not remove the attempt', async ({ page }) => {
  await page.goto('/lab/');
  const count = page.locator('a.open');
  await expect(count).toContainText('No attempts yet');
  await page.getByRole('button', { name: 'Test this strategy' }).click();
  await expect(
    page.getByRole('heading', { name: 'The same choice at earlier dates' }),
  ).toBeVisible();
  await expect(count).toContainText('1 attempt so far');
  // The same strategy again is not a second attempt.
  await page.goto('/lab/#/strategy');
  await page.getByRole('button', { name: 'Test this strategy' }).click();
  await expect(page.getByRole('heading', { name: 'Rejected' })).toBeVisible();
  await expect(count).toContainText('1 attempt so far');
  await page.goto('/lab/#/notebook');
  await page.getByRole('button', { name: 'Remove' }).click();
  await page.getByRole('button', { name: 'Remove for good' }).click();
  await expect(page.getByText('Nothing here yet')).toBeVisible();
  await page.reload();
  await expect(count).toContainText('1 attempt so far');
  await expect(page.getByText('removed')).toBeVisible();
});

test('a stopped search still counts', async ({ page }) => {
  await page.goto('/lab/#/search');
  await page.getByLabel('Strategies to try').selectOption('5000');
  await page.getByRole('button', { name: 'Start the search' }).click();
  await expect(page.getByText(/^\d+ attempts, generation/)).toBeVisible();
  await page.getByRole('button', { name: 'Stop' }).click();
  await expect(page.getByRole('button', { name: 'Start the search' })).toBeVisible();
  await expect(page.locator('a.open')).toContainText('attempts so far');
  await page.goto('/lab/#/notebook');
  await expect(page.getByText('Search, not finished')).toBeVisible();
});

// The same files are repeated by the engine's own tests on Linux, macOS, and Windows.
const replays = join(import.meta.dirname, '../../crates/edge/tests/replay');
for (const file of ['macro.json', 'search.json']) {
  test(`the recorded experiment ${file} gives the same numbers in a browser`, async ({ page }) => {
    await page.goto('/lab/#/notebook');
    await page.locator('input[type=file]').setInputFiles(join(replays, file));
    await page.locator('table.notebook tbody a').click();
    await page.getByRole('button', { name: 'Repeat it' }).click();
    await expect(page.getByText('Repeated. Every number matches.')).toBeVisible({
      timeout: 60_000,
    });
  });
}

test('pairs are scanned without the locked years', async ({ page }) => {
  await page.goto('/lab/#/data');
  await page.getByRole('button', { name: 'Pairs' }).click();
  await expect(page.getByText('BRENT / GASOLINE')).toBeVisible({ timeout: 20_000 });
});

test('suggestions are enough to write a strategy', async ({ page }) => {
  await page.goto('/lab/#/strategy');
  const editor = page.locator('textarea[aria-autocomplete]');
  await editor.fill('');
  await editor.pressSequentially('si');
  await page.keyboard.press('Enter');
  await editor.pressSequentially('close / me');
  await expect(page.getByRole('option', { name: 'mean' })).toBeVisible();
  await page.keyboard.press('Enter');
  // The closing bracket is already there. Typing it steps over it.
  await editor.pressSequentially('close, 50) - 1');
  await expect(editor).toHaveValue('signal close / mean(close, 50) - 1');
  await editor.pressSequentially('\nport');
  await page.keyboard.press('Enter');
  await editor.pressSequentially('reb');
  await page.keyboard.press('Enter');
  await editor.pressSequentially('m');
  await page.keyboard.press('Enter');
  await expect(editor).toHaveValue(/rebalance monthly\n}$/);
  await expect(page.getByRole('heading', { name: 'In words' })).toBeVisible();
  await expect(page.locator('.messages .error')).toHaveCount(0);
});

test('every example in the guide compiles', async ({ page }) => {
  await page.goto('/lab/#/strategy');
  const editor = page.locator('textarea[aria-autocomplete]');
  const words = page.getByRole('heading', { name: 'In words' });
  const examples = page.locator('.guide dt button');
  await expect(editor).toBeVisible();
  let seen = 0;
  for (const tab of ['Through time', 'Across assets', 'Numbers', 'Portfolio']) {
    await page.getByRole('button', { name: tab }).click();
    for (let i = 0; i < (await examples.count()); i++) {
      await editor.fill(tab === 'Portfolio' ? 'signal returns(close)' : 'nothing');
      if (tab !== 'Portfolio') {
        await expect(words).toBeHidden();
        await editor.fill('signal returns(close)\nlet a = ');
        await editor.press('ArrowRight');
      }
      await examples.nth(i).click();
      await expect(words, (await examples.nth(i).textContent())!).toBeVisible();
      await expect(page.locator('.messages .error')).toHaveCount(0);
      seen++;
    }
  }
  expect(seen).toBe(37);
});
