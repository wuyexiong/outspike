#!/usr/bin/env bash
set -euo pipefail

TARGET="aarch64-apple-darwin"
SKIP_SMOKE="${OUTSPIKE_SKIP_SMOKE:-0}"
for arg in "$@"; do
  case "${arg}" in
    --skip-smoke)
      SKIP_SMOKE="1"
      ;;
    -*)
      echo "Unknown option: ${arg}" >&2
      exit 1
      ;;
    *)
      TARGET="${arg}"
      ;;
  esac
done
APP_NAME="Outspike"

# 1. Ensure locked cargo-bundle version (prevents transitive yanked-crate breakage)
if ! command -v cargo-bundle >/dev/null 2>&1; then
  cargo install --locked cargo-bundle@0.11.0
fi

# 2. Build LTO-optimized macOS .app bundle + companion headless outspike-cli binary
cargo bundle --release --target "${TARGET}"
cargo build -p outspike-cli --release --target "${TARGET}"
APP_DIR="target/${TARGET}/release/bundle/osx/${APP_NAME}.app"
test -d "${APP_DIR}"
cp "target/${TARGET}/release/outspike-cli" "${APP_DIR}/Contents/MacOS/outspike-cli"
chmod 755 "${APP_DIR}/Contents/MacOS/outspike-cli"

plutil -replace NSDownloadsFolderUsageDescription -string \
  "Outspike exports filtered YouTube outlier CSV and JSON reports directly to your Downloads folder." \
  "${APP_DIR}/Contents/Info.plist"

# 2b. Bundle alternate macOS .icns assets (128x128 previews are already embedded via RustEmbed)
rm -rf "${APP_DIR}/Contents/Resources/Icons"
mkdir -p "${APP_DIR}/Contents/Resources/Icons"
cp assets/icons/*.icns "${APP_DIR}/Contents/Resources/Icons/"

# 2c. TI-BC-08: Strip any leftover custom Finder icon resource fork before codesign
rm -rf "${APP_DIR}/Icon"$'\r'
xattr -cr "${APP_DIR}"

# 3. Run first-frame GPU smoke check when host architecture can execute TARGET natively
HOST_ARCH="$(uname -m)"
CAN_EXEC_TARGET="0"
if [ "${HOST_ARCH}" = "arm64" ]; then
  # Apple Silicon can execute arm64 natively (x86_64 requires Rosetta, so only force native match)
  if [ "${TARGET}" = "aarch64-apple-darwin" ]; then
    CAN_EXEC_TARGET="1"
  fi
elif [ "${HOST_ARCH}" = "x86_64" ] && [ "${TARGET}" = "x86_64-apple-darwin" ]; then
  CAN_EXEC_TARGET="1"
fi

if [ "${SKIP_SMOKE}" != "1" ] && [ "${CAN_EXEC_TARGET}" = "1" ]; then
  SMOKE_TMP_DIR="$(mktemp -d)"
  trap 'rm -rf "${SMOKE_TMP_DIR}"' EXIT
  SMOKE_OUT="$(
    OUTSPIKE_SMOKE_TEST=1 \
    OUTSPIKE_DISABLE_KEYCHAIN=1 \
    OUTSPIKE_CONFIG_DIR="${SMOKE_TMP_DIR}" \
      "target/${TARGET}/release/outspike"
  )"
  grep -q "OUTSPIKE_SMOKE_OK" <<<"${SMOKE_OUT}"
else
  echo "Skipping first-frame GPU smoke test (skip=${SKIP_SMOKE}, host=${HOST_ARCH}, target=${TARGET})."
fi

# 4. Sign .app (Developer ID when MACOS_CERT_NAME is set, ad-hoc '-' locally)
SIGN_ID="${MACOS_CERT_NAME:--}"
if [ "${SIGN_ID}" = "-" ]; then
  codesign --force --deep --sign - "${APP_DIR}"
else
  codesign --force --deep --verbose --options runtime --timestamp \
    --entitlements Entitlements.plist \
    --sign "${SIGN_ID}" "${APP_DIR}"
fi

# 5. Package DMG using ULMO (LZMA, native on macOS 10.15+; Outspike requires macOS 12.0+)
mkdir -p dist
DMG_BASENAME="${APP_NAME}-${TARGET}.dmg"
DMG_PATH="dist/${DMG_BASENAME}"
rm -f "${DMG_PATH}" "${DMG_PATH}.sha256"

if command -v create-dmg >/dev/null 2>&1; then
  CREATE_DMG_ARGS=(
    --volname "${APP_NAME} Installer"
    --format ULMO
    --window-pos 200 120
    --window-size 760 400
    --icon-size 100
    --icon "${APP_NAME}.app" 190 190
    --hide-extension "${APP_NAME}.app"
    --app-drop-link 570 185
  )
  # Avoid Finder AppleEvent timeout (-1712) on headless macOS CI runners
  if [ -n "${CI:-}" ]; then
    CREATE_DMG_ARGS+=(--skip-jenkins)
  fi
  create-dmg "${CREATE_DMG_ARGS[@]}" "${DMG_PATH}" "${APP_DIR}"
else
  hdiutil create -volname "${APP_NAME}" -srcfolder "${APP_DIR}" -ov -format ULMO "${DMG_PATH}"
fi

if [ "${SIGN_ID}" != "-" ]; then
  codesign --force --verbose --timestamp --sign "${SIGN_ID}" "${DMG_PATH}"
fi

(cd dist && shasum -a 256 "${DMG_BASENAME}" > "${DMG_BASENAME}.sha256")
cat "${DMG_PATH}.sha256"

echo "Packaged app: ${APP_DIR}"
echo "Packaged dmg: ${DMG_PATH}"
