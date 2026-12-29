# Fighter content schema (schemaVersion 1)

One bundle per fighter (e.g. `Content/Fighters/greybox/greybox.contentbundle/`) with macOS `Info.plist` (`CFBundlePackageType` = `BNDL`, no `CFBundleExecutable`), containing:

- `fighter.json` — definition and moves
- Sprite sheet PNG (shipped fighters: RGBA straight alpha, 224×224 cells at texelScale 2; greybox stays 1×, 112×112 indexed)
- `sheet.json` — sprite frame metadata

## fighter.json

| Field | Type | Required | Notes |
|-------|------|----------|-------|
| `schemaVersion` | integer | yes | Must be `1` |
| `id` | string | yes | Unique fighter id |
| `displayName` | string | yes | HUD label |
| `archetype` | string | yes | Design tag |
| `gamePlan` | string | yes | Non-empty design note |
| `health` | integer | yes | Round start health |
| `walkForward` | integer | yes | Q8 px/tick (`256` = 1 px). Must be ≥ 0 |
| `walkBack` | integer | yes | Q8 px/tick (`256` = 1 px). Must be ≥ 0 |
| `jump` | object | yes | `velocityY`, `gravity` integers; optional `forwardX`, `backX`, `landingTicks`. See jump |
| `movement` | object | no | Optional traction and dash curves. See movement. |
| `pushbox` | box | yes | Standing pushbox |
| `hurtboxes` | array | yes | `{ "state": "<FighterStateKind>", "boxes": [box] }` per state |
| `spriteSheet` | string | yes | Path to PNG relative to fighter folder |
| `sheetMeta` | string | yes | Path to `sheet.json` relative to fighter folder |
| `moves` | array | yes | Move definitions |

### movement

Optional object overriding ground traction and dash curves. Missing or `null` (for the object or any member) uses the legacy default. Fractional numbers and unknown members inside `movement` are rejected.

| Field | Type | Notes |
|-------|------|-------|
| `walkAccelQ8` | integer | `1`–`256`, default `128`. Fraction (`walkAccelQ8 / 256`) of the remaining velocity gap closed each walk tick |
| `idleKeepQ8` | integer | `0`–`255`, default `128`. Fraction (`idleKeepQ8 / 256`) of speed retained each tick in neutral |
| `crouchKeepQ8` | integer | `0`–`255`, default `128`. Fraction (`crouchKeepQ8 / 256`) of speed retained each tick while crouching |
| `attackKeepQ8` | integer | `0`–`255`, default `128`. Fraction (`attackKeepQ8 / 256`) of speed retained each tick during grounded attacks |
| `landingKeepQ8` | integer | `0`–`255`, default `128`. Fraction (`landingKeepQ8 / 256`) of speed retained each tick during jump landing |
| `dashForwardPct` | array of integer | Length `7`–`32`, each sample `0`–`100`, at least one `100`. Array length is the forward dash duration. Default `[50, 90, 100, 100, 100, 95, 90, 80, 70, 55, 40, 30, 20, 15]` |
| `dashBackPct` | array of integer | Length `11`–`32`, each sample `0`–`100`, at least one `100`, must end in exactly four zeros immediately preceded by a positive sample. Array length is the backdash duration. Default `[60, 100, 100, 95, 85, 75, 60, 50, 40, 30, 20, 10, 0, 0, 0, 0]` |

### jump

Missing or `null` optional fields use the legacy defaults. Fractional numbers are rejected.

| Field | Type | Required | Notes |
|-------|------|----------|-------|
| `velocityY` | integer | yes | Initial vertical jump velocity. Tuned profiles use `-4608` to `-2048` |
| `gravity` | integer | yes | Vertical gravity per tick. Tuned profiles use `160` to `384` |
| `forwardX` | integer | no | Nonnegative horizontal jump magnitude, `0`–`2048` raw. Default `704 + walkForward / 4` |
| `backX` | integer | no | Nonnegative horizontal jump magnitude, `0`–`2048` raw. Default `640 + walkBack / 4` (negated once for backward travel) |
| `landingTicks` | integer | no | Landing recovery duration in ticks, `1`–`12`. Default `3` |

The tuned-profile limits are authoring limits, not load errors. A fighter joins the roster only after the camera check for its jump.

### box

Integer rectangle from bottom-centre anchor, facing right: `x`, `y`, `w`, `h`.

### move

| Field | Type | Notes |
|-------|------|-------|
| `id` | string | Unique within fighter |
| `name` | string | Display |
| `input` | object | Normal: `button` + `stance`; special: `motion` + `button`; super: `236236` + `button` |
| `startup` / `active` / `recovery` | integer | Frame counts ≥ 0 |
| `frames` | object | Per-phase box arrays (`hit`, `hurt`, `push`, `throw`) whose lengths match `active`, plus optional `hurtByTick` and `whiffByRecovery`. Unknown members are rejected. See move frames |
| `damage`, `chip`, `hitstun`, `blockstun` | integer | Combat data |
| `pushbackHit`, `pushbackBlock` | integer | Total slide in px, eased out over about 13–18 ticks whatever the stun (slides under 12 px finish sooner). In the corner the attacker takes what the wall leaves over. Early hits of a multi-hit move use a quarter |
| `slideHit`, `slideBlock` | object | Optional exponential slide decay profiles for final melee strikes on hit or block. Omitted or `null` uses legacy decay. Not allowed on projectile or throw moves. See slide profile |
| `launch` | object | Optional launch profile for unblocked, unarmored final melee strikes. Omitted or `null` uses legacy reaction. Not allowed on projectile or throw moves, nonpositive `hitstun`, or combined with explicit `knockdown: true`. See launch profile |
| `meterGain` | integer | Per hit; half on block |
| `hitstop` | integer | Freeze on a clean hit. Blocks use three quarters, counter-hits add 2–5 ticks |
| `strength` | string | `light`, `medium`, `heavy`, `special`, `super`. Omitted means by input: LP light, LK medium, HP/HK heavy. Sets chain order and hitstop bonuses |
| `knockdown` | boolean | The last hit knocks down. Omitted means false. Throws always knock down |
| `guard` | string | `high`, `mid`, `low`, `throw` |
| `unblockable` | boolean | Only allowed when `guard` is `throw`. Omitted means false |
| `armorHits` | integer | Omitted means `0`. Hits absorbed before this attack takes hitstun. Must be ≥ 0 |
| `projectile` | object | Omitted means the move spawns nothing. See projectile |
| `velocities` | array | Omitted or empty means no per-frame velocity. See velocity |
| `invulnerableFrames` | array of integer | `stateTick` values that are invulnerable. Omitted means none |
| `whiffsVsAirborne` | boolean | Command grab: no connect against `airborne`. Only when `guard` is `throw`. Omitted means false |
| `counter` | object | Counter window. Omitted means no counter. See counter |
| `hits` | array | Multi-hit specs. Omitted means the move connects once per attack for its listed damage; a multi-hit move must list each hit. See hit |

### move frames

`moves[].frames` retains all four legacy active-phase arrays (`hit`, `hurt`, `push`, `throw`) and accepts two optional multi-box vulnerability arrays. Unknown members inside `frames` or inside any box in the new arrays are rejected, as are fractional numbers.

| Field | Type | Notes |
|-------|------|-------|
| `hit`, `hurt`, `push`, `throw` | array of box | Legacy active-phase arrays (length equals `active`; `throw` required when `guard` is `throw`) |
| `hurtByTick` | array of `null` or array of box | Optional. When present, total move ticks (`startup + active + recovery`) must be in `1`–`600` and length must equal total move ticks. Each entry is `null` (legacy active-override → state → idle fallback) or `1`–`8` local integer boxes `{ "x", "y", "w", "h" }` in head, torso, then limb order. Coordinates must lie in `−1024`…`1024` px and dimensions in `1`–`1024` px |
| `whiffByRecovery` | array of array of box | Optional. When present, total move ticks must be in `1`–`600` and length must equal `recovery`. Each entry is `0`–`4` extra limb boxes appended during recovery at `stateTick − startup − active` only while `attackContact` is `false` (held air recovery holds the last sample). Same coordinate and dimension bounds as `hurtByTick`. Missing or `null` means no extras |

Explicit `invulnerableFrames` takes precedence over `hurtByTick` and `whiffByRecovery`. Multi-box vulnerability and whiff extras apply to strikes and projectiles; throws remain restricted to legacy body selection.

### projectile

Required keys when the object is present:

| Field | Type | Notes |
|-------|------|-------|
| `speed` | integer | Q8 magnitude along facing. Positive moves forward. `256` = 1 px/tick |
| `lifetime` | integer | Ticks until the projectile expires. Must be > 0 |
| `hitbox` | box | Must have `w` > 0 and `h` > 0 |
| `damage` | integer | Must be ≥ 0 |
| `maxOnScreen` | integer | Owner's active projectiles must be below this to spawn another. Must be > 0 |
| `spawnCount` | integer | How many projectiles this activation spawns. Must be ≥ 1 and ≤ `active` |
| `hitsAirborne` | boolean | `false` skips defenders in `airborne` (ground-only shockwaves) |

A projectile hits with its move's `hitstun`, `blockstun`, `pushbackHit`, `pushbackBlock`, `hitstop`, `meterGain` and `strength`; only `damage` comes from this object.

Spawn rule: on each active frame index `i` with `0 ≤ i < spawnCount` (`stateTick == startup + i`), spawn one projectile if the owner has fewer than `maxOnScreen` active projectiles. A volley sets `spawnCount` above 1 and `active` at least that large.

### velocity

Each element is `{ "x": <Q8>, "y": <Q8> }`. When absent or empty, root travel is treated as zero on every tick. When non-empty, the array length must equal `startup + active + recovery` (checked in `i64` before narrowing). Element `i` is applied on the settled `stateTick == i`. The tick an attack starts settles at `stateTick` 0 (velocity, invulnerability, and hitboxes for that index apply before the tick advances). Each later tick advances once, then applies that index. `x` is facing-right and is mirrored when the fighter faces left. `y` uses jump sign (negative is up). One large `x` on a single tick (`|x| > 8192` raw with zero-`x` neighbors) is a teleport; consecutive large samples are a dash or lunge. Ground momentum left over from a walk or dash is added on top and wears off within a few ticks. A normal drops its forward samples once it connects, and ignores `velocities` in the air, where it follows the jump.

#### Root travel authoring (`schemaVersion: 1`)

Moves reuse `velocities` unchanged as the per-tick root displacement curve; there is no runtime scripting or second root channel. Author new curves offline (for example with `FighterValidator::bake_root_travel`) and bake the resulting samples directly into `velocities`:

1. Start at local cumulative target `(0, 0)` and authored velocity `(0, 0)` before tick 0.
2. On each tick `i`, apply that tick's operations in order:
   - **Set `[vx, vy]`** replaces the current authored velocity.
   - **Add `[dvx, dvy]`** adds to the current authored velocity for tick `i` and subsequent ticks.
   - **Offset `[ox, oy]`** adds a one-tick displacement to tick `i` without changing the authored velocity.
3. Compute each tick's cumulative local Q8 target in `i64` with checked arithmetic, then take successive differences from the initial `(0, 0)` to produce `{ "x", "y" }`.
4. Newly baked curves must have length `1..=600` (or be empty) and keep every baked sample within `-32768..=32768` raw (`±128` px/tick). Legacy empty arrays and intentional teleports remain valid on load.

Example (4-tick lunge): tick 0 `Set([512, 0])`, tick 1 `Add([256, 0])`, tick 2 `Offset([256, 0])`, tick 3 `Set([0, 0])` produces cumulative X targets `[512, 1280, 2304, 2304]` and baked `velocities`:

```json
[
  { "x": 512, "y": 0 },
  { "x": 768, "y": 0 },
  { "x": 1024, "y": 0 },
  { "x": 0, "y": 0 }
]
```

### counter

| Field | Type | Notes |
|-------|------|-------|
| `startTick` | integer | Inclusive `stateTick`. Must be ≥ 0 |
| `endTick` | integer | Exclusive. Must be greater than `startTick` and ≤ total frames |
| `followUpMoveID` | string | Must name another move on this fighter |

A non-throw strike that connects inside the window is negated. `followUpMoveID` is applied immediately as a hit using that move's damage, hitstun, blockstun, and hitstop. Throws ignore the window.

### hit

| Field | Type | Notes |
|-------|------|-------|
| `activeFrame` | integer | Index within the active window. Must be unique and in `0 ..< active` |
| `damage`, `hitstun`, `blockstun`, `hitstop` | integer | Must be ≥ 0 |
| `launch` | object | Optional per-hit launch profile; replaces `moves[].launch` in full and may opt in on early hits. See launch profile |

When `hits` is non-empty, active frames that are not listed do not connect.

### slide profile

Optional objects on `moves[].slideHit` and `moves[].slideBlock`. Both fields inside each present object are required, unknown members are rejected, and the `AFP1` hash trailer is omitted when no configured slide is active.

| Field | Type | Notes |
|-------|------|-------|
| `ticks` | integer | Slide duration in unfrozen ticks, `1`–`32` |
| `keepQ8` | integer | Per-tick integer retention factor in Q8, `128`–`255` (larger values decay more slowly) |

Applies only to the final hit of a melee strike; early multi-hit contacts, throws, throw breaks, and projectile impacts keep legacy decay. When either profile is present on a move, `pushbackHit` and `pushbackBlock` must be in `0`–`512` px. Profiles freeze during hitstop, continue past stun expiry, preserve corner recoil transfer (combined balance capped at ±2048 px), and drain the exact distance over integer weights `w[0] = 65536`, `w[i + 1] = max(1, floor(w[i] * keepQ8 / 256))`.

### launch profile

Optional objects on `moves[].launch` and `moves[].hits[].launch` using the same shape. Unknown members are rejected, and `AFP1` hash section 2 is omitted when all launch runtime state is default.

| Field | Type | Notes |
|-------|------|-------|
| `ground` | object | Optional launch vector `{ "x", "y" }` used when defender is grounded (`y == 0`) before impact. `x` in `0`–`2048` raw away from attacker; `y` in `−3072`…`−1024` raw |
| `air` | object | Optional launch vector `{ "x", "y" }` used when defender is airborne (`y < 0`) before impact. Same ranges as `ground`. At least one of `ground` and `air` is required |
| `gravity` | integer | Optional base launch gravity in `160`–`384` raw. When omitted, resolves to `clamp(defender.gravity, 160, 384)` without modifying legacy jumps |
| `gravityStep` | integer | Optional per-juggle gravity increment in `0`–`128` raw. Defaults to `32` |
| `bounceY` | integer | Optional floor-bounce vertical velocity in `−1536`…`−768` raw, or `0` (default, disabled) |
| `wallSplatTicks` | integer | Optional wall-splat hold duration in `0`–`12` unfrozen ticks. Defaults to `0` (disabled) |

A per-hit `launch` object replaces `moves[].launch` in full; move-level `launch` applies only on final hits while explicit hit entries may opt in earlier. At most one secondary effect (`bounceY != 0` or `wallSplatTicks > 0`) is allowed. If the height-selected vector is absent, the hit follows legacy push/pop/knockdown rules. Launches freeze during hitstop, bypass ground drive on the first unfrozen step, clamp altitude at `−102400` raw (`−400` px), and scale gravity over contacts `n = 1..3` as `clamp(base + (n − 1) * gravityStep, 160, 512)`. A fourth launch attempt applies damage and a terminal untouchable knockdown with zero X, nonnegative Y velocity, and no pop or secondary effect. Floor bounce fires at most once (halving X toward zero; floor wins simultaneous corner crossings), and an ordinary hit on the bounce floor tick cancels the pending relaunch while retaining juggle count and used-secondary state until actionable recovery.

## sheet.json

Object with a texel scale and the frames:

```json
{ "texelScale": 2,
  "frames": [{ "name": "idle_0", "x": 0, "y": 0, "w": 224, "h": 224, "anchorX": 112, "anchorY": 220 }] }
```

- `texelScale` (integer, default 1): texels per logical pixel. Rects and anchors are in sheet
  pixels; nodes are sized `w / texelScale` by `h / texelScale`, so logical sizes and anchors
  keep their meaning.
- A bare array of frames is still accepted and means `texelScale` 1 (greybox and fixtures use it).
- Shipped fighters (kestrel, bruno, ilse, rook): 224×224 cells, 8 columns, anchor `(112, 220)`
  (feet 4 texels above the cell bottom), RGBA PNG with straight alpha, `texelScale` 2.
  Projectile frames (`proj_*`) anchor at the cell centre, `(112, 112)`.
- Generated by `scripts/art/gen_fighters.py`; greybox is a separate 1× asset it does not touch.

### Fighter art

The four shipped fighters are drawn in code as anime-style cel figures (flat tones with one shadow
tone, tinted outline, 3/4 face). `python3 -I scripts/art/gen_fighters.py` rewrites each bundle's
`<id>.png`, `<id>_alt.png` (the P2 costume) and `sheet.json`; output is byte-identical between runs.

| File (`scripts/art/`) | Role |
|---|---|
| `gen_fighters.py` | Driver: pose tables, per-fighter stances and tweaks, frame list, sheet / PNG writing |
| `fighter_designs.py` | The four designs and palettes; `build_figure(fighter_id, pose, p2, ctx)` |
| `facekit.py` | Shared shape kit and the 3/4 head (expressions, hair shine) |
| `raster.py` | Analytic rasteriser, cel shader, outline, PNG encoder |
| `contact_sheet.py` | Review tool: every frame of both costumes on labelled sheets, plus a border check |

- One scale per fighter: a pose that would leave its cell is moved inside it, never shrunk. Feet of a
  grounded pose sit on the anchor row; `contact_sheet.py` lists every frame that was moved.
- The frame context (`ctx`) drives scarf / cape / braid / coat-tail flow, expressions, and the
  knocked-down frames (`down_*`, `ko_0`, `thrown_0`), which are posed standing and then rotated.
- After changing art, run `python3 -I scripts/art/contact_sheet.py <out_dir>` and look at the sheets;
  it exits 1 if any frame touches its cell border.

## Validation failures (load error, never silent default)

- Wrong `schemaVersion`
- Duplicate move `id`
- Negative `startup` / `active` / `recovery`
- Box arrays not matching frame counts for a phase
- Sprite `name` referenced in moves missing from `sheet.json`
- `unblockable: true` when guard is not throw
- Empty `gamePlan`
- Missing sheet or sprite references
- Negative `walkForward` or `walkBack`
- `movement` values out of range, dash arrays with invalid length or samples, no `100` peak, or a backdash that does not end in exactly four zeros preceded by a positive sample
- `jump.forwardX` or `jump.backX` outside `0`–`2048`, or `jump.landingTicks` outside `1`–`12`
- Unknown member inside `movement`
- Negative `armorHits`
- Unknown `strength`
- Projectile `lifetime` ≤ 0, `spawnCount` outside `1...active`, `maxOnScreen` ≤ 0, negative `damage`, or hitbox `w`/`h` ≤ 0
- `velocities` length other than `startup + active + recovery`
- `invulnerableFrames` out of range or duplicated
- `whiffsVsAirborne: true` when guard is not throw
- Counter window outside the move, or `followUpMoveID` missing
- Multi-hit `activeFrame` out of range or duplicated, or negative hit damage/stun/hitstop
- `slideHit` or `slideBlock` on a projectile or throw move, unknown member inside either object, `ticks` outside `1`–`32`, `keepQ8` outside `128`–`255`, or `pushbackHit`/`pushbackBlock` outside `0`–`512` on a slide-configured move
- `launch` on a projectile or throw move, with nonpositive `hitstun`, or combined with an explicit final `knockdown: true`; unknown member inside `launch` or its vectors; missing both `ground` and `air`; vector `x` outside `0`–`2048` or `y` outside `−3072`…`−1024`; `gravity` outside `160`–`384`, `gravityStep` outside `0`–`128`, `bounceY` neither `0` nor in `−1536`…`−768`, `wallSplatTicks` outside `0`–`12`, or both secondary effects enabled
- `moves[].frames` unknown member, or unknown member/fractional number inside `hurtByTick` / `whiffByRecovery` boxes; `hurtByTick` length other than `startup + active + recovery` (or total outside `1`–`600`), empty replacement set (`0` boxes), or `> 8` boxes; `whiffByRecovery` length other than `recovery` (or total outside `1`–`600`) or `> 4` boxes; any `hurtByTick` or `whiffByRecovery` box with `x`/`y` outside `−1024`…`1024` px or `w`/`h` outside `1`–`1024` px

## Shipped roster profiles

The eight playable fighters use the following movement profiles. Walk caps, jump `velocityY` (`-3584`), move timing and move velocity arrays are unchanged. Greybox keeps its legacy profile.

| Fighter | `walkAccelQ8` | `jump.gravity` | `forwardX` / `backX` | `landingTicks` | Dash |
|---|---:|---:|---|---:|---|
| Kestrel | 160 | 256 | 880 / 832 | 3 | Quick |
| Bruno | 120 | 272 | 800 / 768 | 5 | Heavy |
| Ilse | 136 | 248 | 800 / 792 | 4 | Default |
| Rook | 128 | 264 | 824 / 784 | 4 | Heavy |
| Solis | 152 | 256 | 848 / 800 | 3 | Default |
| Vance | 128 | 272 | 816 / 768 | 5 | Heavy |
| Vesper | 152 | 248 | 856 / 832 | 3 | Quick |
| Kuroi | 176 | 264 | 944 / 880 | 2 | Quick |

- Quick dash: forward `[70,100,100,100,95,90,80,65,50,35,20,10]`, back `[80,100,100,95,85,70,55,40,25,10,0,0,0,0]`.
- Heavy dash: forward `[35,65,85,100,100,100,95,90,80,70,60,50,35,25,15,10]`, back `[45,75,95,100,95,90,80,70,60,50,40,30,20,10,0,0,0,0]`.
- All eight use `idleKeepQ8 = 96`, `crouchKeepQ8 = 80`, `attackKeepQ8 = 128` and `landingKeepQ8 = 112`.
- Heavy normals use `slideHit = { "ticks": 20, "keepQ8": 224 }` and `slideBlock = { "ticks": 18, "keepQ8": 216 }`, retaining the authored pushback distances.
- Kestrel `sp_crag_lp` is the pilot launcher: `knockdown` is false, ground launch is `(640, -2048)`, air launch is `(512, -1536)`, gravity is `256` and `gravityStep` is `32`. No shipped move enables floor bounce or wall splat.

### Shipped hurt regions

Idle, both walk directions, crouch and airborne hurt sets split the original body at measured neck and hip heights and add measured arm and, where needed, foot regions. All 83 moves across the 8 playable fighters use measured `hurtByTick` and `whiffByRecovery`. Explicit `invulnerableFrames` wins before any other hurt-region selection, and incoming throw queries use legacy body selection. For other queries in an attack state, a present `hurtByTick` entry wins over legacy frame arrays, while legacy selection applies where `hurtByTick` is absent or `null` (such as startup and late recovery) and outside an attack state using the state hurt sets. Active ticks use head, torso, and exposed-limb regions; the first half of recovery uses head and torso regions, and `whiffByRecovery` adds the protruding limb only during a whiff. Rook `sp_guard_protocol` adds one extra measured leg region on ticks 4 to 11, beside the head, torso, and exposed-limb regions.

| Fighter | Migrated moves | Moves retained on legacy data |
|---|---:|---|
| kestrel | 10 | none |
| bruno | 8 | none |
| ilse | 10 | none |
| rook | 9 | none |
| solis | 12 | none |
| vance | 10 | none |
| vesper | 12 | none |
| kuroi | 12 | none |

### Render-only support-foot correction

`render-bevy` applies two-bone leg IK on `LeftUpLeg`/`LeftLeg`/`LeftFoot` and the right-leg equivalents after `fighter::strip_motion` and `motion::blend`, before transform propagation. It anchors the supporting foot across `[startup-2, startup+2]` with ease-in and ease-out while preserving bone lengths and hips/upper body. The correction never mutates simulation state and is disabled for `greybox`, airborne frames, dashes, reactions, and fallback clips.

### Shipped stage walls

Simulation walls are the stored bounds minus 192 px.

| Stage | Stored `leftBound` / `rightBound` | Simulation walls |
|---|---|---|
| stage1 | 4 / 380 | -188 / 188 |
| stage2 | -16 / 400 | -208 / 208 |
| stage3 | -8 / 392 | -200 / 200 |
| stage4 | -20 / 404 | -212 / 212 |

To roll back a tuning trial, remove the individual optional fields and restore the previous required values, hurt sets or stage bounds.
