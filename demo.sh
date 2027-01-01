#!/usr/bin/env bash
# VouchLens 60-second demo: one real judgement on a screenshot bundled with the repo.
# Requires: `cargo build --release` (or ./build.sh) and the qwen3-vl-4b model is downloaded.
set -euo pipefail
cd "$(dirname "$0")"

CLI="${VOUCHLENS_CLI:-target/release/vouchlens}"
if [ ! -x "$CLI" ]; then
  echo "找不到 $CLI。先运行 cargo build --release（或 ./build.sh）。" >&2
  exit 1
fi

"$CLI" run \
  --model qwen3-vl-4b \
  --title "demo: 0.3.0 main window" \
  --expect "1. 左侧边栏包含「测试」「记录」「设置」三个导航项\n2. 主区域显示「监视判定」标题和「开始监视」按钮\n3. 左侧底部显示版本号 v0.3.0" \
  --image "docs/截图-0.3-主窗口.png" \
  --json
