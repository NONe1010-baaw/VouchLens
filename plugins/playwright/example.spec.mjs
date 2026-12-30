// Example usage:
//   npx playwright test example.spec.mjs --reporter=./reporter.mjs
//   VOUCHLENS_BIN=/path/to/vouchlens npx playwright test
import { test, expect } from './fixtures.mjs';

test(
  '登录页显示登录按钮',
  { annotation: { type: 'vouchlens', description: '页面显示登录按钮' } },
  async ({ page }) => {
    await page.goto('http://127.0.0.1:8000/login');
    await expect(page.getByRole('button', { name: '登录' })).toBeVisible();
  },
);

test(
  '带多个检查点的断言失败示例',
  {
    annotations: [
      { type: 'vouchlens', description: '结算页显示总价和提交订单按钮' },
      { type: 'vouchlens:checkpoint', description: '页面可见总价' },
      { type: 'vouchlens:checkpoint', description: '页面可见提交订单按钮' },
    ],
  },
  async ({ page }) => {
    await page.goto('http://127.0.0.1:8000/checkout');
    await expect(page.getByRole('button', { name: '提交订单' })).toBeVisible();
  },
);
