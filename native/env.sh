# Points the build at FFmpeg.   . native/env.sh [linux|windows]
# Downloads the FFmpeg 8.1 libraries into vendor/native.
_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
_os="${1:-linux}"
[ "$_os" = windows ] && _p=win64 _e=zip || _p=linux64 _e=tar.xz
_n="ffmpeg-n8.1-latest-$_p-gpl-shared-8.1"
_d="$_root/vendor/native"
if [ ! -d "$_d/$_n" ]; then
  mkdir -p "$_d"
  curl -fsSL --retry 3 -o "$_d/$_n.$_e" "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/$_n.$_e" &&
    if [ "$_e" = zip ]; then unzip -qo "$_d/$_n.$_e" -d "$_d"; else tar -xJf "$_d/$_n.$_e" -C "$_d"; fi && rm "$_d/$_n.$_e"
fi
export FFMPEG_LIBS_DIR="$_d/$_n/lib" FFMPEG_INCLUDE_DIR="$_d/$_n/include" FFMPEG_LINK_MODE=dynamic FFMPEG_DIR="$_d/$_n"
if [ "$_os" = windows ]; then
  export CARGO_BUILD_TARGET=x86_64-pc-windows-gnu
  export BINDGEN_EXTRA_CLANG_ARGS="--target=x86_64-w64-mingw32 --sysroot=/usr/x86_64-w64-mingw32 -I/usr/x86_64-w64-mingw32/include"
else
  unset CARGO_BUILD_TARGET BINDGEN_EXTRA_CLANG_ARGS
  export LD_LIBRARY_PATH="$_d/$_n/lib"
  # The app starts this one too, as on Windows. The system's own is often older and behaves differently.
  export MPP_FFMPEG="$_d/$_n/bin/ffmpeg"
fi
