//! The motion state handed to renderers, checked against the real simulation.

use std::collections::BTreeMap;

use app_logic::{MatchSimulationFactory, RenderSnapshotBuilder};
use fight_core::{
    ContentPaths, Direction, FighterDef, Fixed, GameSnapshot, GroundMotion, InputFrame, Simulation,
};
use render_api::{MotionPhase, MotionRenderState};

const LP: u8 = 1;
const LK: u8 = 4;

struct Bout {
    sim: Simulation,
    snap: GameSnapshot,
    builder: RenderSnapshotBuilder,
    def: FighterDef,
}

impl Bout {
    /// Kestrel against herself, `gap` px apart.
    fn new(gap: i32) -> Self {
        let root = ContentPaths::repo_root();
        let def = MatchSimulationFactory::load_fighter("kestrel", &root);
        let id = def.id.as_str();
        let (sim, _) = MatchSimulationFactory::make(id, &def, id, &def, "stage1", &root).unwrap();
        let mut snap =
            MatchSimulationFactory::match_snapshot(1, &def, &def, vec![id.into(), id.into()]);
        snap.fighters[0].position.x = Fixed::from_pixels(-gap / 2);
        snap.fighters[1].position.x = Fixed::from_pixels(gap / 2);
        let builder = RenderSnapshotBuilder::new()
            .with_definitions(BTreeMap::from([(id.to_string(), def.clone())]));
        Self { sim, snap, builder, def }
    }

    /// One tick with P1's stick and buttons; returns both motions and the hitstop left.
    fn step(&mut self, stick: Direction, buttons: u8) -> (MotionRenderState, MotionRenderState, i32) {
        let inputs = [InputFrame::new(stick, buttons), InputFrame::new(Direction::Neutral, 0)];
        self.sim.step(&inputs, &mut self.snap);
        let render = self.builder.build(&self.snap, "stage1", 1.0 / 60.0);
        (render.fighters[0].motion, render.fighters[1].motion, render.hitstop_remaining)
    }
}

#[test]
fn a_strike_reports_its_frame_data_and_holds_still_through_hitstop() {
    let mut bout = Bout::new(44);
    let jab = bout.def.moves.iter().find(|m| m.id == "norm_lp").unwrap().clone();
    let (first, before, _) = bout.step(Direction::Neutral, LP);
    assert_eq!((first.phase, first.tick), (MotionPhase::Strike, 0));
    assert_eq!((first.startup, first.active, first.recovery), (jab.startup, jab.active, jab.recovery));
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
