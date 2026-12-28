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
        assert_eq!(
            bout.def.movement.dash_forward_pct.len(),
            12,
            "Kestrel ships the Quick dash"
        );
        assert_eq!(
            last.tick + last.remaining,
            bout.def.movement.dash_forward_pct.len() as i32
        );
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

#[cfg(test)]
mod wp5_travel_tests {
    use super::*;
    use fight_core::{
        BoxMath, FighterStateKind as Kind, FighterStateMachine, FrameVelocity, SlideProfile,
        StageBoundsLoader,
    };

    struct Trace {
        sim: Simulation,
        snap: GameSnapshot,
        builder: RenderSnapshotBuilder,
        def: FighterDef,
        dir: i32,
    }

    impl Trace {
        fn new(dir: i32, gap: i32) -> Self {
            let def = MatchSimulationFactory::load_fighter("kestrel", &ContentPaths::repo_root());
            Self::with_def(def, dir, gap)
        }

        fn with_def(def: FighterDef, dir: i32, gap: i32) -> Self {
            let root = ContentPaths::repo_root();
            let (sim, _) =
                MatchSimulationFactory::make("kestrel", &def, "kestrel", &def, "stage1", &root)
                    .unwrap();
            let mut snap = MatchSimulationFactory::match_snapshot(
                1,
                &def,
                &def,
                vec!["kestrel".into(), "kestrel".into()],
            );
            snap.fighters[0].position.x = Fixed::from_pixels(-dir * gap / 2);
            snap.fighters[1].position.x = Fixed::from_pixels(dir * (gap - gap / 2));
            snap.fighters[0].facing_right = dir > 0;
            snap.fighters[1].facing_right = dir < 0;
            let mut builder = RenderSnapshotBuilder::new()
                .with_definitions(BTreeMap::from([("kestrel".to_string(), def.clone())]));
            builder.build(&snap, "stage1", 1.0 / 60.0);
            Self { sim, snap, builder, def, dir }
        }

        fn step(&mut self, forward: i32, buttons: u8) -> MotionRenderState {
            let world = forward * self.dir;
            let stick = if world > 0 {
                Direction::Right
            } else if world < 0 {
                Direction::Left
            } else {
                Direction::Neutral
            };
            self.sim.step(
                &[InputFrame::new(stick, buttons), InputFrame::new(Direction::Neutral, 0)],
                &mut self.snap,
            );
            let a = self.builder.build(&self.snap, "stage1", 1.0 / 60.0);
            let b = self.builder.build(&self.snap, "stage1", 1.0 / 60.0);
            assert_eq!(a.fighters[0].motion, b.fighters[0].motion, "duplicate build");
            a.fighters[0].motion
        }
    }
    #[test]
    fn wp5_travel_walk_acceleration_reverse_and_slide_only() {
        for dir in [1, -1] {
            let mut t = Trace::new(dir, 200);
            let mut total = 0;
            let mut serial = None;
            for _ in 0..6 {
                let before = t.snap.fighters[0].position.x.raw;
                let m = t.step(1, 0);
                let dx = t.snap.fighters[0].position.x.raw - before;
                assert_eq!(m.phase, MotionPhase::WalkForward);
                assert!(m.travel_valid);
                total += (dx * dir).max(0);
                assert_eq!(m.travel_raw, total);
                serial = Some(m.serial);
            }
            assert!(total > 0);

            let before = t.snap.fighters[0].position.x.raw;
            let mut m = t.step(-1, 0);
            assert_eq!(m.phase, MotionPhase::WalkBack);
            assert_ne!(Some(m.serial), serial);
            let dx = t.snap.fighters[0].position.x.raw - before;
            assert_eq!(m.travel_raw, (-dx * dir).max(0));
            for _ in 0..4 {
                m = t.step(-1, 0);
            }
            assert!(m.travel_valid && m.travel_raw > 0);

            // Slide-only displacement of an idle fighter is passive.
            let mut t = Trace::new(dir, 200);
            t.snap.fighters[0].pushback_remaining = dir * 1024;
            let before = t.snap.fighters[0].position.x.raw;
            let m = t.step(0, 0);
            assert_ne!(t.snap.fighters[0].position.x.raw, before);
            assert_eq!(m.travel_raw, 0);
            assert!(!m.travel_valid);

            // A stationary authored sample does not credit a slide during a strike.
            let mut def = t.def.clone();
            let idx = def.moves.iter().position(|m| m.id == "norm_lp").unwrap();
            def.moves[idx].velocities.fill(FrameVelocity { x: 0, y: 0 });
            let mut t = Trace::with_def(def, dir, 200);
            FighterStateMachine::begin_attack(&mut t.snap.fighters[0], &t.def.moves[idx]);
            t.snap.fighters[0].pushback_remaining = dir * 1024;
            let m = t.step(0, 0);
            assert_eq!(m.travel_raw, 0);
        }
    }

    #[test]
    fn wp5_travel_wall_pin_and_opposing_slide_in_builder() {
        for dir in [1_i32, -1] {
            for room in [32_i32, 0] {
                for configured in [false, true] {
                    let mut def =
                        MatchSimulationFactory::load_fighter("kestrel", &ContentPaths::repo_root());
                    let idx = def.moves.iter().position(|m| m.id == "sp_rime_lk").unwrap();
                    def.moves[idx].velocities.fill(FrameVelocity { x: 512, y: 0 });
                    let mut t = Trace::with_def(def, dir, 200);
                    let (left, right) =
                        StageBoundsLoader::play_bounds("stage1", &ContentPaths::repo_root())
                            .unwrap();
                    let local = BoxMath::mirror_x(t.def.pushbox, dir > 0);
                    let wall = if dir > 0 {
                        (right - local.x - local.w) * 256
                    } else {
                        (left - local.x) * 256
                    };
                    // Start a fresh builder at the wall so the placement is not a seek.
                    t.snap.fighters[0].position.x = Fixed::new(wall - dir * room);
                    t.snap.fighters[1].position.x = Fixed::new(-dir * 100 * 256);
                    t.builder = RenderSnapshotBuilder::new().with_definitions(BTreeMap::from([
                        ("kestrel".to_string(), t.def.clone()),
                    ]));
                    t.builder.build(&t.snap, "stage1", 1.0 / 60.0);
                    FighterStateMachine::begin_attack(&mut t.snap.fighters[0], &t.def.moves[idx]);
                    t.snap.fighters[0].pushback_remaining = -dir * 128;
                    if configured {
                        FighterStateMachine::set_slide_profile(
                            &mut t.snap.fighters[0],
                            SlideProfile { ticks: 1, keep_q8: 128 },
                        );
                    }
                    // The same step away from the wall shows the unclamped displacement.
                    let mut open = Trace::with_def(t.def.clone(), dir, 200);
                    open.snap.fighters[0].position.x = Fixed::new(0);
                    open.snap.fighters[1].position.x = Fixed::new(-dir * 100 * 256);
                    open.snap.fighters[0].facing_right = dir > 0;
                    FighterStateMachine::begin_attack(
                        &mut open.snap.fighters[0],
                        &open.def.moves[idx],
                    );
                    open.snap.fighters[0].pushback_remaining = -dir * 128;
                    if configured {
                        FighterStateMachine::set_slide_profile(
                            &mut open.snap.fighters[0],
                            SlideProfile { ticks: 1, keep_q8: 128 },
                        );
                    }
                    let open_start = open.snap.fighters[0].position.x.raw;
                    open.step(0, 0);
                    let unclamped = open.snap.fighters[0].position.x.raw - open_start;
                    assert_eq!(unclamped, dir * 384, "dir {dir}, configured {configured}");

                    let start = t.snap.fighters[0].position.x.raw;
                    let m = t.step(0, 0);
                    let f = &t.snap.fighters[0];
                    assert_eq!(f.velocity.x.raw, dir * 512);
                    assert_eq!(f.velocity.x.raw - dir * 128, unclamped);
                    assert_eq!(f.position.x.raw - start, dir * room);
                    assert!(m.travel_valid);
                    assert_eq!(m.travel_raw, room, "dir {dir}, room {room}");
                    let pinned = t.step(0, 0);
                    assert_eq!(pinned.travel_raw, room, "pinned fighter gains no travel");
                }
            }
        }
    }
    #[test]
    fn wp5_travel_cancel_freeze_resume_and_canonical_bytes() {
        for dir in [1, -1] {
            let mut t = Trace::new(dir, 44);
            let root = ContentPaths::repo_root();
            let (mut headless, _) = MatchSimulationFactory::make(
                "kestrel", &t.def, "kestrel", &t.def, "stage1", &root,
            )
            .unwrap();
            let mut other = t.snap.clone();
            let mut frozen = 0;
            let mut cancelled = false;
            let mut first_serial = None;
            let mut previous = t.builder.build(&t.snap, "stage1", 1.0 / 60.0).fighters[0].motion;
            for tick in 0..40 {
                let buttons = if tick == 0 {
                    LP
                } else if frozen > 0 && tick % 2 == 1 {
                    LK
                } else {
                    0
                };
                let inputs = [
                    InputFrame::new(Direction::Neutral, buttons),
                    InputFrame::new(Direction::Neutral, 0),
                ];
                let was_frozen = t.snap.rules.hitstop_remaining > 0;
                let before_x = t.snap.fighters[0].position.x.raw;
                t.sim.step(&inputs, &mut t.snap);
                headless.step(&inputs, &mut other);
                let bytes = StateHash::canonical_bytes(&t.snap);
                let r = t.builder.build(&t.snap, "stage1", 1.0 / 60.0);
                let dup = t.builder.build(&t.snap, "stage1", 1.0 / 60.0);
                assert_eq!(r.fighters[0].motion, dup.fighters[0].motion);
                assert_eq!(bytes, StateHash::canonical_bytes(&t.snap));
                assert_eq!(bytes, StateHash::canonical_bytes(&other));
                let m = r.fighters[0].motion;
                if tick == 0 {
                    first_serial = Some(m.serial);
                    assert!(m.travel_valid);
                    assert_eq!(
                        m.travel_raw,
                        ((t.snap.fighters[0].position.x.raw - before_x) * dir).max(0)
                    );
                }
                if was_frozen {
                    frozen += 1;
                    if m.serial == previous.serial {
                        assert_eq!(m.travel_raw, previous.travel_raw);
                    }
                }
                if m.phase == MotionPhase::Strike
                    && Some(m.serial) != first_serial
                    && t.snap.fighters[0].active_move_id == "norm_lk"
                {
                    cancelled = true;
                    assert_eq!(m.tick, 0);
                    let dx = (t.snap.fighters[0].position.x.raw - before_x) * dir;
                    assert!(m.travel_raw <= dx.max(0));
                    break;
                }
                previous = m;
            }
            assert!(frozen > 0, "dir {dir}: no freeze");
            assert!(cancelled, "dir {dir}: no cancel");
        }
    }
    #[test]
    fn wp5_travel_frozen_walk_resumes_from_same_anchor() {
        for dir in [1, -1] {
            let mut t = Trace::new(dir, 200);
            t.step(1, 0);
            let moving = t.step(1, 0);
            t.snap.rules.hitstop_remaining = 2;
            for _ in 0..2 {
                let m = t.step(1, 0);
                assert_eq!(m.travel_raw, moving.travel_raw);
                assert!(m.travel_valid);
            }
            let before = t.snap.fighters[0].position.x.raw;
            let m = t.step(1, 0);
            let dx = (t.snap.fighters[0].position.x.raw - before) * dir;
            assert!(dx > 0);
            assert_eq!(m.travel_raw, moving.travel_raw + dx);
        }
    }

    #[test]
    fn wp5_travel_seek_skip_round_roster_and_missing_definitions_rebase() {
        for case in 0..5 {
            let mut t = Trace::new(1, 200);
            t.step(1, 0);
            let good = t.step(1, 0);
            assert!(good.travel_valid && good.travel_raw > 0);
            let mut snap = t.snap.clone();
            match case {
                0 => snap.tick -= 1,
                1 => snap.tick += 2,
                2 => {
                    snap.tick += 1;
                    snap.rules.round_number += 1;
                }
                3 => {
                    snap.tick += 1;
                    snap.fighter_ids[0] = "bruno".into();
                }
                _ => {
                    snap.tick += 1;
                    snap.fighter_ids.clear();
                }
            }
            snap.fighters[0].position.x.raw += 4000;
            let r = t.builder.build(&snap, "stage1", 1.0 / 60.0);
            assert!(!r.fighters[0].motion.travel_valid, "case {case}");
            assert_eq!(r.fighters[0].motion.travel_raw, 0, "case {case}");
            let again = t.builder.build(&snap, "stage1", 1.0 / 60.0);
            assert_eq!(r.fighters[0].motion, again.fighters[0].motion);

            // Restore the roster before the next motion, keeping this segment invalid.
            if case == 3 || case == 4 {
                snap.fighter_ids = vec!["kestrel".into(), "kestrel".into()];
            }
            // The next consecutive sample continues from the rebased anchor.
            snap.tick += 1;
            snap.fighters[0].position.x.raw += 100;
            snap.fighters[0].state_tick += 1;
            let r = t.builder.build(&snap, "stage1", 1.0 / 60.0);
            assert!(!r.fighters[0].motion.travel_valid);
            assert_eq!(r.fighters[0].motion.travel_raw, 0);

            // A new motion starts valid tracking without including the old jump.
            snap.fighter_ids = vec!["kestrel".into(), "kestrel".into()];
            snap.tick += 1;
            snap.fighters[0].kind = Kind::WalkBack;
            snap.fighters[0].state_tick = 1;
            snap.fighters[0].velocity.x = Fixed::new(-200);
            snap.fighters[0].position.x.raw -= 200;
            let r = t.builder.build(&snap, "stage1", 1.0 / 60.0);
            assert!(r.fighters[0].motion.travel_valid, "case {case}");
            assert_eq!(r.fighters[0].motion.travel_raw, 200, "case {case}");
        }

        let mut t = Trace::new(1, 200);
        let mut bare = RenderSnapshotBuilder::new();
        bare.build(&t.snap, "stage1", 1.0 / 60.0);
        t.step(1, 0);
        let r = bare.build(&t.snap, "stage1", 1.0 / 60.0);
        assert!(!r.fighters[0].motion.travel_valid);
    }
}

#[test]
fn wp6_multi_box_and_whiff_recovery_keep_motion_state_pure_and_deterministic() {
    use fight_core::{Hitbox, HurtboxQueryKind, HurtboxSelector, MovePhaseMath};

    let root = ContentPaths::repo_root();
    let mut def = MatchSimulationFactory::load_fighter("kestrel", &root);
    let idx = def.moves.iter().position(|m| m.id == "norm_lp").unwrap();
    let total = MovePhaseMath::total_frames(&def.moves[idx]) as usize;
    let rec = def.moves[idx].recovery as usize;
    let whiff_tip = Hitbox::new(48, -62, 22, 14);
    def.moves[idx].frames.hurt_by_tick = Some(vec![
        Some(vec![Hitbox::new(-10, -90, 20, 20), Hitbox::new(-16, -68, 32, 46)]);
        total
    ]);
    def.moves[idx].frames.whiff_by_recovery = Some(vec![vec![whiff_tip]; rec]);

    // Run both whiff (far) and contact (close) bouts; Bout::step_pair checks canonical byte identity
    // before/after RenderSnapshotBuilder::build and against a headless simulation on every tick.
    for (gap, expect_whiff_extras) in [(160, true), (40, false)] {
        let mut bout = Bout::with_def(def.clone(), gap);
        bout.step(Direction::Neutral, LP);
        let mut saw_recovery = false;
        for _ in 0..total + 4 {
            let (m, _, _) = bout.step(Direction::Neutral, 0);
            let f = &bout.snap.fighters[0];
            if f.kind == fight_core::FighterStateKind::AttackRecovery {
                saw_recovery = true;
                assert_eq!(m.phase, MotionPhase::Strike);
                let sel = HurtboxSelector::select(
                    f,
                    &def,
                    f.state_tick,
                    f.attack_contact,
                    HurtboxQueryKind::Strike,
                );
                assert_eq!(!sel.whiff_extras.is_empty(), expect_whiff_extras);
            }
        }
        assert!(saw_recovery, "gap {gap}: move never entered recovery");
    }
}

#[test]
fn polish_shipped_presentation_keeps_canonical_state_hash_and_greybox_pure() {
    let root = ContentPaths::repo_root();
    for (p1, p2) in [("kestrel", "bruno"), ("greybox", "greybox")] {
        let d1 = MatchSimulationFactory::load_fighter(p1, &root);
        let d2 = MatchSimulationFactory::load_fighter(p2, &root);

        let (mut sim_r, _) =
            MatchSimulationFactory::make(p1, &d1, p2, &d2, "stage1", &root).unwrap();
        let mut snap_r = MatchSimulationFactory::match_snapshot(
            1,
            &d1,
            &d2,
            vec![p1.into(), p2.into()],
        );
        let (mut sim_h, _) =
            MatchSimulationFactory::make(p1, &d1, p2, &d2, "stage1", &root).unwrap();
        let mut snap_h = MatchSimulationFactory::match_snapshot(
            1,
            &d1,
            &d2,
            vec![p1.into(), p2.into()],
        );

        let mut builder = RenderSnapshotBuilder::new().with_definitions(
            app_logic::menus::FighterDefinitionMap::keyed_by_roster_pick(p1, &d1, p2, &d2),
        );

        for tick in 0..30 {
            let inputs = if tick == 5 {
                [InputFrame::new(Direction::Neutral, LP), InputFrame::new(Direction::Neutral, 0)]
            } else {
                [InputFrame::new(Direction::Neutral, 0), InputFrame::new(Direction::Neutral, 0)]
            };
            sim_r.step(&inputs, &mut snap_r);
            sim_h.step(&inputs, &mut snap_h);
            let _ = builder.build(&snap_r, "stage1", 1.0 / 60.0);
            assert_eq!(
                fight_core::StateHash::canonical_bytes(&snap_r),
                fight_core::StateHash::canonical_bytes(&snap_h),
                "{p1} vs {p2} at tick {tick}"
            );
        }
    }
}
