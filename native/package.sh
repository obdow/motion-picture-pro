#!/bin/bash
# Builds the Windows version on Linux and puts it in native/dist, ready to zip.   bash native/package.sh
# Needs: gcc-mingw-w64-x86-64 libclang-dev
set -e
cd "$(dirname "$0")"
. ./env.sh windows
cargo build --release --locked --target-dir target/w
python3 check-exe.py target/w/x86_64-pc-windows-gnu/release/motion-picture-pro.exe
out="dist/Motion Picture Pro 2 trial"
rm -rf dist
mkdir -p "$out"
cp target/w/x86_64-pc-windows-gnu/release/motion-picture-pro.exe "$out/Motion Picture Pro 2.exe"
for l in avcodec avformat avutil swresample swscale; do cp "$FFMPEG_DIR"/bin/$l-*.dll "$out/"; done
python3 licenses.py > "$out/LICENSES.txt"
cp ../LICENSE "$out/LICENSE.txt"
cp README.txt "$out/"
du -sh "$out"
