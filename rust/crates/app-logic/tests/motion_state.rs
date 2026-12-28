//! The motion state handed to renderers, checked against the real simulation.

use std::collections::BTreeMap;

use app_logic::{MatchSimulationFactory, RenderSnapshotBuilder};
use fight_core::{
    ContentPaths, Direction, FighterDef, Fixed, GameSnapshot, GroundMotion, InputFrame, Simulation,
    StateHash,
};
use render_api::{MotionPhase, MotionRenderState};

const LP: u8 = 1;
const LK: u8 = 4;

struct Bout {
    sim: Simulation,
    snap: GameSnapshot,
    builder: RenderSnapshotBuilder,
    headless: (Simulation, GameSnapshot),
    def: FighterDef,
}

impl Bout {
    /// Kestrel against herself, `gap` px apart.
    fn new(gap: i32) -> Self {
        let root = ContentPaths::repo_root();
        let def = MatchSimulationFactory::load_fighter("kestrel", &root);
        Self::with_def(def, gap)
    }

    fn with_def(def: FighterDef, gap: i32) -> Self {
        Self::with_setup(def, [-gap / 2, gap / 2], false, None)
    }

    fn with_setup(
        def: FighterDef,
        positions: [i32; 2],
        mirror: bool,
        air_y: Option<Fixed>,
    ) -> Self {
        let root = ContentPaths::repo_root();
        let id = def.id.as_str();
        let (sim, _) = MatchSimulationFactory::make(id, &def, id, &def, "stage1", &root).unwrap();
        let mut snap =
            MatchSimulationFactory::match_snapshot(1, &def, &def, vec![id.into(), id.into()]);
        for (fighter, x) in snap.fighters.iter_mut().zip(positions) {
            fighter.position.x = Fixed::from_pixels(if mirror { -x } else { x });
            fighter.facing_right ^= mirror;
            // roster_match starts full, but strike_mechanics::Bout clears both meters.
            fighter.meter = if air_y.is_some() { 0 } else { fight_core::MatchRules::METER_CAP };
        }
        if let Some(y) = air_y {
            snap.fighters[1].kind = fight_core::FighterStateKind::Airborne;
            snap.fighters[1].position.y = y;
        }
        let builder = RenderSnapshotBuilder::new()
            .with_definitions(BTreeMap::from([(id.to_string(), def.clone())]));
        let (headless, _) =
            MatchSimulationFactory::make(id, &def, id, &def, "stage1", &root).unwrap();
        let headless = (headless, snap.clone());
        Self { sim, snap, builder, def, headless }
    }

    /// One tick with P1's stick and buttons; returns both motions and the hitstop left.
    fn step(
        &mut self,
        stick: Direction,
        buttons: u8,
    ) -> (MotionRenderState, MotionRenderState, i32) {
        let inputs = [InputFrame::new(stick, buttons), InputFrame::new(Direction::Neutral, 0)];
        self.step_pair(inputs, "P1")
    }

    fn step_pair(
        &mut self,
        inputs: [InputFrame; 2],
        case: &str,
    ) -> (MotionRenderState, MotionRenderState, i32) {
        self.sim.step(&inputs, &mut self.snap);
        let (sim, snap) = &mut self.headless;
        sim.step(&inputs, snap);
        let tick = self.snap.tick;
        let before = StateHash::canonical_bytes(&self.snap);
        let render = self.builder.build(&self.snap, "stage1", 1.0 / 60.0);
        assert_eq!(before, StateHash::canonical_bytes(&self.snap), "{case} build at tick {tick}");
        let again = self.builder.build(&self.snap, "stage1", 1.0 / 60.0);
        for slot in 0..2 {
            assert_eq!(
                render.fighters[slot].motion, again.fighters[slot].motion,
                "{case} duplicate build at tick {tick}, slot {slot}"
            );
        }
        assert_eq!(before, StateHash::canonical_bytes(&self.snap), "{case} rebuild at tick {tick}");
        assert_eq!(before, StateHash::canonical_bytes(snap), "{case} headless at tick {tick}");
        (render.fighters[0].motion, render.fighters[1].motion, render.hitstop_remaining)
    }
}

#[test]
fn a_strike_reports_its_frame_data_and_holds_still_through_hitstop() {
    let mut bout = Bout::new(44);
    let jab = bout.def.moves.iter().find(|m| m.id == "norm_lp").unwrap().clone();
    let (first, before, _) = bout.step(Direction::Neutral, LP);
    assert_eq!((first.phase, first.tick), (MotionPhase::Strike, 0));
    assert_eq!(
        (first.startup, first.active, first.recovery),
        (jab.startup, jab.active, jab.recovery)
    );
    assert!(!first.heavy);

    let mut frozen = Vec::new();
    for _ in 0..40 {
        let (p1, p2, hitstop) = bout.step(Direction::Neutral, 0);
        if hitstop > 0 {
            frozen.push((p1, p2));
        } else if !frozen.is_empty() {
            break;
        }
    }
    // Contact comes on the first active tick, and nothing moves on for either fighter.
    let (p1, p2) = frozen[0];
    assert!(frozen.len() as i32 >= jab.hitstop);
    assert!(frozen.iter().all(|f| *f == (p1, p2)));
    assert_eq!((p1.serial, p1.tick), (first.serial, jab.startup));
    assert_eq!((p2.phase, p2.tick), (MotionPhase::Hitstun, 0));
    assert_eq!(p2.remaining, jab.hitstun);
    assert_ne!(p2.serial, before.serial);
    // Continue the byte and duplicate-build checks through recovery.
    for _ in 0..jab.active + jab.recovery {
        bout.step(Direction::Neutral, 0);
    }
}

#[test]
fn a_cancel_begins_a_new_motion() {
    let mut bout = Bout::new(44);
    let (jab, ..) = bout.step(Direction::Neutral, LP);
    let mut kick = None;
    for tick in 0..40 {
        // Tapped on and off, so one press lands inside the cancel window.
        let (p1, ..) = bout.step(Direction::Neutral, if tick % 2 == 0 { LK } else { 0 });
        if p1.serial != jab.serial {
            kick = Some(p1);
            break;
        }
    }
    let kick = kick.expect("jab cancels into the light kick");
    // Straight from strike to strike, without an idle frame in between.
    assert_eq!((kick.phase, kick.tick), (MotionPhase::Strike, 0));
    assert_eq!(kick.startup, bout.def.moves.iter().find(|m| m.id == "norm_lk").unwrap().startup);
}

#[test]
fn dashes_and_walks_are_told_apart_and_carry_their_timing() {
    let mut bout = Bout::new(200);
    let (walk, ..) = bout.step(Direction::Right, 0);
    assert_eq!((walk.phase, walk.walk_speed), (MotionPhase::WalkForward, bout.def.walk_forward));
    bout.step(Direction::Neutral, 0);
    let (dash, ..) = bout.step(Direction::Right, 0);
    assert_eq!(dash.phase, MotionPhase::DashForward);
    assert_eq!(dash.walk_speed, 0);
    let mut last = dash;
    while last.phase == MotionPhase::DashForward {
        assert_eq!(last.tick + last.remaining, GroundMotion::DASH_FORWARD_TICKS);
        assert_eq!(last.serial, dash.serial);
        last = bout.step(Direction::Neutral, 0).0;
    }
    assert_eq!(last.phase, MotionPhase::Neutral);

    // Custom forward and backdash lengths are reflected in tick + remaining on every dash tick.
    let mut custom_def = bout.def.clone();
    custom_def.movement.dash_forward_pct = vec![70, 100, 100, 95, 85, 75, 65, 50, 35, 20];
    custom_def.movement.dash_back_pct =
        vec![60, 100, 100, 95, 90, 85, 80, 75, 70, 65, 60, 50, 40, 30, 20, 10, 0, 0, 0, 0];
    let custom_fwd_len = custom_def.movement.dash_forward_pct.len() as i32;
    let custom_back_len = custom_def.movement.dash_back_pct.len() as i32;
    assert_ne!(custom_fwd_len, GroundMotion::DASH_FORWARD_TICKS);
    assert_ne!(custom_back_len, GroundMotion::DASH_BACK_TICKS);

    let mut custom_fwd = Bout::with_def(custom_def.clone(), 300);
    custom_fwd.step(Direction::Right, 0);
    custom_fwd.step(Direction::Neutral, 0);
    let (fwd, ..) = custom_fwd.step(Direction::Right, 0);
    assert_eq!(fwd.phase, MotionPhase::DashForward);
    assert_eq!(fwd.walk_speed, 0);
    let mut cur = fwd;
    let mut fwd_ticks = 0;
    while cur.phase == MotionPhase::DashForward {
        assert_eq!(cur.tick, fwd_ticks);
        assert_eq!(cur.tick + cur.remaining, custom_fwd_len);
        assert_eq!(cur.serial, fwd.serial);
        fwd_ticks += 1;
        cur = custom_fwd.step(Direction::Neutral, 0).0;
    }
    assert_eq!(fwd_ticks, custom_fwd_len);
    assert_eq!(cur.phase, MotionPhase::Neutral);

    let mut custom_back = Bout::with_def(custom_def, 300);
    custom_back.step(Direction::Left, 0);
    custom_back.step(Direction::Neutral, 0);
    let (back, ..) = custom_back.step(Direction::Left, 0);
    assert_eq!(back.phase, MotionPhase::DashBack);
    assert_eq!(back.walk_speed, 0);
    let mut cur = back;
    let mut back_ticks = 0;
    while cur.phase == MotionPhase::DashBack {
        assert_eq!(cur.tick, back_ticks);
        assert_eq!(cur.tick + cur.remaining, custom_back_len);
        assert_eq!(cur.serial, back.serial);
        back_ticks += 1;
        cur = custom_back.step(Direction::Neutral, 0).0;
    }
    assert_eq!(back_ticks, custom_back_len);
    assert_eq!(cur.phase, MotionPhase::Neutral);
}

#[test]
fn jump_reports_launch_speed_magnitude_and_signed_rise_speed() {
    let mut bout = Bout::new(200);
    let expected_launch = bout.def.jump_velocity_y.abs();
    assert!(expected_launch > 0);

    let mut saw_airborne = false;
    let mut saw_rising = false;
    let mut saw_falling = false;
    let mut min_abs_rise = i32::MAX;

    let (first, ..) = bout.step(Direction::Up, 0);
    assert_eq!(first.launch_speed_raw, expected_launch);

    for _ in 0..80 {
        let (m, ..) = bout.step(Direction::Neutral, 0);
        assert_eq!(m.launch_speed_raw, expected_launch);
        assert_eq!(m.rise_speed, -bout.snap.fighters[0].velocity.y.raw);
        if m.phase == MotionPhase::Airborne {
            saw_airborne = true;
            if m.rise_speed > 0 {
                saw_rising = true;
            }
            if m.rise_speed < 0 {
                saw_falling = true;
            }
            min_abs_rise = min_abs_rise.min(m.rise_speed.abs());
        } else if saw_airborne && m.phase == MotionPhase::Landing {
            break;
        }
    }

    assert!(saw_airborne, "jump must enter Airborne");
    assert!(saw_rising, "rising portion of jump must have positive rise_speed");
    assert!(saw_falling, "falling portion of jump must have negative rise_speed");
    assert!(min_abs_rise < expected_launch / 4, "jump must pass near zero rise_speed at apex");

    // A custom jump velocity Y reports its own magnitude through launch_speed_raw.
    let mut tall_def = bout.def.clone();
    tall_def.jump_velocity_y = -4800;
    let mut tall = Bout::with_def(tall_def, 200);
    let (m, ..) = tall.step(Direction::Up, 0);
    assert_eq!(m.launch_speed_raw, 4800);
}

#[test]
fn building_the_same_tick_twice_does_not_restart_anything() {
    let mut bout = Bout::new(44);
    bout.step(Direction::Neutral, LP);
    loop {
        let (_, p2, hitstop) = bout.step(Direction::Neutral, 0);
        if hitstop > 0 {
            let again = bout.builder.build(&bout.snap, "stage1", 1.0 / 60.0);
            assert_eq!(again.fighters[1].motion, p2);
            break;
        }
    }
}

#[test]
fn jump_motion_matches_core_through_landing() {
    for direction in [Direction::Up, Direction::UpRight] {
        let mut bout = Bout::new(280);
        assert_eq!(bout.step(direction, 0).0.phase, MotionPhase::JumpStartup);
        let mut phases = Vec::new();
        for _ in 0..120 {
            let (motion, ..) = bout.step(Direction::Neutral, 0);
            assert_eq!(motion.rise_speed, -bout.snap.fighters[0].velocity.y.raw);
            if phases.last() != Some(&motion.phase) {
                phases.push(motion.phase);
            }
            if motion.phase == MotionPhase::Neutral {
                break;
            }
        }
        assert!(phases.ends_with(&[
            MotionPhase::Airborne,
            MotionPhase::Landing,
            MotionPhase::Neutral
        ]));
    }
}

#[test]
fn presentation_preserves_mirrored_baseline_bytes() {
    use fight_core::{Button, FacingInput, MoveHit, StageBoundsLoader, StrikeStrength};

    let root = ContentPaths::repo_root();
    let shipped = MatchSimulationFactory::load_fighter("kestrel", &root);
    assert_eq!(shipped.id, "kestrel");
    let (_, right) = StageBoundsLoader::play_bounds("stage1", &root).unwrap();
    let idle = [InputFrame::default(); 2];
    let forward = InputFrame::new(Direction::Right, 0);
    let replay = |name: &str, def: &FighterDef, positions, air_y, inputs: &[[InputFrame; 2]]| {
        for mirror in [false, true] {
            let case = format!("{name} mirror={mirror}");
            let mut bout = Bout::with_setup(def.clone(), positions, mirror, air_y);
            let mut saw_air_hit = false;
            for frames in inputs {
                let frames = frames.map(|mut frame| {
                    if mirror {
                        let pad = FacingInput::logical_numpad(frame.direction, false);
                        frame.direction = Direction::from_raw(pad as i8).unwrap();
                    }
                    frame
                });
                bout.step_pair(frames, &case);
                if air_y.is_some() && !saw_air_hit && bout.snap.fighters[0].attack_contact {
                    assert_eq!(bout.snap.fighters[1].position.y, Fixed::from_pixels(-20), "{case}");
                    saw_air_hit = true;
                }
            }
            assert_eq!(saw_air_hit, air_y.is_some(), "{case}");
        }
    };

    let mut movement = [idle; 90];
    for frames in &mut movement[..12] {
        frames[0] = forward;
    }
    replay("ramp/release", &shipped, [-100, 100], None, &movement);
    movement.fill(idle);
    movement[0][0] = forward;
    movement[2][0] = forward;
    movement[8][0].set(Button::HeavyPunch, true);
    replay("dash cancel", &shipped, [-140, 140], None, &movement);
    for direction in [Direction::Up, Direction::UpRight] {
        movement.fill(idle);
        movement[0][0] = InputFrame::new(direction, 0);
        replay(&format!("{direction:?} jump"), &shipped, [-140, 140], None, &movement);
    }

    let mut attacks = [idle; 60];
    attacks[0][0].set(Button::HeavyPunch, true);
    replay("planted heavy", &shipped, [-40, 40], None, &attacks);
    replay("corner", &shipped, [right - 64, right - 20], None, &attacks);
    attacks[0][1].set(Button::HeavyPunch, true);
    replay("trade", &shipped, [-40, 40], None, &attacks);
    for frames in &mut attacks {
        frames[1] = forward;
    }
    replay("block", &shipped, [-40, 40], None, &attacks);

    // Match the single-hit, non-launching anti-air fixtures in strike_mechanics.
    for strength in [StrikeStrength::Light, StrikeStrength::Heavy] {
        let mut def = shipped.clone();
        def.gravity = 256;
        let jab = def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
        jab.strength = strength;
        jab.knockdown = false;
        jab.hitstun = 6;
        jab.hits = vec![MoveHit {
            active_frame: 0,
            damage: jab.damage,
            hitstun: jab.hitstun,
            blockstun: jab.blockstun,
            hitstop: jab.hitstop,
            launch: None,
        }];
        let steps = jab.startup + 1;
        let y = Fixed::new(-20 * Fixed::SCALE - def.gravity * steps * (steps + 1) / 2);
        attacks.fill(idle);
        attacks[0][0].set(Button::LightPunch, true);
        replay(&format!("{strength:?} air hit"), &def, [-28, 28], Some(y), &attacks);
    }
}

#[test]
fn configured_slide_reaction_clips_follow_stun_and_render_resolved_positions() {
    let root = ContentPaths::repo_root();
    let mut legacy_def = MatchSimulationFactory::load_fighter("kestrel", &root);
    let hp = legacy_def.moves.iter_mut().find(|m| m.id == "norm_hp").unwrap();
    (hp.hitstun, hp.blockstun) = (4, 4);
    for hit in &mut hp.hits {
        (hit.hitstun, hit.blockstun) = (4, 4);
    }
    let mut cfg_def = legacy_def.clone();
    let hp = cfg_def.moves.iter_mut().find(|m| m.id == "norm_hp").unwrap();
    hp.slide_hit = Some(fight_core::SlideProfile { ticks: 20, keep_q8: 224 });
    hp.slide_block = Some(fight_core::SlideProfile { ticks: 18, keep_q8: 216 });

    for mirror in [false, true] {
        for block in [false, true] {
            let case = format!("mirror={mirror} block={block}");
            let mut legacy = Bout::with_setup(legacy_def.clone(), [-25, 25], mirror, None);
            let mut cfg = Bout::with_setup(cfg_def.clone(), [-25, 25], mirror, None);
            let guard = if mirror { Direction::Left } else { Direction::Right };
            let (mut contact_x, mut frozen_ticks, mut saw_slide) = (None, 0, false);
            let (mut prev_hitstop, mut prev_x) = (0, [0, 0]);

            for tick in 0..80 {
                let mut p1 = InputFrame::new(Direction::Neutral, 0);
                if tick == 0 {
                    p1.set(fight_core::Button::HeavyPunch, true);
                }
                let p2 = InputFrame::new(
                    if block && contact_x.is_none() { guard } else { Direction::Neutral },
                    0,
                );
                let (_, leg_p2, _) = legacy.step_pair([p1, p2], &case);
                let (_, cfg_p2, hitstop) = cfg.step_pair([p1, p2], &case);
                assert_eq!(cfg_p2, leg_p2, "{case} tick {tick}");

                let render = cfg.builder.build(&cfg.snap, "stage1", 1.0 / 60.0);
                let cur_x = [render.fighters[0].sim_x_raw, render.fighters[1].sim_x_raw];
                for slot in 0..2 {
                    assert_eq!(
                        cur_x[slot],
                        cfg.snap.fighters[slot].position.x.raw,
                        "{case} tick {tick} slot {slot}"
                    );
                }
                if prev_hitstop > 0 {
                    assert_eq!(cur_x, prev_x, "{case} frozen tick {tick}");
                    frozen_ticks += 1;
                }
                if contact_x.is_none() && cfg.snap.fighters[0].attack_contact {
                    contact_x = Some(cur_x[1]);
                }
                saw_slide |= cfg.snap.fighters[1].slide_ticks_left > 0;
                (prev_hitstop, prev_x) = (hitstop, cur_x);
            }

            let start_x = contact_x.expect("expected contact");
            assert!(frozen_ticks > 0 && saw_slide, "{case}");
            let expected_px = if block { 24 } else { 22 };
            let sign = if mirror { -1 } else { 1 };
            assert_eq!(prev_x[1] - start_x, sign * expected_px * Fixed::SCALE, "{case} distance");
            let f = &cfg.snap.fighters[1];
            assert_eq!(
                (f.pushback_remaining, f.slide_total_ticks, f.slide_ticks_left, f.slide_keep_q8),
                (0, 0, 0, 0),
                "{case} cleared"
            );
        }
    }
}

#[test]
fn configured_slide_corner_recoil_is_rendered_from_resolved_positions() {
    let root = ContentPaths::repo_root();
    let (_, right) = fight_core::StageBoundsLoader::play_bounds("stage1", &root).unwrap();
    let mut cfg_def = MatchSimulationFactory::load_fighter("kestrel", &root);
    let hp = cfg_def.moves.iter_mut().find(|m| m.id == "norm_hp").unwrap();
    hp.slide_hit = Some(fight_core::SlideProfile { ticks: 20, keep_q8: 224 });
    hp.slide_block = Some(fight_core::SlideProfile { ticks: 18, keep_q8: 216 });

    for block in [false, true] {
        let case = format!("corner block={block}");
        let mut bout = Bout::with_setup(cfg_def.clone(), [right - 64, right - 20], false, None);
        let (mut contact_p1_x, mut saw_recoil_slide) = (None, false);
        let (mut prev_hitstop, mut prev_x) = (0, [0, 0]);

        for tick in 0..80 {
            let mut p1 = InputFrame::new(Direction::Neutral, 0);
            if tick == 0 {
                p1.set(fight_core::Button::HeavyPunch, true);
            }
            let p2 = InputFrame::new(
                if block && contact_p1_x.is_none() { Direction::Right } else { Direction::Neutral },
                0,
            );
            let (_, _, hitstop) = bout.step_pair([p1, p2], &case);
            let render = bout.builder.build(&bout.snap, "stage1", 1.0 / 60.0);
            let cur_x = [render.fighters[0].sim_x_raw, render.fighters[1].sim_x_raw];
            for slot in 0..2 {
                assert_eq!(
                    cur_x[slot],
                    bout.snap.fighters[slot].position.x.raw,
                    "{case} tick {tick} slot {slot}"
                );
            }
            if prev_hitstop > 0 {
                assert_eq!(cur_x, prev_x, "{case} frozen tick {tick}");
            }
            if contact_p1_x.is_none() && bout.snap.fighters[0].attack_contact {
                contact_p1_x = Some(cur_x[0]);
            }
            saw_recoil_slide |= bout.snap.fighters[0].slide_ticks_left > 0;
            (prev_hitstop, prev_x) = (hitstop, cur_x);
        }

        let start_x = contact_p1_x.expect("expected contact");
        assert!(saw_recoil_slide, "{case} expected attacker recoil slide");
        assert!(prev_x[0] < start_x, "{case} expected attacker to recoil left");
        for slot in 0..2 {
            let f = &bout.snap.fighters[slot];
            assert_eq!(
                (f.pushback_remaining, f.slide_total_ticks, f.slide_ticks_left, f.slide_keep_q8),
                (0, 0, 0, 0),
                "{case} slot {slot} cleared"
            );
        }
    }
}
#[test]
fn wp4_launch_defaults_and_serde() {
    let def_state = MotionRenderState::default();
    assert!(!def_state.launch_active);
    assert_eq!(def_state.wall_hold_left, 0);

    let mut val = serde_json::to_value(def_state).unwrap();
    let obj = val.as_object_mut().unwrap();
    obj.remove("wall_hold_left");
    obj.remove("launch_active");
    let decoded: MotionRenderState = serde_json::from_value(val).unwrap();
    assert_eq!(decoded, def_state);

    let active = MotionRenderState {
        launch_active: true,
        wall_hold_left: 5,
        ..def_state
    };
    let rt: MotionRenderState =
        serde_json::from_str(&serde_json::to_string(&active).unwrap()).unwrap();
    assert_eq!(rt, active);

    let mut bout = Bout::new(44);
    for tick in 0..40 {
        let (_, p2, _) = bout.step(Direction::Neutral, if tick == 0 { LP } else { 0 });
        assert!(!p2.launch_active, "legacy tick {tick}");
        assert_eq!(p2.wall_hold_left, 0, "legacy tick {tick}");
    }
}

#[test]
fn wp4_launch_presentation_wall_hold_mirror_serials_and_frozen_poses() {
    let root = ContentPaths::repo_root();
    let (left, right) = fight_core::StageBoundsLoader::play_bounds("stage1", &root).unwrap();
    assert_eq!(left, -right);

    let mut wall_def = MatchSimulationFactory::load_fighter("kestrel", &root);
    let lp = wall_def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
    lp.hitstop = 4;
    lp.hitstun = 15;
    lp.launch = Some(fight_core::LaunchProfile {
        ground: Some(fight_core::LaunchVector { x: 1536, y: -2048 }),
        air: Some(fight_core::LaunchVector { x: 1024, y: -1536 }),
        gravity: Some(256),
        gravity_step: 32,
        bounce_y: 0,
        wall_splat_ticks: 4,
    });

    type Sample = (MotionRenderState, String, i32, i32, i32);
    let mut traces: Vec<Vec<Sample>> = Vec::new();
    for mirror in [false, true] {
        let case = format!("wp4 wall mirror={mirror}");
        let mut bout = Bout::with_setup(wall_def.clone(), [right - 84, right - 40], mirror, None);
        let mut trace = Vec::new();
        let mut hitstop_contact: Option<(MotionRenderState, String, i32, i32, i32)> = None;
        let mut hitstop_frozen = 0;
        let mut wall_hold_pos: Option<(i32, i32)> = None;
        let mut wall_hold_seen = Vec::new();
        let mut saw_fall_pose = false;
        let mut prev_hitstop = 0;

        for tick in 0..80 {
            let p1 = InputFrame::new(Direction::Neutral, if tick == 0 { LP } else { 0 });
            let p2_dir = if bout.snap.fighters[1].launch_active {
                if mirror { Direction::Left } else { Direction::Right }
            } else {
                Direction::Neutral
            };
            let (_, p2_m, hitstop) = bout.step_pair([p1, InputFrame::new(p2_dir, 0)], &case);
            let r = bout.builder.build(&bout.snap, "stage1", 1.0 / 60.0);
            let f2 = &r.fighters[1];
            assert_eq!(p2_m.launch_active, bout.snap.fighters[1].launch_active);
            assert_eq!(p2_m.wall_hold_left, bout.snap.fighters[1].wall_hold_left);

            let sample = (p2_m, f2.pose_key.clone(), f2.pose_tick, f2.sim_x_raw, f2.sim_y_raw);
            if p2_m.launch_active {
                assert_eq!(p2_m.phase, MotionPhase::Hitstun, "{case} tick {tick}");
                assert_eq!(p2_m.walk_speed, 0, "{case} no walk cycle in flight tick {tick}");
            }
            if hitstop > 0 && hitstop_contact.is_none() {
                hitstop_contact = Some(sample.clone());
            } else if prev_hitstop > 0 {
                assert_eq!(sample, *hitstop_contact.as_ref().unwrap(), "{case} hitstop freeze");
                hitstop_frozen += 1;
            }
            if p2_m.wall_hold_left > 0 {
                assert!(p2_m.launch_active);
                assert_eq!(f2.pose_key, "hit_0", "{case} wall hold pose");
                assert_eq!(f2.pose_tick, 0, "{case} wall hold frozen pose_tick");
                assert_eq!(p2_m.rise_speed, 0, "{case} wall hold zero vertical speed");
                let pos = (f2.sim_x_raw, f2.sim_y_raw);
                match wall_hold_pos {
                    None => wall_hold_pos = Some(pos),
                    Some(prev) => assert_eq!(pos, prev, "{case} wall hold frozen pos"),
                }
                wall_hold_seen.push(p2_m.wall_hold_left);
            } else if wall_hold_pos.is_some() && p2_m.launch_active && p2_m.rise_speed < 0 {
                assert_eq!(f2.pose_key, "jump_3", "{case} falling pose after wall hold");
                saw_fall_pose = true;
            }
            trace.push(sample);
            prev_hitstop = hitstop;
        }

        assert_eq!(hitstop_frozen, 4, "{case} hitstop freeze ticks");
        assert_eq!(wall_hold_seen, vec![4, 3, 2, 1], "{case} wall hold countdown");
        assert!(saw_fall_pose, "{case} expected falling pose after wall hold");
        assert!(!bout.snap.fighters[1].launch_active);
        assert_eq!(bout.snap.fighters[1].wall_hold_left, 0);
        traces.push(trace);
    }

    for (tick, (a, b)) in traces[0].iter().zip(&traces[1]).enumerate() {
        assert_eq!(a.0, b.0, "mirrored motion tick {tick}");
        assert_eq!((&a.1, a.2), (&b.1, b.2), "mirrored pose tick {tick}");
        assert_eq!(b.3, -a.3, "mirrored sim_x_raw tick {tick}");
        assert_eq!(b.4, a.4, "mirrored sim_y_raw tick {tick}");
    }

    // Reaction serial increments on relaunch while airborne in launch Hitstun.
    let mut relaunch_def = MatchSimulationFactory::load_fighter("kestrel", &root);
    let lp = relaunch_def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
    lp.hitstop = 0;
    lp.hitstun = 15;
    lp.frames.hit = vec![fight_core::Hitbox::new(-16, -200, 96, 220); lp.frames.hit.len()];
    lp.launch = Some(fight_core::LaunchProfile {
        ground: Some(fight_core::LaunchVector { x: 0, y: -2560 }),
        air: Some(fight_core::LaunchVector { x: 0, y: -1536 }),
        gravity: Some(160),
        gravity_step: 32,
        bounce_y: 0,
        wall_splat_ticks: 0,
    });
    let mut bout = Bout::with_setup(relaunch_def, [-22, 22], false, None);
    let mut first_serial = None;
    let mut relaunch_serial = None;
    for tick in 0..45 {
        let btn = if tick == 0 || tick == 14 { LP } else { 0 };
        let p2_dir = if first_serial.is_some() { Direction::Right } else { Direction::Neutral };
        let (_, p2, _) = bout.step_pair(
            [InputFrame::new(Direction::Neutral, btn), InputFrame::new(p2_dir, 0)],
            "relaunch",
        );
        if p2.launch_active {
            assert_eq!(p2.phase, MotionPhase::Hitstun);
            assert_eq!(p2.walk_speed, 0);
            if first_serial.is_none() {
                first_serial = Some(p2.serial);
            } else if tick >= 14 && p2.serial != first_serial.unwrap() && relaunch_serial.is_none() {
                assert_eq!(p2.serial, first_serial.unwrap().wrapping_add(1));
                assert_eq!(p2.tick, 0);
                assert_eq!(p2.rise_speed, 1536);
                relaunch_serial = Some(p2.serial);
            }
        }
    }
    assert!(relaunch_serial.is_some(), "expected relaunch to bump reaction serial");
}
