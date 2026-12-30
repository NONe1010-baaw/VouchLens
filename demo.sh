#!/usr/bin/env bash
# VouchLens 60-second demo: one real judgement on a screenshot bundled with the repo.
# Requires: ./build.sh has been run (or `swift build -c release`) and the qwen3-vl-4b model is downloaded.
set -euo pipefail
cd "$(dirname "$0")"

CLI="${VOUCHLENS_CLI:-.build/release/vouchlens}"
if [ ! -x "$CLI" ]; then
  echo "找不到 $CLI。先运行 ./build.sh（或 swift build -c release）。" >&2
  exit 1
fi

"$CLI" run \
  --model qwen3-vl-4b \
  --title "demo: main window" \
  --expect "左侧边栏包含「测试」和「记录」两个导航项，主区域显示「期望结果」输入框和「开始判定」按钮。" \
  --image "docs/截图-0.0.1-主窗口.png" \
  --json
