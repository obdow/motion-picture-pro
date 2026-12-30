#!/bin/bash
# Builds the plug-in for tests into native/dist/testplug: bash native/testplug.sh windows|linux
#   motion-picture-pro --plugin-test native/dist/testplug
set -e
cd "$(dirname "$0")/testplug"
if [ "$1" = linux ]; then
  t=x86_64-unknown-linux-gnu; file=libtestplug.so; to=x86_64-linux/TestPlugin.so
else
  t=x86_64-pc-windows-gnu; file=testplug.dll; to=x86_64-win/TestPlugin.vst3
fi
cargo build --release --locked --target $t --target-dir ../target/testplug
mkdir -p "../dist/testplug/TestPlugin.vst3/Contents/$(dirname $to)"
cp ../target/testplug/$t/release/$file "../dist/testplug/TestPlugin.vst3/Contents/$to"
