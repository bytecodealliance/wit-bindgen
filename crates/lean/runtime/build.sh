#!/usr/bin/env bash
# Builds the Lean 4.36 runtime and `Init` for wasm32-wasip2 with wasi-sdk, for
# use as `LEAN_WASM_RUNTIME` by the test harness and by `wit-bindgen lean`
# users. See README.md.
#
# Usage: WASI_SDK_PATH=/path/to/wasi-sdk crates/lean/runtime/build.sh <out-dir>
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
out=$(mkdir -p "${1:?usage: build.sh <out-dir>}" && cd "$1" && pwd)
sdk=${WASI_SDK_PATH:?set WASI_SDK_PATH}
tag=v4.36.0

src=$out/lean4
if [ ! -d "$src" ]; then
  git clone --depth 1 --branch "$tag" https://github.com/leanprover/lean4 "$src"
fi
if git -C "$src" apply --check "$here/lean-wasi.patch" 2>/dev/null; then
  git -C "$src" apply "$here/lean-wasi.patch"
else
  git -C "$src" apply --reverse --check "$here/lean-wasi.patch"
fi

cmake -S "$here" -B "$out/build" -G Ninja \
  -DCMAKE_TOOLCHAIN_FILE="$sdk/share/cmake/wasi-sdk-p2.cmake" \
  -DCMAKE_BUILD_TYPE=MinSizeRel -DCMAKE_CXX_FLAGS=-fwasm-exceptions \
  -DLEAN_SOURCE="$src" -DLEAN_GIT_SHA1="$(git -C "$src" rev-parse HEAD)" \
  -DWASI_SDK="$sdk"
cmake --build "$out/build" --target leanrt leanInit leanStd

mkdir -p "$out/runtime/lib" "$out/runtime/include"
cp "$out/build/lib/libleanrt.a" "$out/build/lib/libleanInit.a" "$out/build/lib/libleanStd.a" "$out/runtime/lib/"
cp -r "$src/src/include/lean" "$out/runtime/include/"
cp "$out/build/include/lean/"*.h "$out/runtime/include/lean/"
echo "LEAN_WASM_RUNTIME=$out/runtime"
