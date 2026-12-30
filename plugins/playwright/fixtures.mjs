// Playwright fixture extension: captures a full-page screenshot whenever a test fails,
// and attaches it for VouchLensReporter. Requires `@playwright/test` in your project.
import { test as base, expect } from '@playwright/test';

export const test = base.extend({
  page: async ({ page }, use, testInfo) => {
    await use(page);
    if (testInfo.status !== testInfo.expectedStatus) {
      try {
        const shot = await page.screenshot({ fullPage: true });
        await testInfo.attach('vouchlens-screenshot', { body: shot, contentType: 'image/png' });
      } catch {
        // Page may already be closed; the reporter will skip if no screenshot exists.
      }
    }
  },
});

export { expect };
