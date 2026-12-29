#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEFAULT_REPO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

REPO_DIR="${REPO_DIR:-$DEFAULT_REPO_DIR}"
OUT_DIR="${OUT_DIR:-}"
BUILD_DIR="${BUILD_DIR:-}"
ASSETS_DIR="${ASSETS_DIR:-}"
TARGET_DIR="${CARGO_TARGET_DIR:-}"

usage() {
  cat <<'EOF'
Usage: package_web.sh [options]

Options:
  --out-dir <path>      Output directory (default: $REPO_DIR/dist; env: OUT_DIR)
  --build-dir <path>    Intermediate build directory (default: $REPO_DIR/build-web; env: BUILD_DIR)
  --assets-dir <path>   Required extra assets directory to copy into $OUT_DIR/assets (env: ASSETS_DIR)
  --repo-dir <path>     Repository root directory (default: parent of scripts/; env: REPO_DIR)
  --target-dir <path>   Cargo target directory (default: $REPO_DIR/rust/target; env: CARGO_TARGET_DIR)
  -h, --help            Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out-dir)
      if [[ $# -lt 2 ]]; then
        echo "ERROR: --out-dir requires a value" >&2
        exit 1
      fi
      OUT_DIR="$2"
      shift 2
      ;;
    --out-dir=*)
      OUT_DIR="${1#*=}"
      shift
      ;;
    --build-dir)
      if [[ $# -lt 2 ]]; then
        echo "ERROR: --build-dir requires a value" >&2
        exit 1
      fi
      BUILD_DIR="$2"
      shift 2
      ;;
    --build-dir=*)
      BUILD_DIR="${1#*=}"
      shift
      ;;
    --assets-dir)
      if [[ $# -lt 2 ]]; then
        echo "ERROR: --assets-dir requires a value" >&2
        exit 1
      fi
      ASSETS_DIR="$2"
      shift 2
      ;;
    --assets-dir=*)
      ASSETS_DIR="${1#*=}"
      shift
      ;;
    --repo-dir)
      if [[ $# -lt 2 ]]; then
        echo "ERROR: --repo-dir requires a value" >&2
        exit 1
      fi
      REPO_DIR="$2"
      shift 2
      ;;
    --repo-dir=*)
      REPO_DIR="${1#*=}"
      shift
      ;;
    --target-dir)
      if [[ $# -lt 2 ]]; then
        echo "ERROR: --target-dir requires a value" >&2
        exit 1
      fi
      TARGET_DIR="$2"
      shift 2
      ;;
    --target-dir=*)
      TARGET_DIR="${1#*=}"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

OUT_DIR="${OUT_DIR:-$REPO_DIR/dist}"
BUILD_DIR="${BUILD_DIR:-$REPO_DIR/build-web}"
TARGET_DIR="${TARGET_DIR:-$REPO_DIR/rust/target}"

for tool in wasm-bindgen wasm-opt gzip node python3; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "ERROR: required tool not found in PATH: $tool" >&2
    exit 1
  fi
done

WASM_IN="$TARGET_DIR/wasm32-unknown-unknown/release/game-app.wasm"
if [[ ! -f "$WASM_IN" ]]; then
  echo "ERROR: input wasm not found: $WASM_IN" >&2
  echo "Build it first with cargo build --target wasm32-unknown-unknown --release" >&2
  exit 1
fi

if [[ -z "$ASSETS_DIR" ]]; then
  echo "ERROR: --assets-dir (or ASSETS_DIR) is required" >&2
  exit 1
fi

RESOLVED_PATHS="$(python3 - "$REPO_DIR" "$OUT_DIR" "$ASSETS_DIR" <<'PY'
import os
import sys

repo_arg, out_arg, assets_arg = sys.argv[1], sys.argv[2], sys.argv[3]
if not out_arg:
    sys.exit("ERROR: OUT_DIR must not be empty")
repo_real = os.path.realpath(repo_arg)
out_real = os.path.realpath(out_arg)
home_env = os.environ.get("HOME") or os.path.expanduser("~")
home_real = os.path.realpath(home_env) if home_env and home_env != "~" else ""

if out_real == "/":
    sys.exit("ERROR: refusing OUT_DIR '/': cannot delete root directory")
if home_real and out_real == home_real:
    sys.exit(f"ERROR: refusing OUT_DIR '{out_real}': matches HOME")
if out_real == repo_real or os.path.commonpath([out_real, repo_real]) == out_real:
    sys.exit(f"ERROR: refusing OUT_DIR '{out_real}': is repository or a parent of repository '{repo_real}'")

if not os.path.isdir(assets_arg):
    sys.exit(f"ERROR: ASSETS_DIR does not exist or is not a directory: {assets_arg}")
assets_real = os.path.realpath(assets_arg)
if os.path.commonpath([out_real, assets_real]) in (out_real, assets_real):
    sys.exit(f"ERROR: refusing overlapping OUT_DIR '{out_real}' and ASSETS_DIR '{assets_real}'")

marker_expected = "arcade-fighter-web-package-v1"
marker_path = os.path.join(os.path.dirname(out_real), f".{os.path.basename(out_real)}.af-web-package-marker")

if os.path.exists(out_real) or os.path.exists(out_arg) or os.path.islink(out_arg):
    if not os.path.isdir(out_real):
        sys.exit(f"ERROR: OUT_DIR exists and is not a directory: {out_arg}")
    is_empty = len(os.listdir(out_real)) == 0
    has_marker = False
    if os.path.isfile(marker_path):
        try:
            has_marker = open(marker_path, "r", encoding="utf-8").read().strip() == marker_expected
        except OSError:
            has_marker = False
    if not is_empty and not has_marker:
        sys.exit(f"ERROR: refusing to delete non-empty OUT_DIR without package marker: {out_real}")

for label, value in (("OUT_DIR", out_real), ("ASSETS_DIR", assets_real), ("MARKER_FILE", marker_path)):
    if "\n" in value or "\r" in value:
        sys.exit(f"ERROR: refusing {label} containing newline characters")

print(out_real)
print(assets_real)
print(marker_path)
PY
)"
{
  IFS= read -r OUT_DIR
  IFS= read -r ASSETS_DIR
  IFS= read -r MARKER_FILE
} <<< "$RESOLVED_PATHS"

if [[ -z "$OUT_DIR" || -z "$ASSETS_DIR" || -z "$MARKER_FILE" ]]; then
  echo "ERROR: failed to resolve validated paths" >&2
  exit 1
fi

rm -rf "$OUT_DIR" "$BUILD_DIR/bindgen"
mkdir -p "$OUT_DIR" "$BUILD_DIR/bindgen"
printf '%s\n' "arcade-fighter-web-package-v1" > "$MARKER_FILE"

mkdir -p "$OUT_DIR/assets"
cp -R "$ASSETS_DIR/." "$OUT_DIR/assets/"

if [[ ! -d "$REPO_DIR/Content" ]]; then
  echo "ERROR: Content directory not found: $REPO_DIR/Content" >&2
  exit 1
fi
rm -rf "$OUT_DIR/assets/content"
mkdir -p "$OUT_DIR/assets/content"
cp -R "$REPO_DIR/Content/." "$OUT_DIR/assets/content/"

wasm-bindgen --target web --no-typescript --out-dir "$BUILD_DIR/bindgen" "$WASM_IN"

WASM_OPT_OUT="$BUILD_DIR/bindgen/game-app_bg.opt.wasm"
wasm-opt -Oz --strip-debug \
  --enable-bulk-memory \
  --enable-nontrapping-float-to-int \
  --enable-sign-ext \
  --enable-mutable-globals \
  --enable-simd \
  --enable-reference-types \
  --enable-multivalue \
  -o "$WASM_OPT_OUT" \
  "$BUILD_DIR/bindgen/game-app_bg.wasm"

sha256_12() {
  python3 - "$1" <<'PY'
import hashlib
import sys

h = hashlib.sha256()
with open(sys.argv[1], "rb") as f:
    for chunk in iter(lambda: f.read(1024 * 1024), b""):
        h.update(chunk)
print(h.hexdigest()[:12])
PY
}

file_size() {
  python3 -c 'import os, sys; print(os.path.getsize(sys.argv[1]))' "$1"
}

WASM_HASH="$(sha256_12 "$WASM_OPT_OUT")"
WASM_BR_OUT="$OUT_DIR/game-app_bg.${WASM_HASH}.wasm.br"
WASM_GZ_OUT="$OUT_DIR/game-app_bg.${WASM_HASH}.wasm.gz"

node -e '
const fs = require("fs");
const zlib = require("zlib");
const args = process.argv.slice(1).filter((a, i) => !(i === 0 && a === "--"));
const [input, output] = args;
if (!input || !output) {
  console.error("ERROR: brotli compression requires <input> and <output> arguments");
  process.exit(1);
}
const buf = fs.readFileSync(input);
const compressed = zlib.brotliCompressSync(buf, {
  params: { [zlib.constants.BROTLI_PARAM_QUALITY]: 11 },
});
fs.writeFileSync(output, compressed);
' -- "$WASM_OPT_OUT" "$WASM_BR_OUT"

gzip -9 -n -c "$WASM_OPT_OUT" > "$WASM_GZ_OUT"

python3 "$REPO_DIR/scripts/patch_wasm_loader.py" \
  "$BUILD_DIR/bindgen/game-app.js" \
  --wasm-url "/wasm/game-app_bg.${WASM_HASH}.wasm" \
  --gzip-fallback "./game-app_bg.${WASM_HASH}.wasm.gz"

JS_HASH="$(sha256_12 "$BUILD_DIR/bindgen/game-app.js")"
JS_OUT="$OUT_DIR/game-app.${JS_HASH}.js"
cp "$BUILD_DIR/bindgen/game-app.js" "$JS_OUT"

cp "$REPO_DIR/rust/web/index.html" "$OUT_DIR/index.html"
python3 - "$OUT_DIR/index.html" "$JS_HASH" <<'PY'
import pathlib
import sys

html_path = pathlib.Path(sys.argv[1])
js_hash = sys.argv[2]
original = 'import init from "./game-app.js";'
replacement = f'import init from "./game-app.{js_hash}.js";'

content = html_path.read_text(encoding="utf-8")
if original not in content:
    print(f"ERROR: expected import statement not found in {html_path}: {original}", file=sys.stderr)
    sys.exit(1)

html_path.write_text(content.replace(original, replacement, 1), encoding="utf-8")
PY

cp "$REPO_DIR/rust/web/_headers" "$OUT_DIR/_headers"
cp "$REPO_DIR/rust/web/_routes.json" "$OUT_DIR/_routes.json"

RAW_BYTES="$(file_size "$WASM_OPT_OUT")"
BR_BYTES="$(file_size "$WASM_BR_OUT")"
GZ_BYTES="$(file_size "$WASM_GZ_OUT")"
JS_BYTES="$(file_size "$JS_OUT")"

echo "Web package built in $OUT_DIR:"
printf "  raw: %-40s %10s bytes\n" "$(basename "$WASM_OPT_OUT")" "$RAW_BYTES"
printf "  br:  %-40s %10s bytes\n" "$(basename "$WASM_BR_OUT")" "$BR_BYTES"
printf "  gz:  %-40s %10s bytes\n" "$(basename "$WASM_GZ_OUT")" "$GZ_BYTES"
printf "  js:  %-40s %10s bytes\n" "$(basename "$JS_OUT")" "$JS_BYTES"
