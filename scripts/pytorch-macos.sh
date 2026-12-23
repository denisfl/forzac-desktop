#!/bin/bash
# PyTorch Lite 2.1, Silero's runtime (read-aloud, design decision 2), built static for macOS arm64: the lite interpreter
# on the CPU, no Python, macOS 14.0 at least. Prints the folder with include/ and lib/, which core/build.rs links under
# the feature `silero`. About 5 minutes once; the sources and Python are the ones the Android and iOS builds use.
#   PYTORCH_LITE=$(scripts/pytorch-macos.sh) cargo run --release -p forzac-core --features silero --example silero -- NETS
# Needs uv and Xcode's command line tools. JOBS: how many files compile at once (half the cores).
set -euo pipefail
work=${WORK:-$HOME/.cache/forzac/pytorch-lite}
src=${SRC:-$work/src}
build=${BUILD:-$work/macos-arm64}
export MACOSX_DEPLOYMENT_TARGET=14.0
if [ ! -f "$build/install/lib/libtorch_cpu.a" ]; then
  [ -d "$src/.git" ] || git clone --depth 1 --branch v2.1.0 --recurse-submodules --shallow-submodules -j 8 \
    https://github.com/pytorch/pytorch.git "$src" >&2
  # Python 3.10 and CMake 3.27: PyTorch 2.1 configures with nothing newer.
  if [ ! -x "$work/venv/bin/cmake" ]; then
    [ -d "$work/venv" ] || uv venv --python 3.10 "$work/venv" >&2
    uv pip install --python "$work/venv/bin/python" pyyaml typing_extensions ninja setuptools "cmake<3.28" >&2
  fi
  export PATH="$work/venv/bin:$PATH" CMAKE_POLICY_VERSION_MINIMUM=3.5
  # The build for phones with the Mac's own compiler. Its script leaves BLAS out; Eigen's is what iOS and Android use.
  BUILD_LITE_INTERPRETER=1 BUILD_ROOT=$build MAX_JOBS=${JOBS:-$(($(sysctl -n hw.ncpu) / 2))} \
    "$src/scripts/build_mobile.sh" -DCMAKE_BUILD_TYPE=MinSizeRel -DUSE_BLAS=ON -DUSE_MPS=OFF -DUSE_LITE_INTERPRETER_PROFILER=OFF \
    -DCMAKE_OSX_ARCHITECTURES=arm64 >&2
fi
echo "$build/install"
