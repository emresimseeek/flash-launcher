#!/usr/bin/env bash
set -euo pipefail

# Packages a signed-ready, Retina-styled macOS DMG installer with Space Black Matte background,
# custom volume icon, hidden toolbar/sidebar/statusbar, and centered icon layout.
# Usage: package-dmg.sh <app-bundle-path> <output-dmg-path> <channel:stable|nightly> <version-label>

if [ "$#" -lt 4 ]; then
  echo "Usage: $0 <app-bundle> <output-dmg> <stable|nightly> <version-label>" >&2
  exit 2
fi

APP_PATH="$1"
OUT_DMG="$2"
CHANNEL="$3"
VERSION_LABEL="$4"

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
APP_BUNDLE_NAME="$(basename "$APP_PATH")"
VOL_NAME="${APP_BUNDLE_NAME%.app}"

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/flash-dmg.XXXXXX")"
MOUNT_DIR=""
DEV_NODE=""

cleanup() {
  if [ -n "${DEV_NODE:-}" ]; then
    hdiutil detach "$DEV_NODE" -quiet 2>/dev/null || hdiutil detach "$DEV_NODE" -force -quiet 2>/dev/null || true
  elif [ -n "${MOUNT_DIR:-}" ] && [ -d "$MOUNT_DIR" ]; then
    hdiutil detach "$MOUNT_DIR" -quiet 2>/dev/null || hdiutil detach "$MOUNT_DIR" -force -quiet 2>/dev/null || true
  fi
  rm -rf "$WORK_DIR"
}
trap cleanup EXIT

STAGE_DIR="$WORK_DIR/stage"
BG_DIR="$STAGE_DIR/.background"
mkdir -p "$BG_DIR" "$(dirname "$OUT_DMG")"

# 1. Copy app bundle & Applications symlink
cp -R "$APP_PATH" "$STAGE_DIR/$APP_BUNDLE_NAME"
ln -s /Applications "$STAGE_DIR/Applications"

# 2. Render 1x + 2x Retina background and pack into a HiDPI multi-rep TIFF for Finder
swift "$SCRIPT_DIR/render-dmg-bg.swift" \
  "$WORK_DIR/bg-1x.png" \
  "$WORK_DIR/bg-2x.png" \
  "$CHANNEL" \
  "$VERSION_LABEL"
tiffutil -cathidpicheck "$WORK_DIR/bg-1x.png" "$WORK_DIR/bg-2x.png" -out "$BG_DIR/background.tiff" >/dev/null

# 3. Copy app icon as custom DMG volume icon
ICON_SRC="$APP_PATH/Contents/Resources/AppIcon.icns"
if [ -f "$ICON_SRC" ]; then
  cp "$ICON_SRC" "$STAGE_DIR/.VolumeIcon.icns"
fi

# 4. Build temporary read-write HFS+ DMG with generous headroom for .DS_Store
APP_KB="$(du -sk "$STAGE_DIR" | awk '{print $1}')"
SIZE_MB="$(( (APP_KB / 1024) + 48 ))"
RW_DMG="$WORK_DIR/rw.dmg"

hdiutil create \
  -volname "$VOL_NAME" \
  -srcfolder "$STAGE_DIR" \
  -fs HFS+ \
  -fsargs "-c c=64,a=16,e=16" \
  -format UDRW \
  -size "${SIZE_MB}m" \
  "$RW_DMG" >/dev/null

# 5. Mount read-write volume and mark custom volume icon + hidden background folder
ATTACH_OUT="$(hdiutil attach -readwrite -noverify -noautoopen "$RW_DMG")"
DEV_NODE="$(printf '%s\n' "$ATTACH_OUT" | awk '/\/Volumes\// {print $1; exit}')"
MOUNT_DIR="$(printf '%s\n' "$ATTACH_OUT" | awk -F'\t' '/\/Volumes\// {print $NF; exit}')"

if [ -z "$MOUNT_DIR" ] || [ ! -d "$MOUNT_DIR" ]; then
  echo "package-dmg: failed to determine mount point for $RW_DMG" >&2
  exit 1
fi

if [ -x /usr/bin/SetFile ]; then
  [ -f "$MOUNT_DIR/.VolumeIcon.icns" ] && /usr/bin/SetFile -a C "$MOUNT_DIR" || true
  [ -d "$MOUNT_DIR/.background" ] && /usr/bin/SetFile -a V "$MOUNT_DIR/.background" || true
fi

# 6. Write Finder .DS_Store headlessly (zero Finder / AppleScript / TCC dependency)
swift "$SCRIPT_DIR/write-dmg-dsstore.swift" "$MOUNT_DIR" "$APP_BUNDLE_NAME"

# Clean Finder/Spotlight noise and flush writes before converting
rm -rf "$MOUNT_DIR/.fseventsd" "$MOUNT_DIR/.Trashes" 2>/dev/null || true
chmod -Rf go-w "$MOUNT_DIR" 2>/dev/null || true
sync
sleep 1

# Detach cleanly (retry up to 5 times if Finder is still releasing the volume)
for _ in 1 2 3 4 5; do
  if hdiutil detach "$DEV_NODE" -quiet 2>/dev/null; then
    DEV_NODE=""
    MOUNT_DIR=""
    break
  fi
  sleep 1
done
if [ -n "$DEV_NODE" ]; then
  hdiutil detach "$DEV_NODE" -force -quiet
  DEV_NODE=""
  MOUNT_DIR=""
fi

# 7. Compress to final read-only UDZO DMG
rm -f "$OUT_DMG"
hdiutil convert "$RW_DMG" -format UDZO -imagekey zlib-level=9 -o "$OUT_DMG" >/dev/null
