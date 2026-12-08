#!/usr/bin/env bash
# MoriTavern iOS ARM64 未签名侧载 IPA 构建脚本（面向 GitHub Actions macos-14 / 本地 macOS）。
#
# 用法：
#   MORI_CHANNEL=stable bash tools/ci/build-ios-unsigned.sh
#   MORI_CHANNEL=canary MORI_VERSION=0.4.11 bash tools/ci/build-ios-unsigned.sh
#
# 产物命名契约（须与 site/downloads.html 及 .github/workflows/release-dual.yml 一致）：
#   - Stable: dist/ios-ci/MoriTavern-v${VERSION}-ios-arm64.ipa
#   - Canary: dist/ios-ci/MoriTavern-v${VERSION}-canary-ios-arm64.ipa
#
# 退出保障：
#   - 通过 EXIT trap 始终恢复 src-tauri/Cargo.toml（移除临时开启的 staticlib），
#     确保不会把 staticlib 遗留进桌面/Windows 构建。
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
cd "$APP_ROOT"

VERSION="${MORI_VERSION:-$(node -p "require('./package.json').version")}"
if [ -z "$VERSION" ]; then
  echo "[ios-build] ERROR: Could not resolve VERSION from MORI_VERSION or package.json" >&2
  exit 1
fi

CHANNEL="${MORI_CHANNEL:-stable}"
case "$CHANNEL" in
  stable|canary) ;;
  *)
    echo "[ios-build] ERROR: Unsupported MORI_CHANNEL='${CHANNEL}' (expected 'stable' or 'canary')" >&2
    exit 1
    ;;
esac

PREFIX="MoriTavern-v${VERSION}"
if [ "$CHANNEL" = "canary" ]; then
  PREFIX="MoriTavern-v${VERSION}-canary"
fi

OUT_DIR="dist/ios-ci"
IPA_NAME="${PREFIX}-ios-arm64.ipa"
CARGO_TOML="src-tauri/Cargo.toml"
STATICLIB_ENABLED="0"
STAGE_DIR=""

cleanup() {
  local exit_code=$?
  if [ "$STATICLIB_ENABLED" = "1" ]; then
    node tools/ci/patch-ios-plist.mjs --restore-staticlib "$CARGO_TOML" || true
  fi
  if [ -n "$STAGE_DIR" ] && [ -d "$STAGE_DIR" ]; then
    rm -rf "$STAGE_DIR" || true
  fi
  exit "$exit_code"
}
trap cleanup EXIT

echo "[ios-build] Building MoriTavern iOS unsigned IPA (version=${VERSION}, channel=${CHANNEL})"

# 1. 临时在 src-tauri/Cargo.toml 启用 staticlib（退出时由 trap 自动还原）
node tools/ci/patch-ios-plist.mjs --enable-staticlib "$CARGO_TOML"
STATICLIB_ENABLED="1"

# 2. 导出 iOS SDK 与 bindgen 交叉编译参数（rquickjs bindgen 必需）
IPHONEOS_SDK="$(xcrun --sdk iphoneos --show-sdk-path)"
test -d "$IPHONEOS_SDK" || {
  echo "[ios-build] ERROR: Invalid IPHONEOS_SDK path: ${IPHONEOS_SDK}" >&2
  exit 1
}
export IPHONEOS_SDK
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-14.0}"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_apple_ios="--sysroot=${IPHONEOS_SDK} -target arm64-apple-ios14.0"
export RUSTC_WRAPPER="${RUSTC_WRAPPER:-}"
# 正式发布极致体积优化（与 [profile.dist] 保持同口径）
export CARGO_PROFILE_RELEASE_OPT_LEVEL="s"
export CARGO_PROFILE_RELEASE_LTO="true"
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS="1"
export CARGO_PROFILE_RELEASE_PANIC="abort"
export CARGO_PROFILE_RELEASE_STRIP="true"
export CARGO_PROFILE_RELEASE_INCREMENTAL="false"
echo "[ios-build] IPHONEOS_SDK=${IPHONEOS_SDK}"

# 3. 初始化 Tauri iOS Xcode 工程（若已存在则干净跳过）
if [ -d "src-tauri/gen/apple" ]; then
  echo "[ios-build] src-tauri/gen/apple already exists, skipping tauri ios init."
else
  echo "[ios-build] Running Tauri iOS init..."
  npx --no-install @tauri-apps/cli ios init --ci
fi

# 4. 定位 Info.plist 并幂等注入本地网络/文件共享/加密声明
PLIST=""
if [ -f "src-tauri/gen/apple/MoriTavern_iOS/Info.plist" ]; then
  PLIST="src-tauri/gen/apple/MoriTavern_iOS/Info.plist"
else
  PLIST="$(find src-tauri/gen/apple -maxdepth 2 -name 'Info.plist' -path '*_iOS*' | awk 'NR==1 { print }')"
  if [ -z "$PLIST" ]; then
    PLIST="$(find src-tauri/gen/apple -maxdepth 2 -name 'Info.plist' | awk 'NR==1 { print }')"
  fi
fi
test -n "$PLIST" && test -f "$PLIST" || {
  echo "[ios-build] ERROR: Could not locate iOS Info.plist under src-tauri/gen/apple/" >&2
  exit 1
}
node tools/ci/patch-ios-plist.mjs --plist "$PLIST"

# 5. 定位 *.xcodeproj 与 iOS Scheme 并执行无签名 xcodebuild archive
XCODEPROJ="$(find src-tauri/gen/apple -maxdepth 2 -type d -name '*.xcodeproj' | awk 'NR==1 { print }')"
test -n "$XCODEPROJ" && test -d "$XCODEPROJ" || {
  echo "[ios-build] ERROR: Could not locate *.xcodeproj under src-tauri/gen/apple/" >&2
  exit 1
}

SCHEME="${MORI_IOS_SCHEME:-}"
if [ -z "$SCHEME" ] && [ -d "${XCODEPROJ}/xcshareddata/xcschemes" ]; then
  SCHEME_FILE="$(find "${XCODEPROJ}/xcshareddata/xcschemes" -maxdepth 1 -name '*_iOS.xcscheme' | awk 'NR==1 { print }')"
  if [ -z "$SCHEME_FILE" ]; then
    SCHEME_FILE="$(find "${XCODEPROJ}/xcshareddata/xcschemes" -maxdepth 1 -name '*.xcscheme' | awk 'NR==1 { print }')"
  fi
  if [ -n "$SCHEME_FILE" ]; then
    SCHEME="$(basename "$SCHEME_FILE" .xcscheme)"
  fi
fi
if [ -z "$SCHEME" ]; then
  SCHEME="$(xcodebuild -list -json -project "$XCODEPROJ" 2>/dev/null | node -e "
    const raw = require('fs').readFileSync(0, 'utf8');
    const data = raw ? JSON.parse(raw) : {};
    const schemes = (data.project && data.project.schemes) || [];
    const ios = schemes.find((s) => /_iOS$/i.test(s)) || schemes[0] || '';
    process.stdout.write(ios);
  " || true)"
fi
if [ -z "$SCHEME" ]; then
  SCHEME="$(basename "$XCODEPROJ" .xcodeproj)_iOS"
fi

ARCHIVE_PATH="${APP_ROOT}/src-tauri/gen/apple/build/MoriTavern.xcarchive"
rm -rf "$ARCHIVE_PATH"
mkdir -p "$(dirname "$ARCHIVE_PATH")"

echo "[ios-build] Archiving project=${XCODEPROJ} scheme=${SCHEME} -> ${ARCHIVE_PATH}"
xcodebuild archive \
  -project "$XCODEPROJ" \
  -scheme "${SCHEME}" \
  -configuration release \
  -sdk iphoneos \
  -destination "generic/platform=iOS" \
  -archivePath "$ARCHIVE_PATH" \
  CODE_SIGNING_ALLOWED=NO \
  CODE_SIGNING_REQUIRED=NO \
  CODE_SIGN_IDENTITY="" \
  DEVELOPMENT_TEAM=""

# 6. 校验 .app 产物、arm64 Mach-O 二进制与 Info.plist NSAllowsLocalNetworking
APP_BUNDLE="$(find "${ARCHIVE_PATH}/Products/Applications" -maxdepth 1 -type d -name '*.app' | awk 'NR==1 { print }')"
test -n "$APP_BUNDLE" && test -d "$APP_BUNDLE" || {
  echo "[ios-build] ERROR: Missing .app bundle in ${ARCHIVE_PATH}/Products/Applications" >&2
  exit 1
}

BUNDLED_PLIST="${APP_BUNDLE}/Info.plist"
test -f "$BUNDLED_PLIST" || {
  echo "[ios-build] ERROR: Missing Info.plist inside ${APP_BUNDLE}" >&2
  exit 1
}

EXEC_NAME=""
if [ -x /usr/libexec/PlistBuddy ]; then
  EXEC_NAME="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$BUNDLED_PLIST" 2>/dev/null || true)"
fi
if [ -z "$EXEC_NAME" ]; then
  EXEC_NAME="$(basename "$APP_BUNDLE" .app)"
fi

APP_BINARY="${APP_BUNDLE}/${EXEC_NAME}"
test -f "$APP_BINARY" || {
  echo "[ios-build] ERROR: Missing Mach-O executable at ${APP_BINARY}" >&2
  exit 1
}

ARCH_INFO="$(lipo -info "$APP_BINARY" 2>/dev/null || file "$APP_BINARY")"
echo "[ios-build] Verified Mach-O: ${ARCH_INFO}"
if ! printf '%s\n' "$ARCH_INFO" | grep -q 'arm64'; then
  echo "[ios-build] ERROR: Mach-O binary does not include arm64 architecture: ${ARCH_INFO}" >&2
  exit 1
fi

BUNDLED_PLIST_XML="$(plutil -convert xml1 -o - "$BUNDLED_PLIST" 2>/dev/null || cat "$BUNDLED_PLIST")"
if ! printf '%s\n' "$BUNDLED_PLIST_XML" | grep -q 'NSAllowsLocalNetworking'; then
  echo "[ios-build] ERROR: Bundled Info.plist is missing NSAllowsLocalNetworking" >&2
  exit 1
fi
echo "[ios-build] Verified Info.plist contains NSAllowsLocalNetworking."

# 7. 打包为未签名 IPA 并输出 SHA-256 与体积
mkdir -p "$OUT_DIR"
IPA_ABS_PATH="${APP_ROOT}/${OUT_DIR}/${IPA_NAME}"
rm -f "$IPA_ABS_PATH"

STAGE_DIR="$(mktemp -d)"
APP_BASENAME="$(basename "$APP_BUNDLE")"
mkdir -p "${STAGE_DIR}/Payload"
cp -R "$APP_BUNDLE" "${STAGE_DIR}/Payload/${APP_BASENAME}"

(
  cd "$STAGE_DIR"
  zip -qry "$IPA_ABS_PATH" "Payload/${APP_BASENAME}"
)

test -f "$IPA_ABS_PATH" || {
  echo "[ios-build] ERROR: Failed to package IPA at ${IPA_ABS_PATH}" >&2
  exit 1
}

IPA_SHA="$(shasum -a 256 "$IPA_ABS_PATH" | awk '{print $1}')"
IPA_BYTES="$(stat -f%z "$IPA_ABS_PATH")"
IPA_SIZE="$(awk -v b="$IPA_BYTES" 'BEGIN { printf "%.2f MB", b / 1048576 }')"

echo "[ios-build] Packaged IPA: ${OUT_DIR}/${IPA_NAME} (${IPA_SIZE})"
echo "[ios-build] SHA-256: ${IPA_SHA}"

if [ -n "${GITHUB_OUTPUT:-}" ]; then
  {
    echo "ipa_name=${IPA_NAME}"
    echo "ipa_sha=${IPA_SHA}"
    echo "ipa_size=${IPA_SIZE}"
  } >> "$GITHUB_OUTPUT"
fi
