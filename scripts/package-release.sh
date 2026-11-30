#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

OUT_DIR="$ROOT_DIR/target/release-dist"
TARGET=""
SKIP_CLI=0
SKIP_WASM=0
SKIP_WASM_PACK=0
BUNDLE_VERSION=""

usage() {
  cat <<'EOF'
Usage: scripts/package-release.sh [OPTIONS]

Build and package release artifacts for fairy-cli and fairy-wasm, with SHA256SUMS.txt.

Options:
  --out-dir <DIR>          Output directory (default: target/release-dist)
  --target <TRIPLE>        Cargo target triple for fairy-cli (default: host target)
  --skip-cli               Skip building and packaging fairy-cli
  --skip-wasm              Skip building and packaging fairy-wasm
  --skip-wasm-pack         Skip optional wasm-pack web bundle even if wasm-pack is installed
  --with-bundle <VERSION>  Also generate fairy-bundle-<VERSION>.json from local data/raw/nanoka/<VERSION>
  -h, --help               Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out-dir)
      [[ $# -ge 2 ]] || { echo "error: --out-dir requires a value" >&2; exit 2; }
      OUT_DIR="$2"
      shift 2
      ;;
    --target)
      [[ $# -ge 2 ]] || { echo "error: --target requires a value" >&2; exit 2; }
      TARGET="$2"
      shift 2
      ;;
    --skip-cli)
      SKIP_CLI=1
      shift
      ;;
    --skip-wasm)
      SKIP_WASM=1
      shift
      ;;
    --skip-wasm-pack)
      SKIP_WASM_PACK=1
      shift
      ;;
    --with-bundle)
      [[ $# -ge 2 ]] || { echo "error: --with-bundle requires a version (e.g. 3.3)" >&2; exit 2; }
      BUNDLE_VERSION="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ "$SKIP_CLI" -eq 1 && "$SKIP_WASM" -eq 1 ]]; then
  echo "error: cannot pass both --skip-cli and --skip-wasm" >&2
  exit 2
fi

if [[ -n "$BUNDLE_VERSION" && "$SKIP_CLI" -eq 1 ]]; then
  echo "error: --with-bundle requires building fairy-cli (remove --skip-cli)" >&2
  exit 2
fi

VERSION="$(awk '
  /^\[workspace\.package\]/ { in_sec = 1; next }
  /^\[/ { in_sec = 0 }
  in_sec && /^version[[:space:]]*=/ {
    gsub(/"/, "", $3)
    print $3
    exit
  }
' "$ROOT_DIR/Cargo.toml")"

if [[ -z "$VERSION" ]]; then
  echo "error: failed to read workspace version from Cargo.toml" >&2
  exit 1
fi

HOST_TARGET="$(rustc -vV | awk '/^host:/ { print $2 }')"
if [[ -z "$TARGET" ]]; then
  TARGET="$HOST_TARGET"
fi

# Resolve relative --out-dir against workspace root
if [[ "$OUT_DIR" != /* ]]; then
  OUT_DIR="$ROOT_DIR/$OUT_DIR"
fi

mkdir -p "$OUT_DIR"
STAGE_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/fairy-release.XXXXXX")"
trap 'rm -rf "$STAGE_ROOT"' EXIT

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1"
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1"
  else
    echo "error: neither sha256sum nor shasum is installed" >&2
    exit 1
  fi
}

ARTIFACTS=()

if [[ "$SKIP_CLI" -eq 0 ]]; then
  echo "==> Building fairy-cli ($VERSION, target=$TARGET)..."
  CLI_BUILD_ARGS=(build --release --locked -p fairy-cli)
  if [[ "$TARGET" != "$HOST_TARGET" ]]; then
    CLI_BUILD_ARGS+=(--target "$TARGET")
    CLI_BIN_DIR="$ROOT_DIR/target/$TARGET/release"
  else
    CLI_BIN_DIR="$ROOT_DIR/target/release"
  fi
  cargo "${CLI_BUILD_ARGS[@]}"

  BIN_EXT=""
  if [[ "$TARGET" == *windows* ]]; then
    BIN_EXT=".exe"
  fi
  CLI_BIN="$CLI_BIN_DIR/fairy-cli${BIN_EXT}"
  [[ -f "$CLI_BIN" ]] || { echo "error: expected binary not found at $CLI_BIN" >&2; exit 1; }

  CLI_PKG_NAME="fairy-cli-v${VERSION}-${TARGET}"
  CLI_STAGE="$STAGE_ROOT/$CLI_PKG_NAME"
  mkdir -p "$CLI_STAGE"
  cp "$CLI_BIN" "$CLI_STAGE/"
  cp "$ROOT_DIR/README.md" "$CLI_STAGE/"
  [[ -f "$ROOT_DIR/LICENSE" ]] && cp "$ROOT_DIR/LICENSE" "$CLI_STAGE/"

  CLI_ARCHIVE="${CLI_PKG_NAME}.tar.gz"
  tar -C "$STAGE_ROOT" -czf "$OUT_DIR/$CLI_ARCHIVE" "$CLI_PKG_NAME"
  ARTIFACTS+=("$CLI_ARCHIVE")
  echo "    packaged $OUT_DIR/$CLI_ARCHIVE"

  if [[ -n "$BUNDLE_VERSION" ]]; then
    if [[ "$TARGET" != "$HOST_TARGET" ]]; then
      echo "error: --with-bundle cannot run cross-compiled binary ($TARGET != $HOST_TARGET)" >&2
      exit 1
    fi
    SNAPSHOT_DIR="$ROOT_DIR/data/raw/nanoka/$BUNDLE_VERSION"
    if [[ ! -d "$SNAPSHOT_DIR" ]]; then
      echo "error: local Nanoka snapshot not found at $SNAPSHOT_DIR" >&2
      exit 1
    fi
    BUNDLE_FILE="fairy-bundle-${BUNDLE_VERSION}.json"
    echo "==> Building offline runtime bundle ($BUNDLE_VERSION)..."
    "$CLI_BIN" data bundle "$BUNDLE_VERSION" -o "$STAGE_ROOT/$BUNDLE_FILE"
    mv -f "$STAGE_ROOT/$BUNDLE_FILE" "$OUT_DIR/$BUNDLE_FILE"
    ARTIFACTS+=("$BUNDLE_FILE")
    echo "    packaged $OUT_DIR/$BUNDLE_FILE"
  fi
fi

if [[ "$SKIP_WASM" -eq 0 ]]; then
  echo "==> Building fairy-wasm ($VERSION, target=wasm32-unknown-unknown)..."
  cargo build --release --locked -p fairy-wasm --target wasm32-unknown-unknown

  WASM_BIN="$ROOT_DIR/target/wasm32-unknown-unknown/release/fairy_wasm.wasm"
  [[ -f "$WASM_BIN" ]] || { echo "error: expected wasm binary not found at $WASM_BIN" >&2; exit 1; }

  WASM_PKG_NAME="fairy-wasm-v${VERSION}-wasm32-unknown-unknown"
  WASM_STAGE="$STAGE_ROOT/$WASM_PKG_NAME"
  mkdir -p "$WASM_STAGE"
  cp "$WASM_BIN" "$WASM_STAGE/"
  cp "$ROOT_DIR/README.md" "$WASM_STAGE/"
  [[ -f "$ROOT_DIR/LICENSE" ]] && cp "$ROOT_DIR/LICENSE" "$WASM_STAGE/"

  WASM_ARCHIVE="${WASM_PKG_NAME}.tar.gz"
  tar -C "$STAGE_ROOT" -czf "$OUT_DIR/$WASM_ARCHIVE" "$WASM_PKG_NAME"
  ARTIFACTS+=("$WASM_ARCHIVE")
  echo "    packaged $OUT_DIR/$WASM_ARCHIVE"

  if [[ "$SKIP_WASM_PACK" -eq 0 ]] && command -v wasm-pack >/dev/null 2>&1; then
    echo "==> Building fairy-wasm web package via wasm-pack..."
    WASM_WEB_NAME="fairy-wasm-v${VERSION}-web"
    WASM_WEB_STAGE="$STAGE_ROOT/$WASM_WEB_NAME"
    wasm-pack build "$ROOT_DIR/crates/fairy-wasm" --release --target web --out-dir "$WASM_WEB_STAGE"
    rm -f "$WASM_WEB_STAGE/.gitignore"
    [[ -f "$ROOT_DIR/LICENSE" ]] && cp "$ROOT_DIR/LICENSE" "$WASM_WEB_STAGE/"

    WASM_WEB_ARCHIVE="${WASM_WEB_NAME}.tar.gz"
    tar -C "$STAGE_ROOT" -czf "$OUT_DIR/$WASM_WEB_ARCHIVE" "$WASM_WEB_NAME"
    ARTIFACTS+=("$WASM_WEB_ARCHIVE")
    echo "    packaged $OUT_DIR/$WASM_WEB_ARCHIVE"
  fi
fi

echo "==> Writing SHA256SUMS.txt..."
(
  cd "$OUT_DIR"
  rm -f SHA256SUMS.txt
  for artifact in "${ARTIFACTS[@]}"; do
    sha256_file "$artifact" >> SHA256SUMS.txt
  done
)

echo "==> Release artifacts ready in $OUT_DIR:"
cat "$OUT_DIR/SHA256SUMS.txt"
