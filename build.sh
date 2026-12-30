#!/bin/bash
# VouchLens 构建脚本：编译 → 组装 VouchLens.app → 签名（默认 ad-hoc）
# 用法： ./build.sh [--install]    --install 会额外拷贝到 /Applications
set -euo pipefail

cd "$(dirname "$0")"

APP="build/VouchLens.app"
BIN=".build/release/VouchLensApp"

echo "▸ 编译（release）"
/usr/bin/swift build -c release --disable-sandbox -debug-info-format none

echo "▸ 组装 bundle"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/VouchLensApp"
cp ".build/release/vouchlens-mcp" "$APP/Contents/MacOS/vouchlens-mcp"
cp Resources/Info.plist "$APP/Contents/Info.plist"
cp Resources/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
cp Resources/model_link.json "$APP/Contents/Resources/model_link.json"

# 清掉扩展属性，避免 codesign 报 resource fork
xattr -cr "$APP"

echo "▸ 签名"
# 可用环境变量 SIGN_ID 指定签名身份，例如：SIGN_ID="Apple Development: you@example.com" ./build.sh
# 未指定时：有本地 "VouchLens Dev" 证书就用它，否则退回 ad-hoc（"-"，仅本机运行，不用于分发）。
SIGN_ID="${SIGN_ID:-}"
if [ -z "$SIGN_ID" ]; then
  if security find-certificate -c "VouchLens Dev" >/dev/null 2>&1; then
    SIGN_ID="VouchLens Dev"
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
