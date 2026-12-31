#!/usr/bin/env bash
set -euo pipefail
[[ "$MSYSTEM" == UCRT64 ]]
build=target/uxplay-build
cmake -S target/UxPlay -B "$build" -G Ninja -DCMAKE_BUILD_TYPE=Release -DUSE_DNS_SD=OFF -DNO_MARCH_NATIVE=ON
cmake --build "$build" --parallel 4
pacman -Q > "$build/packages.txt"
# Ignore any user configuration and exit during argument parsing, before listening.
: > "$build/empty.rc"
version=$("$build/uxplay.exe" -rc "$build/empty.rc" -v)
echo "$version"
grep -q 'UxPlay version' <<< "$version"
"$build/uxplay.exe" -rc "$build/empty.rc" -h > "$build/help.txt"
grep -F -- '-pw ' "$build/help.txt"
sha256sum "$build/uxplay.exe" | tee "$build/uxplay.sha256"
