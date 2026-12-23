#!/bin/bash
# PyTorch Lite 2.1 for Linux, as scripts/pytorch-macos.sh: static, the lite interpreter on the CPU, no Python. Prints the
# folder with include/ and lib/, which core/build.rs links under the feature `silero`.
#   PYTORCH_LITE=$(scripts/pytorch-linux.sh) cargo run --release -p forzac-core --features silero --example silero -- NETS
# ARCH: aarch64 or x86_64, this machine's by default; the other one needs its cross compiler (g++-x86-64-linux-gnu).
# Needs git, g++ and uv. The oldest glibc the result links with is the build system's: Debian 12's for the releases.
# JOBS: how many files compile at once (half the cores).
set -euo pipefail
arch=${ARCH:-$(uname -m)}
work=${WORK:-$HOME/.cache/forzac/pytorch-lite}
src=${SRC:-$work/src}
build=${BUILD:-$work/linux-$arch}
venv=${VENV:-$work/venv-linux}
if [ ! -f "$build/install/lib/libtorch_cpu.a" ]; then
  [ -e "$src/.git" ] || git clone --depth 1 --branch v2.1.0 --recurse-submodules --shallow-submodules -j 8 \
    https://github.com/pytorch/pytorch.git "$src" >&2
  # Python 3.10 and CMake 3.27: PyTorch 2.1 configures with nothing newer.
  if [ ! -x "$venv/bin/cmake" ]; then
    uv venv --python 3.10 "$venv" >&2
    uv pip install --python "$venv/bin/python" pyyaml typing_extensions ninja setuptools "cmake<3.28" >&2
  fi
  export PATH="$venv/bin:$PATH" CMAKE_POLICY_VERSION_MINIMUM=3.5
  cross=()
  [ "$arch" = "$(uname -m)" ] || cross=(-DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR="$arch"
    -DCMAKE_C_COMPILER="$arch-linux-gnu-gcc" -DCMAKE_CXX_COMPILER="$arch-linux-gnu-g++")
  # In sections, so that the linker leaves out what the networks do not reach.
  export CFLAGS="-ffunction-sections -fdata-sections" CXXFLAGS="-ffunction-sections -fdata-sections"
  # The ABI by name: a cross build cannot run the check for it and falls back to the old one.
  BUILD_LITE_INTERPRETER=1 BUILD_ROOT=$build MAX_JOBS=${JOBS:-$((($(nproc) + 1) / 2))} \
    "$src/scripts/build_mobile.sh" -DCMAKE_BUILD_TYPE=MinSizeRel -DUSE_BLAS=ON -DUSE_LITE_INTERPRETER_PROFILER=OFF \
    -DGLIBCXX_USE_CXX11_ABI=1 \
    ${cross[@]+"${cross[@]}"} >&2
fi
echo "$build/install"
