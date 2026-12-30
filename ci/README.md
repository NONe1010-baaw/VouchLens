# CI 模板

## GitHub Actions

在调用方仓库引用：

```yaml
jobs:
  judge:
    uses: NONe1010-baaw/VouchLens/.github/workflows/vouchlens-judge.yml@main
    with:
      expectation: "页面显示登录按钮"
      evidence: |
        screenshots/login.png
      checkpoints: |
        按钮可见
      model: qwen3-vl-4b
```

- `vouchlens-judge.yml` 默认跑在 `[self-hosted]` runner（需要本机已安装 `vouchlens` 与本地模型）；生成 `vouchlens-out/judgement.json` 产物，退出码 0=pass / 1=fail / 2=uncertain / 3=error / 64=usage；`allow-uncertain: true` 时 uncertain 不使 job 失败。
- `vouchlens-selftest.yml` 不需要模型，在 `ubuntu-22.04` 上构建、测试、重建数据集并跑合成指标自检，上传 `bench/results/dataset-*.json` 与 manifest。

## GitLab CI

```yaml
include:
  - remote: 'https://raw.githubusercontent.com/NONe1010-baaw/VouchLens/main/ci/vouchlens-judge.gitlab-ci.yml'

vouchlens_judge:
  extends: .vouchlens_judge
  variables:
    VOUCHLENS_EXPECTATION: "页面显示登录按钮"
    VOUCHLENS_EVIDENCE: "screenshots/login.png"
    VOUCHLENS_MODEL: "qwen3-vl-4b"
```

- 模板文件：`ci/vouchlens-judge.gitlab-ci.yml`、`ci/vouchlens-selftest.gitlab-ci.yml`。
- 退出码同 CLI：0/1/2/3/64；`VOUCHLENS_ALLOW_UNCERTAIN=1` 时 uncertain(2) 不使 job 失败。
- 产物保存在 `vouchlens-out/`。
