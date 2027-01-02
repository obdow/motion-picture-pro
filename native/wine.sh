#!/bin/bash
# Runs the Windows version on Linux with DirectX 12 and Microsoft's own shader compiler, which finds faults that Linux hides:
#   bash native/package.sh app
#   xvfb-run bash native/wine.sh --selftest .test/m/camA.mp4
# Give paths from the root of the repository. Needs: wine64, and a Vulkan driver, for example mesa-vulkan-drivers.
# PROGRAM="Motion Graphics Pro" runs the other program.
# This is much closer to Windows than the Linux version, and still not Windows.
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
w=$root/.test/wine
mkdir -p "$w"
if [ ! -f "$w/d3dcompiler_47.dll" ]; then
  # The Electron project ships the compiler. It is only used here and never becomes part of the app.
  v=45.8.2
  curl -sfL -o "$w/e.zip" "https://github.com/electron/electron/releases/download/v$v/electron-v$v-win32-x64.zip"
  unzip -qo "$w/e.zip" d3dcompiler_47.dll -d "$w"
  rm "$w/e.zip"
fi
cp "$w/d3dcompiler_47.dll" "$root/native/dist/app/"
trap 'rm -f "$root/native/dist/app/d3dcompiler_47.dll"' EXIT
# Wine's OpenGL sometimes hangs when the app asks whether the graphics chip decodes video, so that is switched off here.
mkdir -p "$w/data"
# MPP_SETTINGS can add more, for example: "layout":"Two screens","meter":false
echo "{\"noHw\":true${MPP_SETTINGS:+,$MPP_SETTINGS}}" > "$w/data/settings.json"
args=()
for a in "$@"; do [[ $a = --* || $a = test || $a =~ ^[0-9]+$ ]] && args+=("$a") || args+=("Z:$(realpath -m "$a")"); done
# MPP_VST3 and MPP_OFX name folders with plug-ins for Windows.
more=()
[ -n "$MPP_VST3" ] && more+=("MPP_VST3=Z:$(realpath "$MPP_VST3")")
[ -n "$MPP_OFX" ] && more+=("MPP_OFX=Z:$(realpath "$MPP_OFX")")
[ -n "$MPP_PICTURES" ] && more+=("MPP_PICTURES=Z:$(realpath "$MPP_PICTURES")")
# With an empty environment, because variables of the Linux build confuse Wine.
env -i HOME="$w" DISPLAY="$DISPLAY" XAUTHORITY="$XAUTHORITY" PATH=/usr/bin:/bin:/usr/lib/wine WINEPREFIX="$w/prefix" WINEDEBUG="${WINEDEBUG:--all}" \
  WINEDLLOVERRIDES="d3dcompiler_47=n" WGPU_BACKEND=dx12 MPP_DATA="Z:$w/data" "${more[@]}" wine64 "$root/native/dist/app/${PROGRAM:-Motion Picture Pro}.exe" "${args[@]}"
