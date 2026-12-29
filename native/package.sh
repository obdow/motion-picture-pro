#!/bin/bash
# Builds the Windows version on Linux: native/dist/app is the program, native/dist/*.exe the installer.
#   bash native/package.sh          everything
#   bash native/package.sh app      without the installer, which takes minutes to compress
# Needs: gcc-mingw-w64-x86-64 libclang-dev nsis, and Node with "npm ci" for the guide
set -e
cd "$(dirname "$0")"
root=$(cd .. && pwd)
. ./env.sh windows
cargo build --release --locked --target-dir target/w
exe=target/w/x86_64-pc-windows-gnu/release/motion-picture-pro.exe
python3 check-exe.py $exe
rm -rf dist
out=dist/app
mkdir -p $out/ai/speech
cp $exe "$out/Motion Picture Pro 2.exe"
cp "$FFMPEG_DIR"/bin/{avcodec,avdevice,avfilter,avformat,avutil,swresample,swscale}-*.dll "$FFMPEG_DIR/bin/ffmpeg.exe" $out/
# The AI engines and models are the ones that version 1.4 ships.
mkdir -p ../vendor/win/ffmpeg
cp -n "$FFMPEG_DIR/bin/ffmpeg.exe" ../vendor/win/ffmpeg/
node ../build/fetch-vendor.mjs
ort=../vendor/win/vision/onnxruntime-node/bin/napi-v6/win32/x64
cp $ort/{onnxruntime,DirectML}.dll $out/ai/
cp ../vendor/win/speech/sherpa-onnx-win-x64/{sherpa-onnx-c-api,onnxruntime}.dll $out/ai/speech/
# Both engines need Microsoft's C++ library, which not every PC has.
for d in ai ai/speech; do cp $ort/{msvcp140,vcruntime140}*.dll $out/$d/; done
cp -r ../vendor/models $out/models
node ../build/make-docs.mjs native
mv dist/guide $out/guide
python3 licenses.py > $out/LICENSES.txt
cp ../LICENSE $out/LICENSE.txt
cp ../THIRD-PARTY.md $out/
du -sh $out
[ "$1" = app ] && exit
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
(cd $out && find . -type f -printf '%P\n' | sed 's|/|\\|g; s|\$|$$|g; s|.*|Delete "$INSTDIR\\&"|' && find . -mindepth 1 -depth -type d -printf '%P\n' | sed 's|/|\\|g; s|.*|RMDir "$INSTDIR\\&"|') > dist/uninstall.nsh
makensis -V2 "-DVERSION=$version" "-DNUMBERS=${version%%-*}.0" "-DROOT=$root" "-DFILES=$PWD/$out" "-DLIST=$PWD/dist/uninstall.nsh" "-DOUT=$PWD/dist/Motion-Picture-Pro-2-Setup-$version.exe" installer.nsi
rm dist/uninstall.nsh
ls -la dist/*.exe
