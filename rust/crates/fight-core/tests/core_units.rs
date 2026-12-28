mod common;

use common::{load, roster_match, roster_match_on_stage, roster_match_with_bounds};
use fight_core::{
    Button, ContentPaths, Direction, FighterLoader, Fixed, Hitbox, InputFrame, InputRingBuffer,
    MotionMatcher, MotionPattern, MoveInputKind, PostMatchSettle, RosterCommandTable,
    SHIPPED_FIGHTER_IDS, SeededRNG, Simulation, SimulationBootstrap, SnapshotInvariants,
    FacingInput, FighterStateKind as Kind, GameEventKind, GameSnapshot, StageBounds,
    StageBoundsError, StageBoundsLoader, StateHash,
};

struct Expected {
    id: &'static str,
    health: i32,
    specials: &'static [&'static str],
    super_move: &'static str,
    throw: &'static str,
}

const EXPECTED_ROSTER: [Expected; 8] = [
    Expected {
        id: "kestrel",
        health: 900,
        specials: &["sp_rime_lk", "sp_rime_hk", "sp_crag_lp", "sp_crag_hp"],
        super_move: "super_whiteout",
        throw: "throw_lp_lk",
    },
    Expected {
        id: "bruno",
        health: 1150,
        specials: &["sp_forge_quake", "sp_bellows"],
        super_move: "super_anvil",
        throw: "throw_lp_lk",
    },
    Expected {
        id: "ilse",
        health: 950,
        specials: &["sp_prayer_lp", "sp_prayer_hp", "sp_vesper_lk", "sp_vesper_hk"],
        super_move: "super_rosary",
        throw: "ilse_throw_lp_lk",
    },
    Expected {
        id: "rook",
        health: 1000,
        specials: &["sp_rocket_lp", "sp_rocket_hp", "sp_guard_protocol"],
        super_move: "super_overclock",
        throw: "rook_throw_lp_lk",
    },
    Expected {
        id: "solis",
        health: 1000,
        specials: &[
            "sp_sunflare_lp",
            "sp_sunflare_hp",
            "sp_dawnbreak_lp",
            "sp_dawnbreak_hp",
            "sp_corona_kick_lk",
            "sp_corona_kick_hk",
        ],
        super_move: "super_zenith",
        throw: "solis_throw_lp_lk",
    },
    Expected {
        id: "vance",
        health: 1020,
        specials: &["sp_crescent_lp", "sp_crescent_hp", "sp_vault_lk", "sp_vault_hk"],
        super_move: "super_horizon",
        throw: "vance_throw_lp_lk",
    },
    Expected {
        id: "vesper",
        health: 920,
        specials: &[
            "sp_gloamfall_lp",
            "sp_gloamfall_hp",
            "sp_undertow_lk",
            "sp_undertow_hk",
            "sp_hollow_lk",
            "sp_hollow_hk",
        ],
        super_move: "super_masquerade",
        throw: "vesper_throw_lp_lk",
    },
    Expected {
        id: "kuroi",
        health: 860,
        specials: &[
            "sp_static_lp",
            "sp_static_hp",
            "sp_talon_lk",
            "sp_talon_hk",
            "sp_ghostwire_lk",
            "sp_ghostwire_hk",
        ],
        super_move: "super_blackout",
        throw: "kuroi_throw_lp_lk",
    },
];

#[test]
fn fixed_and_rng_basics() {
    assert_eq!(Fixed::from_pixels(3).raw, 768);
    assert_eq!(SeededRNG::new(0).state, 0x9E37_79B9_7F4A_7C15);
    let mut a = SeededRNG::new(42);
    let mut b = SeededRNG::new(42);
    assert_eq!(a.next(), b.next());
    assert_eq!(a.next_bounded(100), b.next_bounded(100));
}

#[test]
fn motion_matcher_recognizes_qcf_dp_and_super() {
    let mut buf = InputRingBuffer::new();
    for pad in [2u8, 3, 6] {
        buf.push(pad, 0);
    }
    assert_eq!(MotionMatcher::match_motion(&buf), Some(MotionPattern::Qcf236));

    let mut dp_buf = InputRingBuffer::new();
    for pad in [6u8, 2, 3] {
        dp_buf.push(pad, 0);
    }
    assert_eq!(MotionMatcher::match_motion(&dp_buf), Some(MotionPattern::Dp623));

    let mut super_buf = InputRingBuffer::new();
    for pad in [2u8, 3, 6, 2, 3, 6] {
        super_buf.push(pad, 0);
    }
    assert_eq!(
        MotionMatcher::match_motion(&super_buf),
        Some(MotionPattern::Super236236)
    );
}

#[test]
fn all_shipped_content_loads_and_validates() {
    let root = ContentPaths::repo_root();
    for id in ["greybox"].into_iter().chain(SHIPPED_FIGHTER_IDS) {
        let def = load(id);
        assert_eq!(def.id, id);
        assert!(!def.moves.is_empty());
    }
    assert_eq!(
        StageBoundsLoader::SHIPPED_STAGE_IDS,
        ["stage1", "stage2", "stage3", "stage4"]
    );
    for stage in StageBoundsLoader::SHIPPED_STAGE_IDS {
        let (l, r) = StageBoundsLoader::play_bounds(stage, &root).expect("stage bounds");
        assert!(l < r);
        let embedded = StageBoundsLoader::load_embedded_stage_json(stage).expect("embedded stage");
        let (el, er) = StageBoundsLoader::play_bounds_from_json(&embedded, stage).expect("embedded bounds");
        assert_eq!((l, r), (el, er));
    }
    for (stage, expected) in [
        ("stage1", (-188, 188)),
        ("stage2", (-208, 208)),
        ("stage3", (-200, 200)),
        ("stage4", (-212, 212)),
    ] {
        assert_eq!(
            StageBoundsLoader::play_bounds(stage, &root).unwrap(),
            expected,
            "{stage}"
        );
    }
}

#[test]
fn simulation_determinism_and_post_match_settle() {
    let mut s1 = Simulation::default();
    let mut s2 = Simulation::default();
    let mut snap1 = SimulationBootstrap::greybox_match(99);
    let mut snap2 = SimulationBootstrap::greybox_match(99);
    let mut lp = InputFrame::new(Direction::Right, 0);
    lp.set(Button::LightPunch, true);
    for _ in 0..30 {
        s1.step(&[lp, InputFrame::default()], &mut snap1);
        s2.step(&[lp, InputFrame::default()], &mut snap2);
        assert_eq!(StateHash::hash(&snap1), StateHash::hash(&snap2));
    }

    snap1.fighters[0].position.y = Fixed::from_pixels(-20);
    assert!(PostMatchSettle::any_aloft(&snap1));
    for _ in 0..PostMatchSettle::MAX_TICKS {
        if !PostMatchSettle::step(&mut snap1, &[128, 128]) {
            break;
        }
    }
    assert!(!PostMatchSettle::any_aloft(&snap1));
}

#[test]
fn shipped_roster_has_exact_health_specials_and_supers() {
    assert_eq!(EXPECTED_ROSTER.each_ref().map(|e| e.id), SHIPPED_FIGHTER_IDS);
    for e in &EXPECTED_ROSTER {
        let def = load(e.id);
        let ids = |kind: MoveInputKind| -> Vec<&str> {
            def.moves
                .iter()
                .filter(|m| m.input_kind == kind)
                .map(|m| m.id.as_str())
                .collect()
        };
        assert_eq!(def.health, e.health, "{}", e.id);
        assert_eq!(ids(MoveInputKind::Special), e.specials, "{}", e.id);
        assert_eq!(ids(MoveInputKind::SuperMove), [e.super_move], "{}", e.id);
        assert_eq!(ids(MoveInputKind::ThrowMove), [e.throw], "{}", e.id);
        assert_eq!(ids(MoveInputKind::Normal).len(), 4, "{}", e.id);
    }
}

/// The browser build reads the embedded copies, so they must match the files on disk.
#[test]
fn embedded_fighters_match_content_on_disk() {
    for id in SHIPPED_FIGHTER_IDS {
        let disk = load(id);
        let mut embedded = FighterLoader::load_embedded_fighter(id)
            .unwrap_or_else(|e| panic!("embedded {id}: {e}"));
        embedded.sprite_sheet_path = disk.sprite_sheet_path.clone();
        assert_eq!(embedded, disk, "{id}");
    }
}

/// Performs every authored command through the full simulation, from both sides of the stage.
#[test]
fn every_shipped_command_starts_its_move() {
    use Direction::{Down, DownLeft, DownRight, Left, Neutral, Right};
    let root = ContentPaths::repo_root();
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        let commands = RosterCommandTable::commands(&[id], &root).expect("commands");
        for m in &def.moves {
            assert!(
                commands.iter().any(|c| c.move_id == m.id),
                "{id}: {} has no command",
                m.id
            );
        }
        for cmd in &commands {
            let motion: &[Direction] = match cmd.motion {
                None => &[Neutral],
                Some(MotionPattern::Qcf236) => &[Down, DownRight, Right],
                Some(MotionPattern::Qcb214) => &[Down, DownLeft, Left],
                Some(MotionPattern::Dp623) => &[Right, Down, DownRight],
                Some(MotionPattern::Super236236) => {
                    &[Down, DownRight, Right, Down, DownRight, Right]
                }
            };
            for side in 0..2 {
                let (mut sim, mut snap) = roster_match(&def, &def, 1);
                let last = motion.len() - 1;
                for (i, &dir) in motion.iter().enumerate() {
                    let dir = match (side, dir) {
                        (1, DownRight) => DownLeft,
                        (1, DownLeft) => DownRight,
                        (1, Right) => Left,
                        (1, Left) => Right,
                        _ => dir,
                    };
                    let mut frames = [InputFrame::default(); 2];
                    frames[side] = InputFrame::new(dir, if i == last { cmd.buttons } else { 0 });
                    sim.step(&frames, &mut snap);
                }
                assert_eq!(
                    snap.fighters[side].active_move_id, cmd.move_id,
                    "{id} side {side}: {:?} + {:#06b}",
                    cmd.motion, cmd.buttons
                );
            }
        }
    }
}

// Compare in execution order, before the aggregate hash assertion can hide the field.
#[track_caller]
fn compare_sample(a: &GameSnapshot, b: &GameSnapshot, case: &str, phase: &str) {
    let tick = a.tick;
    assert_eq!(tick, b.tick, "{case} {phase} tick");
    assert_eq!(a.fighters.len(), b.fighters.len(), "{case} tick {tick} {phase} fighter count");
    for (slot, (left, right)) in a.fighters.iter().zip(&b.fighters).enumerate() {
        macro_rules! fields {
            ($($($field:ident).+),+) => {
                $(assert_eq!(left.$($field).+, right.$($field).+,
                    "{} tick {} {} slot {} {}", case, tick, phase, slot, stringify!($($field).+));)+
            };
        }
        fields!(
            position.x.raw,
            position.y.raw,
            velocity.x.raw,
            velocity.y.raw,
            momentum_x,
            pushback_remaining,
            kind,
            state_tick,
            timer,
            facing_right,
            active_move_id,
            attack_contact,
            health,
            meter,
            executing_move_id,
            strike_spent,
            armor_remaining,
            buffered_move_id,
            buffer_ticks,
            combo_count
        );
    }
    assert_eq!(a.events, b.events, "{case} tick {tick} {phase} events");
    assert_eq!(
        a.rules.hitstop_remaining, b.rules.hitstop_remaining,
        "{case} tick {tick} {phase} hitstop_remaining"
    );
    assert_eq!(a.rules, b.rules, "{case} tick {tick} {phase} rules");
    assert_eq!(a.projectiles, b.projectiles, "{case} tick {tick} {phase} projectiles");
    assert_eq!(a.rng, b.rng, "{case} tick {tick} {phase} rng");
    assert_eq!(StateHash::hash(a), StateHash::hash(b), "{case} tick {tick} {phase} hash");
    assert_eq!(
        StateHash::canonical_bytes(a),
        StateHash::canonical_bytes(b),
        "{case} tick {tick} {phase} canonical bytes"
    );
}

fn reflect(snap: &mut GameSnapshot) {
    assert!(snap.projectiles.is_empty());
    for f in &mut snap.fighters {
        f.position.x.raw = -f.position.x.raw;
        f.velocity.x.raw = -f.velocity.x.raw;
        f.momentum_x = -f.momentum_x;
        f.pushback_remaining = -f.pushback_remaining;
        f.facing_right = !f.facing_right;
    }
}

fn baseline(case: &str, positions: [i32; 2], inputs: &[[InputFrame; 2]]) -> Vec<GameSnapshot> {
    let def = load("kestrel");
    let run = |mirror: bool| {
        let (mut sim, mut snap) = roster_match(&def, &def, 1);
        for (f, x) in snap.fighters.iter_mut().zip(positions) {
            f.position.x = Fixed::from_pixels(x);
        }
        if mirror {
            reflect(&mut snap);
        }
        // Each post-step sample is the next pre-step sample, including ordered events.
        let mut trace = vec![snap.clone()];
        for &frames in inputs {
            let frames = frames.map(|mut frame| {
                if mirror {
                    let pad = FacingInput::logical_numpad(frame.direction, false);
                    frame.direction = Direction::from_raw(pad as i8).unwrap();
                }
                frame
            });
            sim.step(&frames, &mut snap);
            trace.push(snap.clone());
        }
        trace
    };
    let trace = run(false);
    let replay = run(false);
    let mut mirrored = run(true);
    for ((a, b), reflected) in trace.iter().zip(&replay).zip(&mut mirrored) {
        compare_sample(a, b, case, "replay");
        reflect(reflected);
        compare_sample(a, reflected, case, "mirror");
    }
    trace
}

fn delta_x(before: &GameSnapshot, after: &GameSnapshot, slot: usize) -> i64 {
    i64::from(after.fighters[slot].position.x.raw) - i64::from(before.fighters[slot].position.x.raw)
}

#[test]
fn mirrored_walk_dash_cancel_and_jump_baselines() {
    use Direction::{Right, Up, UpRight};
    let idle = [InputFrame::default(); 2];
    let forward = InputFrame::new(Right, 0);
    let mut inputs = [idle; 90];
    for frames in &mut inputs[..12] {
        frames[0] = forward;
    }
    let walk = baseline("ramp/release", [-100, 100], &inputs);
    let speed = |i: usize| walk[i].fighters[0].velocity.x.raw;
    assert!(0 < speed(1) && speed(1) < speed(12));
    assert_eq!(speed(12), load("kestrel").walk_forward);
    assert!(0 < speed(13) && speed(13) < speed(12));
    assert_eq!(speed(inputs.len()), 0);
    assert!(delta_x(&walk[12], walk.last().unwrap(), 0) > 0);

    inputs.fill(idle);
    inputs[0][0] = forward;
    inputs[2][0] = forward;
    inputs[8][0].set(Button::HeavyPunch, true);
    let dash = baseline("dash cancel", [-140, 140], &inputs);
    assert_eq!(dash[8].fighters[0].kind, Kind::DashForward);
    assert_eq!(dash[9].fighters[0].active_move_id, "norm_hp");
    assert!(dash[9].fighters[0].momentum_x > 0);

    for (direction, sign) in [(Up, 0), (UpRight, 1)] {
        inputs.fill(idle);
        inputs[0][0] = InputFrame::new(direction, 0);
        let jump = baseline(&format!("{direction:?} jump"), [-140, 140], &inputs);
        assert!(jump.iter().any(|s| s.fighters[0].position.y.raw < 0));
        let landed = jump.iter().find(|s| s.fighters[0].kind == Kind::Landing).expect("landing");
        assert_eq!(landed.fighters[0].position.y.raw, 0);
        assert_eq!(delta_x(&jump[0], landed, 0).signum(), sign);
    }
}

#[test]
fn mirrored_planted_heavy_block_trade_and_corner_baselines() {
    let (_, right) = StageBoundsLoader::play_bounds("stage1", &ContentPaths::repo_root()).unwrap();
    let mut inputs = [[InputFrame::default(); 2]; 60];
    inputs[0][0].set(Button::HeavyPunch, true);
    let hit = |s: &&GameSnapshot| s.events.iter().any(|e| e.kind == GameEventKind::Hit);
    // Leave room for the step-in. Odd pushbox overlaps give the right fighter
    // the spare raw unit, independently of the attacker's facing.
    let heavy = baseline("planted heavy", [-40, 40], &inputs);
    let contact = heavy.iter().find(hit).expect("heavy hit");
    assert!(contact.fighters[0].attack_contact);
    for s in &heavy[contact.tick as usize..] {
        assert_eq!(delta_x(contact, s, 0), 0, "plant at tick {}", s.tick);
    }

    // The standing pushbox extends 20 px from the fighter's origin.
    let corner = baseline("corner", [right - 64, right - 20], &inputs);
    let contact = corner.iter().find(hit).expect("corner hit");
    assert!(delta_x(contact, corner.last().unwrap(), 0) < 0);
    assert_eq!(delta_x(contact, corner.last().unwrap(), 1), 0);

    inputs[0][1].set(Button::HeavyPunch, true);
    let trade = baseline("trade", [-40, 40], &inputs);
    let contact = trade.iter().find(hit).expect("trade");
    for slot in 0..2 {
        assert!(
            contact
                .events
                .iter()
                .any(|e| e.kind == GameEventKind::Hit && e.defender.index() == slot)
        );
    }

    for frames in &mut inputs {
        frames[1] = InputFrame::new(Direction::Right, 0);
    }
    let blocked = baseline("block", [-40, 40], &inputs);
    assert!(blocked.iter().any(|s| s.fighters[1].kind == Kind::BlockstunStand));
    assert!(!blocked.iter().any(|s| hit(&s)));
}

/// Simulation state is all integers, so NaN cannot occur. The equivalent failures are runaway
/// positions and out-of-range values, which `SnapshotInvariants` checks on every tick.
#[test]
fn every_shipped_pairing_is_deterministic_and_stays_in_bounds() {
    const TICKS: usize = 600;
    let root = ContentPaths::repo_root();
    let (left, right) = StageBoundsLoader::play_bounds("stage1", &root).expect("stage bounds");
    let defs = SHIPPED_FIGHTER_IDS.map(load);
    for (a, p1) in defs.iter().enumerate() {
        for (b, p2) in defs.iter().enumerate() {
            let seed = (a * defs.len() + b + 1) as u64;
            let (mut sim1, mut snap1) = roster_match(p1, p2, seed);
            let (mut sim2, mut snap2) = roster_match(p1, p2, seed);
            let mut script = SeededRNG::new(seed);
            let case = format!("{} vs {}", p1.id, p2.id);
            let mut attacked = [false; 2];
            for _ in 0..TICKS {
                let frames = [(); 2].map(|()| {
                    let dir = Direction::from_raw(script.next_bounded(10) as i8);
                    // Attack on a third of ticks so motions have time to complete.
                    let buttons = match script.next_bounded(3) {
                        0 => script.next_bounded(16) as u8,
                        _ => 0,
                    };
                    InputFrame::new(dir.unwrap_or_default(), buttons)
                });
                compare_sample(&snap1, &snap2, &case, "pre");
                sim1.step(&frames, &mut snap1);
                sim2.step(&frames, &mut snap2);
                compare_sample(&snap1, &snap2, &case, "post");
                assert_eq!(
                    StateHash::hash(&snap1),
                    StateHash::hash(&snap2),
                    "{} vs {} diverged at tick {}",
                    p1.id,
                    p2.id,
                    snap1.tick
                );
                SnapshotInvariants::check(&snap1, [p1, p2], left, right)
                    .unwrap_or_else(|e| panic!("{} vs {}: {e}", p1.id, p2.id));
                for (seen, f) in attacked.iter_mut().zip(&snap1.fighters) {
                    *seen |= !f.active_move_id.is_empty();
                }
            }
            assert_eq!(attacked, [true; 2], "{} vs {} never attacked", p1.id, p2.id);
        }
    }
}

/// Gloamfall performed with real inputs against a defender holding one direction throughout.
#[test]
fn gloamfall_beats_held_crouch_but_not_held_back() {
    use fight_core::GameEventKind::{Chip, Hit};
    let (vesper, kestrel) = (load("vesper"), load("kestrel"));
    for button in [Button::LightPunch, Button::HeavyPunch] {
        // P2 faces left, so Right is back and DownRight is down-back.
        for (held, expected) in [
            (Direction::Down, Hit),
            (Direction::DownRight, Hit),
            (Direction::Neutral, Hit),
            (Direction::Right, Chip),
        ] {
            let (mut sim, mut snap) = roster_match(&vesper, &kestrel, 1);
            snap.fighters[0].position.x = Fixed::from_pixels(-30);
            snap.fighters[1].position.x = Fixed::from_pixels(30);
            let mut contact = None;
            for tick in 0..30 {
                let mut p1 = InputFrame::new(
                    match tick {
                        0 => Direction::Down,
                        1 => Direction::DownRight,
                        2 => Direction::Right,
                        _ => Direction::Neutral,
                    },
                    0,
                );
                p1.set(button, tick == 2);
                sim.step(&[p1, InputFrame::new(held, 0)], &mut snap);
                if let Some(e) = snap.events.first() {
                    contact = Some(e.kind);
                    break;
                }
            }
            assert_eq!(contact, Some(expected), "{button:?} vs {held:?}");
        }
    }
}


fn load_solis_raw_files() -> (std::path::PathBuf, Vec<u8>, Vec<u8>) {
    let dir = ContentPaths::fighter_directory("solis", &ContentPaths::repo_root());
    let fighter_bytes = std::fs::read(dir.join("fighter.json")).expect("read solis fighter.json");
    let fighter_json: serde_json::Value =
        serde_json::from_slice(&fighter_bytes).expect("parse solis fighter.json");
    let sheet_name = fighter_json["sheetMeta"].as_str().expect("sheetMeta");
    let sheet_bytes = std::fs::read(dir.join(sheet_name)).expect("read solis sheet.json");
    (dir, fighter_bytes, sheet_bytes)
}

fn load_both_paths(
    json: &serde_json::Value,
    sheet: &[u8],
    dir: &std::path::Path,
) -> (
    Result<fight_core::FighterDef, fight_core::FighterLoadError>,
    Result<fight_core::FighterDef, fight_core::FighterLoadError>,
) {
    let bytes = serde_json::to_vec(json).expect("serialize fighter json");
    let native = FighterLoader::load_fighter_from_slices(&bytes, sheet, Some(dir));
    let embedded = FighterLoader::load_fighter_from_slices(&bytes, sheet, None);
    (native, embedded)
}

#[test]
fn missing_and_explicit_legacy_movement_profiles_give_identical_defs_and_traces() {
    use fight_core::MovementParams;
    use serde_json::json;

    let (dir, fighter_bytes, sheet_bytes) = load_solis_raw_files();
    let mut base: serde_json::Value = serde_json::from_slice(&fighter_bytes).unwrap();
    // Legacy control: remove the shipped optional movement fields.
    base.as_object_mut().unwrap().remove("movement");
    for field in ["forwardX", "backX", "landingTicks"] {
        base["jump"].as_object_mut().unwrap().remove(field);
    }
    let walk_fwd = base["walkForward"].as_i64().unwrap() as i32;
    let walk_back = base["walkBack"].as_i64().unwrap() as i32;

    let mut explicit = base.clone();
    explicit["movement"] = json!({
        "walkAccelQ8": MovementParams::LEGACY_WALK_ACCEL_Q8,
        "idleKeepQ8": MovementParams::LEGACY_KEEP_Q8,
        "crouchKeepQ8": MovementParams::LEGACY_KEEP_Q8,
        "attackKeepQ8": MovementParams::LEGACY_KEEP_Q8,
        "landingKeepQ8": MovementParams::LEGACY_KEEP_Q8,
        "dashForwardPct": MovementParams::LEGACY_DASH_FORWARD_PCT,
        "dashBackPct": MovementParams::LEGACY_DASH_BACK_PCT,
    });
    explicit["jump"]["forwardX"] = json!(MovementParams::legacy_jump_forward_x(walk_fwd));
    explicit["jump"]["backX"] = json!(MovementParams::legacy_jump_back_x(walk_back));
    explicit["jump"]["landingTicks"] = json!(MovementParams::LEGACY_LANDING_TICKS);

    let mut null_movement = base.clone();
    null_movement["movement"] = serde_json::Value::Null;

    let (nat_base, emb_base) = load_both_paths(&base, &sheet_bytes, &dir);
    let (nat_exp, emb_exp) = load_both_paths(&explicit, &sheet_bytes, &dir);
    let (nat_null, emb_null) = load_both_paths(&null_movement, &sheet_bytes, &dir);

    let def_base = nat_base.expect("base native");
    let def_exp = nat_exp.expect("explicit native");
    assert_eq!(def_base, emb_base.expect("base embedded"));
    assert_eq!(def_base, def_exp);
    assert_eq!(def_base, emb_exp.expect("explicit embedded"));
    assert_eq!(def_base, nat_null.expect("null native"));
    assert_eq!(def_base, emb_null.expect("null embedded"));

    let run_trace = |def: &fight_core::FighterDef| -> Vec<u64> {
        let (mut sim, mut snap) = roster_match(def, def, 1);
        let neutral = InputFrame::new(Direction::Neutral, 0);
        let script = [
            Direction::Right, Direction::Right, Direction::Right, Direction::Neutral,
            Direction::Neutral, Direction::Right, Direction::Neutral, Direction::Right,
            Direction::Neutral, Direction::Neutral, Direction::Neutral, Direction::Neutral,
            Direction::Neutral, Direction::Neutral, Direction::Neutral, Direction::Neutral,
            Direction::Neutral, Direction::Neutral, Direction::Neutral, Direction::Neutral,
            Direction::Neutral, Direction::Neutral, Direction::Left, Direction::Neutral,
            Direction::Left, Direction::Neutral, Direction::Neutral, Direction::Neutral,
            Direction::Neutral, Direction::Neutral, Direction::Neutral, Direction::Neutral,
            Direction::Neutral, Direction::Neutral, Direction::Neutral, Direction::Neutral,
            Direction::Neutral, Direction::Neutral, Direction::Neutral, Direction::Neutral,
            Direction::Neutral, Direction::Neutral, Direction::UpRight, Direction::Neutral,
        ];
        let mut hashes = Vec::new();
        for tick in 0..90 {
            let dir = script.get(tick).copied().unwrap_or(Direction::Neutral);
            sim.step(&[InputFrame::new(dir, 0), neutral], &mut snap);
            hashes.push(StateHash::hash(&snap));
        }
        hashes
    };

    assert_eq!(run_trace(&def_base), run_trace(&def_exp));
}

#[test]
fn movement_loader_validates_ranges_arrays_and_backdash_tails() {
    use fight_core::FighterLoadError;
    use serde_json::json;

    let (dir, fighter_bytes, sheet_bytes) = load_solis_raw_files();
    let base: serde_json::Value = serde_json::from_slice(&fighter_bytes).unwrap();

    // Accepted backdash lengths: 11, 14 (Quick), 16 (legacy), 18 (Heavy), 32.
    for len in [11usize, 14, 16, 18, 32] {
        let mut curve = vec![50; len];
        curve[1] = 100;
        curve[len - 5] = 10;
        for sample in &mut curve[len - 4..] {
            *sample = 0;
        }
        let mut v = base.clone();
        v["movement"] = json!({ "dashBackPct": curve });
        let (nat, emb) = load_both_paths(&v, &sheet_bytes, &dir);
        let def = nat.unwrap_or_else(|e| panic!("len {len} native rejected: {e}"));
        assert_eq!(def.movement.dash_back_pct.len(), len);
        assert_eq!(emb.expect("embedded accepted").movement.dash_back_pct.len(), len);
    }

    // Reject equal-length (16) backdashes with 3 or 5 trailing zeros through both loaders.
    let three_zeros = vec![60, 100, 100, 95, 85, 75, 60, 50, 40, 30, 20, 10, 10, 0, 0, 0];
    let five_zeros = vec![60, 100, 100, 95, 85, 75, 60, 50, 40, 30, 20, 0, 0, 0, 0, 0];
    for (label, curve) in [("three trailing zeros", three_zeros), ("five trailing zeros", five_zeros)] {
        let mut v = base.clone();
        v["movement"] = json!({ "dashBackPct": curve });
        let (nat, emb) = load_both_paths(&v, &sheet_bytes, &dir);
        for (path, res) in [("native", nat), ("embedded", emb)] {
            match res {
                Err(FighterLoadError::InvalidMovement(msg)) => {
                    assert!(msg.contains("solis"), "{label} ({path}): {msg}");
                    assert!(msg.contains("movement.dashBackPct"), "{label} ({path}): {msg}");
                }
                other => panic!("{label} ({path}): expected InvalidMovement, got {other:?}"),
            }
        }
    }

    // Out-of-range fields and invalid arrays rejected with fighter id and field name.
    let invalid_cases: Vec<(&str, serde_json::Value)> = vec![
        ("movement.walkAccelQ8", json!({ "movement": { "walkAccelQ8": 0 } })),
        ("movement.walkAccelQ8", json!({ "movement": { "walkAccelQ8": 257 } })),
        ("movement.idleKeepQ8", json!({ "movement": { "idleKeepQ8": -1 } })),
        ("movement.idleKeepQ8", json!({ "movement": { "idleKeepQ8": 256 } })),
        ("movement.crouchKeepQ8", json!({ "movement": { "crouchKeepQ8": 256 } })),
        ("movement.attackKeepQ8", json!({ "movement": { "attackKeepQ8": -1 } })),
        ("movement.landingKeepQ8", json!({ "movement": { "landingKeepQ8": 256 } })),
        ("movement.dashForwardPct", json!({ "movement": { "dashForwardPct": [100, 80, 60, 40, 20, 10] } })),
        ("movement.dashForwardPct", json!({ "movement": { "dashForwardPct": vec![100; 33] } })),
        ("movement.dashForwardPct", json!({ "movement": { "dashForwardPct": [50, 90, 90, 80, 60, 40, 20] } })),
        ("movement.dashForwardPct", json!({ "movement": { "dashForwardPct": [100, 101, 80, 60, 40, 20, 10] } })),
        ("movement.dashForwardPct", json!({ "movement": { "dashForwardPct": [100, -1, 80, 60, 40, 20, 10] } })),
        ("movement.dashBackPct", json!({ "movement": { "dashBackPct": [100, 80, 60, 40, 20, 10, 0, 0, 0, 0] } })),
        ("movement.dashBackPct", json!({ "movement": { "dashBackPct": [50, 90, 90, 80, 60, 40, 20, 0, 0, 0, 0] } })),
        ("jump.forwardX", json!({ "jump": { "forwardX": -1 } })),
        ("jump.forwardX", json!({ "jump": { "forwardX": 2049 } })),
        ("jump.backX", json!({ "jump": { "backX": -1 } })),
        ("jump.backX", json!({ "jump": { "backX": 2049 } })),
        ("jump.landingTicks", json!({ "jump": { "landingTicks": 0 } })),
        ("jump.landingTicks", json!({ "jump": { "landingTicks": 13 } })),
    ];

    for (expected_field, patch) in invalid_cases {
        let mut v = base.clone();
        if let Some(m) = patch.get("movement") {
            v["movement"] = m.clone();
        }
        if let Some(j) = patch.get("jump").and_then(|x| x.as_object()) {
            for (k, val) in j {
                v["jump"][k] = val.clone();
            }
        }
        let (nat, emb) = load_both_paths(&v, &sheet_bytes, &dir);
        for (path, res) in [("native", nat), ("embedded", emb)] {
            match res {
                Err(FighterLoadError::InvalidMovement(msg)) => {
                    assert!(msg.contains("solis"), "{expected_field} ({path}): {msg}");
                    assert!(msg.contains(expected_field), "{expected_field} ({path}): {msg}");
                }
                other => panic!("{expected_field} ({path}): expected InvalidMovement, got {other:?}"),
            }
        }
    }

    // Unknown field in movement and fractional numbers are rejected at decode.
    let mut unknown = base.clone();
    unknown["movement"] = json!({ "walkAccelQ8": 128, "bogusField": 1 });
    let (nat, emb) = load_both_paths(&unknown, &sheet_bytes, &dir);
    assert!(matches!(nat, Err(FighterLoadError::DecodeFailed(_))));
    assert!(matches!(emb, Err(FighterLoadError::DecodeFailed(_))));

    let mut frac = base.clone();
    frac["movement"] = json!({ "walkAccelQ8": 128.5 });
    let (nat, emb) = load_both_paths(&frac, &sheet_bytes, &dir);
    assert!(matches!(nat, Err(FighterLoadError::DecodeFailed(_))));
    assert!(matches!(emb, Err(FighterLoadError::DecodeFailed(_))));

    let mut frac_jump = base.clone();
    frac_jump["jump"]["landingTicks"] = json!(3.5);
    let (nat, emb) = load_both_paths(&frac_jump, &sheet_bytes, &dir);
    assert!(matches!(nat, Err(FighterLoadError::DecodeFailed(_))));
    assert!(matches!(emb, Err(FighterLoadError::DecodeFailed(_))));
}

#[test]
fn ground_motion_traction_matches_legacy_and_handles_signed_reversals() {
    use fight_core::GroundMotion;

    for speed in -1024..=1024 {
        assert_eq!(
            GroundMotion::friction_with(speed, 128),
            GroundMotion::friction(speed),
            "legacy friction mismatch at {speed}"
        );
        assert_eq!(GroundMotion::friction_with(-speed, 192), -GroundMotion::friction_with(speed, 192));
        for target in [-768, -64, 0, 64, 768] {
            assert_eq!(
                GroundMotion::accelerate_with(speed, target, 128),
                GroundMotion::accelerate(speed, target),
                "legacy accel mismatch at speed={speed}, target={target}"
            );
            assert_eq!(
                GroundMotion::accelerate_with(-speed, -target, 48),
                -GroundMotion::accelerate_with(speed, target, 48),
                "signed symmetry mismatch at speed={speed}, target={target}"
            );
        }
    }

    // Minimum step of 1 when gap > 64 and walkAccelQ8 = 1.
    assert_eq!(GroundMotion::accelerate_with(0, 65, 1), 1);
    assert_eq!(GroundMotion::accelerate_with(0, -65, 1), -1);
    assert_eq!(GroundMotion::accelerate_with(0, 64, 1), 64);

    // Full snap when walkAccelQ8 = 256.
    assert_eq!(GroundMotion::accelerate_with(768, -512, 256), -512);
    // Signed reversal with slow accel progresses monotonically from +768 to -512.
    let mut s = 768;
    let mut ticks = 0;
    while s != -512 {
        let next = GroundMotion::accelerate_with(s, -512, 48);
        assert!(next < s && next >= -512, "bad reversal step {s} -> {next}");
        s = next;
        ticks += 1;
        assert!(ticks < 64, "reversal failed to converge");
    }
}

#[test]
fn stage_bounds_loader_validates_wider_trials_and_rejects_invalid_inputs() {
    let root = ContentPaths::repo_root();
    // Native vs embedded shipped limits must match exactly.
    let shipped = [
        ("stage1", (-188, 188)),
        ("stage2", (-208, 208)),
        ("stage3", (-200, 200)),
        ("stage4", (-212, 212)),
    ];
    for (stage, expected) in shipped {
        let native = StageBoundsLoader::play_bounds(stage, &root).expect(stage);
        let embedded_json = StageBoundsLoader::load_embedded_stage_json(stage).expect(stage);
        let embedded = StageBoundsLoader::play_bounds_from_json(&embedded_json, stage).expect(stage);
        assert_eq!(native, expected, "native {stage}");
        assert_eq!(embedded, expected, "embedded {stage}");
    }

    // Proposed WP-7/WP-8 wider stages (+16 px per wall, +32 px total width gain) tested in memory.
    let trials = [
        ("stage1", 4i64, 380i64, (-188, 188), (-172, 172)),
        ("stage2", -16, 400, (-208, 208), (-192, 192)),
        ("stage3", -8, 392, (-200, 200), (-184, 184)),
        ("stage4", -20, 404, (-212, 212), (-196, 196)),
    ];
    for (stage, left_b, right_b, expected, prev) in trials {
        let mut json = StageBoundsLoader::load_stage_json(stage, &root).expect(stage);
        let obj = json.as_object_mut().expect("stage json object");
        obj.insert("leftBound".to_string(), serde_json::json!(left_b));
        obj.insert("rightBound".to_string(), serde_json::json!(right_b));
        let bounds = StageBoundsLoader::play_bounds_from_json(&json, stage).expect(stage);
        assert_eq!(bounds, expected, "trial {stage}");
        let prev_width = prev.1 - prev.0;
        let new_width = bounds.1 - bounds.0;
        assert_eq!(new_width - prev_width, 32, "width gain for {stage}");
        if stage == "stage2" {
            // Stage2 retains its visual cameraBounds alongside explicit play bounds.
            let cam = json.get("cameraBounds").and_then(|v| v.as_object()).expect("cameraBounds");
            assert_eq!(cam.get("left").and_then(|v| v.as_i64()), Some(0));
            assert_eq!(cam.get("right").and_then(|v| v.as_i64()), Some(384));
        }
    }

    // Camera fallback preserved for files without explicit bounds.
    let cam_only = serde_json::json!({
        "cameraBounds": { "left": 0, "right": 384 }
    });
    assert_eq!(
        StageBoundsLoader::play_bounds_from_json(&cam_only, "cam_only").unwrap(),
        (-192, 192)
    );

    // Boundary values: exact +-4096 px limits and exact room for both +-80 spawn bodies (+-20 px).
    let max_limits = serde_json::json!({ "leftBound": -3904, "rightBound": 4288 });
    assert_eq!(
        StageBoundsLoader::play_bounds_from_json(&max_limits, "max").unwrap(),
        (-4096, 4096)
    );
    let min_spawn_room = serde_json::json!({ "leftBound": 92, "rightBound": 292 });
    assert_eq!(
        StageBoundsLoader::play_bounds_from_json(&min_spawn_room, "min_spawn").unwrap(),
        (-100, 100)
    );

    // Invalid cases must all be rejected.
    let invalid_cases = [
        ("only_left", serde_json::json!({ "leftBound": 4 })),
        ("only_right", serde_json::json!({ "rightBound": 380 })),
        (
            "only_left_with_camera",
            serde_json::json!({ "leftBound": -16, "cameraBounds": { "left": 0, "right": 384 } }),
        ),
        (
            "only_right_with_camera",
            serde_json::json!({ "rightBound": 400, "cameraBounds": { "left": 0, "right": 384 } }),
        ),
        ("inverted", serde_json::json!({ "leftBound": 380, "rightBound": 4 })),
        ("equal", serde_json::json!({ "leftBound": 192, "rightBound": 192 })),
        ("left_underflow_i64_min", serde_json::json!({ "leftBound": i64::MIN, "rightBound": 400 })),
        ("right_i64_max", serde_json::json!({ "leftBound": 0, "rightBound": i64::MAX })),
        ("right_u64_max", serde_json::json!({ "leftBound": 0, "rightBound": u64::MAX })),
        ("left_past_neg_4096", serde_json::json!({ "leftBound": -3905, "rightBound": 4288 })),
        ("right_past_pos_4096", serde_json::json!({ "leftBound": -3904, "rightBound": 4289 })),
        ("clips_p1_spawn", serde_json::json!({ "leftBound": 93, "rightBound": 292 })),
        ("clips_p2_spawn", serde_json::json!({ "leftBound": 92, "rightBound": 291 })),
        ("too_narrow_both", serde_json::json!({ "leftBound": 142, "rightBound": 242 })),
        ("non_int_left_float", serde_json::json!({ "leftBound": 4.5, "rightBound": 380 })),
        ("non_int_right_str", serde_json::json!({ "leftBound": 4, "rightBound": "380" })),
        ("null_left", serde_json::json!({ "leftBound": null, "rightBound": 380 })),
        ("camera_incomplete", serde_json::json!({ "cameraBounds": { "left": 0 } })),
        ("camera_inverted", serde_json::json!({ "cameraBounds": { "left": 384, "right": 0 } })),
        ("camera_overflow", serde_json::json!({ "cameraBounds": { "left": i64::MIN, "right": 384 } })),
        ("camera_not_object", serde_json::json!({ "cameraBounds": [0, 384] })),
    ];
    for (name, val) in invalid_cases {
        let err = StageBoundsLoader::play_bounds_from_json(&val, name)
            .expect_err(&format!("{name} should fail"));
        assert!(
            matches!(err, StageBoundsError::InvalidPlayBounds(..)),
            "{name}: unexpected error {err:?}"
        );
    }

    assert!(matches!(
        StageBoundsLoader::play_bounds_from_json(&serde_json::json!({}), "empty"),
        Err(StageBoundsError::MissingPlayBounds(_))
    ));
    assert!(matches!(
        StageBoundsLoader::play_bounds_from_json(&serde_json::json!([1, 2]), "array"),
        Err(StageBoundsError::InvalidStageJSON(_))
    ));
}

#[test]
fn stage_defaults_spawns_and_pushboxes_remain_unchanged() {
    assert_eq!(StageBounds::PLAY_LEFT_PX, -168);
    assert_eq!(StageBounds::PLAY_RIGHT_PX, 168);
    assert_eq!(StageBounds::FLOOR_PX, 0);

    let grey = SimulationBootstrap::greybox_match(1);
    assert_eq!(grey.fighters[0].position.x, Fixed::from_pixels(-80));
    assert_eq!(grey.fighters[1].position.x, Fixed::from_pixels(80));
    assert_eq!(grey.fighters[0].position.y, Fixed::ZERO);
    assert_eq!(grey.fighters[1].position.y, Fixed::ZERO);

    for id in ["greybox"].into_iter().chain(SHIPPED_FIGHTER_IDS) {
        let def = load(id);
        assert_eq!(def.pushbox, Hitbox::new(-20, -90, 40, 90), "{id}");
    }

    // Parameterized helpers keep +-80 spawns on both shipped stages and wider +-212 trial bounds,
    // including across round resets.
    let kestrel = load("kestrel");
    for stage in StageBoundsLoader::SHIPPED_STAGE_IDS {
        let (_, snap) = roster_match_on_stage(&kestrel, &kestrel, stage, 1);
        assert_eq!(snap.fighters[0].position.x, Fixed::from_pixels(-80), "{stage}");
        assert_eq!(snap.fighters[1].position.x, Fixed::from_pixels(80), "{stage}");
    }
    let (mut sim, mut snap) = roster_match_with_bounds(&kestrel, &kestrel, 1, -212, 212);
    assert_eq!(snap.fighters[0].position.x, Fixed::from_pixels(-80));
    assert_eq!(snap.fighters[1].position.x, Fixed::from_pixels(80));
    // Trigger round end via KO and verify round 2 respawns at +-80.
    snap.fighters[1].health = 0;
    for _ in 0..160 {
        sim.step(&[InputFrame::default(); 2], &mut snap);
        if snap.rules.round_number == 2 {
            break;
        }
    }
    assert_eq!(snap.rules.round_number, 2);
    assert_eq!(snap.fighters[0].position.x, Fixed::from_pixels(-80));
    assert_eq!(snap.fighters[1].position.x, Fixed::from_pixels(80));
}


#[test]
fn slide_profile_validation_native_and_embedded() {
    use fight_core::{FighterLoadError, SlideProfile};
    use serde_json::json;

    let (dir, fighter_bytes, sheet_bytes) = load_solis_raw_files();
    let base: serde_json::Value = serde_json::from_slice(&fighter_bytes).unwrap();
    let moves = base["moves"].as_array().unwrap();
    let normal_idx = moves
        .iter()
        .position(|m| m["projectile"].is_null() && m["guard"].as_str() != Some("throw"))
        .expect("normal move");
    let proj_idx = moves.iter().position(|m| !m["projectile"].is_null()).expect("projectile move");
    let throw_idx =
        moves.iter().position(|m| m["guard"].as_str() == Some("throw")).expect("throw move");

    // Valid boundaries and explicit null.
    let mut valid = base.clone();
    valid["moves"][normal_idx]["slideHit"] = json!({"ticks": 1, "keepQ8": 128});
    valid["moves"][normal_idx]["slideBlock"] = json!({"ticks": 32, "keepQ8": 255});
    let (nat, emb) = load_both_paths(&valid, &sheet_bytes, &dir);
    let (nat, emb) = (nat.unwrap(), emb.unwrap());
    assert_eq!(nat.moves[normal_idx].slide_hit, Some(SlideProfile { ticks: 1, keep_q8: 128 }));
    assert_eq!(nat.moves[normal_idx].slide_block, Some(SlideProfile { ticks: 32, keep_q8: 255 }));
    assert_eq!(nat, emb);

    let mut explicit_null = base.clone();
    explicit_null["moves"][normal_idx]["slideHit"] = json!(null);
    explicit_null["moves"][normal_idx]["slideBlock"] = json!(null);
    let (nat, emb) = load_both_paths(&explicit_null, &sheet_bytes, &dir);
    assert_eq!(nat.unwrap().moves[normal_idx].slide_hit, None);
    assert_eq!(emb.unwrap().moves[normal_idx].slide_block, None);

    // Invalid ranges, pushback bounds, projectile, and throw.
    let invalid_cases: Vec<(&str, Box<dyn Fn(&mut serde_json::Value)>)> = vec![
        ("ticks_0", Box::new(move |v| v["moves"][normal_idx]["slideHit"] = json!({"ticks": 0, "keepQ8": 200}))),
        ("ticks_33", Box::new(move |v| v["moves"][normal_idx]["slideHit"] = json!({"ticks": 33, "keepQ8": 200}))),
        ("keep_127", Box::new(move |v| v["moves"][normal_idx]["slideBlock"] = json!({"ticks": 10, "keepQ8": 127}))),
        ("keep_256", Box::new(move |v| v["moves"][normal_idx]["slideBlock"] = json!({"ticks": 10, "keepQ8": 256}))),
        ("proj", Box::new(move |v| v["moves"][proj_idx]["slideHit"] = json!({"ticks": 10, "keepQ8": 200}))),
        ("throw", Box::new(move |v| v["moves"][throw_idx]["slideHit"] = json!({"ticks": 10, "keepQ8": 200}))),
        ("pb_hit_neg", Box::new(move |v| {
            v["moves"][normal_idx]["slideHit"] = json!({"ticks": 10, "keepQ8": 200});
            v["moves"][normal_idx]["pushbackHit"] = json!(-1);
        })),
        ("pb_hit_hi", Box::new(move |v| {
            v["moves"][normal_idx]["slideHit"] = json!({"ticks": 10, "keepQ8": 200});
            v["moves"][normal_idx]["pushbackHit"] = json!(513);
        })),
        ("pb_blk_hi", Box::new(move |v| {
            v["moves"][normal_idx]["slideBlock"] = json!({"ticks": 10, "keepQ8": 200});
            v["moves"][normal_idx]["pushbackBlock"] = json!(513);
        })),
    ];
    for (label, mutate) in invalid_cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        let (nat, emb) = load_both_paths(&bad, &sheet_bytes, &dir);
        for res in [nat, emb] {
            match res {
                Err(FighterLoadError::InvalidSlideProfile(msg)) => {
                    assert!(msg.contains("solis"), "{label}: {msg}");
                }
                other => panic!("{label}: expected InvalidSlideProfile, got {other:?}"),
            }
        }
    }

    // Unknown member and fractional numbers rejected at decode.
    for (label, val) in [
        ("unknown", json!({"ticks": 10, "keepQ8": 200, "extra": 1})),
        ("frac_ticks", json!({"ticks": 10.5, "keepQ8": 200})),
        ("frac_keep", json!({"ticks": 10, "keepQ8": 200.25})),
    ] {
        let mut bad = base.clone();
        bad["moves"][normal_idx]["slideHit"] = val;
        let (nat, emb) = load_both_paths(&bad, &sheet_bytes, &dir);
        assert!(matches!(nat, Err(FighterLoadError::DecodeFailed(_))), "{label}");
        assert!(matches!(emb, Err(FighterLoadError::DecodeFailed(_))), "{label}");
    }
}

#[test]
fn configured_slide_step_math_properties() {
    use fight_core::GroundMotion;

    let run = |dist_raw: i32, ticks: i32, keep_q8: i32| -> Vec<i32> {
        let mut rem = dist_raw;
        let mut left = ticks;
        let mut steps = Vec::new();
        while left > 0 && rem != 0 {
            let step = GroundMotion::configured_slide_step(rem, ticks, left, keep_q8);
            steps.push(step);
            rem -= step;
            left -= 1;
        }
        assert_eq!(rem, 0, "residue left for dist={dist_raw} ticks={ticks} keep={keep_q8}");
        steps
    };

    for (dist_px, ticks, keep_q8) in [(22, 12, 192), (24, 16, 224), (512, 32, 128), (2048, 32, 255)]
    {
        let dist = dist_px * Fixed::SCALE;
        let pos = run(dist, ticks, keep_q8);
        let neg = run(-dist, ticks, keep_q8);
        assert_eq!(pos.iter().sum::<i32>(), dist);
        assert_eq!(neg, pos.iter().map(|s| -s).collect::<Vec<_>>());
        assert!(pos.windows(2).all(|w| w[0] >= w[1]), "nonincreasing failed: {pos:?}");
    }

    // Larger keep_q8 declines more slowly (smaller opening step, larger late tail).
    let fast = run(24 * Fixed::SCALE, 16, 160);
    let slow = run(24 * Fixed::SCALE, 16, 240);
    assert!(slow[0] < fast[0], "slow={slow:?} fast={fast:?}");
    assert!(slow.last().unwrap() > fast.last().unwrap());

    // Tiny distance ends early and zero inputs produce zero.
    let tiny = run(2, 16, 200);
    assert_eq!(tiny, vec![1, 1]);
    assert_eq!(GroundMotion::configured_slide_step(0, 10, 10, 200), 0);
    assert_eq!(GroundMotion::configured_slide_step(1000, 10, 0, 200), 0);
}

#[test]
fn state_hash_slide_trailer_and_round_trip() {
    let base = SimulationBootstrap::greybox_match(7);
    let base_bytes = StateHash::canonical_bytes(&base);
    let base_hash = StateHash::hash(&base);
    assert!(!base_bytes.windows(4).any(|w| w == b"AFP1"));

    let mut seen_hashes = std::collections::HashSet::from([base_hash]);
    for slot in [0usize, 1] {
        for field in 0..3 {
            let mut s = base.clone();
            match field {
                0 => s.fighters[slot].slide_total_ticks = 12,
                1 => s.fighters[slot].slide_ticks_left = 8,
                _ => s.fighters[slot].slide_keep_q8 = 200,
            }
            let bytes = StateHash::canonical_bytes(&s);
            assert!(bytes.starts_with(&base_bytes), "prefix changed");
            assert_eq!(&bytes[base_bytes.len()..base_bytes.len() + 5], b"AFP1\x01");
            let h = StateHash::hash(&s);
            assert!(seen_hashes.insert(h), "collision for slot={slot} field={field}");

            // Clone and JSON serde round-trip preserve fields and hash.
            let round: GameSnapshot =
                serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!(round, s);
            assert_eq!(StateHash::hash(&round), h);

            // Resetting back to zero strips trailer and restores legacy bytes.
            s.fighters[slot].slide_total_ticks = 0;
            s.fighters[slot].slide_ticks_left = 0;
            s.fighters[slot].slide_keep_q8 = 0;
            assert_eq!(StateHash::canonical_bytes(&s), base_bytes);
            assert_eq!(StateHash::hash(&s), base_hash);
        }
    }

    // Legacy snapshot JSON without slide_* fields deserializes to zeros.
    let mut v = serde_json::to_value(&base).unwrap();
    for f in v["fighters"].as_array_mut().unwrap() {
        let obj = f.as_object_mut().unwrap();
        obj.remove("slide_total_ticks");
        obj.remove("slide_ticks_left");
        obj.remove("slide_keep_q8");
    }
    let decoded: GameSnapshot = serde_json::from_value(v).unwrap();
    assert_eq!(StateHash::canonical_bytes(&decoded), base_bytes);
}

#[test]
fn wp4_launch_state_hash_section2() {
    let base = SimulationBootstrap::greybox_match(11);
    let base_bytes = StateHash::canonical_bytes(&base);
    let base_hash = StateHash::hash(&base);
    assert!(!base_bytes.windows(4).any(|w| w == b"AFP1"));

    // Byte sensitivity to each of the 7 launch fields across both slots, plus round-trip and reset.
    let mut seen_hashes = std::collections::HashSet::from([base_hash]);
    for slot in [0usize, 1] {
        for field in 0..7 {
            let mut s = base.clone();
            match field {
                0 => s.fighters[slot].launch_active = true,
                1 => s.fighters[slot].juggle_count = 1,
                2 => s.fighters[slot].launch_gravity = 256,
                3 => s.fighters[slot].bounce_y = -1024,
                4 => s.fighters[slot].wall_splat_ticks = 10,
                5 => s.fighters[slot].wall_hold_left = 5,
                _ => s.fighters[slot].secondary_used = true,
            }
            let bytes = StateHash::canonical_bytes(&s);
            assert!(bytes.starts_with(&base_bytes), "prefix changed");
            assert_eq!(&bytes[base_bytes.len()..base_bytes.len() + 5], b"AFP1\x02");
            let h = StateHash::hash(&s);
            assert!(seen_hashes.insert(h), "collision for slot={slot} field={field}");

            let round: GameSnapshot =
                serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!(round, s);
            assert_eq!(StateHash::hash(&round), h);

            s.fighters[slot].launch_active = false;
            s.fighters[slot].juggle_count = 0;
            s.fighters[slot].launch_gravity = 0;
            s.fighters[slot].bounce_y = 0;
            s.fighters[slot].wall_splat_ticks = 0;
            s.fighters[slot].wall_hold_left = 0;
            s.fighters[slot].secondary_used = false;
            assert_eq!(StateHash::canonical_bytes(&s), base_bytes);
            assert_eq!(StateHash::hash(&s), base_hash);
        }
    }

    // Exact section 2 encoding (tag 2, count 2, slot 0 populated, slot 1 default).
    let mut sec2 = base.clone();
    sec2.fighters[0].launch_active = true;
    sec2.fighters[0].juggle_count = 2;
    sec2.fighters[0].launch_gravity = 256;
    sec2.fighters[0].bounce_y = -1024;
    sec2.fighters[0].wall_splat_ticks = 10;
    sec2.fighters[0].wall_hold_left = 5;
    sec2.fighters[0].secondary_used = true;
    let sec2_trailer: Vec<u8> = vec![
        b'A', b'F', b'P', b'1',
        2, 2,
        1, 2, 0x80, 0x02, 0x80, 0xF8, 10, 5, 1,
        0, 0, 0, 0, 0, 0, 0,
    ];
    let sec2_bytes = StateHash::canonical_bytes(&sec2);
    assert_eq!(&sec2_bytes[base_bytes.len()..], sec2_trailer.as_slice());

    // Combined section 1 + section 2 in order (AFP1, tag 1 ..., tag 2 ...).
    let mut both = sec2.clone();
    both.fighters[1].slide_total_ticks = 12;
    both.fighters[1].slide_ticks_left = 6;
    both.fighters[1].slide_keep_q8 = 192;
    let both_trailer: Vec<u8> = vec![
        b'A', b'F', b'P', b'1',
        1, 2,
        0, 0, 0,
        12, 6, 0xC0, 0x01,
        2, 2,
        1, 2, 0x80, 0x02, 0x80, 0xF8, 10, 5, 1,
        0, 0, 0, 0, 0, 0, 0,
    ];
    let both_bytes = StateHash::canonical_bytes(&both);
    assert_eq!(&both_bytes[base_bytes.len()..], both_trailer.as_slice());

    // Legacy snapshot JSON without the 7 launch fields deserializes cleanly to defaults.
    let mut v = serde_json::to_value(&base).unwrap();
    for f in v["fighters"].as_array_mut().unwrap() {
        let obj = f.as_object_mut().unwrap();
        for key in [
            "launch_active",
            "juggle_count",
            "launch_gravity",
            "bounce_y",
            "wall_splat_ticks",
            "wall_hold_left",
            "secondary_used",
        ] {
            obj.remove(key);
        }
    }
    let decoded: GameSnapshot = serde_json::from_value(v).unwrap();
    assert_eq!(StateHash::canonical_bytes(&decoded), base_bytes);
}

#[test]
fn wp4_launch_validation_native_and_embedded() {
    use fight_core::{
        DEFAULT_LAUNCH_GRAVITY_STEP, FighterLoadError, LaunchProfile, LaunchVector,
    };
    use serde_json::json;

    let (dir, fighter_bytes, sheet_bytes) = load_solis_raw_files();
    let base: serde_json::Value = serde_json::from_slice(&fighter_bytes).unwrap();
    let moves = base["moves"].as_array().unwrap();
    let normal_idx = moves
        .iter()
        .position(|m| {
            m["projectile"].is_null()
                && m["guard"].as_str() != Some("throw")
                && m["knockdown"].as_bool() != Some(true)
                && m["hits"].is_null()
                && m["active"].as_i64().unwrap_or(0) >= 2
                && m["hitstun"].as_i64().unwrap_or(0) > 0
        })
        .expect("normal multi-active move");
    let proj_idx = moves.iter().position(|m| !m["projectile"].is_null()).expect("projectile move");
    let throw_idx =
        moves.iter().position(|m| m["guard"].as_str() == Some("throw")).expect("throw move");

    // Default absent launch is None.
    let (nat, emb) = load_both_paths(&base, &sheet_bytes, &dir);
    assert_eq!(nat.unwrap().moves[normal_idx].launch, None);
    assert_eq!(emb.unwrap().moves[normal_idx].launch, None);

    // Valid move-level launch with defaults + boundary values, and explicit null.
    let mut valid_defaults = base.clone();
    valid_defaults["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -3072}});
    let (nat, emb) = load_both_paths(&valid_defaults, &sheet_bytes, &dir);
    let (nat, emb) = (nat.unwrap(), emb.unwrap());
    assert_eq!(
        nat.moves[normal_idx].launch,
        Some(LaunchProfile {
            ground: Some(LaunchVector { x: 0, y: -3072 }),
            air: None,
            gravity: None,
            gravity_step: DEFAULT_LAUNCH_GRAVITY_STEP,
            bounce_y: 0,
            wall_splat_ticks: 0,
        })
    );
    assert_eq!(nat, emb);

    let mut valid_full = base.clone();
    valid_full["moves"][normal_idx]["launch"] = json!({
        "ground": {"x": 2048, "y": -1024},
        "air": {"x": 512, "y": -1536},
        "gravity": 160,
        "gravityStep": 0,
        "bounceY": -1536,
        "wallSplatTicks": 0
    });
    let (nat, emb) = load_both_paths(&valid_full, &sheet_bytes, &dir);
    let (nat, emb) = (nat.unwrap(), emb.unwrap());
    assert_eq!(
        nat.moves[normal_idx].launch,
        Some(LaunchProfile {
            ground: Some(LaunchVector { x: 2048, y: -1024 }),
            air: Some(LaunchVector { x: 512, y: -1536 }),
            gravity: Some(160),
            gravity_step: 0,
            bounce_y: -1536,
            wall_splat_ticks: 0,
        })
    );
    assert_eq!(nat, emb);

    // Valid per-hit launch with wallSplatTicks + max gravity/gravityStep, and explicit null.
    let mut valid_hits = base.clone();
    valid_hits["moves"][normal_idx]["launch"] = json!(null);
    valid_hits["moves"][normal_idx]["hits"] = json!([
        {
            "activeFrame": 0, "damage": 30, "hitstun": 10, "blockstun": 8, "hitstop": 4,
            "launch": {
                "air": {"x": 256, "y": -1280},
                "gravity": 384,
                "gravityStep": 128,
                "bounceY": 0,
                "wallSplatTicks": 12
            }
        },
        {
            "activeFrame": 1, "damage": 40, "hitstun": 12, "blockstun": 8, "hitstop": 4,
            "launch": null
        }
    ]);
    let (nat, emb) = load_both_paths(&valid_hits, &sheet_bytes, &dir);
    let (nat, emb) = (nat.unwrap(), emb.unwrap());
    assert_eq!(nat.moves[normal_idx].launch, None);
    assert_eq!(
        nat.moves[normal_idx].hits[0].launch,
        Some(LaunchProfile {
            ground: None,
            air: Some(LaunchVector { x: 256, y: -1280 }),
            gravity: Some(384),
            gravity_step: 128,
            bounce_y: 0,
            wall_splat_ticks: 12,
        })
    );
    assert_eq!(nat.moves[normal_idx].hits[1].launch, None);
    assert_eq!(nat, emb);

    // Earlier per-hit launch is allowed even when move has knockdown: true (final hit has no launch).
    let mut valid_early_kd = valid_hits.clone();
    valid_early_kd["moves"][normal_idx]["knockdown"] = json!(true);
    let (nat, emb) = load_both_paths(&valid_early_kd, &sheet_bytes, &dir);
    assert!(nat.is_ok() && emb.is_ok());

    // Semantic validation failures (InvalidLaunchProfile) on both native and embedded paths.
    let ok_launch = json!({"ground": {"x": 512, "y": -2048}});
    let invalid_cases: Vec<(&str, Box<dyn Fn(&mut serde_json::Value)>)> = vec![
        ("neither_vec", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({}))),
        ("x_neg", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": -1, "y": -2048}}))),
        ("x_hi", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 2049, "y": -2048}}))),
        ("y_lo", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"air": {"x": 0, "y": -3073}}))),
        ("y_hi", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"air": {"x": 0, "y": -1023}}))),
        ("grav_lo", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "gravity": 159}))),
        ("grav_hi", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "gravity": 385}))),
        ("step_neg", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "gravityStep": -1}))),
        ("step_hi", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "gravityStep": 129}))),
        ("bounce_lo", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "bounceY": -1537}))),
        ("bounce_hi", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "bounceY": -767}))),
        ("bounce_pos", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "bounceY": 1}))),
        ("wall_neg", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "wallSplatTicks": -1}))),
        ("wall_hi", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "wallSplatTicks": 13}))),
        ("both_sec", Box::new(move |v| v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 0, "y": -2048}, "bounceY": -768, "wallSplatTicks": 1}))),
        ("proj", Box::new(move |v| v["moves"][proj_idx]["launch"] = ok_launch.clone())),
        ("throw", Box::new(move |v| v["moves"][throw_idx]["launch"] = json!({"ground": {"x": 512, "y": -2048}}))),
        ("hitstun_zero", Box::new(move |v| {
            v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 512, "y": -2048}});
            v["moves"][normal_idx]["hitstun"] = json!(0);
        })),
        ("hit_hitstun_zero", Box::new(move |v| {
            v["moves"][normal_idx]["hits"] = json!([
                {"activeFrame": 0, "damage": 30, "hitstun": 0, "blockstun": 8, "hitstop": 4, "launch": {"ground": {"x": 512, "y": -2048}}}
            ]);
        })),
        ("final_hit_inherits_zero_hitstun", Box::new(move |v| {
            v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 512, "y": -2048}});
            v["moves"][normal_idx]["hits"] = json!([
                {"activeFrame": 0, "damage": 20, "hitstun": 8, "blockstun": 6, "hitstop": 4},
                {"activeFrame": 1, "damage": 30, "hitstun": 0, "blockstun": 6, "hitstop": 4}
            ]);
        })),
        ("final_kd_move", Box::new(move |v| {
            v["moves"][normal_idx]["launch"] = json!({"ground": {"x": 512, "y": -2048}});
            v["moves"][normal_idx]["knockdown"] = json!(true);
        })),
        ("final_kd_hit", Box::new(move |v| {
            v["moves"][normal_idx]["knockdown"] = json!(true);
            v["moves"][normal_idx]["hits"] = json!([
                {"activeFrame": 0, "damage": 20, "hitstun": 8, "blockstun": 6, "hitstop": 4},
                {"activeFrame": 1, "damage": 30, "hitstun": 10, "blockstun": 6, "hitstop": 4, "launch": {"ground": {"x": 512, "y": -2048}}}
            ]);
        })),
    ];
    for (label, mutate) in invalid_cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        let (nat, emb) = load_both_paths(&bad, &sheet_bytes, &dir);
        for res in [nat, emb] {
            match res {
                Err(FighterLoadError::InvalidLaunchProfile(msg)) => {
                    assert!(msg.contains("solis"), "{label}: {msg}");
                }
                other => panic!("{label}: expected InvalidLaunchProfile, got {other:?}"),
            }
        }
    }

    // Unknown members, missing pair members, and fractional numbers rejected at decode.
    for (label, val) in [
        ("unknown_profile", json!({"ground": {"x": 512, "y": -2048}, "extra": 1})),
        ("unknown_vec", json!({"ground": {"x": 512, "y": -2048, "z": 0}})),
        ("missing_x", json!({"ground": {"y": -2048}})),
        ("missing_y", json!({"air": {"x": 512}})),
        ("frac_x", json!({"ground": {"x": 512.5, "y": -2048}})),
        ("frac_y", json!({"ground": {"x": 512, "y": -2048.25}})),
        ("frac_grav", json!({"ground": {"x": 512, "y": -2048}, "gravity": 256.5})),
        ("frac_step", json!({"ground": {"x": 512, "y": -2048}, "gravityStep": 16.5})),
        ("frac_bounce", json!({"ground": {"x": 512, "y": -2048}, "bounceY": -1024.5})),
        ("frac_wall", json!({"ground": {"x": 512, "y": -2048}, "wallSplatTicks": 4.5})),
    ] {
        let mut bad = base.clone();
        bad["moves"][normal_idx]["launch"] = val;
        let (nat, emb) = load_both_paths(&bad, &sheet_bytes, &dir);
        assert!(matches!(nat, Err(FighterLoadError::DecodeFailed(_))), "{label}");
        assert!(matches!(emb, Err(FighterLoadError::DecodeFailed(_))), "{label}");
    }
}

#[test]
fn wp6_hurtbox_schema_validation_native_and_embedded() {
    use fight_core::FighterLoadError;
    use serde_json::json;

    let root = ContentPaths::repo_root();
    let dir = ContentPaths::fighter_directory("kestrel", &root);
    let fighter_bytes = std::fs::read(dir.join("fighter.json")).unwrap();
    let sheet_bytes = std::fs::read(dir.join("sheet.json")).unwrap();
    let mut base: serde_json::Value = serde_json::from_slice(&fighter_bytes).unwrap();
    // Build the unextended legacy control by removing the shipped WP-8 vulnerability fields.
    for m in base["moves"].as_array_mut().unwrap() {
        let frames = m["frames"].as_object_mut().unwrap();
        frames.remove("hurtByTick");
        frames.remove("whiffByRecovery");
    }

    let load_both = |val: &serde_json::Value| {
        let bytes = serde_json::to_vec(val).unwrap();
        let nat = FighterLoader::load_fighter_from_slices(&bytes, &sheet_bytes, Some(&dir));
        let emb = FighterLoader::load_fighter_from_slices(&bytes, &sheet_bytes, None);
        (nat, emb)
    };

    // Unextended content stays unchanged with None for both new optional fields,
    // and serializing MoveFrameBoxes omits them.
    let (nat_base, emb_base) = load_both(&base);
    let (nat_base, emb_base) = (nat_base.unwrap(), emb_base.unwrap());
    assert_eq!(nat_base, emb_base);
    for m in &nat_base.moves {
        assert_eq!(m.frames.hurt_by_tick, None);
        assert_eq!(m.frames.whiff_by_recovery, None);
        let ser = serde_json::to_value(&m.frames).unwrap();
        let obj = ser.as_object().unwrap();
        assert!(!obj.contains_key("hurt_by_tick") && !obj.contains_key("whiff_by_recovery"));
    }

    let move_idx = nat_base.moves.iter().position(|m| m.id == "norm_hp").unwrap();
    let mv = &nat_base.moves[move_idx];
    let total = (mv.startup + mv.active + mv.recovery) as usize;
    let recovery = mv.recovery as usize;
    assert!(total >= 4 && recovery >= 2);

    // Valid hurtByTick (null entries + 1..=8 boxes, boundary coords/dims) and whiffByRecovery (0..=4 boxes).
    let mut valid = base.clone();
    let mut hurt_ticks: Vec<serde_json::Value> = vec![json!(null); total];
    hurt_ticks[0] = json!([
        {"x": -1024, "y": -1024, "w": 1, "h": 1},
        {"x": 1024, "y": 1024, "w": 1024, "h": 1024}
    ]);
    hurt_ticks[mv.startup as usize] = json!([
        {"x": -12, "y": -92, "w": 24, "h": 24},
        {"x": -18, "y": -68, "w": 36, "h": 44},
        {"x": 16, "y": -62, "w": 32, "h": 14},
        {"x": -14, "y": -24, "w": 12, "h": 24},
        {"x": 2, "y": -24, "w": 12, "h": 24},
        {"x": -22, "y": -60, "w": 10, "h": 12},
        {"x": 48, "y": -60, "w": 10, "h": 10},
        {"x": 0, "y": -80, "w": 8, "h": 8}
    ]);
    let mut whiff_rec: Vec<serde_json::Value> = vec![json!([]); recovery];
    whiff_rec[0] = json!([
        {"x": 30, "y": -62, "w": 28, "h": 14},
        {"x": 58, "y": -62, "w": 12, "h": 12},
        {"x": 20, "y": -48, "w": 10, "h": 10},
        {"x": 40, "y": -48, "w": 10, "h": 10}
    ]);
    valid["moves"][move_idx]["frames"]["hurtByTick"] = json!(hurt_ticks);
    valid["moves"][move_idx]["frames"]["whiffByRecovery"] = json!(whiff_rec);
    let (nat, emb) = load_both(&valid);
    let (nat, emb) = (nat.unwrap(), emb.unwrap());
    assert_eq!(nat, emb);
    let loaded_frames = &nat.moves[move_idx].frames;
    assert_eq!(loaded_frames.hurt_by_tick.as_ref().unwrap().len(), total);
    assert_eq!(loaded_frames.hurt_by_tick.as_ref().unwrap()[0].as_ref().unwrap().len(), 2);
    assert!(loaded_frames.hurt_by_tick.as_ref().unwrap()[1].is_none());
    assert_eq!(
        loaded_frames.hurt_by_tick.as_ref().unwrap()[mv.startup as usize].as_ref().unwrap().len(),
        8
    );
    assert_eq!(loaded_frames.whiff_by_recovery.as_ref().unwrap().len(), recovery);
    assert_eq!(loaded_frames.whiff_by_recovery.as_ref().unwrap()[0].len(), 4);
    assert!(loaded_frames.whiff_by_recovery.as_ref().unwrap()[1].is_empty());

    // Explicit null for both fields is treated as legacy None.
    let mut explicit_null = base.clone();
    explicit_null["moves"][move_idx]["frames"]["hurtByTick"] = json!(null);
    explicit_null["moves"][move_idx]["frames"]["whiffByRecovery"] = json!(null);
    let (nat, emb) = load_both(&explicit_null);
    assert_eq!(nat.unwrap(), emb.unwrap());

    // Semantic validation failures with fighter/move/field/index context on both loaders.
    let ok_box = json!({"x": 0, "y": -50, "w": 20, "h": 20});
    let invalid_cases: Vec<(&str, &str, Box<dyn Fn(&mut serde_json::Value)>)> = vec![
        ("hurt_bad_len_short", "frames.hurtByTick", Box::new(move |v| {
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(vec![json!(null); total - 1]);
        })),
        ("hurt_bad_len_long", "frames.hurtByTick", Box::new(move |v| {
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(vec![json!(null); total + 1]);
        })),
        ("hurt_empty_set", "frames.hurtByTick[2]", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[2] = json!([]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("hurt_too_many", "frames.hurtByTick[1]", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[1] = json!(vec![ok_box.clone(); 9]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("hurt_x_lo", "frames.hurtByTick[0][0].x", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": -1025, "y": 0, "w": 10, "h": 10}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("hurt_x_hi", "frames.hurtByTick[0][0].x", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": 1025, "y": 0, "w": 10, "h": 10}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("hurt_y_lo", "frames.hurtByTick[0][0].y", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": 0, "y": -1025, "w": 10, "h": 10}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("hurt_y_hi", "frames.hurtByTick[0][0].y", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": 0, "y": 1025, "w": 10, "h": 10}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("hurt_w_zero", "frames.hurtByTick[0][0].w", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": 0, "y": 0, "w": 0, "h": 10}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("hurt_w_hi", "frames.hurtByTick[0][0].w", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": 0, "y": 0, "w": 1025, "h": 10}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("hurt_h_neg", "frames.hurtByTick[0][0].h", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": 0, "y": 0, "w": 10, "h": -1}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("hurt_h_hi", "frames.hurtByTick[0][0].h", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": 0, "y": 0, "w": 10, "h": 1025}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("whiff_bad_len", "frames.whiffByRecovery", Box::new(move |v| {
            v["moves"][move_idx]["frames"]["whiffByRecovery"] = json!(vec![json!([]); recovery + 1]);
        })),
        ("whiff_too_many", "frames.whiffByRecovery[1]", Box::new(move |v| {
            let mut arr = vec![json!([]); recovery];
            arr[1] = json!(vec![json!({"x": 0, "y": -50, "w": 20, "h": 20}); 5]);
            v["moves"][move_idx]["frames"]["whiffByRecovery"] = json!(arr);
        })),
        ("whiff_bad_dim", "frames.whiffByRecovery[0][0].w", Box::new(move |v| {
            let mut arr = vec![json!([]); recovery];
            arr[0] = json!([{"x": 10, "y": -50, "w": 0, "h": 20}]);
            v["moves"][move_idx]["frames"]["whiffByRecovery"] = json!(arr);
        })),
        ("total_over_600", "frames.hurtByTick", Box::new(move |v| {
            v["moves"][move_idx]["recovery"] = json!(601);
            v["moves"][move_idx]["velocities"] = json!([]);
            v["moves"][move_idx]["frames"]["hurtByTick"] =
                json!(vec![json!(null); (mv.startup + mv.active + 601) as usize]);
        })),
    ];
    for (label, expected_field, mutate) in invalid_cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        let (nat, emb) = load_both(&bad);
        for res in [nat, emb] {
            match res {
                Err(FighterLoadError::InvalidHurtboxProfile(msg)) => {
                    assert!(
                        msg.contains("kestrel")
                            && msg.contains("norm_hp")
                            && msg.contains(expected_field),
                        "{label}: missing context in {msg}"
                    );
                }
                other => panic!("{label}: expected InvalidHurtboxProfile, got {other:?}"),
            }
        }
    }

    // Unknown members, fractional numbers, and array-encoded boxes rejected with full
    // fighter/move/field/index context on both native and embedded loaders.
    let context_cases: Vec<(&str, &str, Box<dyn Fn(&mut serde_json::Value)>)> = vec![
        ("unknown_frames_member", "frames.extraBoxes", Box::new(move |v| {
            v["moves"][move_idx]["frames"]["extraBoxes"] = json!([]);
        })),
        ("unknown_hurt_box_member", "frames.hurtByTick[0][0].tag", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": 0, "y": -50, "w": 20, "h": 20, "tag": "head"}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("unknown_whiff_box_member", "frames.whiffByRecovery[0][0].extra", Box::new(move |v| {
            let mut arr = vec![json!([]); recovery];
            arr[0] = json!([{"x": 0, "y": -50, "w": 20, "h": 20, "extra": 1}]);
            v["moves"][move_idx]["frames"]["whiffByRecovery"] = json!(arr);
        })),
        ("fractional_hurt_x", "frames.hurtByTick[0][0].x", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([{"x": 1.5, "y": -50, "w": 20, "h": 20}]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("fractional_whiff_w", "frames.whiffByRecovery[0][0].w", Box::new(move |v| {
            let mut arr = vec![json!([]); recovery];
            arr[0] = json!([{"x": 0, "y": -50, "w": 20.0, "h": 20}]);
            v["moves"][move_idx]["frames"]["whiffByRecovery"] = json!(arr);
        })),
        ("array_encoded_hurt_box", "frames.hurtByTick[0][0]", Box::new(move |v| {
            let mut arr = vec![json!(null); total];
            arr[0] = json!([[0, -50, 20, 20]]);
            v["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
        })),
        ("array_encoded_whiff_box", "frames.whiffByRecovery[0][0]", Box::new(move |v| {
            let mut arr = vec![json!([]); recovery];
            arr[0] = json!([[0, -50, 20, 20]]);
            v["moves"][move_idx]["frames"]["whiffByRecovery"] = json!(arr);
        })),
    ];
    for (label, expected_field, mutate) in context_cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        let (nat, emb) = load_both(&bad);
        for (path_kind, res) in [("native", nat), ("embedded", emb)] {
            match res {
                Err(FighterLoadError::InvalidHurtboxProfile(msg)) => {
                    assert!(
                        msg.contains("kestrel")
                            && msg.contains(&format!("moves[{move_idx}]"))
                            && msg.contains("norm_hp")
                            && msg.contains(expected_field),
                        "{label} ({path_kind}): missing context in {msg}"
                    );
                }
                other => panic!("{label} ({path_kind}): expected InvalidHurtboxProfile, got {other:?}"),
            }
        }
    }

    // Also verify native directory entry points (load_fighter & load_fighter_json) report full context.
    let tmp_dir = std::env::temp_dir().join(format!(
        "af_wp6_loader_ctx_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let mut bad_disk = base.clone();
    let mut arr = vec![json!(null); total];
    arr[0] = json!([{"x": 1.5, "y": -50, "w": 20, "h": 20}]);
    bad_disk["moves"][move_idx]["frames"]["hurtByTick"] = json!(arr);
    std::fs::write(tmp_dir.join("fighter.json"), serde_json::to_vec(&bad_disk).unwrap()).unwrap();
    std::fs::write(tmp_dir.join("sheet.json"), &sheet_bytes).unwrap();
    let disk_err = FighterLoader::load_fighter(&tmp_dir).unwrap_err();
    let json_err = FighterLoader::load_fighter_json(&tmp_dir).unwrap_err();
    let _ = std::fs::remove_dir_all(&tmp_dir);
    for (entry, err) in [("load_fighter", disk_err), ("load_fighter_json", json_err)] {
        match err {
            FighterLoadError::InvalidHurtboxProfile(msg) => {
                assert!(
                    msg.contains("kestrel")
                        && msg.contains(&format!("moves[{move_idx}]"))
                        && msg.contains("norm_hp")
                        && msg.contains("frames.hurtByTick[0][0].x"),
                    "{entry}: missing context in {msg}"
                );
            }
            other => panic!("{entry}: expected InvalidHurtboxProfile, got {other:?}"),
        }
    }
}

#[test]
fn wp6_pure_selector_invulnerability_throw_scope_and_degenerate_legacy() {
    use fight_core::{
        FighterState, FighterStepper, HurtboxQueryKind, HurtboxSelector, MovePhaseMath,
    };
    use std::collections::BTreeMap;

    let mut def = load("kestrel");
    let move_idx = def.moves.iter().position(|m| m.id == "norm_hp").unwrap();
    let mv = &mut def.moves[move_idx];
    let total = MovePhaseMath::total_frames(mv) as usize;
    let startup = mv.startup;
    let active = mv.active;
    let recovery = mv.recovery;

    let head = Hitbox::new(-10, -90, 20, 20);
    let torso = Hitbox::new(-16, -70, 32, 46);
    let limb = Hitbox::new(16, -64, 34, 14);
    let whiff_tip = Hitbox::new(50, -64, 24, 14);
    let whiff_late = Hitbox::new(36, -64, 18, 14);

    let mut by_tick = vec![None; total];
    by_tick[startup as usize] = Some(vec![head, torso, limb]);
    by_tick[(startup + active) as usize] = Some(vec![head, torso]);
    mv.frames.hurt_by_tick = Some(by_tick);

    let mut by_rec = vec![Vec::new(); recovery as usize];
    by_rec[0] = vec![whiff_tip];
    by_rec[(recovery - 1) as usize] = vec![whiff_late];
    mv.frames.whiff_by_recovery = Some(by_rec);
    mv.invulnerable_frames = vec![startup, startup + active];

    let mut stepper = FighterStepper::new(BTreeMap::from([(def.id.clone(), def.clone())]));

    // Explicit invulnerableFrames wins over both hurtByTick and whiffByRecovery.
    let mut f = FighterState {
        kind: Kind::AttackActive,
        active_move_id: "norm_hp".into(),
        state_tick: startup,
        attack_contact: false,
        ..Default::default()
    };
    let sel = HurtboxSelector::select(&f, &def, startup, false, HurtboxQueryKind::Strike);
    assert!(sel.explicitly_invulnerable);
    assert!(sel.all().is_empty());
    assert!(sel.is_invulnerable());
    assert!(stepper.is_invulnerable(&f, &def.id));

    // Explicit invulnerability on recovery tick suppresses both base and whiff extras.
    f.kind = Kind::AttackRecovery;
    f.state_tick = startup + active;
    let sel_rec_inv =
        HurtboxSelector::select(&f, &def, startup + active, false, HurtboxQueryKind::Strike);
    assert!(sel_rec_inv.explicitly_invulnerable);
    assert!(sel_rec_inv.whiff_extras.is_empty());
    assert!(stepper.is_invulnerable(&f, &def.id));

    // Remove invulnerableFrames to inspect authored multi-box & whiff selection.
    def.moves[move_idx].invulnerable_frames.clear();
    stepper.register_definition(def.clone());

    // Strike query on active tick uses hurtByTick; Throw query stays on legacy active hurtbox.
    f.kind = Kind::AttackActive;
    f.state_tick = startup;
    let strike_sel = HurtboxSelector::select(&f, &def, startup, false, HurtboxQueryKind::Strike);
    assert_eq!(strike_sel.base, vec![head, torso, limb]);
    assert!(strike_sel.whiff_extras.is_empty());
    assert!(!stepper.is_invulnerable(&f, &def.id));

    let throw_sel = HurtboxSelector::select(&f, &def, startup, false, HurtboxQueryKind::Throw);
    assert_eq!(throw_sel.base, vec![def.moves[move_idx].frames.hurt[0]]);
    assert!(throw_sel.whiff_extras.is_empty());

    // First recovery tick: whiff extras appended only when attack_contact is false; throw ignores them.
    f.kind = Kind::AttackRecovery;
    f.state_tick = startup + active;
    let whiff_first =
        HurtboxSelector::select(&f, &def, startup + active, false, HurtboxQueryKind::Strike);
    assert_eq!(whiff_first.base, vec![head, torso]);
    assert_eq!(whiff_first.whiff_extras, vec![whiff_tip]);

    let contact_first =
        HurtboxSelector::select(&f, &def, startup + active, true, HurtboxQueryKind::Strike);
    assert_eq!(contact_first.base, vec![head, torso]);
    assert!(contact_first.whiff_extras.is_empty());

    let throw_rec =
        HurtboxSelector::select(&f, &def, startup + active, false, HurtboxQueryKind::Throw);
    assert!(throw_rec.whiff_extras.is_empty());
    assert_ne!(throw_rec.base, vec![head, torso]);

    // Held air recovery holds the last whiffByRecovery sample.
    f.position.y = Fixed::from_pixels(-30);
    f.state_tick = MovePhaseMath::total_frames(&def.moves[move_idx]) - 1;
    let held_air = HurtboxSelector::select(
        &f,
        &def,
        MovePhaseMath::total_frames(&def.moves[move_idx]) + 5,
        false,
        HurtboxQueryKind::Strike,
    );
    assert_eq!(held_air.whiff_extras, vec![whiff_late]);

    // Degenerate legacy placeholder {0,0,0,0} on active frame preserves legacy invulnerability.
    let mut legacy_def = load("kestrel");
    let lp_idx = legacy_def.moves.iter().position(|m| m.id == "norm_lp").unwrap();
    legacy_def.moves[lp_idx].frames.hurt_by_tick = None;
    legacy_def.moves[lp_idx].frames.whiff_by_recovery = None;
    legacy_def.moves[lp_idx].frames.hurt[0] = Hitbox::new(0, 0, 0, 0);
    let legacy_stepper =
        FighterStepper::new(BTreeMap::from([(legacy_def.id.clone(), legacy_def.clone())]));
    let legacy_f = FighterState {
        kind: Kind::AttackActive,
        active_move_id: "norm_lp".into(),
        state_tick: legacy_def.moves[lp_idx].startup,
        ..Default::default()
    };
    assert!(legacy_stepper.is_invulnerable(&legacy_f, &legacy_def.id));
    let legacy_boxes =
        MovePhaseMath::frame_boxes(&legacy_def.moves[lp_idx], legacy_def.moves[lp_idx].startup);
    assert!(MovePhaseMath::is_invulnerable_frame(&legacy_boxes));
}

#[test]
fn wp8_all_pairings_on_all_stages_are_deterministic_and_bodies_stay_inside() {
    use fight_core::{BoxMath, CollisionResolver};

    const TICKS: usize = 600;
    let root = ContentPaths::repo_root();
    let defs = SHIPPED_FIGHTER_IDS.map(load);
    let mut matches = 0usize;
    let mismatches = 0usize;
    let escapes = 0usize;
    let mut saturations = 0usize;

    for stage in StageBoundsLoader::SHIPPED_STAGE_IDS {
        let (left, right) = StageBoundsLoader::play_bounds(stage, &root).expect("stage bounds");
        for (a, p1) in defs.iter().enumerate() {
            for (b, p2) in defs.iter().enumerate() {
                let seed = (a * defs.len() + b + 1) as u64;
                let (mut sim1, mut snap1) = roster_match_on_stage(p1, p2, stage, seed);
                let (mut sim2, mut snap2) = roster_match_on_stage(p1, p2, stage, seed);
                let mut script = SeededRNG::new(seed);
                let case = format!("{stage}: {} vs {}", p1.id, p2.id);
                assert_eq!(
                    StateHash::hash(&snap1),
                    StateHash::hash(&snap2),
                    "{case} tick 0"
                );
                for tick in 0..TICKS {
                    let frames: [InputFrame; 2] = [0usize, 1].map(|slot| {
                        let dir = Direction::from_raw(script.next_bounded(10) as i8);
                        let buttons = match script.next_bounded(3) {
                            0 => script.next_bounded(16) as u8,
                            _ => 0,
                        };
                        // Every fourth 100-tick window, drive both fighters outward to the walls.
                        if (tick / 100) % 4 == 3 {
                            let out = if slot == 0 {
                                Direction::Left
                            } else {
                                Direction::Right
                            };
                            return InputFrame::new(out, 0);
                        }
                        InputFrame::new(dir.unwrap_or_default(), buttons)
                    });
                    sim1.step(&frames, &mut snap1);
                    sim2.step(&frames, &mut snap2);
                    if StateHash::hash(&snap1) != StateHash::hash(&snap2) {
                        panic!("{case}: hash mismatch at tick {tick}");
                    }
                    SnapshotInvariants::check(&snap1, [p1, p2], left, right)
                        .unwrap_or_else(|e| panic!("{case}: {e}"));
                    for (slot, def) in [p1, p2].into_iter().enumerate() {
                        let f = &snap1.fighters[slot];
                        let body = BoxMath::world_box(
                            f.position.x.raw,
                            f.position.y.raw,
                            CollisionResolver::resolved_pushbox(f, def),
                            f.facing_right,
                        );
                        if body.left < left * Fixed::SCALE || body.right > right * Fixed::SCALE {
                            panic!(
                                "{case}: slot {slot} body escaped at tick {tick}: [{}, {}] outside [{left}, {right}] px",
                                body.left, body.right
                            );
                        }
                        for v in [
                            f.position.x.raw,
                            f.position.y.raw,
                            f.velocity.x.raw,
                            f.velocity.y.raw,
                            f.momentum_x,
                            f.pushback_remaining,
                        ] {
                            if v == i32::MAX || v == i32::MIN {
                                saturations += 1;
                            }
                        }
                        assert!(
                            f.pushback_remaining.abs() <= 2048 * Fixed::SCALE,
                            "{case}: slide exceeds 2048 px at tick {tick}"
                        );
                    }
                }
                matches += 1;
            }
        }
    }
    println!(
        "WP8-DETERMINISM matches={matches} ticks_per_match={TICKS} runs=2 hash_mismatches={mismatches} body_escapes={escapes} saturations={saturations}"
    );
    assert_eq!(matches, 64 * 4);
    assert_eq!(mismatches, 0);
    assert_eq!(escapes, 0);
    assert_eq!(saturations, 0);
}

#[test]
fn wp8_shipped_roster_profiles_match_the_tuning_table() {
    use fight_core::{GuardLevel, LaunchVector, MovementParams, SlideProfile, StrikeStrength};

    let quick_f = vec![70, 100, 100, 100, 95, 90, 80, 65, 50, 35, 20, 10];
    let quick_b = vec![80, 100, 100, 95, 85, 70, 55, 40, 25, 10, 0, 0, 0, 0];
    let heavy_f = vec![
        35, 65, 85, 100, 100, 100, 95, 90, 80, 70, 60, 50, 35, 25, 15, 10,
    ];
    let heavy_b = vec![
        45, 75, 95, 100, 95, 90, 80, 70, 60, 50, 40, 30, 20, 10, 0, 0, 0, 0,
    ];
    // id, walk acceleration, gravity, forward jump, back jump, landing ticks, dash
    let table = [
        ("kestrel", 160, 256, 880, 832, 3, "quick"),
        ("bruno", 120, 272, 800, 768, 5, "heavy"),
        ("ilse", 136, 248, 800, 792, 4, "existing"),
        ("rook", 128, 264, 824, 784, 4, "heavy"),
        ("solis", 152, 256, 848, 800, 3, "existing"),
        ("vance", 128, 272, 816, 768, 5, "heavy"),
        ("vesper", 152, 248, 856, 832, 3, "quick"),
        ("kuroi", 176, 264, 944, 880, 2, "quick"),
    ];
    assert_eq!(table.len(), SHIPPED_FIGHTER_IDS.len());
    for (id, accel, gravity, forward, back, landing, dash) in table {
        let def = load(id);
        assert_eq!(
            def,
            FighterLoader::load_embedded_fighter(id).unwrap(),
            "{id} embedded"
        );
        assert_eq!(def.movement.walk_accel_q8, accel, "{id}");
        assert_eq!(
            (
                def.movement.idle_keep_q8,
                def.movement.crouch_keep_q8,
                def.movement.attack_keep_q8,
                def.movement.landing_keep_q8
            ),
            (96, 80, 128, 112),
            "{id}"
        );
        assert_eq!(def.jump_velocity_y, -3584, "{id}");
        assert_eq!(def.gravity, gravity, "{id}");
        assert_eq!(
            (
                def.movement.jump_forward_x,
                def.movement.jump_back_x,
                def.movement.landing_ticks
            ),
            (forward, back, landing),
            "{id}"
        );
        let (df, db) = match dash {
            "quick" => (quick_f.clone(), quick_b.clone()),
            "heavy" => (heavy_f.clone(), heavy_b.clone()),
            _ => (
                MovementParams::LEGACY_DASH_FORWARD_PCT.to_vec(),
                MovementParams::LEGACY_DASH_BACK_PCT.to_vec(),
            ),
        };
        assert_eq!(def.movement.dash_forward_pct, df, "{id}");
        assert_eq!(def.movement.dash_back_pct, db, "{id}");

        for state in [
            Kind::Idle,
            Kind::WalkForward,
            Kind::WalkBack,
            Kind::Crouch,
            Kind::Airborne,
        ] {
            let set = def.hurtboxes.iter().find(|h| h.state == state).unwrap();
            assert!(
                set.boxes.len() >= 3,
                "{id} {state:?} must have anatomical regions"
            );
        }

        let mut heavies = 0;
        for m in &def.moves {
            let heavy_normal = m.input_kind == MoveInputKind::Normal
                && m.strength == StrikeStrength::Heavy
                && m.guard_level != GuardLevel::ThrowAttack;
            if heavy_normal {
                heavies += 1;
                assert_eq!(
                    m.slide_hit,
                    Some(SlideProfile {
                        ticks: 20,
                        keep_q8: 224
                    }),
                    "{id} {}",
                    m.id
                );
                assert_eq!(
                    m.slide_block,
                    Some(SlideProfile {
                        ticks: 18,
                        keep_q8: 216
                    }),
                    "{id} {}",
                    m.id
                );
            } else {
                assert_eq!((m.slide_hit, m.slide_block), (None, None), "{id} {}", m.id);
            }
            let melee = m.projectile.is_none()
                && m.guard_level != GuardLevel::ThrowAttack
                && m.counter.is_none()
                && m.frames.hit.iter().any(|b| b.w > 0 && b.h > 0);
            if melee {
                let hurt = m
                    .frames
                    .hurt_by_tick
                    .as_ref()
                    .unwrap_or_else(|| panic!("{id} {} is a measured melee strike", m.id));
                assert_eq!(hurt.len() as i32, m.startup + m.active + m.recovery);
                for t in m.startup..m.startup + m.active {
                    assert!(
                        hurt[t as usize].as_ref().is_some_and(|b| b.len() >= 3),
                        "{id} {} {t}",
                        m.id
                    );
                }
                assert_eq!(
                    m.frames.whiff_by_recovery.as_ref().map(Vec::len),
                    Some(m.recovery as usize),
                    "{id} {}",
                    m.id
                );
            } else {
                assert!(
                    m.frames.hurt_by_tick.is_none(),
                    "{id} {} stays legacy",
                    m.id
                );
                assert!(
                    m.frames.whiff_by_recovery.is_none(),
                    "{id} {} stays legacy",
                    m.id
                );
            }
            if id == "kestrel" && m.id == "sp_crag_lp" {
                let l = m.launch.expect("Kestrel launcher");
                assert!(!m.knockdown);
                assert_eq!(l.ground, Some(LaunchVector { x: 640, y: -2048 }));
                assert_eq!(l.air, Some(LaunchVector { x: 512, y: -1536 }));
                assert_eq!((l.gravity, l.gravity_step), (Some(256), 32));
            } else {
                assert!(m.launch.is_none(), "{id} {}", m.id);
            }
            for l in m
                .launch
                .iter()
                .chain(m.hits.iter().filter_map(|h| h.launch.as_ref()))
            {
                assert_eq!(
                    (l.bounce_y, l.wall_splat_ticks),
                    (0, 0),
                    "{id} {} secondary effect",
                    m.id
                );
            }
        }
        assert_eq!(heavies, 2, "{id}");
    }

    let grey = load("greybox");
    assert_eq!(
        grey.movement,
        MovementParams::legacy(grey.walk_forward, grey.walk_back)
    );
    assert_eq!(grey.gravity, 256);
    for m in &grey.moves {
        assert!(m.slide_hit.is_none() && m.slide_block.is_none() && m.launch.is_none());
        assert!(m.frames.hurt_by_tick.is_none() && m.frames.whiff_by_recovery.is_none());
    }
}
