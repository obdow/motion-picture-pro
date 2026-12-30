#!/bin/bash
# Gets a fresh Linux computer ready to build and test. Claude Code cloud sessions run this when they start.
# Safe to run again. It skips whatever is already there.
cd "$(dirname "$0")/.." || exit 1
as_root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }
# For the build, for the Windows version, and for trying the app without a screen
need="libclang-dev libasound2-dev pkg-config gcc-mingw-w64-x86-64 nsis unzip ffmpeg xvfb xauth xdotool imagemagick mesa-vulkan-drivers"
missing=$(for p in $need; do dpkg -s "$p" >/dev/null 2>&1 || echo "$p"; done)
if [ -n "$missing" ]; then
  as_root apt-get update -q
  as_root env DEBIAN_FRONTEND=noninteractive apt-get install -yq --no-install-recommends $missing || exit 1
fi
python3 -c 'import PIL, numpy' 2>/dev/null || pip3 install -q --break-system-packages numpy pillow || pip3 install -q numpy pillow
(cd native && rustup show active-toolchain >/dev/null 2>&1 || rustup toolchain install) || exit 1 # the one in rust-toolchain.toml
stamp=node_modules/.lock-used
if ! cmp -s package-lock.json "$stamp"; then npm ci && cp package-lock.json "$stamp" || exit 1; fi
node build/get-assets.mjs || echo "The AI models or test media are not available yet. The Assets workflow on GitHub makes them."
(. native/env.sh linux && [ -d "$FFMPEG_DIR" ]) || exit 1
echo "Ready. In every new shell: . native/env.sh linux    Then: cd native && cargo test"
