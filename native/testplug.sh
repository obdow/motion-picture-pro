#!/bin/bash
# Builds the plug-ins for tests into native/dist/testplug: bash native/testplug.sh windows|linux
#   motion-picture-pro --plugin-test native/dist/testplug
set -e
cd "$(dirname "$0")"
if [ "$1" = linux ]; then
  t=x86_64-unknown-linux-gnu; sound=libtestplug.so; film=libtestfilm.so
  to=x86_64-linux/TestPlugin.so; arch=Linux-x86-64
else
  t=x86_64-pc-windows-gnu; sound=testplug.dll; film=testfilm.dll
  to=x86_64-win/TestPlugin.vst3; arch=Win64
fi
for p in testplug testfilm; do
  (cd $p && cargo build --release --locked --target $t --target-dir ../target/testplug)
done
o=dist/testplug
mkdir -p "$o/TestPlugin.vst3/Contents/$(dirname $to)" "$o/TestFilm.ofx.bundle/Contents/$arch"
cp target/testplug/$t/release/$sound "$o/TestPlugin.vst3/Contents/$to"
cp target/testplug/$t/release/$film "$o/TestFilm.ofx.bundle/Contents/$arch/TestFilm.ofx"
