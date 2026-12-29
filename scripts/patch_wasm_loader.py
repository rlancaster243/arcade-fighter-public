#!/usr/bin/env python3
"""Patch wasm-bindgen JS loader to load compressed WASM binaries.

Supports two modes:
1. Default (legacy 1-arg): rewrites game-app_bg.wasm -> game-app_bg.wasm.gz
   and stream-decompresses with DecompressionStream('gzip').
2. Precompressed endpoint (--wasm-url): fetches the primary WASM URL directly
   (letting the browser decode HTTP br/gzip natively for instantiateStreaming)
   and falls back to client-side gzip stream decompression via --gzip-fallback.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
from pathlib import Path

OLD_URL_SINGLE = "module_or_path = new URL('game-app_bg.wasm', import.meta.url);"
OLD_URL_DOUBLE = 'module_or_path = new URL("game-app_bg.wasm", import.meta.url);'
OLD_FETCH = "module_or_path = fetch(module_or_path);"


def build_legacy_fetch() -> str:
    return (
        "module_or_path = fetch(module_or_path).then(async (resp) => {\n"
        "        if (!resp.ok) {\n"
        "            throw new Error(`Failed to fetch compressed WASM (${resp.status})`);\n"
        "        }\n"
        "        if (typeof DecompressionStream !== 'undefined' && resp.body) {\n"
        "            const stream = resp.body.pipeThrough(new DecompressionStream('gzip'));\n"
        "            return new Response(stream, {\n"
        "                status: 200,\n"
        "                headers: { 'Content-Type': 'application/wasm' },\n"
        "            });\n"
        "        }\n"
        "        const buf = await resp.arrayBuffer();\n"
        "        return new Response(buf, {\n"
        "            status: 200,\n"
        "            headers: { 'Content-Type': 'application/wasm' },\n"
        "        });\n"
        "    });"
    )


def build_primary_with_fallback_fetch(gzip_fallback_url: str) -> str:
    fallback_literal = json.dumps(gzip_fallback_url)
    return (
        "module_or_path = (async () => {\n"
        "        try {\n"
        "            const resp = await fetch(module_or_path);\n"
        "            if (\n"
        "                resp.ok &&\n"
        "                (resp.headers.get('content-type') || '').toLowerCase().includes('application/wasm') &&\n"
        "                resp.headers.get('x-wasm-function') === '1'\n"
        "            ) {\n"
        "                return resp;\n"
        "            }\n"
        "            if (resp.body && typeof resp.body.cancel === 'function') {\n"
        "                resp.body.cancel().catch(() => {});\n"
        "            }\n"
        "        } catch (_) {}\n"
        f"        const fallbackResp = await fetch(new URL({fallback_literal}, import.meta.url));\n"
        "        if (!fallbackResp.ok) {\n"
        "            throw new Error(`Failed to fetch WASM gzip fallback (${fallbackResp.status})`);\n"
        "        }\n"
        "        if (typeof DecompressionStream !== 'undefined' && fallbackResp.body) {\n"
        "            const stream = fallbackResp.body.pipeThrough(new DecompressionStream('gzip'));\n"
        "            return new Response(stream, {\n"
        "                status: 200,\n"
        "                headers: { 'Content-Type': 'application/wasm' },\n"
        "            });\n"
        "        }\n"
        "        const buf = await fallbackResp.arrayBuffer();\n"
        "        return new Response(buf, {\n"
        "            status: 200,\n"
        "            headers: { 'Content-Type': 'application/wasm' },\n"
        "        });\n"
        "    })();"
    )


def patch_loader(js_path: Path, wasm_url: str | None, gzip_fallback: str | None) -> None:
    src = js_path.read_text(encoding="utf-8")

    if OLD_URL_SINGLE in src:
        old_url_stmt = OLD_URL_SINGLE
    elif OLD_URL_DOUBLE in src:
        old_url_stmt = OLD_URL_DOUBLE
    else:
        raise SystemExit(
            f"error: expected WASM URL assignment not found in {js_path}"
        )

    if OLD_FETCH not in src:
        raise SystemExit(
            f"error: expected WASM fetch call ({OLD_FETCH!r}) not found in {js_path}"
        )

    if wasm_url is None:
        gz_url = gzip_fallback or "game-app_bg.wasm.gz"
        new_url_stmt = f"module_or_path = new URL({json.dumps(gz_url)}, import.meta.url);"
        new_fetch_stmt = build_legacy_fetch()
    else:
        fallback_url = gzip_fallback or f"./{os.path.basename(wasm_url)}.gz"
        new_url_stmt = f"module_or_path = new URL({json.dumps(wasm_url)}, import.meta.url);"
        new_fetch_stmt = build_primary_with_fallback_fetch(fallback_url)

    patched = src.replace(old_url_stmt, new_url_stmt, 1).replace(
        OLD_FETCH, new_fetch_stmt, 1
    )
    js_path.write_text(patched, encoding="utf-8")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Patch wasm-bindgen JS loader for compressed WASM delivery."
    )
    parser.add_argument(
        "js_path",
        type=Path,
        help="Path to the generated wasm-bindgen JS glue file.",
    )
    parser.add_argument(
        "--wasm-url",
        default=None,
        help="Primary WASM URL (e.g. /wasm/game-app_bg.<hash>.wasm).",
    )
    parser.add_argument(
        "--gzip-fallback",
        default=None,
        help="Fallback gzipped WASM URL (e.g. ./game-app_bg.<hash>.wasm.gz).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    patch_loader(args.js_path, args.wasm_url, args.gzip_fallback)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
