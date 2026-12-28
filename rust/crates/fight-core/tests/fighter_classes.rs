//! Overhead guard rule and the class traits promised by the new fighters' `gamePlan` text.

mod common;

use fight_core::{
    CollisionMatchContext, CollisionResolver, CollisionResolving, ContentPaths, FighterDef,
    FighterLoadError, FighterLoader, FighterStateKind, Fixed, GameEventKind, GameSnapshot,
    GuardLevel, MoveDef, MoveHit, MoveInputKind, SHIPPED_FIGHTER_IDS, SimulationBootstrap,
};
use serde_json::{Value, json};

const NEW_FIGHTERS: [&str; 4] = ["solis", "vance", "vesper", "kuroi"];
const CROUCH_GUARDS: [FighterStateKind; 2] =
    [FighterStateKind::Crouch, FighterStateKind::BlockstunCrouch];
const STAND_GUARDS: [FighterStateKind; 2] =
    [FighterStateKind::WalkBack, FighterStateKind::BlockstunStand];

fn load(id: &str) -> FighterDef {
    FighterLoader::load_embedded_fighter(id).unwrap_or_else(|e| panic!("failed to load {id}: {e}"))
}

fn find<'a>(def: &'a FighterDef, id: &str) -> &'a MoveDef {
    def.moves.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("{} has no {id}", def.id))
}

/// Active frame indices on which the move can connect.
fn connecting_frames(m: &MoveDef) -> Vec<i32> {
    if m.hits.is_empty() {
        (0..m.active).collect()
    } else {
        m.hits.iter().map(|h| h.active_frame).collect()
    }
}

/// P1 (`attacker`) is on active frame `frame` of `m`, 40 px from P2 (Kestrel) in state `kind`.
fn attack_snapshot(
    attacker: &FighterDef,
    m: &MoveDef,
    frame: i32,
    kind: FighterStateKind,
) -> (CollisionResolver, GameSnapshot) {
    let defender = load("kestrel");
    let mut snap = SimulationBootstrap::greybox_match(1);
    snap.fighter_ids = vec![attacker.id.clone(), defender.id.clone()];
    snap.fighters[0].position.x = Fixed::from_pixels(-20);
    snap.fighters[1].position.x = Fixed::from_pixels(20);
    snap.fighters[0].kind = FighterStateKind::AttackActive;
    snap.fighters[0].active_move_id = m.id.clone();
    snap.fighters[0].state_tick = m.startup + frame;
    snap.fighters[1].kind = kind;
    let context = CollisionMatchContext {
        fighter_defs: vec![attacker.clone(), defender],
        ..Default::default()
    };
    (CollisionResolver::new(context), snap)
}

/// What `m` does to a defender in `kind`: the event (None = whiff) and the defender's new state.
fn strike(
    attacker: &FighterDef,
    m: &MoveDef,
    frame: i32,
    kind: FighterStateKind,
) -> (Option<GameEventKind>, FighterStateKind) {
    let (mut resolver, mut snap) = attack_snapshot(attacker, m, frame, kind);
    resolver.resolve_hits(&mut snap);
    (snap.events.first().map(|e| e.kind), snap.fighters[1].kind)
}

fn assert_overhead_behaviour(def: &FighterDef, m: &MoveDef) {
    for frame in connecting_frames(m) {
        for kind in CROUCH_GUARDS.into_iter().chain([FighterStateKind::Idle]) {
            assert_eq!(
                strike(def, m, frame, kind),
                (Some(GameEventKind::Hit), FighterStateKind::Hitstun),
                "{} frame {frame} vs {kind:?}",
                m.id
            );
        }
        for kind in STAND_GUARDS {
            let (event, state) = strike(def, m, frame, kind);
            assert!(
                matches!(event, Some(GameEventKind::Block | GameEventKind::Chip)),
                "{} frame {frame} vs {kind:?}: {event:?}",
                m.id
            );
            assert_eq!(state, FighterStateKind::BlockstunStand);
        }
    }
}

/// `Crouch` is both "crouching" and "crouch blocking" here: holding down guards mids and lows.
#[test]
fn gloamfall_hits_crouchers_and_is_only_blocked_standing() {
    let vesper = load("vesper");
    for id in ["sp_gloamfall_lp", "sp_gloamfall_hp"] {
        let m = find(&vesper, id);
        assert_eq!((m.guard_level, m.overhead), (GuardLevel::Mid, true), "{id}");
        assert_overhead_behaviour(&vesper, m);
    }
}

#[test]
fn every_hit_of_a_multi_hit_overhead_follows_the_overhead_rule() {
    let mut vesper = load("vesper");
    let index = vesper.moves.iter().position(|m| m.id == "sp_gloamfall_lp").unwrap();
    vesper.moves[index].hits = [0, 2]
        .map(|active_frame| MoveHit {
            active_frame,
            damage: 40,
            hitstun: 12,
            blockstun: 8,
            hitstop: 4,
            launch: None,
        })
        .to_vec();
    let m = vesper.moves[index].clone();
    assert_overhead_behaviour(&vesper, &m);
}

#[test]
fn only_gloamfall_is_an_overhead() {
    for id in SHIPPED_FIGHTER_IDS.into_iter().chain(["greybox"]) {
        let def = load(id);
        let overheads: Vec<_> =
            def.moves.iter().filter(|m| m.overhead).map(|m| m.id.as_str()).collect();
        let expected: &[&str] =
            if id == "vesper" { &["sp_gloamfall_lp", "sp_gloamfall_hp"] } else { &[] };
        assert_eq!(overheads, expected, "{id}");
    }
}

/// Pins the guard table for every non-overhead strike, so `overhead` cannot leak into it.
#[test]
fn high_mid_and_low_guard_rules_are_unchanged() {
    let mut seen = [0; 3];
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        for m in &def.moves {
            let strikes = m.guard_level != GuardLevel::ThrowAttack
                && !m.overhead
                && m.frames.hit.iter().any(|b| b.w > 0 && b.h > 0);
            if !strikes {
                continue;
            }
            let frame = connecting_frames(m)[0];
            let blocked = |kind| {
                matches!(
                    strike(&def, m, frame, kind).0,
                    Some(GameEventKind::Block | GameEventKind::Chip)
                )
            };
            let result = |kind| strike(&def, m, frame, kind).0;
            assert_eq!(result(FighterStateKind::Idle), Some(GameEventKind::Hit), "{}", m.id);
            for kind in CROUCH_GUARDS {
                match m.guard_level {
                    GuardLevel::High => assert_eq!(result(kind), None, "{} {kind:?}", m.id),
                    _ => assert!(blocked(kind), "{} {kind:?}", m.id),
                }
            }
            for kind in STAND_GUARDS {
                match m.guard_level {
                    GuardLevel::Low => {
                        assert_eq!(result(kind), Some(GameEventKind::Hit), "{} {kind:?}", m.id)
                    }
                    _ => assert!(blocked(kind), "{} {kind:?}", m.id),
                }
            }
            seen[m.guard_level as usize] += 1;
        }
    }
    assert!(seen.iter().all(|&n| n > 0), "high/mid/low coverage: {seen:?}");
}

fn fighter_json(id: &str) -> (Value, Vec<u8>) {
    let dir = ContentPaths::fighter_directory(id, &ContentPaths::repo_root());
    let fighter = std::fs::read(dir.join("fighter.json")).expect("fighter.json");
    let sheet = std::fs::read(dir.join("sheet.json")).expect("sheet.json");
    (serde_json::from_slice(&fighter).expect("json"), sheet)
}

#[test]
fn loader_accepts_overhead_only_on_non_projectile_mids() {
    let load_edited = |fighter: &str, move_id: &str, fields: Value| {
        let (mut json, sheet) = fighter_json(fighter);
        let moves = json["moves"].as_array_mut().unwrap();
        let m = moves.iter_mut().find(|m| m["id"] == move_id).unwrap();
        for (k, v) in fields.as_object().unwrap() {
            m[k] = v.clone();
        }
        FighterLoader::load_fighter_from_slices(&serde_json::to_vec(&json).unwrap(), &sheet, None)
    };
    let id = "sp_gloamfall_lp";
    for guard in ["high", "low", "throw"] {
        assert_eq!(
            load_edited("vesper", id, json!({ "guard": guard })),
            Err(FighterLoadError::OverheadNonMid(id.to_string())),
            "{guard}"
        );
        // `false` is the same as leaving the field out, so it is fine with any guard.
        if guard != "throw" {
            let ok = load_edited("vesper", id, json!({ "guard": guard, "overhead": false }));
            assert!(!find(&ok.expect(guard), id).overhead);
        }
    }
    assert_eq!(
        load_edited("solis", "sp_sunflare_lp", json!({ "overhead": true })),
        Err(FighterLoadError::OverheadProjectile("sp_sunflare_lp".to_string()))
    );
    assert!(matches!(
        load_edited("vesper", id, json!({ "overhead": "yes" })),
        Err(FighterLoadError::DecodeFailed(_))
    ));
}

/// Altitude in Q8 (negative = up) on each tick of a move.
fn altitudes(m: &MoveDef) -> Vec<i32> {
    m.velocities
        .iter()
        .scan(0, |y, v| {
            *y = (*y + v.y).min(0);
            Some(*y)
        })
        .collect()
}

#[test]
fn hopping_specials_clear_every_low_in_the_roster() {
    let defs = SHIPPED_FIGHTER_IDS.map(load);
    for (fighter, id) in [
        ("vesper", "sp_gloamfall_lp"),
        ("vesper", "sp_gloamfall_hp"),
        ("vance", "sp_vault_lk"),
        ("vance", "sp_vault_hk"),
    ] {
        let hopper = load(fighter);
        let hop = find(&hopper, id);
        let mut lows = 0;
        for attacker in &defs {
            for low in attacker.moves.iter().filter(|m| m.guard_level == GuardLevel::Low) {
                lows += 1;
                let frame = connecting_frames(low)[0];
                let cleared = |tick: usize, y: i32| {
                    let (mut resolver, mut snap) =
                        attack_snapshot(attacker, low, frame, FighterStateKind::AttackStartup);
                    resolver.context.fighter_defs[1] = hopper.clone();
                    snap.fighter_ids[1] = hopper.id.clone();
                    snap.fighters[1].active_move_id = hop.id.clone();
                    snap.fighters[1].state_tick = tick as i32;
                    snap.fighters[1].position.y = Fixed::new(y);
                    resolver.resolve_hits(&mut snap);
                    snap.events.is_empty()
                };
                assert!(!cleared(0, 0), "{} must hit {id} on the ground", low.id);
                let ticks = altitudes(hop)
                    .into_iter()
                    .take(hop.startup as usize)
                    .enumerate()
                    .filter(|&(t, y)| cleared(t, y))
                    .count();
                assert!(ticks >= 3, "{id} clears {} for only {ticks} ticks", low.id);
            }
        }
        assert!(lows >= 4, "expected Kestrel's and Vesper's lows, saw {lows}");
    }
}

/// Average speed in Q8 px/tick over the whole move; positive is forward.
fn average_speed(m: &MoveDef) -> i32 {
    m.velocities.iter().map(|v| v.x).sum::<i32>() / (m.startup + m.active + m.recovery).max(1)
}

#[test]
fn kuroi_is_the_fastest_and_frailest_fighter() {
    let kuroi = load("kuroi");
    let fwd = average_speed(find(&kuroi, "sp_ghostwire_lk"));
    let back = average_speed(find(&kuroi, "sp_ghostwire_hk"));
    for id in SHIPPED_FIGHTER_IDS.into_iter().filter(|id| *id != "kuroi") {
        let other = load(id);
        assert!(kuroi.walk_forward > other.walk_forward, "{id} walk forward");
        assert!(kuroi.walk_back > other.walk_back, "{id} walk back");
        assert!(kuroi.health < other.health, "{id} health");
        // The universal dash scales with walk speed; every travelling move is slower as well.
        for m in &other.moves {
            assert!(fwd > average_speed(m), "{id} {} outruns Ghostwire Dash", m.id);
            assert!(back < average_speed(m), "{id} {} out-retreats Ghostwire Dash", m.id);
        }
    }
}

fn normal<'a>(def: &'a FighterDef, button: &str) -> &'a MoveDef {
    let m = find(def, &def.moves.iter().find(|m| m.id.ends_with(&format!("norm_{button}"))).unwrap().id);
    assert_eq!(m.input_kind, MoveInputKind::Normal);
    m
}

/// Farthest hitbox edge from the fighter's own anchor, in px.
fn hitbox_reach(m: &MoveDef) -> i32 {
    m.frames.hit.iter().map(|b| b.x + b.w).max().unwrap_or(0)
}

/// Farthest point the move can hit, in Q8 px from where the attacker stood when it started.
fn strike_range(m: &MoveDef) -> i32 {
    connecting_frames(m)
        .into_iter()
        .map(|i| {
            let travelled: i32 =
                m.velocities.iter().take((m.startup + i + 1) as usize).map(|v| v.x).sum();
            let b = m.frames.hit[i as usize];
            travelled + (b.x + b.w) * Fixed::SCALE
        })
        .max()
        .unwrap_or(0)
}

#[test]
fn vance_out_reaches_the_new_fighters_but_starts_slower_than_solis() {
    let (vance, solis) = (load("vance"), load("solis"));
    for id in ["solis", "vesper", "kuroi"] {
        let other = load(id);
        for button in ["lp", "hp", "hk"] {
            let (v, o) = (normal(&vance, button), normal(&other, button));
            assert!(hitbox_reach(v) > hitbox_reach(o), "{button} hitbox vs {id}");
        }
        assert!(hitbox_reach(normal(&vance, "lk")) >= hitbox_reach(normal(&other, "lk")), "{id}");
    }
    for button in ["lp", "hp", "lk", "hk"] {
        assert!(normal(&vance, button).startup > normal(&solis, button).startup, "{button}");
    }
}

/// The gamePlan claim: LP, HP and HK each strike from farther away than any other fighter's
/// version of that button, and the two heavies beat every normal in the game.
#[test]
fn vance_punches_and_heavy_kick_out_range_the_roster() {
    let vance = load("vance");
    for id in SHIPPED_FIGHTER_IDS.into_iter().filter(|id| *id != "vance") {
        let other = load(id);
        for button in ["lp", "hp", "hk"] {
            let (v, o) = (
                strike_range(normal(&vance, button)),
                strike_range(normal(&other, button)),
            );
            assert!(v > o, "{button}: vance {v} vs {id} {o}");
            if button != "lp" {
                for any in ["lp", "hp", "lk", "hk"] {
                    assert!(v > strike_range(normal(&other, any)), "{button} vs {id} {any}");
                }
            }
        }
    }
}

#[test]
fn new_fighters_have_their_designed_health() {
    assert_eq!(NEW_FIGHTERS.map(|id| load(id).health), [1000, 1020, 920, 860]);
}

/// Header-level check (no image dependency): both costumes are RGBA PNGs covering every frame.
#[test]
fn shipped_sprite_sheets_are_rgba_pngs_that_cover_every_frame() {
    for id in SHIPPED_FIGHTER_IDS {
        let dir = ContentPaths::fighter_directory(id, &ContentPaths::repo_root());
        let sheet: Value = serde_json::from_slice(&fighter_json(id).1).expect("sheet json");
        let extent = |pos: &str, len: &str| {
            let frames = sheet["frames"].as_array().unwrap();
            frames.iter().map(|f| f[pos].as_u64().unwrap() + f[len].as_u64().unwrap()).max()
        };
        for name in [format!("{id}.png"), format!("{id}_alt.png")] {
            let png = std::fs::read(dir.join(&name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(png.len() > 10_000, "{name} is only {} bytes", png.len());
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "{name}");
            let be = |at: usize| u64::from(u32::from_be_bytes(png[at..at + 4].try_into().unwrap()));
            assert_eq!((png[24], png[25]), (8, 6), "{name} must be 8-bit RGBA");
            assert!(Some(be(16)) >= extent("x", "w") && Some(be(20)) >= extent("y", "h"), "{name}");
        }
    }
}

#[test]
fn wp4_launch_per_hit_mapping() {
    use fight_core::{DEFAULT_LAUNCH_GRAVITY_STEP, LaunchProfile, LaunchVector};

    let (base_json, sheet) = fighter_json("solis");
    let load_with = |final_hit_launch: Option<Value>| -> FighterDef {
        let mut json = base_json.clone();
        let moves = json["moves"].as_array_mut().unwrap();
        let m = moves.iter_mut().find(|m| m["id"] == "super_zenith").unwrap();
        m["knockdown"] = json!(false);
        m["launch"] = json!({
            "ground": {"x": 384, "y": -1792},
            "air": {"x": 512, "y": -1536},
            "gravity": 256,
            "gravityStep": 48,
            "bounceY": -1024
        });
        let hits = m["hits"].as_array_mut().unwrap();
        hits[0]["launch"] = json!({
            "ground": {"x": 640, "y": -2048},
            "wallSplatTicks": 8
        });
        if let Some(final_launch) = final_hit_launch {
            hits[4]["launch"] = final_launch;
        }
        FighterLoader::load_fighter_from_slices(
            &serde_json::to_vec(&json).unwrap(),
            &sheet,
            None,
        )
        .expect("load solis with per-hit launch")
    };

    let expected_move = LaunchProfile {
        ground: Some(LaunchVector { x: 384, y: -1792 }),
        air: Some(LaunchVector { x: 512, y: -1536 }),
        gravity: Some(256),
        gravity_step: 48,
        bounce_y: -1024,
        wall_splat_ticks: 0,
    };
    let expected_hit0 = LaunchProfile {
        ground: Some(LaunchVector { x: 640, y: -2048 }),
        air: None,
        gravity: None,
        gravity_step: DEFAULT_LAUNCH_GRAVITY_STEP,
        bounce_y: 0,
        wall_splat_ticks: 8,
    };

    // Variant A: earlier hit overrides in full, middle hits get None, final hit inherits move launch.
    let solis_a = load_with(None);
    let zenith_a = find(&solis_a, "super_zenith");
    assert_eq!(zenith_a.launch, Some(expected_move));
    assert_eq!(zenith_a.hits[0].launch, Some(expected_hit0));
    assert_eq!(zenith_a.hits[1].launch, None);
    assert_eq!(zenith_a.hits[4].launch, None);
    assert_eq!(zenith_a.launch_for_hit(0), Some(expected_hit0));
    assert_eq!(zenith_a.launch_for_hit(2), None);
    assert_eq!(zenith_a.launch_for_hit(10), Some(expected_move));

    // Resolve hit 0 grounded -> uses hit 0 profile (full replacement: wallSplatTicks=8, bounceY=0).
    let (mut resolver, mut snap) =
        attack_snapshot(&solis_a, zenith_a, 0, FighterStateKind::Idle);
    resolver.resolve_hits(&mut snap);
    assert!(snap.fighters[1].launch_active);
    assert_eq!(snap.fighters[1].velocity.x.raw, 640);
    assert_eq!(snap.fighters[1].velocity.y.raw, -2048);
    assert_eq!(snap.fighters[1].wall_splat_ticks, 8);
    assert_eq!(snap.fighters[1].bounce_y, 0);

    // Resolve hit 0 airborne -> does NOT inherit move-level air vector; falls back to legacy reaction.
    let (mut resolver, mut snap) =
        attack_snapshot(&solis_a, zenith_a, 0, FighterStateKind::Airborne);
    snap.fighters[1].position.y = Fixed::from_pixels(-40);
    resolver.resolve_hits(&mut snap);
    assert_eq!(snap.events.first().map(|e| e.kind), Some(GameEventKind::Hit));
    assert!(!snap.fighters[1].launch_active);

    // Resolve non-final hit 2 grounded -> move-level launch applies on final hits only.
    let (mut resolver, mut snap) =
        attack_snapshot(&solis_a, zenith_a, 2, FighterStateKind::Idle);
    resolver.resolve_hits(&mut snap);
    assert_eq!(snap.events.first().map(|e| e.kind), Some(GameEventKind::Hit));
    assert!(!snap.fighters[1].launch_active);

    // Resolve final hit 10 grounded -> inherits move-level launch.
    let (mut resolver, mut snap) =
        attack_snapshot(&solis_a, zenith_a, 10, FighterStateKind::Idle);
    resolver.resolve_hits(&mut snap);
    assert!(snap.fighters[1].launch_active);
    assert_eq!(snap.fighters[1].velocity.x.raw, 384);
    assert_eq!(snap.fighters[1].velocity.y.raw, -1792);
    assert_eq!(snap.fighters[1].launch_gravity, 256);
    assert_eq!(snap.fighters[1].bounce_y, -1024);

    // Variant B: final hit per-hit launch replaces move-level launch in full (air-only).
    let solis_b = load_with(Some(json!({
        "air": {"x": 768, "y": -2560},
        "gravity": 320
    })));
    let zenith_b = find(&solis_b, "super_zenith");
    let expected_hit4 = LaunchProfile {
        ground: None,
        air: Some(LaunchVector { x: 768, y: -2560 }),
        gravity: Some(320),
        gravity_step: DEFAULT_LAUNCH_GRAVITY_STEP,
        bounce_y: 0,
        wall_splat_ticks: 0,
    };
    assert_eq!(zenith_b.hits[4].launch, Some(expected_hit4));
    assert_eq!(zenith_b.launch_for_hit(10), Some(expected_hit4));

    // Grounded final hit has no ground vector in the replacing profile -> no launch.
    let (mut resolver, mut snap) =
        attack_snapshot(&solis_b, zenith_b, 10, FighterStateKind::Idle);
    resolver.resolve_hits(&mut snap);
    assert_eq!(snap.events.first().map(|e| e.kind), Some(GameEventKind::Hit));
    assert!(!snap.fighters[1].launch_active);

    // Airborne final hit uses the replacing profile with bounce_y=0 and gravity=320.
    let (mut resolver, mut snap) =
        attack_snapshot(&solis_b, zenith_b, 10, FighterStateKind::Airborne);
    snap.fighters[1].position.y = Fixed::from_pixels(-40);
    resolver.resolve_hits(&mut snap);
    assert!(snap.fighters[1].launch_active);
    assert_eq!(snap.fighters[1].velocity.x.raw, 768);
    assert_eq!(snap.fighters[1].velocity.y.raw, -2560);
    assert_eq!(snap.fighters[1].launch_gravity, 320);
    assert_eq!(snap.fighters[1].bounce_y, 0);
}

#[test]
fn wp6_multi_box_preserves_high_crouch_low_counter_and_air_normal_rules() {
    use fight_core::{Hitbox, HurtboxQueryKind, HurtboxSelector, MovePhaseMath};

    // 1. High attack still whiffs over crouching defender; low attack still requires crouching block.
    let kestrel = load("kestrel");
    let high = kestrel
        .moves
        .iter()
        .find(|m| m.guard_level == GuardLevel::High)
        .expect("kestrel has a high move");
    let (mut resolver, mut snap) = attack_snapshot(&kestrel, high, 0, FighterStateKind::Crouch);
    resolver.resolve_hits(&mut snap);
    assert!(snap.events.is_empty(), "high attack must still whiff over crouching defender");

    let low = kestrel.moves.iter().find(|m| m.guard_level == GuardLevel::Low).unwrap();
    let (mut resolver, mut snap) = attack_snapshot(&kestrel, low, 0, FighterStateKind::WalkBack);
    resolver.resolve_hits(&mut snap);
    assert_eq!(snap.events.first().map(|e| e.kind), Some(GameEventKind::Hit), "low beats standing guard");

    // 2. Counter stance with multi-box hurtByTick still triggers counter follow-up when struck.
    let mut rook = load("rook");
    let guard_idx = rook.moves.iter().position(|m| m.id == "sp_guard_protocol").unwrap();
    let counter_start = rook.moves[guard_idx].counter.as_ref().unwrap().start_tick;
    let total = MovePhaseMath::total_frames(&rook.moves[guard_idx]) as usize;
    rook.moves[guard_idx].frames.hurt_by_tick = Some(vec![
        Some(vec![Hitbox::new(-12, -92, 24, 24), Hitbox::new(-18, -68, 36, 48)]);
        total
    ]);
    let (mut resolver, mut snap) =
        attack_snapshot(&kestrel, high, 0, FighterStateKind::AttackStartup);
    resolver.context.fighter_defs[1] = rook.clone();
    snap.fighter_ids[1] = rook.id.clone();
    snap.fighters[1].active_move_id = "sp_guard_protocol".into();
    snap.fighters[1].state_tick = counter_start;
    resolver.resolve_hits(&mut snap);
    assert!(
        snap.events.iter().any(|e| e.kind == GameEventKind::Hit && e.attacker == fight_core::PlayerSlot::P2),
        "counter follow-up triggers through multi-box hurtByTick"
    );

    // 3. Held air recovery holds the last whiff box.
    let mut air_def = load("kestrel");
    let hp_idx = air_def.moves.iter().position(|m| m.id == "norm_hp").unwrap();
    let hp_rec = air_def.moves[hp_idx].recovery as usize;
    let last_whiff = Hitbox::new(28, -58, 22, 16);
    let mut whiff_arr = vec![vec![Hitbox::new(40, -60, 20, 14)]; hp_rec];
    whiff_arr[hp_rec - 1] = vec![last_whiff];
    air_def.moves[hp_idx].frames.whiff_by_recovery = Some(whiff_arr);
    let total_hp = MovePhaseMath::total_frames(&air_def.moves[hp_idx]);

    let air_f = fight_core::FighterState {
        kind: FighterStateKind::AttackRecovery,
        position: fight_core::Vec2::new(Fixed::ZERO, Fixed::from_pixels(-40)),
        active_move_id: "norm_hp".into(),
        state_tick: total_hp - 1,
        attack_contact: false,
        ..Default::default()
    };
    let sel = HurtboxSelector::select(&air_f, &air_def, total_hp - 1, false, HurtboxQueryKind::Strike);
    assert_eq!(sel.whiff_extras, vec![last_whiff]);
    let held = HurtboxSelector::select(&air_f, &air_def, total_hp + 4, false, HurtboxQueryKind::Strike);
    assert_eq!(held.whiff_extras, vec![last_whiff], "held air recovery holds last sample");
}

#[test]
fn wp8_air_normal_drop_overlaps_multi_box_hurtboxes() {
    use fight_core::{BoxMath, Hitbox, HurtboxQueryKind, HurtboxSelector, MovePhaseMath};

    // Attacker at y=-40 with hitbox y=-60, h=10: original world y [-100, -90).
    // The +34 px air-normal drop extends it to world y [-100, -56).
    let head = Hitbox::new(-8, -88, 8, 12);
    let torso = Hitbox::new(4, -76, 8, 16);
    let below = Hitbox::new(-8, -56, 20, 10);
    let gap = Hitbox::new(60, -88, 8, 28);

    for facing_right in [true, false] {
        let run = |regions: Vec<Hitbox>, kind: MoveInputKind, airborne: bool, immune: bool| {
            let mut attacker = load("bruno");
            let ai = attacker
                .moves
                .iter()
                .position(|m| m.id == "norm_lp")
                .unwrap();
            attacker.moves[ai].input_kind = kind;
            attacker.moves[ai].guard_level = GuardLevel::Mid;
            // Keep the same world hitbox for the grounded control.
            attacker.moves[ai].frames.hit[0] =
                Hitbox::new(10, if airborne { -60 } else { -100 }, 40, 10);
            let attack = attacker.moves[ai].clone();

            let mut defender = load("kestrel");
            let di = defender
                .moves
                .iter()
                .position(|m| m.id == "norm_hp")
                .unwrap();
            let dm = &mut defender.moves[di];
            let total = MovePhaseMath::total_frames(dm) as usize;
            let dtick = dm.startup;
            dm.frames.hurt = vec![Hitbox::new(300, -10, 4, 4); dm.active as usize];
            dm.frames.hurt_by_tick = Some(vec![Some(regions.clone()); total]);
            dm.frames.whiff_by_recovery = None;
            dm.invulnerable_frames = if immune { vec![dtick] } else { Vec::new() };
            dm.counter = None;
            dm.armor_hits = 0;
            // Only the attacker strikes in this direct resolver test.
            dm.frames.hit = vec![Hitbox::new(0, 0, 0, 0); dm.frames.hit.len()];

            let (mut resolver, mut snap) =
                attack_snapshot(&attacker, &attack, 0, FighterStateKind::AttackActive);
            resolver.context.fighter_defs[1] = defender.clone();
            snap.fighter_ids[1] = defender.id.clone();
            let dir = if facing_right { 1 } else { -1 };
            snap.fighters[0].position.x = Fixed::from_pixels(-20 * dir);
            snap.fighters[0].position.y = Fixed::from_pixels(if airborne { -40 } else { 0 });
            snap.fighters[0].facing_right = facing_right;
            snap.fighters[1].position.x = Fixed::from_pixels(10 * dir);
            snap.fighters[1].position.y = Fixed::ZERO;
            snap.fighters[1].facing_right = facing_right;
            snap.fighters[1].active_move_id = "norm_hp".into();
            snap.fighters[1].state_tick = dtick;
            snap.fighters[1].health = defender.health;

            let selected = HurtboxSelector::select(
                &snap.fighters[1],
                &defender,
                dtick,
                false,
                HurtboxQueryKind::Strike,
            );
            if immune {
                assert!(selected.all().is_empty());
            } else {
                assert_eq!(selected.all(), regions);
            }
            let original = BoxMath::world_box(
                snap.fighters[0].position.x.raw,
                snap.fighters[0].position.y.raw,
                attack.frames.hit[0],
                facing_right,
            );
            let dropped = BoxMath::world_box(
                snap.fighters[0].position.x.raw,
                snap.fighters[0].position.y.raw,
                Hitbox {
                    h: attack.frames.hit[0].h + 34,
                    ..attack.frames.hit[0]
                },
                facing_right,
            );
            let original_overlaps = regions
                .iter()
                .filter(|&&b| {
                    original.overlaps(&BoxMath::world_box(
                        snap.fighters[1].position.x.raw,
                        0,
                        b,
                        facing_right,
                    ))
                })
                .count();
            let dropped_overlaps = regions
                .iter()
                .filter(|&&b| {
                    dropped.overlaps(&BoxMath::world_box(
                        snap.fighters[1].position.x.raw,
                        0,
                        b,
                        facing_right,
                    ))
                })
                .count();
            resolver.resolve_hits(&mut snap);
            let hits = snap
                .events
                .iter()
                .filter(|e| e.kind == GameEventKind::Hit)
                .count();
            (
                hits,
                defender.health - snap.fighters[1].health,
                original_overlaps,
                dropped_overlaps,
                attack.damage,
            )
        };

        let (hits, damage, original, dropped, expected) =
            run(vec![head, torso], MoveInputKind::Normal, true, false);
        assert_eq!(
            original, 0,
            "facing_right={facing_right}: original box must miss"
        );
        assert_eq!(
            dropped, 2,
            "facing_right={facing_right}: dropped box overlaps both regions"
        );
        assert_eq!(
            hits, 1,
            "facing_right={facing_right}: two regions produce one hit"
        );
        // The defender is in an active move, so this is a single counter hit.
        let counter_damage = expected * 120 / 100;
        assert_eq!(
            damage, counter_damage,
            "facing_right={facing_right}: damage applies once"
        );

        for region in [head, torso] {
            let (hits, single_damage, original, dropped, _) =
                run(vec![region], MoveInputKind::Normal, true, false);
            assert_eq!((hits, original, dropped), (1, 0, 1));
            assert_eq!(single_damage, damage, "one region and two regions deal equal damage");
        }
        // A special in the air and a grounded normal do not receive the drop.
        assert_eq!(
            run(vec![head, torso], MoveInputKind::Special, true, false).0,
            0
        );
        assert_eq!(
            run(vec![head, torso], MoveInputKind::Normal, false, false).0,
            0
        );
        // Touching the lower edge and missing horizontally do not connect.
        assert_eq!(
            run(vec![below, gap], MoveInputKind::Normal, true, false).0,
            0
        );
        // Explicit invulnerability still wins.
        assert_eq!(
            run(vec![head, torso], MoveInputKind::Normal, true, true).0,
            0
        );
    }
}

#[test]
fn polish_counter_and_evasion_moves_keep_rules_with_measured_hurt_regions() {
    let rook = load("rook");
    let guard_protocol = find(&rook, "sp_guard_protocol");
    assert!(
        guard_protocol.counter.is_some(),
        "rook sp_guard_protocol must keep its counter rule"
    );
    assert!(
        guard_protocol.frames.hurt_by_tick.as_ref().is_some_and(|v| !v.is_empty()),
        "rook sp_guard_protocol must have measured hurt_by_tick"
    );
    assert!(
        guard_protocol.frames.whiff_by_recovery.as_ref().is_some_and(|v| !v.is_empty()),
        "rook sp_guard_protocol must have measured whiff_by_recovery"
    );

    let ilse = load("ilse");
    let kuroi = load("kuroi");
    let vesper = load("vesper");
    let fighters = [(&ilse.id, &ilse), (&kuroi.id, &kuroi), (&vesper.id, &vesper)];

    let evasion_cases: &[(&str, &str, Option<&[i32]>)] = &[
        ("ilse", "sp_vesper_lk", None),
        ("ilse", "sp_vesper_hk", None),
        ("kuroi", "sp_ghostwire_lk", Some(&[1, 2, 3])),
        ("kuroi", "sp_ghostwire_hk", Some(&[1, 2, 3])),
        ("vesper", "sp_hollow_lk", Some(&[2, 3, 4, 5, 6])),
        ("vesper", "sp_hollow_hk", Some(&[2, 3, 4, 5, 6])),
    ];

    for &(fighter_id, move_id, expected_invuln) in evasion_cases {
        let def = fighters
            .iter()
            .find(|(id, _)| id.as_str() == fighter_id)
            .map(|(_, d)| *d)
            .unwrap();
        let m = find(def, move_id);
        assert!(
            m.frames.hurt_by_tick.as_ref().is_some_and(|v| !v.is_empty()),
            "{fighter_id} {move_id} must have measured hurt_by_tick"
        );
        assert!(
            m.frames.whiff_by_recovery.as_ref().is_some_and(|v| !v.is_empty()),
            "{fighter_id} {move_id} must have measured whiff_by_recovery"
        );
        assert!(
            m.frames.hit.iter().all(|b| b.w <= 0 || b.h <= 0),
            "{fighter_id} {move_id} must keep frames.hit zero-area"
        );
        if let Some(expected) = expected_invuln {
            assert_eq!(
                m.invulnerable_frames.as_slice(),
                expected,
                "{fighter_id} {move_id} must keep invulnerable_frames"
            );
        }
    }
}

#[test]
fn polish_fix1_low_strikes_counter_sp_guard_protocol_and_evasion_keeps_invuln() {
    use fight_core::{Direction, HurtboxQueryKind, HurtboxSelector, InputFrame};

    fn pad(stick: u8, buttons: u8) -> InputFrame {
        InputFrame::new(Direction::from_raw(stick as i8).unwrap_or_default(), buttons)
    }
    let neutral = pad(0, 0);
    const LP: u8 = 1;
    const LK: u8 = 4;
    const HK: u8 = 8;

    let rook = common::load("rook");
    let guard = find(&rook, "sp_guard_protocol");
    let counter = guard.counter.as_ref().expect("counter rule");

    for (attacker_id, move_id, button) in [
        ("kestrel", "sp_rime_lk", LK),
        ("kestrel", "sp_rime_hk", HK),
        ("vesper", "sp_undertow_lk", LK),
        ("vesper", "sp_undertow_hk", HK),
    ] {
        let attacker = common::load(attacker_id);
        let low = find(&attacker, move_id);
        assert!(
            !low.frames.hit.is_empty(),
            "{attacker_id} {move_id} has no hitboxes"
        );
        for t in 4..=11 {
            let regions = guard.frames.hurt_by_tick.as_ref().unwrap()[t as usize]
                .as_ref()
                .unwrap_or_else(|| panic!("sp_guard_protocol tick {t} has no hurt regions"));
            for (box_idx, strike) in low.frames.hit.iter().enumerate() {
                let overlaps = regions.iter().any(|region| {
                    strike.y < region.y + region.h && region.y < strike.y + strike.h
                });
                assert!(
                    overlaps,
                    "{attacker_id} {move_id} hitbox {box_idx} does not vertically overlap sp_guard_protocol on tick {t}"
                );
            }
        }

        let mut triggered = false;
        for delay in 0..24 {
            let (mut sim, mut snap) = common::roster_match(&rook, &attacker, 1);
            snap.fighters[0].position.x = fight_core::Fixed::from_pixels(-22);
            snap.fighters[1].position.x = fight_core::Fixed::from_pixels(22);
            let rook_motion = [(2, 0), (1, 0), (4, LP)];
            let low_motion = [(2, 0), (1, 0), (4, button)];
            let mut saw_low_move = false;
            let mut saw_counter = false;
            let mut contact_tick = None;
            for step in 0..80 {
                let p1 = if step < rook_motion.len() {
                    pad(rook_motion[step].0, rook_motion[step].1)
                } else {
                    neutral
                };
                let p2 = if step >= delay && step < delay + low_motion.len() {
                    pad(low_motion[step - delay].0, low_motion[step - delay].1)
                } else {
                    neutral
                };
                let before_rook_tick = snap.fighters[0].state_tick;
                let before_rook_move = snap.fighters[0].active_move_id.clone();
                if snap.fighters[1].active_move_id == move_id {
                    saw_low_move = true;
                }
                sim.step(&[p1, p2], &mut snap);
                if snap.fighters[1].active_move_id == move_id {
                    saw_low_move = true;
                }
                if before_rook_move == "sp_guard_protocol"
                    && snap.fighters[0].active_move_id == "rook_norm_hp"
                    && saw_low_move
                {
                    saw_counter = true;
                    contact_tick = Some(before_rook_tick);
                    break;
                }
            }
            if saw_counter {
                assert!(
                    saw_low_move,
                    "{attacker_id} {move_id} did not start before sp_guard_protocol counter"
                );
                let tick = contact_tick.unwrap();
                assert!(
                    tick >= counter.start_tick && tick < counter.end_tick,
                    "{attacker_id} {move_id} counter outside window at rook tick {tick}"
                );
                assert_eq!(snap.fighters[0].health, rook.health, "{attacker_id} {move_id} damaged rook");
                triggered = true;
                break;
            }
        }
        assert!(triggered, "{attacker_id} {move_id} did not trigger the sp_guard_protocol counter");

        let mut early_ticks = Vec::new();
        let rook_motion = [(2, 0), (1, 0), (4, LP)];
        let low_motion = [(2, 0), (1, 0), (4, button)];
        for lead in 0..16i32 {
            for dist in (14..40).step_by(4) {
                let (mut sim, mut snap) = common::roster_match(&rook, &attacker, 1);
                snap.fighters[0].position.x = fight_core::Fixed::from_pixels(-dist);
                snap.fighters[1].position.x = fight_core::Fixed::from_pixels(dist);
                for step in 0..60i32 {
                    let rook_idx = step - lead;
                    let p1 = if (0..3).contains(&rook_idx) {
                        pad(rook_motion[rook_idx as usize].0, rook_motion[rook_idx as usize].1)
                    } else {
                        neutral
                    };
                    let p2 = if (0..3).contains(&step) {
                        pad(low_motion[step as usize].0, low_motion[step as usize].1)
                    } else {
                        neutral
                    };
                    let before_rook_tick = snap.fighters[0].state_tick;
                    let before_rook_move = snap.fighters[0].active_move_id.clone();
                    let before_attacker_move = snap.fighters[1].active_move_id.clone();
                    sim.step(&[p1, p2], &mut snap);
                    if before_rook_move == "sp_guard_protocol"
                        && before_attacker_move == move_id
                        && snap.fighters[0].active_move_id == "rook_norm_hp"
                    {
                        assert!(
                            before_rook_tick >= counter.start_tick
                                && before_rook_tick < counter.end_tick,
                            "{attacker_id} {move_id} counter outside window at rook tick {before_rook_tick}"
                        );
                        early_ticks.push(before_rook_tick);
                        break;
                    }
                }
            }
        }
        assert!(
            early_ticks.iter().any(|&t| (4..=6).contains(&t)),
            "{attacker_id} {move_id} did not trigger sp_guard_protocol counter on rook ticks 4..=6 (ticks: {early_ticks:?})"
        );
    }

    for (fighter_id, move_id, button, invuln) in [
        ("ilse", "sp_vesper_lk", LK, &[][..]),
        ("ilse", "sp_vesper_hk", HK, &[][..]),
        ("kuroi", "sp_ghostwire_lk", LK, &[1, 2, 3][..]),
        ("kuroi", "sp_ghostwire_hk", HK, &[1, 2, 3][..]),
        ("vesper", "sp_hollow_lk", LK, &[2, 3, 4, 5, 6][..]),
        ("vesper", "sp_hollow_hk", HK, &[2, 3, 4, 5, 6][..]),
    ] {
        let def = common::load(fighter_id);
        let m = find(&def, move_id);
        assert_eq!(m.invulnerable_frames.as_slice(), invuln, "{fighter_id} {move_id} invulnerable_frames");
        let (mut sim, mut snap) = common::roster_match(&def, &def, 1);
        let motion = [(2, 0), (1, 0), (4, button)];
        let mut started = false;
        let mut seen = vec![false; invuln.len()];
        for step in 0..40 {
            let p1 = if step < motion.len() {
                pad(motion[step].0, motion[step].1)
            } else {
                neutral
            };
            sim.step(&[p1, neutral], &mut snap);
            if snap.fighters[0].active_move_id == move_id {
                started = true;
                let tick = snap.fighters[0].state_tick;
                if let Some(i) = invuln.iter().position(|&t| t == tick) {
                    let sel = HurtboxSelector::select(
                        &snap.fighters[0],
                        &def,
                        tick,
                        snap.fighters[0].attack_contact,
                        HurtboxQueryKind::Strike,
                    );
                    assert!(
                        sel.explicitly_invulnerable && sel.all().is_empty(),
                        "{fighter_id} {move_id} tick {tick} lost invulnerability"
                    );
                    seen[i] = true;
                }
            }
        }
        assert!(started, "{fighter_id} {move_id} did not start");
        assert!(seen.iter().all(|&v| v), "{fighter_id} {move_id} missed invulnerable ticks {seen:?}");
    }
}
