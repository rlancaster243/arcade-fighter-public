use std::collections::BTreeMap;

use fight_core::{
    Button, CollisionMatchContext, CollisionResolver, ContentPaths, Direction, FighterDef,
    FighterLoader, FighterStepper, Fixed, GameSnapshot, InputFrame, InputRingBuffer, MatchDirector,
    MatchMoveMetadataResolver, MatchRules, MotionMatcher, MotionParser, MotionPattern,
    MoveCommandTable, MoveInputKind, PostMatchSettle, RosterCommandTable, SHIPPED_FIGHTER_IDS,
    SeededRNG, Simulation, SimulationBootstrap, SnapshotInvariants, StageBoundsLoader, StateHash,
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

fn load(id: &str) -> FighterDef {
    FighterLoader::load_fighter(&ContentPaths::fighter_directory(id, &ContentPaths::repo_root()))
        .unwrap_or_else(|e| panic!("failed to load {id}: {e}"))
}

/// Production simulation stack for `p1` vs `p2` on stage1, both on full meter.
fn roster_match(p1: &FighterDef, p2: &FighterDef, seed: u64) -> (Simulation, GameSnapshot) {
    let root = ContentPaths::repo_root();
    let (left, right) = StageBoundsLoader::play_bounds("stage1", &root).expect("stage bounds");
    let commands = RosterCommandTable::commands(&[&p1.id, &p2.id], &root).expect("commands");
    let defs = vec![p1.clone(), p2.clone()];
    let by_id: BTreeMap<_, _> = defs.iter().map(|d| (d.id.clone(), d.clone())).collect();
    let sim = Simulation::new(
        Box::new(MotionParser::new(MoveCommandTable::new(commands))),
        Box::new(FighterStepper::new(by_id)),
        Box::new(CollisionResolver::new(CollisionMatchContext::new(
            defs.clone(),
            left,
            right,
        ))),
        Box::new(MatchDirector::new(
            MatchMoveMetadataResolver::from_fighter_defs(&defs),
        )),
    );
    let mut snap = SimulationBootstrap::greybox_match(seed);
    snap.fighter_ids = vec![p1.id.clone(), p2.id.clone()];
    snap.fighter_start_health = vec![p1.health, p2.health];
    for (f, def) in snap.fighters.iter_mut().zip([p1, p2]) {
        f.health = def.health;
        f.meter = MatchRules::METER_CAP;
    }
    (sim, snap)
}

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
    assert_eq!(StageBoundsLoader::play_bounds("stage3", &root).unwrap(), (-184, 184));
    assert_eq!(StageBoundsLoader::play_bounds("stage4", &root).unwrap(), (-196, 196));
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
                sim1.step(&frames, &mut snap1);
                sim2.step(&frames, &mut snap2);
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
