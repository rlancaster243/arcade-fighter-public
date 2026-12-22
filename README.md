# Arcade Fighter

An original 2.5D one-on-one arcade fighting game built in **Rust** with **Bevy 0.20.1** and **Meshy 3D** character/stage assets, targeting **WebAssembly (WebGL2)** in the browser as well as native desktop. The deterministic fixed-point simulation runs at a fixed 60 ticks per second and matches all 2,557 golden replay FNV-1a hashes bit-for-bit.

> **Swift / macOS Archive:** The original Swift + SpriteKit + SwiftUI macOS codebase is preserved on branch `archive/swift-macos` and tag `swift-archive`.

## Features

- **Four fighters**, each with four normals, specials, a super, and a throw:

  | Fighter | Style | Health |
  |---|---|---|
  | Kestrel Vane | Rushdown | 900 |
  | Bruno "Anvil" Okafor | Grappler | 1150 |
  | Sister Ilse | Zoner | 950 |
  | Rook | Armor / counter | 1000 |

- **Two 3D stages:** Glacier Forge Quarry (`stage1`) and Bell Tower Cloister (`stage2`).
- **Arcade:** three-fight ladder against the CPU (easy, normal, hard).
- **Versus:** local two-player match (keyboard + keyboard, or keyboard + gamepad).
- **Matches:** best-of-three rounds, 99-second round timer, and full-bar super meter.
- **Audio:** 11 WAV sound effects in `Content/Audio/` with clean browser autoplay unlock.
- **Quick-match shortcut:** launch with `--quick-match` natively or `/?quick=1` in the browser to jump straight into a match.

## Controls

| | Move / jump / crouch | Light Punch | Heavy Punch | Light Kick | Heavy Kick |
|---|---|---|---|---|---|
| Player 1 | W A S D | F | G | H | J |
| Player 2 (default) | Arrow keys | Numpad 4 | Numpad 5 | Numpad 1 | Numpad 2 |
| Player 2 (alternate) | Arrow keys | I | O | K | L |
| Gamepad (drives Player 1) | D-pad or left stick | X | Y | A | B |

- **Block:** hold back to block high/mid attacks, or crouch to block low/mid attacks.
- **Throw:** Light Punch + Light Kick together at close range.
- **Dash:** double-tap forward or back. A forward dash can be cancelled into an attack.
- **Combos:** once an attack touches, chain Light Punch > Light Kick > either heavy > special > super. Rules are in [`docs/strike-mechanics.md`](docs/strike-mechanics.md).
- **Menus:** Arrow keys or WASD to move, Enter or Space to confirm, Esc to go back.
- **Pause:** P or Esc during a fight.

### Move list

Motions use numpad notation for a fighter facing right (`2` = down, `3` = down-forward, `6` = forward, `4` = back, `1` = down-back). **P** = either punch, **K** = either kick.

| Fighter | Specials | Super (full meter) | Throw |
|---|---|---|---|
| Kestrel | Rime Slide `236+LK/HK`, Crag Hook `623+LP/HP` | Whiteout Line `236236+P` | Ice Toss |
| Bruno | Forge Quake `214+P`, Bellows Lift `236+K` | Anvil Drop `236236+P` | Slag Throw |
| Ilse | Prayer Bead `236+LP/HP`, Vesper Step `214+LK/HK` | Rosary Storm `236236+P` | Throw |
| Rook | Rocket Jab `236+LP/HP`, Guard Protocol `214+P` | Overclock Barrage `236236+K` | Throw |

## Workspace Structure

The Rust workspace lives under `rust/` with a strict zero-Bevy boundary for simulation and app logic:

| Crate / Path | Role |
|---|---|
| `rust/crates/fight-core` | Deterministic fixed-point 60 Hz simulation, input buffer, motion parser, collision, match rules, CPU AI, content loader (zero Bevy) |
| `rust/crates/app-logic` | Platform-free menus, key mapping, match factory, render snapshots, golden parity suite (zero Bevy) |
| `rust/crates/fight-sim` | Headless deterministic batch simulator CLI (zero Bevy) |
| `rust/crates/render-api` | Renderer-agnostic snapshot and event contract (zero Bevy) |
| `rust/crates/assets-meshy` | Meshy 3D manifest parser and fighter/stage/clip asset metadata (zero Bevy) |
| `rust/crates/render-bevy` | Bevy `0.20.1` 3D scene, rigged fighter playback, Hips root-motion stripping, lighting, VFX, WebGL2 guards |
| `rust/crates/game-app` | Bevy shell (window/canvas, keyboard + gamepad input, WAV audio, HUD, menus, fixed 60 Hz loop) |
| `rust/web/index.html` | Full-viewport WebAssembly browser host page |
| `Content/` | Fighter and stage JSON data plus `Content/Audio/*.wav` |
| `Fixtures/Replays/` | Recorded replay inputs |
| `docs/` | Fighter schema and balance simulation reports |

## Build, Test, and Run

### Run tests (native)

```bash
cargo test --manifest-path rust/Cargo.toml --workspace
```

This runs the unit tests, zero-Bevy dependency boundary check, WAV decode check, jump-height root-motion regression tests, balance sim determinism tests, and all 2,557 golden FNV-1a replay hashes.

### Run headless simulator

```bash
cargo run --manifest-path rust/Cargo.toml -p fight-sim -- \
  --p1-fighter kestrel --p2-fighter bruno --seed-start 1 --seed-end 20 \
  --p1 hard --p2 hard --stage stage1 --quiet
```

### Run native desktop app

```bash
cargo run --manifest-path rust/Cargo.toml -p game-app -- --quick-match
```

### Build and serve WebAssembly (browser)

Requires the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` (matching workspace `wasm-bindgen`), and Binaryen `wasm-opt`:

```bash
rustup target add wasm32-unknown-unknown
cargo build --manifest-path rust/Cargo.toml --target wasm32-unknown-unknown --release -p game-app

mkdir -p dist
wasm-bindgen --target web --no-typescript --out-dir dist \
  rust/target/wasm32-unknown-unknown/release/game-app.wasm

wasm-opt -Oz --strip-debug \
  --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
  --enable-mutable-globals --enable-simd --enable-reference-types --enable-multivalue \
  -o dist/game-app_bg.opt.wasm dist/game-app_bg.wasm
mv dist/game-app_bg.opt.wasm dist/game-app_bg.wasm

cp rust/web/index.html dist/index.html
mkdir -p dist/assets
ln -sfn "$(pwd)/Content" dist/assets/content
# Symlink your Meshy 3D asset pack directory to dist/assets/meshy
python3 -m http.server 8080 --directory dist
```

Open `http://127.0.0.1:8080/` (or `http://127.0.0.1:8080/?quick=1` for an immediate match).

## Credits & License

- **Audio:** CC0 sound excerpts and synthesized clips; notices are kept in [`Content/Audio/CREDITS.md`](Content/Audio/CREDITS.md).
- **License:** Released under the [MIT License](LICENSE).
