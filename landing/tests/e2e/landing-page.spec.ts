import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

/**
 * The new homepage at desktop (1440) and phone (390) widths.
 * Motion is reduced so the tour and the card drawings show their still frame.
 */
const VIEWPORTS = [
  { name: 'desktop', width: 1440, height: 900 },
  { name: 'phone', width: 390, height: 844 },
] as const;

async function openHome(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce', colorScheme: 'dark' });
  // Keep the page stable: no live releases or testimonials from the network.
  await page.route('**/api/releases', (route) => route.abort());
  await page.route('**/api/testimonials', (route) => route.abort());
  await page.goto('/');
  await page.locator('main#main-content').waitFor({ state: 'visible' });
  await page.evaluate(() => document.fonts.ready);
}

for (const viewport of VIEWPORTS) {
  test.describe(`Landing page · ${viewport.name}`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height } });

    test('shows every section', async ({ page }) => {
      await openHome(page);
      await expect(page.getByRole('heading', { level: 1, name: /Any Agents\s*in One UI/ })).toBeVisible();
      for (const name of [
        'Works with the agents you use',
        /Watch the troupe do the work/,
        'One window for the whole troupe',
        /Everything around the chat/,
        /Stop switching windows/,
        /Developers who run/,
        /Frequently asked/,
      ]) {
        await expect(page.getByRole('heading', { name }).first()).toBeAttached();
      }
    });

    test('has no automatic accessibility violations', async ({ page }) => {
      await openHome(page);
      const results = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag22aa']).analyze();
      expect(results.violations.map((v) => `${v.id}: ${v.nodes.length}`)).toEqual([]);
    });

    test('matches the full page screenshot', async ({ page }) => {
      await openHome(page);
      await expect(page).toHaveScreenshot(`landing-${viewport.name}.png`, {
        fullPage: true,
        animations: 'disabled',
        maxDiffPixelRatio: 0.02,
      });
    });
  });
}

test.describe('Download control', () => {
  test('desktop: the menu lists Stable and Nightly', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await openHome(page);
    await page.getByRole('button', { name: /^Download for / }).first().click();
    const menu = page.getByRole('menu');
    await expect(menu).toBeVisible();
    await expect(menu.getByRole('menuitem', { name: /Stable/ })).toBeVisible();
    await expect(menu.getByRole('menuitem', { name: /Nightly/ })).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(menu).toBeHidden();
  });

  test('phone: the button opens the sheet with Copy link', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await openHome(page);
    await page.getByRole('button', { name: 'Get Troupe for desktop' }).first().click();
    const sheet = page.getByRole('dialog');
    await expect(sheet).toBeVisible();
    await expect(sheet.getByRole('heading', { name: 'Get Troupe on your computer' })).toBeVisible();
    await expect(sheet.getByRole('button', { name: /Copy link/ })).toBeVisible();
    await expect(sheet.getByText(/Also for macOS, Windows and Linux/)).toBeVisible();
  });
});

test.describe('Feature tour', () => {
  test('tabs switch with a click and with the arrow keys', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await openHome(page);
    const tabs = page.getByRole('tablist', { name: 'Troupe features' });
    await tabs.getByRole('tab', { name: 'Remote' }).click();
    await expect(tabs.getByRole('tab', { name: 'Remote' })).toHaveAttribute('aria-selected', 'true');
    await page.keyboard.press('ArrowLeft');
    await expect(tabs.getByRole('tab', { name: 'Browser' })).toHaveAttribute('aria-selected', 'true');
  });

  test('the Pause button toggles', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await openHome(page);
    const pause = page.getByRole('button', { name: 'Pause' });
    await pause.click();
    await expect(page.getByRole('button', { name: 'Play' })).toHaveAttribute('aria-pressed', 'true');
  });
});

test.describe('FAQ', () => {
  test('opens and closes an answer', async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await openHome(page);
    const question = page.getByRole('button', { name: 'Is Troupe free?' });
    await expect(question).toHaveAttribute('aria-expanded', 'false');
    await question.click();
    await expect(question).toHaveAttribute('aria-expanded', 'true');
    await expect(page.getByText(/free and open source under the MIT License/)).toBeVisible();
    await question.click();
    await expect(question).toHaveAttribute('aria-expanded', 'false');
  });
});


const MAC_UA =
  'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15';
const WIN_UA =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36';

type CtaSample = { phase: string; os: string | null; text: string };

async function watchDesktopCta(page: Page) {
  // A string, not a function: Playwright injects it as-is, with no TypeScript syntax.
  await page.addInitScript(`(() => {
    const seen = [];
    window.__downloadCtaSeen = seen;
    const capture = (phase) => {
      const root = document.querySelector('#download [data-download-cta="desktop"]');
      const text = root instanceof HTMLElement ? (root.innerText || '').trim() : '';
      seen.push({ phase, os: document.documentElement.getAttribute('data-os'), text });
    };
    const observer = new MutationObserver(() => capture('mutation'));
    const start = () => {
      capture('domcontentloaded');
      observer.observe(document.documentElement, {
        subtree: true,
        childList: true,
        characterData: true,
        attributes: true,
        attributeFilter: ['data-os', 'data-os-item', 'class', 'style', 'hidden'],
      });
    };
    if (document.readyState === 'loading') {
      document.addEventListener('DOMContentLoaded', start, { once: true });
    } else {
      start();
    }
  })();`);
}

async function readCtaSamples(page: Page): Promise<CtaSample[]> {
  return page.evaluate('window.__downloadCtaSeen') as Promise<CtaSample[]>;
}

async function openHomeWithUa(page: Page) {
  await page.emulateMedia({ reducedMotion: 'reduce', colorScheme: 'dark' });
  await page.route('**/api/releases', (route) => route.abort());
  await page.route('**/api/testimonials', (route) => route.abort());
  await page.goto('/');
}

test.describe('Download CTA · no OS flash', () => {
  test.describe('Windows user agent', () => {
    test.use({
      userAgent: WIN_UA,
      viewport: { width: 1440, height: 900 },
    });

    test('first painted label is Download for Windows, never macOS', async ({ page }) => {
      await watchDesktopCta(page);
      await openHomeWithUa(page);
      await page.locator('#download [data-download-cta="desktop"]').waitFor({ state: 'visible' });

      const painted = (await readCtaSamples(page)).filter((sample) => sample.text.length > 0);
      expect(painted.length).toBeGreaterThan(0);
      expect(painted[0]?.os).toBe('windows');
      expect(painted[0]?.text).toMatch(/Download for Windows/);
      for (const sample of painted) {
        expect(sample.text, `label changed to "${sample.text}" at ${sample.phase}`).not.toMatch(/macOS/);
        expect(sample.text).not.toMatch(/Linux/);
        expect(sample.text).toMatch(/Download for Windows/);
      }

      const subline = page.locator('#download [data-download-subline="desktop"]');
      await expect(subline).toHaveText(/Also for macOS and Linux/);
      await expect(subline.getByRole('link', { name: 'macOS' })).toHaveAttribute('href', /\.dmg$/);
      await expect(subline.getByRole('link', { name: 'Linux' })).toHaveAttribute('href', /\.AppImage$/);
    });
  });

  test.describe('Mac user agent', () => {
    test.use({
      userAgent: MAC_UA,
      viewport: { width: 1440, height: 900 },
    });

    test('first painted label is Download for macOS', async ({ page }) => {
      await watchDesktopCta(page);
      await openHomeWithUa(page);
      await page.locator('#download [data-download-cta="desktop"]').waitFor({ state: 'visible' });

      const painted = (await readCtaSamples(page)).filter((sample) => sample.text.length > 0);
      expect(painted.length).toBeGreaterThan(0);
      expect(painted[0]?.os).toBe('mac');
      for (const sample of painted) {
        expect(sample.text).toMatch(/Download for macOS/);
        expect(sample.text).not.toMatch(/Windows/);
        expect(sample.text).not.toMatch(/Linux/);
      }

      const subline = page.locator('#download [data-download-subline="desktop"]');
      await expect(subline).toHaveText(/Also for Windows and Linux/);
      await expect(subline.getByRole('link', { name: 'Windows' })).toHaveAttribute('href', /setup\.exe$/);
      await expect(subline.getByRole('link', { name: 'Linux' })).toHaveAttribute('href', /\.AppImage$/);
    });
  });

  test.describe('phone viewport', () => {
    test.use({ viewport: { width: 390, height: 844 } });

    test('the button is OS-neutral and the subline lists all three systems', async ({ page }) => {
      await openHome(page);
      const phoneCta = page.locator('#download [data-download-cta="phone"]');
      await expect(phoneCta.getByRole('button', { name: 'Get Troupe for desktop' })).toBeVisible();
      await expect(phoneCta.locator('svg')).toHaveCount(0);
      await expect(phoneCta).not.toHaveText(/Mac/);

      const subline = page.locator('#download [data-download-subline="phone"]');
      await expect(subline).toHaveText(/Also for macOS, Windows and Linux/);
      await expect(subline).toHaveText(/Free and open source, MIT/);
      await expect(subline.getByRole('link', { name: 'macOS' })).toHaveAttribute('href', /\.dmg$/);
      await expect(subline.getByRole('link', { name: 'Windows' })).toHaveAttribute('href', /setup\.exe$/);
      await expect(subline.getByRole('link', { name: 'Linux' })).toHaveAttribute('href', /\.AppImage$/);
    });
  });
});
