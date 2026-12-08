#!/usr/bin/env bash
# Build MoriTavern HarmonyOS NEXT unsigned ARM64 HAP on Linux CI (ubuntu-22.04).
#
# Environment variables:
#   OHOS_NDK_HOME  (required) Path to OpenHarmony/HarmonyOS NDK native directory
#                             (e.g. /opt/command-line-tools/sdk/default/openharmony/native)
#   HVIGORW_BIN    (optional) Explicit path to hvigorw executable (defaults to `hvigorw` in PATH)
#   MORI_VERSION   (optional) Override version string (defaults to package.json version)
#   MORI_CHANNEL   (optional) Release channel: "stable" (default) or "canary"
#   GITHUB_OUTPUT  (optional) GitHub Actions output file for hap_name / hap_sha / hap_size
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
BRIDGE_DIR="${REPO_ROOT}/harmony/rust-bridge"
HARMONY_APP_DIR="${REPO_ROOT}/harmony/app"
TARGET_TRIPLE="aarch64-unknown-linux-ohos"

log() {
  printf '[harmony-ci] %s\n' "$*"
}

die() {
  printf '[harmony-ci][ERROR] %s\n' "$*" >&2
  exit 1
}

# 1. Resolve version & release channel
if [ -n "${MORI_VERSION:-}" ]; then
  VERSION="${MORI_VERSION}"
else
  command -v node >/dev/null 2>&1 || die "node is required to read version from package.json (or set MORI_VERSION)"
  VERSION="$(node -p "require('${REPO_ROOT}/package.json').version")"
fi
[ -n "${VERSION}" ] || die "Failed to determine MoriTavern version"

CHANNEL="${MORI_CHANNEL:-stable}"
case "${CHANNEL}" in
  stable)
    HAP_NAME="MoriTavern-v${VERSION}-ohos-arm64-v8a.hap"
    ;;
  canary)
    HAP_NAME="MoriTavern-v${VERSION}-canary-ohos-arm64-v8a.hap"
    ;;
  *)
    die "Invalid MORI_CHANNEL='${CHANNEL}' (expected 'stable' or 'canary')"
    ;;
esac

log "Building HarmonyOS NEXT HAP: version=${VERSION}, channel=${CHANNEL}, output=${HAP_NAME}"

# 2. Validate OHOS NDK, hvigorw, Rust target, and prebuilt web/dist
if [ -z "${OHOS_NDK_HOME:-}" ]; then
  die "OHOS_NDK_HOME is not set. Install HarmonyOS Command Line Tools and export OHOS_NDK_HOME=<sdk>/default/openharmony/native."
fi

if [ -d "${OHOS_NDK_HOME}/llvm/bin" ] && [ -d "${OHOS_NDK_HOME}/sysroot" ]; then
  OHOS_NDK_NATIVE="${OHOS_NDK_HOME}"
elif [ -d "${OHOS_NDK_HOME}/native/llvm/bin" ] && [ -d "${OHOS_NDK_HOME}/native/sysroot" ]; then
  OHOS_NDK_NATIVE="${OHOS_NDK_HOME}/native"
else
  die "OHOS_NDK_HOME='${OHOS_NDK_HOME}' does not contain llvm/bin and sysroot (or native/llvm/bin and native/sysroot)."
fi

OHOS_LLVM_BIN="${OHOS_NDK_NATIVE}/llvm/bin"
OHOS_SYSROOT="${OHOS_NDK_NATIVE}/sysroot"
[ -x "${OHOS_LLVM_BIN}/clang" ] || die "Missing OHOS NDK clang at ${OHOS_LLVM_BIN}/clang"
[ -x "${OHOS_LLVM_BIN}/clang++" ] || die "Missing OHOS NDK clang++ at ${OHOS_LLVM_BIN}/clang++"
[ -x "${OHOS_LLVM_BIN}/llvm-ar" ] || die "Missing OHOS NDK llvm-ar at ${OHOS_LLVM_BIN}/llvm-ar"

HVIGORW_BIN="${HVIGORW_BIN:-$(command -v hvigorw || true)}"
if [ -z "${HVIGORW_BIN}" ] || [ ! -x "${HVIGORW_BIN}" ]; then
  die "hvigorw not found in PATH. Install HarmonyOS Command Line Tools and add its bin/ directory to PATH (or set HVIGORW_BIN)."
fi

if [ ! -f "${REPO_ROOT}/web/dist/index.html" ]; then
  die "Missing ${REPO_ROOT}/web/dist/index.html. Build the frontend first with: npm run build -w web"
fi

if ! rustc --print target-libdir --target "${TARGET_TRIPLE}" >/dev/null 2>&1; then
  die "Rust target '${TARGET_TRIPLE}' is not installed. Run: rustup target add ${TARGET_TRIPLE}"
fi

# 3. Generate OHOS NDK LLVM clang/clang++ wrapper scripts in a temporary directory
WRAPPER_DIR="$(mktemp -d "${TMPDIR:-/tmp}/mori-ohos-ndk.XXXXXX")"
trap 'rm -rf "${WRAPPER_DIR}"' EXIT

CC_WRAPPER="${WRAPPER_DIR}/${TARGET_TRIPLE}-clang.sh"
CXX_WRAPPER="${WRAPPER_DIR}/${TARGET_TRIPLE}-clang++.sh"

cat > "${CC_WRAPPER}" <<EOF
#!/usr/bin/env bash
exec "${OHOS_LLVM_BIN}/clang" \\
  --target=aarch64-linux-ohos \\
  --sysroot="${OHOS_SYSROOT}" \\
  -D__MUSL__ \\
  -D_GNU_SOURCE \\
  "\$@"
EOF

cat > "${CXX_WRAPPER}" <<EOF
#!/usr/bin/env bash
exec "${OHOS_LLVM_BIN}/clang++" \\
  --target=aarch64-linux-ohos \\
  --sysroot="${OHOS_SYSROOT}" \\
  -D__MUSL__ \\
  -D_GNU_SOURCE \\
  "\$@"
EOF

chmod +x "${CC_WRAPPER}" "${CXX_WRAPPER}"

CLANG_RESOURCE_INC="$(ls -d "${OHOS_NDK_NATIVE}/llvm/lib/clang"/*/include 2>/dev/null | sort -V | tail -1 || true)"
BINDGEN_ARGS="--target=aarch64-linux-ohos --sysroot=${OHOS_SYSROOT} -D__MUSL__ -D_GNU_SOURCE -isystem ${OHOS_SYSROOT}/usr/include/aarch64-linux-ohos -isystem ${OHOS_SYSROOT}/usr/include"
if [ -n "${CLANG_RESOURCE_INC}" ]; then
  BINDGEN_ARGS="${BINDGEN_ARGS} -isystem ${CLANG_RESOURCE_INC}"
fi

COMPAT_HEADER="${WRAPPER_DIR}/ohos-c-compat.h"
cat > "${COMPAT_HEADER}" <<'EOF'
#ifndef __ASSEMBLER__
#include <sys/types.h>
#endif
EOF

export OHOS_NDK_HOME="${OHOS_NDK_NATIVE}"
export CC_aarch64_unknown_linux_ohos="${CC_WRAPPER}"
export CXX_aarch64_unknown_linux_ohos="${CXX_WRAPPER}"
# OHOS musl <stdlib.h> does not transitively include <sys/types.h>, which sqlite-vec.c expects for u_int*_t;
# guard with #ifndef __ASSEMBLER__ so assembly files (e.g. ring .S) stay untouched.
export CFLAGS_aarch64_unknown_linux_ohos="-D_GNU_SOURCE -include ${COMPAT_HEADER}"
export AR_aarch64_unknown_linux_ohos="${OHOS_LLVM_BIN}/llvm-ar"
if [ -x "${OHOS_LLVM_BIN}/llvm-ranlib" ]; then
  export RANLIB_aarch64_unknown_linux_ohos="${OHOS_LLVM_BIN}/llvm-ranlib"
fi
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_AR="${OHOS_LLVM_BIN}/llvm-ar"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER="${CC_WRAPPER}"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_unknown_linux_ohos="${BINDGEN_ARGS}"

# Avoid failing on CI runners that do not install local sccache declared in .cargo/config.toml
if ! command -v sccache >/dev/null 2>&1; then
  export RUSTC_WRAPPER=""
fi

# 4. Cross-compile harmony/rust-bridge -> libmori_ohos.so
log "Compiling Rust NAPI bridge (${TARGET_TRIPLE})..."
cargo build \
  --manifest-path "${BRIDGE_DIR}/Cargo.toml" \
  --release \
  --target "${TARGET_TRIPLE}"

SO_SRC="${BRIDGE_DIR}/target/${TARGET_TRIPLE}/release/libmori_ohos.so"
[ -f "${SO_SRC}" ] || die "Expected Rust NAPI library not found at ${SO_SRC}"

SO_DEST_DIR="${HARMONY_APP_DIR}/entry/libs/arm64-v8a"
mkdir -p "${SO_DEST_DIR}"
cp -f "${SO_SRC}" "${SO_DEST_DIR}/libmori_ohos.so"
log "Copied libmori_ohos.so -> ${SO_DEST_DIR}/libmori_ohos.so"

# 5. Assemble HarmonyOS NEXT HAP via hvigorw
log "Assembling HAP with hvigorw..."
pushd "${HARMONY_APP_DIR}" >/dev/null
if command -v ohpm >/dev/null 2>&1; then
  ohpm install --all
fi
NODE_OPTIONS="--max-old-space-size=8192" "${HVIGORW_BIN}" assembleHap \
  --mode module \
  -p product=default \
  --no-daemon \
  --no-parallel
popd >/dev/null

# 6. Locate built HAP, verify contents, compute SHA-256 & size
HAP_SRC="$(find "${HARMONY_APP_DIR}/entry/build" -type f -name '*-unsigned.hap' | head -1 || true)"
if [ -z "${HAP_SRC}" ]; then
  HAP_SRC="$(find "${HARMONY_APP_DIR}/entry/build" -type f -name '*.hap' | head -1 || true)"
fi
[ -n "${HAP_SRC}" ] && [ -f "${HAP_SRC}" ] || die "No built .hap artifact found under ${HARMONY_APP_DIR}/entry/build"

OUT_DIR="${REPO_ROOT}/dist/harmony-ci"
mkdir -p "${OUT_DIR}"
OUT_HAP="${OUT_DIR}/${HAP_NAME}"
cp -f "${HAP_SRC}" "${OUT_HAP}"

log "Verifying HAP archive contains libs/arm64-v8a/libmori_ohos.so..."
if command -v unzip >/dev/null 2>&1; then
  unzip -tq "${OUT_HAP}" >/dev/null || die "HAP archive integrity check failed: ${OUT_HAP}"
  if ! unzip -l "${OUT_HAP}" | grep -q 'libs/arm64-v8a/libmori_ohos.so'; then
    die "HAP archive ${OUT_HAP} is missing libs/arm64-v8a/libmori_ohos.so"
  fi
elif command -v python3 >/dev/null 2>&1; then
  python3 - "${OUT_HAP}" <<'PY'
import sys, zipfile
hap_path = sys.argv[1]
with zipfile.ZipFile(hap_path, 'r') as zf:
    bad = zf.testzip()
    if bad is not None:
        sys.stderr.write(f"Corrupt entry in HAP: {bad}\n")
        sys.exit(1)
    if 'libs/arm64-v8a/libmori_ohos.so' not in zf.namelist():
        sys.stderr.write("HAP archive is missing libs/arm64-v8a/libmori_ohos.so\n")
        sys.exit(1)
PY
else
  die "Neither unzip nor python3 is available to verify HAP ZIP contents"
fi

if command -v sha256sum >/dev/null 2>&1; then
  HAP_SHA="$(sha256sum "${OUT_HAP}" | awk '{print $1}')"
elif command -v shasum >/dev/null 2>&1; then
  HAP_SHA="$(shasum -a 256 "${OUT_HAP}" | awk '{print $1}')"
else
  die "Neither sha256sum nor shasum is available to compute SHA-256"
fi

HAP_BYTES="$(wc -c < "${OUT_HAP}" | tr -d '[:space:]')"
HAP_SIZE="$(awk -v b="${HAP_BYTES}" 'BEGIN { printf "%.2f MB", b / 1048576 }')"

log "HAP ready: ${OUT_HAP}"
log "  Size   : ${HAP_SIZE} (${HAP_BYTES} bytes)"
log "  SHA-256: ${HAP_SHA}"

if [ -n "${GITHUB_OUTPUT:-}" ]; then
  {
    printf 'hap_name=%s\n' "${HAP_NAME}"
    printf 'hap_sha=%s\n' "${HAP_SHA}"
    printf 'hap_size=%s\n' "${HAP_SIZE}"
  } >> "${GITHUB_OUTPUT}"
fi
