# vouchlens-playwright

Playwright 失败自动截图 + 本机 VouchLens 裁决：

1. `fixtures.mjs` 扩展 `test`：用例失败时自动 `page.screenshot({ fullPage: true })` 并以 `vouchlens-screenshot` 附件挂到结果。
2. `reporter.mjs` 零依赖 reporter：测试失败时读取截图附件，调用本机 `vouchlens run --image ... --json --expect ...`，把裁决写入 `.vouchlens/playwright-report.jsonl`。

用法（把本目录复制/安装到测试项目，或直接引用路径）：

```js
import { test, expect } from './plugins/playwright/fixtures.mjs';

test('登录页显示登录按钮',
  { annotation: { type: 'vouchlens', description: '页面显示登录按钮' } },
  async ({ page }) => {
    await page.goto('http://127.0.0.1:8000/login');
    await expect(page.getByRole('button', { name: '登录' })).toBeVisible();
  });
```

```bash
VOUCHLENS_BIN=/path/to/vouchlens npx playwright test --reporter=./plugins/playwright/reporter.mjs
```

reporter 选项：`bin`、`model`、`report`、`defaultExpectation`、`checkpoints`、`timeoutMs`。没有 `vouchlens` 注解/附件时自动跳过，不影响原有 Playwright 结果；全程本机离线，不上传任何数据。
