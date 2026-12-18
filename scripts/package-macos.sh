#!/usr/bin/env bash
set -euo pipefail

TARGET="${1:-aarch64-apple-darwin}"
APP_NAME="Outspike"

# 1. Ensure locked cargo-bundle version (prevents transitive yanked-crate breakage)
if ! command -v cargo-bundle >/dev/null 2>&1; then
  cargo install --locked cargo-bundle@0.11.0
fi

# 2. Build LTO-optimized macOS .app bundle
cargo bundle --release --target "${TARGET}"
APP_DIR="target/${TARGET}/release/bundle/osx/${APP_NAME}.app"
test -d "${APP_DIR}"
plutil -replace NSDownloadsFolderUsageDescription -string \
  "Outspike exports filtered YouTube outlier CSV and JSON reports directly to your Downloads folder." \
  "${APP_DIR}/Contents/Info.plist"

# 2b. Bundle alternate macOS .icns and 128x128 Retina icon previews
rm -rf "${APP_DIR}/Contents/Resources/Icons"
mkdir -p "${APP_DIR}/Contents/Resources/Icons"
cp assets/icons/*.icns "${APP_DIR}/Contents/Resources/Icons/"
cp assets/icons/previews/*.png "${APP_DIR}/Contents/Resources/Icons/"

# 2c. TI-BC-08: Strip any leftover custom Finder icon resource fork before codesign
rm -rf "${APP_DIR}/Icon"$'\r'
xattr -cr "${APP_DIR}"

# 3. Run first-frame GPU smoke check in isolated temporary config directory
SMOKE_TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${SMOKE_TMP_DIR}"' EXIT
SMOKE_OUT="$(
  OUTSPIKE_SMOKE_TEST=1 \
  OUTSPIKE_CONFIG_DIR="${SMOKE_TMP_DIR}" \
    "target/${TARGET}/release/outspike"
)"
grep -q "OUTSPIKE_SMOKE_OK" <<<"${SMOKE_OUT}"

# 4. Sign .app (Developer ID when MACOS_CERT_NAME is set, ad-hoc '-' locally)
SIGN_ID="${MACOS_CERT_NAME:--}"
if [ "${SIGN_ID}" = "-" ]; then
  codesign --force --deep --sign - "${APP_DIR}"
else
  codesign --force --deep --verbose --options runtime --timestamp \
    --entitlements Entitlements.plist \
    --sign "${SIGN_ID}" "${APP_DIR}"
fi

# 5. Package DMG (uses create-dmg when installed, falls back to built-in hdiutil)
mkdir -p dist
DMG_PATH="dist/${APP_NAME}-${TARGET}.dmg"
rm -f "${DMG_PATH}"

if command -v create-dmg >/dev/null 2>&1; then
  create-dmg \
    --volname "${APP_NAME} Installer" \
    --window-pos 200 120 \
    --window-size 760 400 \
    --icon-size 100 \
    --icon "${APP_NAME}.app" 190 190 \
    --hide-extension "${APP_NAME}.app" \
    --app-drop-link 570 185 \
    "${DMG_PATH}" \
    "${APP_DIR}"
else
  hdiutil create -volname "${APP_NAME}" -srcfolder "${APP_DIR}" -ov -format UDZO "${DMG_PATH}"
fi

echo "Packaged app: ${APP_DIR}"
echo "Packaged dmg: ${DMG_PATH}"
