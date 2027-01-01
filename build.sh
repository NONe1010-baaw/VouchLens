#!/bin/bash
# VouchLens 构建脚本（Rust + Slint 原生版）：编译 → 组装 VouchLens.app → 签名（默认 ad-hoc）
# 用法： ./build.sh [--install]    --install 会额外拷贝到 /Applications
set -euo pipefail
cd "$(dirname "$0")"

APP="build/VouchLens.app"
export PATH="$HOME/.cargo/bin:$PATH"

echo "▸ 编译（release）"
cargo build --release --locked

echo "▸ 组装 bundle"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/vouchlens-app "$APP/Contents/MacOS/vouchlens-app"
cp target/release/vouchlens-mcp "$APP/Contents/MacOS/vouchlens-mcp"
cp target/release/vouchlens "$APP/Contents/MacOS/vouchlens"
cp Resources/Info.plist "$APP/Contents/Info.plist"
cp Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
cp THIRD-PARTY-NOTICES.md "$APP/Contents/Resources/THIRD-PARTY-NOTICES.md"
mkdir -p "$APP/Contents/Resources/licenses"
cp Resources/licenses/* "$APP/Contents/Resources/licenses/" 2>/dev/null || true

if [ "${VOUCHLENS_NO_BUNDLE_RUNTIME:-0}" = "1" ]; then
  echo "▸ 跳过内置运行时（VOUCHLENS_NO_BUNDLE_RUNTIME=1）"
else
  echo "▸ 内置运行时（llama-server / ffmpeg / ffprobe）"
  python3 scripts/fetch_runtime.py --dest "$APP/Contents/Resources/runtime/bin"
fi

xattr -cr "$APP"

echo "▸ 签名"
SIGN_ID="${SIGN_ID:-}"
if [ -z "$SIGN_ID" ]; then
  # 优先用固定的本地开发证书（重装后 TCC 屏幕录制权限不会失效）；都没有才退回 ad-hoc
  if security find-certificate -c "VouchLens Dev" >/dev/null 2>&1; then
    SIGN_ID="VouchLens Dev"
  elif security find-certificate -c "StockMac Local Code Signing" >/dev/null 2>&1; then
    SIGN_ID="StockMac Local Code Signing"
  else
    SIGN_ID="-"
  fi
fi
echo "  签名身份：$SIGN_ID"
codesign --force --deep --sign "$SIGN_ID" "$APP"
codesign -dv "$APP" 2>&1 | head -3 || true

echo "▸ 完成：$APP"

if [ "${1:-}" = "--install" ]; then
  echo "▸ 安装到 /Applications"
  rm -rf "/Applications/VouchLens.app"
  ditto "$APP" "/Applications/VouchLens.app"
  xattr -cr "/Applications/VouchLens.app"
  codesign --force --deep --sign "$SIGN_ID" "/Applications/VouchLens.app" 2>/dev/null || true
  echo "  已安装：/Applications/VouchLens.app"
fi
