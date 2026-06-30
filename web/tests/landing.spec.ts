import { expect, type Page, test } from '@playwright/test';

/** Any error on the page fails the test. */
function watch(page: Page) {
  const problems: string[] = [];
  page.on('pageerror', (e) => problems.push(e.message));
  page.on('console', (m) => m.type() === 'error' && problems.push(m.text()));
  return problems;
}

test('the playground judges a strategy on real data', async ({ page }) => {
  const problems = watch(page);
  await page.goto('/');
  await page.locator('#playground').scrollIntoViewIfNeeded();
  await expect(page.getByText('You tried 1 version.')).toBeVisible();
  const dial = page.getByRole('slider').first();
  await dial.focus();
  await page.keyboard.press('ArrowLeft');
  await expect(dial).toHaveAttribute('aria-valuenow', '248');
  await expect(page.getByText('You tried 2 versions.')).toBeVisible();
  await expect(page.getByText('Locked', { exact: true })).toHaveCount(0);
  await page.getByRole('button', { name: 'Open the locked years' }).click();
  await expect(page.getByRole('heading', { name: 'Rejected' })).toBeVisible();
  await expect(page.getByText('Locked', { exact: true })).toBeVisible();
  // A verdict belongs to one version, so it goes away when the strategy changes.
  await dial.focus();
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('heading', { name: 'Rejected' })).toHaveCount(0);
  expect(problems).toEqual([]);
});

test('a number can be dragged', async ({ page, isMobile }) => {
  test.skip(isMobile, 'uses a mouse');
  await page.goto('/');
  const dial = page.getByRole('slider').first();
  await dial.scrollIntoViewIfNeeded();
  await expect(page.getByText('You tried 1 version.')).toBeVisible();
  const box = (await dial.boundingBox())!;
  await page.mouse.move(box.x + 20, box.y + 20);
  await page.mouse.down();
  await page.mouse.move(box.x + 80, box.y + 20, { steps: 6 });
  await page.mouse.up();
  expect(Number(await dial.getAttribute('aria-valuenow'))).toBeGreaterThan(300);
});

test('looking into the future does not compile', async ({ page }) => {
  await page.goto('/');
  await page.locator('#playground').scrollIntoViewIfNeeded();
  await expect(page.getByText('You tried 1 version.')).toBeVisible();
  await page.getByRole('button', { name: 'Edit the code' }).click();
  await page.getByLabel('Strategy').fill('strategy "Cheat"\nsignal lag(close, -1) / close - 1\n');
  await expect(page.locator('.messages .error').first()).toBeVisible();
  await expect(page.getByRole('button', { name: 'Open the locked years' })).toBeDisabled();
});

test('the page fits the screen and works without the network', async ({ page, context }) => {
  await page.goto('/');
  await page.locator('#playground').scrollIntoViewIfNeeded();
  await expect(page.getByText('You tried 1 version.')).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBe(0);
  await context.setOffline(true);
  await page.getByRole('button', { name: 'Buy the dip' }).click();
  await page.getByRole('button', { name: 'Open the locked years' }).click();
  await expect(page.locator('.ruling h3').first()).toBeVisible();
});

test('a picture replaces the dice when there is no WebGL', async ({ page }) => {
  await page.addInitScript(() => {
    HTMLCanvasElement.prototype.getContext = () => null;
  });
  await page.goto('/');
  await expect(page.locator('.stage img')).toBeVisible();
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
});

test('the wheel glides, and stops for people who want less motion', async ({ page }, info) => {
  test.skip(info.project.name === 'phone', 'Phones have no wheel');
  const travel = async () => {
    await page.goto('/');
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
    await page.mouse.move(300, 300);
    // Count the different positions on the way.
    const seen = page.evaluate(
      () =>
        new Promise<number>((resolve) => {
          const places = new Set<number>();
          const end = performance.now() + 1500;
          const look = () => {
            places.add(Math.round(scrollY));
            if (performance.now() < end) requestAnimationFrame(look);
            else resolve(places.size);
          };
          look();
        }),
    );
    await page.mouse.wheel(0, 600);
    const places = await seen;
    expect(await page.evaluate(() => scrollY)).toBeGreaterThan(550);
    return places;
  };
  expect(await travel()).toBeGreaterThan(10);
  await page.emulateMedia({ reducedMotion: 'reduce' });
  expect(await travel()).toBeLessThan(5);

  // The link to the playground arrives there.
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.goto('/');
  await page.getByRole('link', { name: 'Try your own' }).click();
  await expect(page.locator('#playground')).toBeInViewport({ ratio: 0.2, timeout: 5000 });
});
