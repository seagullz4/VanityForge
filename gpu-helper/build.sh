#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="$ROOT/bin"
CXX="${CXX:-g++}"

mkdir -p "$BIN"

"$CXX" \
  -std=c++20 \
  -O3 \
  -DNDEBUG \
  -DCL_TARGET_OPENCL_VERSION=120 \
  -I"$ROOT/third_party/OpenCL-Headers" \
  "$ROOT/src/BatchDispatcher.cpp" \
  "$ROOT/src/Dispatcher.cpp" \
  "$ROOT/src/Ed25519Dispatcher.cpp" \
  "$ROOT/src/Mode.cpp" \
  "$ROOT/src/precomp.cpp" \
  "$ROOT/src/profanity.cpp" \
  "$ROOT/src/SpeedSample.cpp" \
  -o "$BIN/vanity-gpu-helper" \
  -lOpenCL \
  -pthread

cp "$ROOT"/kernels/*.cl "$BIN/"
cp "$ROOT/kernels/ed25519_precomp.bin" "$BIN/"
chmod +x "$BIN/vanity-gpu-helper"

echo "Built $BIN/vanity-gpu-helper"
