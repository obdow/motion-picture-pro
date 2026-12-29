#!/bin/bash
# Gets a fresh Linux computer ready to build and test: used by Claude Code cloud sessions and GitHub.
# Safe to run again. It skips whatever is already there.
cd "$(dirname "$0")/.." || exit 1
as_root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }
if ! command -v ffmpeg >/dev/null || ! command -v xvfb-run >/dev/null || ! command -v xmllint >/dev/null; then
  as_root apt-get update -q
  gtk=libgtk-3-0; apt-cache show libgtk-3-0t64 >/dev/null 2>&1 && gtk=libgtk-3-0t64
  asound=libasound2; apt-cache show libasound2t64 >/dev/null 2>&1 && asound=libasound2t64
  as_root env DEBIAN_FRONTEND=noninteractive apt-get install -yq --no-install-recommends ffmpeg xvfb xauth libxml2-utils libnss3 libgbm1 $gtk $asound || exit 1
fi
python3 -c 'import cv2, numpy' 2>/dev/null || pip3 install -q --break-system-packages numpy opencv-python-headless || pip3 install -q numpy opencv-python-headless
stamp=node_modules/.lock-used
if ! cmp -s package-lock.json "$stamp"; then npm ci && cp package-lock.json "$stamp" || exit 1; fi
node -e "require('electron')" # downloads Electron the first time
node build/get-assets.mjs || echo "The AI models or test media are not available yet. The Assets workflow on GitHub makes them."
[ -f dist-electron/main.js ] || npm run build --silent
echo "Ready. npm test, npm run test:e2e"
