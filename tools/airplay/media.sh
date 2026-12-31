#!/usr/bin/env bash
set -euo pipefail
build=target/uxplay-build
grep '^mingw-w64-ucrt-x86_64-' "$build/packages.txt" > "$build/ucrt64-packages.txt"
if [[ "$(cat tools/airplay/ucrt64-packages.txt)" != "$(cat "$build/ucrt64-packages.txt")" ]]; then
    echo "Package versions differ from the recorded media test environment." >&2
fi
export GST_REGISTRY="$(cygpath -w "$PWD/$build/registry.bin")"
export GST_PLUGIN_SYSTEM_PATH_1_0="$(cygpath -w /ucrt64/lib/gstreamer-1.0)"
unset GST_PLUGIN_PATH GST_PLUGIN_PATH_1_0
g++ -std=c++17 -Wall -Wextra -Itarget/UxPlay/renderers tools/airplay/media.cpp \
    "$build/renderers/librenderers.a" "$build/lib/libairplay.a" \
    $(pkg-config --cflags --libs gstreamer-app-1.0 fdk-aac) -o "$build/media-check.exe"
"$build/media-check.exe"
