# vouchlens-pytest

Pytest reporter：测试断言失败时，如果测试用了 Playwright 的 `page` fixture，就自动截图并调用本机 `vouchlens run` 裁决，结果追加到 JSONL 报告。

```python
@pytest.mark.vouchlens(expectation="页面显示登录按钮", checkpoints=["按钮可见"])
def test_login(page):
    page.goto("http://127.0.0.1:8000")
    assert page.locator("button", has_text="登录").is_visible()
```

```bash
pip install -e plugins/pytest
pytest --vouchlens-bin /path/to/vouchlens --vouchlens-model qwen3-vl-4b
```

选项：`--vouchlens-artifacts`（默认 `.vouchlens/screenshots`）、`--vouchlens-report`（默认 `.vouchlens/pytest-report.jsonl`）、`--vouchlens-default-expectation`、`--vouchlens-timeout`。
没有配置 expectation 或没有 `page` fixture 时只跳过并记录，不会让测试框架崩溃；全程本机离线，不上传任何数据。
