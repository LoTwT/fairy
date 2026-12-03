#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

BUILD_PROFILE="dev"
LOCAL_BUNDLE_VERSION=""
FORCE_REBUILD_BUNDLE=0

usage() {
  cat <<'EOF'
Usage: scripts/build-web-wasm.sh [OPTIONS]

Build fairy-wasm web bindings into web/src/wasm via wasm-pack.

Options:
  --dev                         Build unoptimized wasm for fast local iteration (default)
  --release                     Build release-optimized wasm for production
  --with-local-bundle <VERSION> Generate web/.local-bundle/bundle-<VERSION>.<sha8>.json.gz and bundle-manifest.json
  --rebuild-bundle              Force regenerating bundle JSON via fairy-cli even if cached
  -h, --help                    Show this help message
EOF
}

sha256_of_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{ print $1 }'
  else
    echo "error: neither sha256sum nor shasum is installed" >&2
    exit 1
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dev)
      BUILD_PROFILE="dev"
      shift
      ;;
    --release)
      BUILD_PROFILE="release"
      shift
      ;;
    --with-local-bundle)
      if [[ $# -lt 2 ]]; then
        echo "error: --with-local-bundle requires a version (e.g. 3.3)" >&2
        exit 2
      fi
      LOCAL_BUNDLE_VERSION="$2"
      shift 2
      ;;
    --rebuild-bundle)
      FORCE_REBUILD_BUNDLE=1
      shift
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

if ! command -v wasm-pack >/dev/null 2>&1; then
  echo "error: wasm-pack is not installed (install via: cargo install wasm-pack)" >&2
  exit 1
fi

WASM_OUT_DIR="$ROOT_DIR/web/src/wasm"
mkdir -p "$WASM_OUT_DIR"

echo "==> Building fairy-wasm ($BUILD_PROFILE) into web/src/wasm ..."
if [[ "$BUILD_PROFILE" == "release" ]]; then
  wasm-pack build "$ROOT_DIR/crates/fairy-wasm" --release --target web --out-dir "$WASM_OUT_DIR"
else
  wasm-pack build "$ROOT_DIR/crates/fairy-wasm" --dev --target web --out-dir "$WASM_OUT_DIR"
fi

rm -f "$WASM_OUT_DIR/.gitignore"
echo "    wasm bindings ready in $WASM_OUT_DIR"

if [[ -n "$LOCAL_BUNDLE_VERSION" ]]; then
  SNAPSHOT_DIR="$ROOT_DIR/data/raw/nanoka/$LOCAL_BUNDLE_VERSION"
  LOCAL_BUNDLE_DIR="$ROOT_DIR/web/.local-bundle"
  CACHED_BUNDLE="$ROOT_DIR/target/release-dist/fairy-bundle-${LOCAL_BUNDLE_VERSION}.json"

  # Ensure no stale bundle files remain under web/public/ so web/dist stays clean.
  rm -f "$ROOT_DIR/web/public"/bundle-*.json* "$ROOT_DIR/web/public/bundle-manifest.json"
  mkdir -p "$LOCAL_BUNDLE_DIR"

  TMP_DIR=""
  SOURCE_JSON=""
  cleanup_tmp() {
    if [[ -n "$TMP_DIR" ]]; then
      rm -rf "$TMP_DIR"
    fi
    rm -f "$LOCAL_BUNDLE_DIR"/*.tmp
  }
  trap cleanup_tmp EXIT

  is_cached_bundle_fresh() {
    local cache_file="$1"
    local ver="$2"
    [[ -s "$cache_file" ]] || return 1
    local newer=""
    local watch_paths=()
    [[ -d "$ROOT_DIR/data/rules/$ver" ]] && watch_paths+=("$ROOT_DIR/data/rules/$ver")
    [[ -d "$ROOT_DIR/data/raw/nanoka/$ver" ]] && watch_paths+=("$ROOT_DIR/data/raw/nanoka/$ver")
    [[ -d "$ROOT_DIR/crates" ]] && watch_paths+=("$ROOT_DIR/crates")
    if [[ "${#watch_paths[@]}" -gt 0 ]]; then
      newer="$(find "${watch_paths[@]}" -type f -newer "$cache_file" -print -quit 2>/dev/null || true)"
      if [[ -n "$newer" ]]; then
        return 1
      fi
    fi
    return 0
  }

  if [[ "$FORCE_REBUILD_BUNDLE" -eq 0 ]] && is_cached_bundle_fresh "$CACHED_BUNDLE" "$LOCAL_BUNDLE_VERSION"; then
    echo "==> Reusing fresh cached bundle $CACHED_BUNDLE ..."
    SOURCE_JSON="$CACHED_BUNDLE"
  elif [[ -d "$SNAPSHOT_DIR" ]]; then
    if [[ "$FORCE_REBUILD_BUNDLE" -eq 0 && -s "$CACHED_BUNDLE" ]]; then
      echo "==> Cached bundle $CACHED_BUNDLE is stale relative to local rules/sources; rebuilding ..."
    fi
    TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/fairy-bundle-${LOCAL_BUNDLE_VERSION}.XXXXXX")"
    SOURCE_JSON="$TMP_DIR/fairy-bundle-${LOCAL_BUNDLE_VERSION}.json"
    echo "==> Generating runtime bundle ($LOCAL_BUNDLE_VERSION) from $SNAPSHOT_DIR ..."
    cargo run --release -p fairy-cli -- data bundle "$LOCAL_BUNDLE_VERSION" -o "$SOURCE_JSON"
  elif [[ -s "$CACHED_BUNDLE" ]]; then
    echo "==> Reusing cached bundle $CACHED_BUNDLE (no local snapshot dir) ..."
    SOURCE_JSON="$CACHED_BUNDLE"
  else
    echo "error: local Nanoka snapshot not found at $SNAPSHOT_DIR and no cached bundle at $CACHED_BUNDLE" >&2
    exit 1
  fi

  CONTENT_SHA256="$(sha256_of_file "$SOURCE_JSON")"
  SHA8="${CONTENT_SHA256:0:8}"
  VERSIONED_FILE="bundle-${LOCAL_BUNDLE_VERSION}.${SHA8}.json.gz"
  STABLE_FILE="bundle-${LOCAL_BUNDLE_VERSION}.json.gz"

  rm -f "$LOCAL_BUNDLE_DIR"/bundle-"${LOCAL_BUNDLE_VERSION}".*.json.gz

  echo "==> Compressing runtime bundle -> $LOCAL_BUNDLE_DIR/$VERSIONED_FILE ..."
  gzip -9 -c "$SOURCE_JSON" > "$LOCAL_BUNDLE_DIR/${VERSIONED_FILE}.tmp"
  mv -f "$LOCAL_BUNDLE_DIR/${VERSIONED_FILE}.tmp" "$LOCAL_BUNDLE_DIR/$VERSIONED_FILE"
  cp -f "$LOCAL_BUNDLE_DIR/$VERSIONED_FILE" "$LOCAL_BUNDLE_DIR/$STABLE_FILE"

  cat > "$LOCAL_BUNDLE_DIR/bundle-manifest.json.tmp" <<EOF
{
  "file": "${VERSIONED_FILE}",
  "sha256": "${CONTENT_SHA256}",
  "schema_version": 1,
  "game_version": "${LOCAL_BUNDLE_VERSION}"
}
EOF
  mv -f "$LOCAL_BUNDLE_DIR/bundle-manifest.json.tmp" "$LOCAL_BUNDLE_DIR/bundle-manifest.json"

  GZ_SIZE="$(wc -c < "$LOCAL_BUNDLE_DIR/$VERSIONED_FILE" | tr -d ' ')"
  echo "    local bundle ready: $LOCAL_BUNDLE_DIR/$VERSIONED_FILE ($GZ_SIZE bytes)"
  echo "    manifest ready:     $LOCAL_BUNDLE_DIR/bundle-manifest.json (sha256=${SHA8}...)"
fi
