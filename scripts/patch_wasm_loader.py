#!/usr/bin/env python3
"""
Patch wasm-bindgen's generated game-app.js to stream-decompress game-app_bg.wasm.gz
directly into WebAssembly.instantiateStreaming (eliminating the ~50-80 MiB double-buffer
memory spike on mobile browsers), with a safe fallback for older browsers.
"""
import sys
from pathlib import Path

path = Path(sys.argv[1])
src = path.read_text(encoding="utf-8")

old_url = "module_or_path = new URL('game-app_bg.wasm', import.meta.url);"
new_url = "module_or_path = new URL('game-app_bg.wasm.gz', import.meta.url);"
if old_url not in src:
    raise SystemExit("Expected default wasm URL line not found in " + str(path))
src = src.replace(old_url, new_url, 1)

old_fetch = "module_or_path = fetch(module_or_path);"
new_fetch = """module_or_path = fetch(module_or_path).then(async (resp) => {
            if (!resp.ok) return resp;
            if (typeof DecompressionStream === 'function' && resp.body) {
                const stream = resp.body.pipeThrough(new DecompressionStream('gzip'));
                return new Response(stream, {
                    status: 200,
                    headers: { 'Content-Type': 'application/wasm' },
                });
            }
            const buf = new Uint8Array(await resp.arrayBuffer());
            return new Response(buf, {
                status: 200,
                headers: { 'Content-Type': 'application/wasm' },
            });
        });"""
if old_fetch not in src:
    raise SystemExit("Expected fetch(module_or_path) line not found in " + str(path))
src = src.replace(old_fetch, new_fetch, 1)

path.write_text(src, encoding="utf-8")
print("Patched streaming gzip loader in", path)
