#!/usr/bin/env bash
set -euo pipefail

WHISPER_VERSION="v1.9.6"
WHISPER_SHA256="7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445"
URL="https://github.com/ggml-org/whisper.cpp/archive/refs/tags/${WHISPER_VERSION}.tar.gz"
TARGET_OS="${FLASH_MAC_DEPLOYMENT_TARGET:-26.0}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${FLASH_WHISPER_OUT_DIR:-${REPO_ROOT}/core/target/whisper-cpp/${WHISPER_VERSION}}"
OUT_BIN="${OUT_DIR}/whisper-cli"
OUT_SERVER_BIN="${OUT_DIR}/whisper-server"
WORK_DIR="${REPO_ROOT}/core/target/whisper-cpp-build-${WHISPER_VERSION}"
TARBALL="${WORK_DIR}/whisper.cpp-${WHISPER_VERSION}.tar.gz"

verify_binary() {
    local bin="$1"
    [ -x "$bin" ] || return 1
    local file_info
    file_info="$(file "$bin")"
    if [[ "$file_info" != *"arm64"* ]]; then
        echo "build-whisper-helper: expected arm64 binary at $bin, got: $file_info" >&2
        return 1
    fi
    local bad_deps
    bad_deps="$(otool -L "$bin" | tail -n +2 | awk '{ print $1 }' | grep -vE '^(/System/Library/|/usr/lib/)' || true)"
    if [ -n "$bad_deps" ]; then
        echo "build-whisper-helper: unexpected non-system dynamic libraries in $bin:" >&2
        echo "$bad_deps" >&2
        return 1
    fi
    local newer
    newer="$(otool -l "$bin" | awk -v t="$TARGET_OS" '$1 == "minos" { split($2, v, "."); split(t, w, "."); if (v[1] + 0 > w[1] + 0 || (v[1] + 0 == w[1] + 0 && v[2] + 0 > w[2] + 0)) print $2 }' | sort -u)"
    if [ -n "$newer" ]; then
        echo "build-whisper-helper: $bin minos ($newer) exceeds deployment target ($TARGET_OS)" >&2
        return 1
    fi
}

if [ -f "$OUT_BIN" ] && [ -f "$OUT_SERVER_BIN" ] \
    && verify_binary "$OUT_BIN" 2>/dev/null \
    && verify_binary "$OUT_SERVER_BIN" 2>/dev/null; then
    echo "build-whisper-helper: cached $OUT_BIN and $OUT_SERVER_BIN are valid"
    exit 0
fi

command -v cmake >/dev/null 2>&1 || { echo "build-whisper-helper: cmake is required" >&2; exit 1; }

mkdir -p "$OUT_DIR" "$WORK_DIR"
if [ ! -f "$TARBALL" ] || [ "$(shasum -a 256 "$TARBALL" | awk '{ print $1 }')" != "$WHISPER_SHA256" ]; then
    rm -f "$TARBALL"
    echo "build-whisper-helper: downloading whisper.cpp ${WHISPER_VERSION}..."
    curl -fsSL "$URL" -o "$TARBALL"
    GOT_SHA="$(shasum -a 256 "$TARBALL" | awk '{ print $1 }')"
    if [ "$GOT_SHA" != "$WHISPER_SHA256" ]; then
        rm -f "$TARBALL"
        echo "build-whisper-helper: SHA-256 mismatch (expected $WHISPER_SHA256, got $GOT_SHA)" >&2
        exit 1
    fi
fi

SRC_DIR="${WORK_DIR}/src"
BUILD_DIR="${WORK_DIR}/build"
rm -rf "$SRC_DIR" "$BUILD_DIR"
mkdir -p "$SRC_DIR" "$BUILD_DIR"
tar -xzf "$TARBALL" -C "$SRC_DIR" --strip-components=1

cmake -S "$SRC_DIR" -B "$BUILD_DIR" \
    -DCMAKE_BUILD_TYPE=Release \
    -DBUILD_SHARED_LIBS=OFF \
    -DGGML_METAL=ON \
    -DGGML_METAL_EMBED_LIBRARY=ON \
    -DGGML_NATIVE=OFF \
    -DGGML_OPENMP=OFF \
    -DWHISPER_BUILD_TESTS=OFF \
    -DWHISPER_BUILD_SERVER=ON \
    -DWHISPER_BUILD_EXAMPLES=ON \
    -DCMAKE_OSX_ARCHITECTURES=arm64 \
    -DCMAKE_OSX_DEPLOYMENT_TARGET="$TARGET_OS"

JOBS="$(sysctl -n hw.ncpu 2>/dev/null || echo 4)"
cmake --build "$BUILD_DIR" --config Release --target whisper-cli whisper-server -j "$JOBS"

find_built() {
    local name="$1"
    if [ -x "${BUILD_DIR}/bin/${name}" ]; then
        echo "${BUILD_DIR}/bin/${name}"
    else
        find "$BUILD_DIR" -type f -name "$name" -perm -u+x | head -n 1 || true
    fi
}

BUILT_BIN="$(find_built whisper-cli)"
BUILT_SERVER_BIN="$(find_built whisper-server)"
[ -n "$BUILT_BIN" ] || { echo "build-whisper-helper: whisper-cli binary not produced" >&2; exit 1; }
[ -n "$BUILT_SERVER_BIN" ] || { echo "build-whisper-helper: whisper-server binary not produced" >&2; exit 1; }

cp "$BUILT_BIN" "$OUT_BIN"
cp "$BUILT_SERVER_BIN" "$OUT_SERVER_BIN"
chmod 755 "$OUT_BIN" "$OUT_SERVER_BIN"
verify_binary "$OUT_BIN"
verify_binary "$OUT_SERVER_BIN"
rm -rf "$SRC_DIR" "$BUILD_DIR"
echo "build-whisper-helper: built $OUT_BIN and $OUT_SERVER_BIN"
