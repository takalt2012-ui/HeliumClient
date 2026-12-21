#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Builds HeliumClient-Linux-x86_64.AppImage from the Linux archive that package.py produced.
# Usage: linux_appimage.sh HeliumClient-linux-x64.tar.gz OUTPUT_DIRECTORY
set -euo pipefail
archive=$(realpath "$1")
out=$(realpath -m "$2")
brand=$(realpath "$(dirname "$0")/../brand")
tool_version=1.9.0
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out" "$work/AppDir/usr/lib"
tar -xzf "$archive" -C "$work/AppDir/usr/lib"
mv "$work/AppDir/usr/lib/HeliumClient" "$work/AppDir/usr/lib/helium-client"
test -x "$work/AppDir/usr/lib/helium-client/HeliumClient"

cat > "$work/AppDir/AppRun" <<'RUN'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
# The AppImage is replaced by downloading a new one, not by the launcher's own updater.
HORIZON_LAUNCHER_NO_SELF_UPDATE=1
export HORIZON_LAUNCHER_NO_SELF_UPDATE
exec "$here/usr/lib/helium-client/HeliumClient" "$@"
RUN
chmod +x "$work/AppDir/AppRun"
cat > "$work/AppDir/helium-client.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Helium Client
Comment=Minecraft: Java Edition launcher and client
Exec=HeliumClient
Icon=helium-client
Categories=Game;
Terminal=false
DESKTOP
cp "$brand/icon-256.png" "$work/AppDir/helium-client.png"
cp "$brand/icon-256.png" "$work/AppDir/.DirIcon"

tool="$work/appimagetool.AppImage"
curl --fail --location --retry 3 -o "$tool" \
  "https://github.com/AppImage/appimagetool/releases/download/$tool_version/appimagetool-x86_64.AppImage"
echo "appimagetool $tool_version sha256: $(sha256sum "$tool" | cut -d' ' -f1)"
chmod +x "$tool"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream "$work/AppDir" "$out/HeliumClient-Linux-x86_64.AppImage"
chmod +x "$out/HeliumClient-Linux-x86_64.AppImage"
ls -l "$out/HeliumClient-Linux-x86_64.AppImage"
