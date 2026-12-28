//! How strikes hit and move, exercised with real inputs through the full simulation.

mod common;

use common::{load, roster_match_with_bounds};
use fight_core::{
    BoxMath, ComboScaling, ContentPaths, Direction, FighterConstants, FighterDef, FighterState,
    FighterStateKind as Kind, FighterStateMachine, Fixed, GameEventKind, GameSnapshot, GroundMotion,
    Hitbox, HitstopRules, InputFrame, MatchRules, MoveDef, MoveHit, MoveInputKind, PlayerSlot,
    ProjectileImpact, ProjectileLogic, SHIPPED_FIGHTER_IDS, SeededRNG, Simulation,
    SnapshotInvariants, StageBoundsLoader, StateHash, StrikeStrength, WorldBox,
};

const LP: u8 = 1;
const HP: u8 = 2;
const LK: u8 = 4;
const HK: u8 = 8;
const PX: i32 = Fixed::SCALE;

/// Numpad stick (relative to P1's initial facing, i.e. screen directions) plus buttons.
fn pad(stick: u8, buttons: u8) -> InputFrame {
    InputFrame::new(Direction::from_raw(stick as i8).unwrap_or_default(), buttons)
}

fn press(buttons: u8) -> InputFrame {
    pad(0, buttons)
}

const NEUTRAL: InputFrame = InputFrame { direction: Direction::Neutral, buttons: 0 };

struct Bout {
    sim: Simulation,
    snap: GameSnapshot,
    play_left_px: i32,
    play_right_px: i32,
    pushboxes: [Hitbox; 2],
    /// (kind, move id, damage) of every event so far.
    events: Vec<(GameEventKind, String, i32)>,
}

const CORNER_WALL_CLEARANCE_PX: i32 = 4;

fn corner_pair_right(
    right_bound_sim_px: i32,
    p2_pushbox: Hitbox,
    p2_facing_right: bool,
    gap: i32,
) -> (i32, i32) {
    let local = BoxMath::mirror_x(p2_pushbox, p2_facing_right);
    let right_extent_px = local.x + local.w;
    let p2 = right_bound_sim_px - right_extent_px - CORNER_WALL_CLEARANCE_PX;
    let p1 = p2 - gap;
    (p1, p2)
}

fn corner_pair_left(
    left_bound_sim_px: i32,
    p1_pushbox: Hitbox,
    p1_facing_right: bool,
    gap: i32,
) -> (i32, i32) {
    let local = BoxMath::mirror_x(p1_pushbox, p1_facing_right);
    let left_extent_px = -local.x;
    let p1 = left_bound_sim_px + left_extent_px + CORNER_WALL_CLEARANCE_PX;
    let p2 = p1 + gap;
    (p1, p2)
}

impl Bout {
    /// `p1` against `p2`, `gap` px apart around the centre, with empty meters on stage1.
    fn new(p1: &FighterDef, p2: &FighterDef, gap: i32) -> Self {
        let (left, right) =
            StageBoundsLoader::play_bounds("stage1", &ContentPaths::repo_root())
                .expect("stage1 bounds");
        Self::with_bounds(p1, p2, gap, left, right)
    }

    fn with_bounds(
        p1: &FighterDef,
        p2: &FighterDef,
        gap: i32,
        play_left_px: i32,
        play_right_px: i32,
    ) -> Self {
        let (sim, mut snap) = roster_match_with_bounds(p1, p2, 1, play_left_px, play_right_px);
        for f in &mut snap.fighters {
            f.meter = 0;
        }
        let mut bout = Self {
            sim,
            snap,
            play_left_px,
            play_right_px,
            pushboxes: [p1.pushbox, p2.pushbox],
            events: Vec::new(),
        };
        bout.place(-gap / 2, gap - gap / 2);
        bout
    }

    fn mirror(id: &str, gap: i32) -> Self {
        let def = load(id);
        Self::new(&def, &def, gap)
    }

    fn mirror_with_bounds(id: &str, gap: i32, play_left_px: i32, play_right_px: i32) -> Self {
        let def = load(id);
        Self::with_bounds(&def, &def, gap, play_left_px, play_right_px)
    }

    fn place(&mut self, p1_px: i32, p2_px: i32) {
        self.snap.fighters[0].position.x = Fixed::from_pixels(p1_px);
        self.snap.fighters[1].position.x = Fixed::from_pixels(p2_px);
    }

    fn world_pushbox(&self, slot: usize) -> WorldBox {
        let f = &self.snap.fighters[slot];
        BoxMath::world_box(
            f.position.x.raw,
            f.position.y.raw,
            self.pushboxes[slot],
            f.facing_right,
        )
    }

    /// Places P2 `CORNER_WALL_CLEARANCE_PX` (4 px) off the loaded right wall and P1 `gap` px left
    /// of P2, asserting the resulting wall clearance and inter-fighter gap.
    fn place_in_right_corner(&mut self, gap: i32) -> (i32, i32) {
        let (p1_px, p2_px) = corner_pair_right(
            self.play_right_px,
            self.pushboxes[1],
            self.snap.fighters[1].facing_right,
            gap,
        );
        self.place(p1_px, p2_px);
        let p2_body = self.world_pushbox(1);
        assert_eq!(
            self.play_right_px * PX - p2_body.right,
            CORNER_WALL_CLEARANCE_PX * PX,
            "right-corner clearance must be {CORNER_WALL_CLEARANCE_PX} px"
        );
        assert_eq!(
            self.snap.fighters[1].position.x.raw - self.snap.fighters[0].position.x.raw,
            gap * PX,
            "right-corner gap must be {gap} px"
        );
        (p1_px, p2_px)
    }

    /// Mirrored left-corner placement: P1 4 px off the loaded left wall and P2 `gap` px right of P1.
    fn place_in_left_corner(&mut self, gap: i32) -> (i32, i32) {
        let (p1_px, p2_px) = corner_pair_left(
            self.play_left_px,
            self.pushboxes[0],
            self.snap.fighters[0].facing_right,
            gap,
        );
        self.place(p1_px, p2_px);
        let p1_body = self.world_pushbox(0);
        assert_eq!(
            p1_body.left - self.play_left_px * PX,
            CORNER_WALL_CLEARANCE_PX * PX,
            "left-corner clearance must be {CORNER_WALL_CLEARANCE_PX} px"
        );
        assert_eq!(
            self.snap.fighters[1].position.x.raw - self.snap.fighters[0].position.x.raw,
            gap * PX,
            "left-corner gap must be {gap} px"
        );
        (p1_px, p2_px)
    }

    fn step(&mut self, p1: InputFrame, p2: InputFrame) {
        self.sim.step(&[p1, p2], &mut self.snap);
        self.events.extend(self.snap.events.iter().map(|e| (e.kind, e.move_id.clone(), e.damage)));
    }

    fn wait(&mut self, ticks: usize) {
        for _ in 0..ticks {
            self.step(NEUTRAL, NEUTRAL);
        }
    }

    /// Steps with constant inputs until `done`, returning the ticks taken.
    fn until(
        &mut self,
        p1: InputFrame,
        p2: InputFrame,
        what: &str,
        done: impl Fn(&GameSnapshot) -> bool,
    ) -> i32 {
        for tick in 0..240 {
            if done(&self.snap) {
                return tick;
            }
            self.step(p1, p2);
        }
        panic!("never reached: {what}");
    }

    fn until_contact(&mut self, p2: InputFrame) {
        self.until(NEUTRAL, p2, "contact", |s| s.rules.hitstop_remaining > 0);
    }

    fn p1(&self) -> &FighterState {
        &self.snap.fighters[0]
    }

    fn p2(&self) -> &FighterState {
        &self.snap.fighters[1]
    }

    fn count(&self, kind: GameEventKind) -> usize {
        self.events.iter().filter(|e| e.0 == kind).count()
    }
}

/// Whether the fighter acts on the next tick's input.
fn is_free(f: &FighterState) -> bool {
    FighterStateMachine::can_start_move(f.kind) || FighterStateMachine::is_guard_lingering(f)
}

fn normals(def: &FighterDef) -> impl Iterator<Item = &MoveDef> {
    def.moves.iter().filter(|m| m.input_kind == MoveInputKind::Normal)
}

fn normal<'a>(def: &'a FighterDef, suffix: &str) -> &'a MoveDef {
    normals(def).find(|m| m.id.ends_with(suffix)).unwrap()
}

fn button(m: &MoveDef) -> u8 {
    match m.id.rsplit('_').next() {
        Some("lp") => LP,
        Some("hp") => HP,
        Some("lk") => LK,
        _ => HK,
    }
}

/// Advantage from the frame data: positive means the attacker recovers first.
fn advantage(m: &MoveDef, blocked: bool) -> i32 {
    let (contact, stun) = m.hits.iter().max_by_key(|h| h.active_frame).map_or(
        (0, if blocked { m.blockstun } else { m.hitstun }),
        |h| (h.active_frame, if blocked { h.blockstun } else { h.hitstun }),
    );
    stun - (m.active - contact + m.recovery)
}

/// Advantage measured by playing the move and counting unfrozen ticks until each side is free.
fn measured_advantage(def: &FighterDef, m: &MoveDef, blocked: bool) -> i32 {
    let mut bout = Bout::new(def, def, 44);
    let guard = if blocked { pad(6, 0) } else { NEUTRAL };
    bout.step(press(button(m)), guard);
    bout.until_contact(guard);
    let mut free_at = [None; 2];
    for tick in 0..240 {
        bout.step(NEUTRAL, guard);
        for (at, f) in free_at.iter_mut().zip(&bout.snap.fighters) {
            if is_free(f) {
                at.get_or_insert(tick);
            }
        }
        if let [Some(attacker), Some(defender)] = free_at {
            return defender - attacker;
        }
    }
    panic!("{} never resolved", m.id);
}

// ---- Hit mechanics -------------------------------------------------------------------------

#[test]
fn frame_advantage_follows_strike_strength_for_every_fighter() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        let jab = normal(&def, "_lp");
        for m in normals(&def) {
            let (hit, block) = (advantage(m, false), advantage(m, true));
            assert_eq!(measured_advantage(&def, m, false), hit, "{id} {} on hit", m.id);
            assert_eq!(measured_advantage(&def, m, true), block, "{id} {} on block", m.id);
            match m.strength {
                // A jab started on the first free tick lands before the defender can act.
                StrikeStrength::Light | StrikeStrength::Medium => {
                    assert!(hit > jab.startup, "{id} {} cannot link: {hit}", m.id);
                }
                _ => assert!(hit > 0, "{id} {}: {hit}", m.id),
            }
            match m.strength {
                StrikeStrength::Light => assert!((-2..=0).contains(&block), "{id} {block}"),
                StrikeStrength::Medium => assert!((-4..=-1).contains(&block), "{id} {block}"),
                // Slower than every fighter's own jab, so a block earns a punish.
                _ => assert!(-block > jab.startup, "{id} {} is safe: {block}", m.id),
            }
        }
        let [lp, lk, hp, hk] = ["_lp", "_lk", "_hp", "_hk"].map(|s| normal(&def, s).startup);
        assert!(lp < lk && lk < hp.min(hk), "{id}: startup must grow with strength");
    }
}

#[test]
fn striking_specials_and_supers_are_punishable_on_block_and_whiff() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        for m in &def.moves {
            let strikes = m.frames.hit.iter().any(|b| b.w > 0);
            let committed =
                matches!(m.input_kind, MoveInputKind::Special | MoveInputKind::SuperMove);
            if committed && strikes {
                assert!(advantage(m, true) <= -6, "{id} {} on block", m.id);
                assert!(m.recovery >= 13, "{id} {} on whiff", m.id);
            }
        }
    }
}

#[test]
fn blocked_heavy_is_punished_by_a_buffered_jab() {
    let mut bout = Bout::mirror("kestrel", 50);
    let back = pad(6, 0);
    bout.step(press(HK), back);
    bout.until_contact(back);
    assert_eq!(bout.p2().kind, Kind::BlockstunStand);
    bout.until(NEUTRAL, back, "end of blockstun", |s| s.fighters[1].timer <= 3);
    bout.step(NEUTRAL, press(LP));
    bout.wait(12);
    assert!(bout.events.contains(&(GameEventKind::Hit, "norm_lp".into(), 48)), "{:?}", bout.events);
}

#[test]
fn light_attacks_link_into_a_combo_but_never_into_an_infinite() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        for in_corner in [false, true] {
            for m in normals(&def) {
                let mut bout = Bout::mirror(id, 42);
                if in_corner {
                    bout.place_in_right_corner(43);
                }
                let (mut best, mut dealt) = (0, 0);
                for tick in 0..400 {
                    // Mash with perfect timing: a fresh press is always in the buffer.
                    bout.step(press(if tick % 2 == 0 { button(m) } else { 0 }), NEUTRAL);
                    best = best.max(bout.p2().combo_count);
                    let damage: i32 = bout.snap.events.iter().map(|e| e.damage).sum();
                    dealt = if bout.p2().combo_count <= 1 { damage } else { dealt + damage };
                    assert!(dealt * 2 < def.health, "{id} {} loops for {dealt}", m.id);
                }
                if m.strength == StrikeStrength::Light {
                    assert!(best >= 2, "{id} {} never links", m.id);
                }
                assert!(best <= 6, "{id} {} corner={in_corner}: {best} hits", m.id);
            }
        }
    }
}

/// Random chains, links, cancels, dashes and full-meter supers against a helpless opponent. Whatever
/// the string, the opponent is freed before it costs them two thirds of their health.
#[test]
fn no_string_of_attacks_is_a_touch_of_death() {
    const SEQUENCES: [&[u8]; 7] =
        [&[0], &[0], &[2, 3, 6], &[2, 1, 4], &[6, 2, 3], &[2, 3, 6, 2, 3, 6], &[6, 0, 6]];
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        for seed in 0..60 {
            let mut rng = SeededRNG::new(seed + 1);
            let mut bout = Bout::new(&def, &def, 42);
            bout.snap.fighters[0].meter = MatchRules::METER_CAP;
            if seed % 2 == 0 {
                bout.place_in_right_corner(43);
            }
            let mut queue: Vec<InputFrame> = Vec::new();
            let mut dealt = 0;
            for _ in 0..300 {
                if queue.is_empty() {
                    let sequence = SEQUENCES[rng.next_bounded(7) as usize];
                    let last = sequence.len() - 1;
                    let button = 1 << rng.next_bounded(4);
                    queue.extend(vec![NEUTRAL; 1 + rng.next_bounded(5) as usize]);
                    queue.extend(sequence.iter().enumerate().rev().map(|(i, &stick)| {
                        pad(stick, if i == last { button } else { 0 })
                    }));
                }
                let input = queue.pop().unwrap_or(NEUTRAL);
                bout.step(input, NEUTRAL);
                if bout.snap.rules.round_number > 1 {
                    break;
                }
                if is_free(bout.p2()) {
                    dealt = 0;
                }
                dealt += bout.snap.events.iter().map(|e| e.damage).sum::<i32>();
                assert!(dealt * 3 < def.health * 2, "{id} seed {seed}: {dealt} in one string");
            }
        }
    }
}

#[test]
fn combos_scale_damage_and_hitstun() {
    let damage: Vec<i32> = (1..=10).map(|n| ComboScaling::damage(100, n, false)).collect();
    assert_eq!(damage, [100, 100, 85, 70, 60, 50, 40, 30, 30, 30]);
    assert_eq!(ComboScaling::damage(100, 1, true), 120);
    assert_eq!(ComboScaling::damage(1, 9, false), 1, "a hit always hurts");
    assert_eq!(ComboScaling::damage(0, 1, true), 0);
    let stun: Vec<i32> = (1..=6).map(|n| ComboScaling::hitstun(16, n, false)).collect();
    assert_eq!(stun, [16, 16, 16, 14, 12, 10]);
    assert_eq!(ComboScaling::hitstun(16, 1, true), 20);
}

#[test]
fn hitstop_scales_with_strength_and_outcome() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        let stop = ["_lp", "_lk", "_hp"].map(|s| normal(&def, s).hitstop);
        assert!(stop[0] < stop[1] && stop[1] < stop[2], "{id}: {stop:?}");
        let finisher = def.moves.iter().find(|m| m.input_kind == MoveInputKind::SuperMove).unwrap();
        if finisher.projectile.is_none() {
            assert!(finisher.hitstop > stop[2], "{id} super");
        }
    }
    use StrikeStrength::{Heavy, Light, Medium};
    for (base, strength) in [(7, Light), (9, Medium), (12, Heavy)] {
        let hit = HitstopRules::ticks(base, strength, false, false);
        assert_eq!(hit, base);
        assert!(HitstopRules::ticks(base, strength, true, false) < hit);
        assert!(HitstopRules::ticks(base, strength, false, true) > hit);
    }
    assert_eq!(HitstopRules::ticks(0, Heavy, false, true), 0);
    assert_eq!(HitstopRules::ticks(19, Heavy, false, true), HitstopRules::MAXIMUM);
}

#[test]
fn both_fighters_freeze_for_exactly_the_hitstop() {
    for (buttons, guard, counter) in
        [(LP, 0, false), (HP, 0, false), (HP, 6, false), (LP, 0, true)]
    {
        let mut bout = Bout::mirror("kestrel", 44);
        let jab = normal(&load("kestrel"), "_lp").startup;
        // For a counter-hit, P2 is caught in the startup of a slow kick.
        bout.step(press(buttons), if counter { press(HK) } else { pad(guard, 0) });
        bout.until_contact(pad(guard, 0));
        let def = load("kestrel");
        let m = normals(&def).find(|m| button(m) == buttons).unwrap();
        let expected = HitstopRules::ticks(m.hitstop, m.strength, guard == 6, counter);
        assert_eq!(bout.snap.rules.hitstop_remaining, expected);
        assert!(!counter || m.startup == jab);

        let frozen = bout.snap.fighters.clone();
        for _ in 0..expected {
            // Wild stick movement must not leak through the freeze.
            bout.step(pad(8, 0), pad(8, 0));
            for (now, then) in bout.snap.fighters.iter().zip(&frozen) {
                assert_eq!(
                    (now.kind, now.position, now.state_tick, now.timer),
                    (then.kind, then.position, then.state_tick, then.timer)
                );
            }
        }
        assert_eq!(bout.snap.rules.hitstop_remaining, 0);
        bout.wait(1);
        assert_eq!(bout.p1().state_tick, frozen[0].state_tick + 1);
        assert_eq!(bout.p2().timer, frozen[1].timer - 1);
    }
}

#[test]
fn counter_hits_hurt_and_stun_more() {
    let run = |p2: u8| {
        let mut bout = Bout::mirror("solis", 44);
        bout.step(press(LP), press(p2));
        bout.until_contact(NEUTRAL);
        (bout.events[0].2, bout.p2().timer)
    };
    let (plain, countered) = (run(0), run(HK));
    assert!(countered.0 > plain.0 && countered.1 > plain.1, "{plain:?} vs {countered:?}");
}

#[test]
fn being_hit_out_of_an_attack_cancels_it_for_good() {
    let mut bout = Bout::mirror("kestrel", 44);
    bout.step(press(LP), press(HK));
    bout.until_contact(NEUTRAL);
    assert_eq!(bout.p2().kind, Kind::Hitstun);
    for _ in 0..60 {
        bout.wait(1);
        assert!(!FighterStateMachine::is_attack_state(bout.p2().kind), "ghost attack");
    }
    assert_eq!(bout.p2().armor_remaining, 0);
}

#[test]
fn pushback_slides_out_and_covers_the_authored_distance() {
    for (guard, expected) in [(0, 22), (6, 24)] {
        let mut bout = Bout::mirror("kestrel", 50);
        bout.step(press(HP), pad(guard, 0));
        bout.until_contact(pad(guard, 0));
        let start = bout.p2().position.x.raw;
        let mut last = i32::MAX;
        while bout.snap.rules.hitstop_remaining > 0 || bout.p2().pushback_remaining != 0 {
            let before = bout.p2().position.x.raw;
            let frozen = bout.snap.rules.hitstop_remaining > 0;
            bout.wait(1);
            let moved = bout.p2().position.x.raw - before;
            assert!(!frozen || moved == 0);
            if !frozen {
                assert!(moved > 0 && moved <= last, "slide must ease out: {moved} after {last}");
                last = moved;
            }
        }
        assert_eq!(bout.p2().position.x.raw - start, expected * PX);
    }
}

/// Runs `buttons` against a defender `room` px from the right wall and returns how far the attacker
/// and the defender end up from where they stood at contact, in Q8.
fn shove(buttons: u8, guard: u8, room: i32) -> (i32, i32) {
    let (_, right) = StageBoundsLoader::play_bounds("stage1", &ContentPaths::repo_root()).unwrap();
    let mut bout = Bout::mirror("rook", 44);
    let body = right - 20 - room;
    bout.place(body - 44, body);
    bout.step(press(buttons), pad(guard, 0));
    bout.until_contact(pad(guard, 0));
    let at_contact = [bout.p1().position.x.raw, bout.p2().position.x.raw];
    // Exact for the defender: the wall takes whatever the slide could not use.
    bout.until(NEUTRAL, NEUTRAL, "slides to finish", |s| {
        s.rules.hitstop_remaining == 0 && s.fighters.iter().all(|f| f.pushback_remaining == 0)
    });
    for f in &bout.snap.fighters {
        assert!(f.position.x.raw + 20 * PX <= right * PX, "clipped into the wall");
    }
    (bout.p1().position.x.raw - at_contact[0], bout.p2().position.x.raw - at_contact[1])
}

#[test]
fn corner_transfers_leftover_pushback_to_the_attacker() {
    let rook = load("rook");
    let heavy = normal(&rook, "_hp");
    for (guard, push) in [(0, heavy.pushback_hit), (6, heavy.pushback_block)] {
        // Mid-screen the attacker holds its ground.
        let (attacker, defender) = shove(HP, guard, 120);
        assert_eq!((attacker, defender), (0, push * PX), "open space, guard {guard}");
        // Against the wall the attacker takes all of it.
        let (attacker, defender) = shove(HP, guard, 0);
        assert_eq!((attacker, defender), (-push * PX, 0), "cornered, guard {guard}");
    }
    // Part way: the defender uses the room there is and the attacker takes the rest.
    let (attacker, defender) = shove(HP, 0, 10);
    assert_eq!(defender - attacker, heavy.pushback_hit * PX);
    assert!(attacker < 0 && defender > 0 && defender <= 10 * PX, "{attacker} {defender}");
}

/// Two heavies land on the same tick, P1 at `p1_px` and P2 44 px to the right. Returns how far each
/// fighter slides from where they stood at contact, in Q8.
fn trade(p1_px: i32) -> [i32; 2] {
    let mut bout = Bout::mirror("kestrel", 44);
    bout.place(p1_px, p1_px + 44);
    bout.step(press(HP), press(HP));
    bout.until_contact(NEUTRAL);
    assert_eq!(bout.count(GameEventKind::Hit), 2, "not a trade");
    let start = [bout.p1().position.x.raw, bout.p2().position.x.raw];
    bout.until(NEUTRAL, NEUTRAL, "slides to finish", |s| {
        s.rules.hitstop_remaining == 0 && s.fighters.iter().all(|f| f.pushback_remaining == 0)
    });
    [bout.p1().position.x.raw - start[0], bout.p2().position.x.raw - start[1]]
}

#[test]
fn trading_strikes_push_both_fighters_back_equally() {
    let push = normal(&load("kestrel"), "_hp").pushback_hit * PX;
    assert_eq!(trade(-22), [-push, push], "mid-screen");
    // With one fighter on the wall (bar the px they stepped in), the other takes on what the wall
    // leaves over, whichever slot they play.
    let (left, right) =
        StageBoundsLoader::play_bounds("stage1", &ContentPaths::repo_root()).unwrap();
    let [p1, p2] = trade(left + 20);
    assert_eq!(p2 - p1, 2 * push, "both slides happen in full");
    assert!((-4 * PX..=0).contains(&p1), "P1 cornered: {p1}");
    assert_eq!(trade(right - 20 - 44), [-p2, -p1], "P2 cornered must mirror P1 cornered");
}

// ---- Cancels -------------------------------------------------------------------------------

/// P1 enters each `(stick, buttons)` sequence in turn, starting every one after the first while the
/// contact of the previous move is still frozen. Returns every move P1 performed.
fn string(
    p1: &str,
    gap: i32,
    guard: u8,
    meter: i32,
    sequences: &[&[(u8, u8)]],
) -> (Vec<String>, Bout) {
    let mut bout = Bout::mirror(p1, gap);
    bout.snap.fighters[0].meter = meter;
    let guard = pad(guard, 0);
    let mut performed: Vec<String> = Vec::new();
    for sequence in sequences {
        let mut inputs = sequence.iter().map(|&(stick, buttons)| pad(stick, buttons));
        for _ in 0..40 {
            bout.step(inputs.next().unwrap_or(NEUTRAL), guard);
            let id = bout.p1().active_move_id.clone();
            let new_move = !id.is_empty() && performed.last() != Some(&id);
            if new_move {
                performed.push(id);
            }
            let touched = bout.snap.events.iter().any(|e| e.kind != GameEventKind::Whiff);
            if touched && inputs.len() == 0 {
                break;
            }
        }
    }
    (performed, bout)
}

const QCF_HK: &[(u8, u8)] = &[(2, 0), (3, 0), (6, HK)];
const SUPER_LP: &[(u8, u8)] = &[(2, 0), (3, 0), (6, 0), (2, 0), (3, 0), (6, LP)];

#[test]
fn chains_climb_in_strength_and_finish_with_a_special_for_every_fighter() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        for heavy in [HP, HK] {
            for guard in [0, 6] {
                let (moves, bout) =
                    string(id, 42, guard, 0, &[&[(0, LP)], &[(0, LK)], &[(0, heavy)]]);
                let expected = [LP, LK, heavy]
                    .map(|b| normals(&def).find(|m| button(m) == b).unwrap().id.clone());
                assert_eq!(moves, expected, "{id} guard {guard}");
                if guard == 0 {
                    assert_eq!(bout.p2().combo_count, 3, "{id}: the chain is a true combo");
                }
            }
        }
    }
}

#[test]
fn normals_cancel_into_specials_and_supers_on_hit_and_block_only() {
    let start = 48;
    for guard in [0, 6] {
        let (moves, bout) = string("kestrel", start, guard, 0, &[&[(0, HP)], QCF_HK]);
        assert_eq!(moves, ["norm_hp", "sp_rime_hk"], "guard {guard}");
        assert!(guard == 6 || bout.p2().combo_count == 2);

        let (moves, bout) =
            string("kestrel", start, guard, MatchRules::METER_CAP, &[&[(0, HP)], SUPER_LP]);
        assert_eq!(moves, ["norm_hp", "super_whiteout"], "guard {guard}");
        assert!(bout.p1().meter < MatchRules::SUPER_METER_COST, "the super must be paid for");

        // A special cancels into the super, but not into another special or a normal.
        let (moves, _) = string(
            "kestrel",
            start,
            guard,
            MatchRules::METER_CAP,
            &[&[(0, HP)], &[(2, 0), (3, 0), (6, LK)], SUPER_LP],
        );
        assert_eq!(moves, ["norm_hp", "sp_rime_lk", "super_whiteout"], "guard {guard}");
    }
    // Same inputs out of range: the special waits for the normal to finish recovering.
    let mut bout = Bout::mirror("kestrel", 160);
    let heavy = normal(&load("kestrel"), "_hp").clone();
    bout.step(press(HP), NEUTRAL);
    bout.wait(heavy.startup as usize);
    for &(stick, buttons) in QCF_HK {
        bout.step(pad(stick, buttons), NEUTRAL);
    }
    for _ in 0..FighterConstants::INPUT_BUFFER_TICKS + 2 {
        assert_eq!(bout.p1().active_move_id, "norm_hp", "cancelled on whiff");
        bout.wait(1);
    }
}

#[test]
fn chains_never_go_down_or_sideways() {
    for (first, second) in [(LK, LP), (HP, LK), (HP, HK), (HK, HP), (LP, LP)] {
        let mut bout = Bout::mirror("kestrel", 44);
        bout.step(press(first), NEUTRAL);
        bout.until_contact(NEUTRAL);
        let opener = bout.p1().active_move_id.clone();
        bout.step(press(second), NEUTRAL);
        bout.until(NEUTRAL, NEUTRAL, "thaw", |s| s.rules.hitstop_remaining == 0);
        for _ in 0..4 {
            bout.wait(1);
            assert_eq!(bout.p1().active_move_id, opener, "{first} cancelled into {second}");
            assert!(bout.p1().state_tick > 0);
        }
    }
}

#[test]
fn supers_never_refund_meter() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        let finisher = def.moves.iter().find(|m| m.input_kind == MoveInputKind::SuperMove).unwrap();
        assert_eq!(finisher.meter_gain, 0, "{id} {}", finisher.id);
    }
    // Ilse's super is all projectiles, which carry their own meter gain.
    let mut bout = Bout::mirror("ilse", 100);
    bout.snap.fighters[0].meter = MatchRules::METER_CAP;
    for &(stick, buttons) in SUPER_LP {
        bout.step(pad(stick, buttons), NEUTRAL);
    }
    assert_eq!(bout.p1().active_move_id, "super_rosary");
    bout.wait(150);
    assert!(bout.count(GameEventKind::Hit) > 0);
    assert_eq!(bout.p1().meter, MatchRules::METER_CAP - MatchRules::SUPER_METER_COST);
}

#[test]
fn a_super_without_meter_comes_out_as_the_special_in_its_motion() {
    let mut bout = Bout::mirror("solis", 140);
    for &(stick, buttons) in SUPER_LP {
        bout.step(pad(stick, buttons), NEUTRAL);
    }
    assert_eq!(bout.p1().active_move_id, "sp_sunflare_lp");
}

// ---- Movement ------------------------------------------------------------------------------

#[test]
fn every_normal_steps_in_with_an_eased_lunge() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        for m in normals(&def) {
            for side in [1, -1] {
                let mut bout = Bout::mirror(id, 160);
                if side < 0 {
                    bout.place(80, -80);
                    bout.wait(2);
                }
                let start = bout.p1().position.x.raw;
                bout.step(press(button(m)), NEUTRAL);
                let mut speeds = vec![bout.p1().velocity.x.raw * side];
                while !is_free(bout.p1()) {
                    bout.wait(1);
                    speeds.push(bout.p1().velocity.x.raw * side);
                }
                let peak = speeds.iter().copied().max().unwrap();
                let peak_at = speeds.iter().position(|&s| s == peak).unwrap();
                assert!(speeds[..=peak_at].is_sorted(), "{id} {}: {speeds:?}", m.id);
                assert!(speeds[peak_at..].is_sorted_by(|a, b| a >= b), "{id} {}", m.id);
                // The body drives hardest around the moment the limb extends.
                assert!((m.startup - 1..=m.startup).contains(&(peak_at as i32)), "{id} {}", m.id);
                assert!(peak <= 8 * PX, "{id} {} teleports: {peak}", m.id);
                let travelled = (bout.p1().position.x.raw - start) * side;
                assert!((5 * PX..=32 * PX).contains(&travelled), "{id} {}: {travelled}", m.id);
                let recovery = (m.startup + m.active) as usize;
                assert!(speeds[recovery..].iter().all(|&s| s == 0), "{id} {} slides", m.id);
            }
        }
    }
}

#[test]
fn the_step_in_turns_a_whiff_into_a_hit() {
    let kestrel = load("kestrel");
    let heavy = normal(&kestrel, "_hp");
    let reach = heavy.frames.hit[0].x + heavy.frames.hit[0].w + 25;
    let mut bout = Bout::mirror("kestrel", reach + 12);
    bout.step(press(HP), NEUTRAL);
    bout.wait(30);
    assert_eq!(bout.count(GameEventKind::Hit), 1);
    // But not from across the stage: the hitbox ends where the limb does.
    let mut bout = Bout::mirror("kestrel", 125);
    bout.step(press(HP), NEUTRAL);
    bout.wait(30);
    assert_eq!((bout.count(GameEventKind::Hit), bout.count(GameEventKind::Whiff)), (0, 1));
}

#[test]
fn a_normal_plants_on_impact() {
    let mut bout = Bout::mirror("kestrel", 60);
    bout.step(press(HK), NEUTRAL);
    bout.until_contact(NEUTRAL);
    let at_contact = bout.p1().position.x.raw;
    bout.until(NEUTRAL, NEUTRAL, "recovery", |s| is_free(&s.fighters[0]));
    assert_eq!(bout.p1().position.x.raw, at_contact);
}

#[test]
fn strike_hitboxes_match_the_drawn_limbs() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        for m in normals(&def) {
            // Vance's glaive and Ilse's rosary are longer than an arm; nobody else outreaches one.
            let limit = match (id, m.strength) {
                ("vance", _) => 92,
                ("ilse", StrikeStrength::Heavy) => 76,
                _ => 64,
            };
            for b in &m.frames.hit {
                assert!((40..=limit).contains(&(b.x + b.w)), "{id} {}: {b:?}", m.id);
                assert!(b.h <= 34 && b.y >= -95 && b.y + b.h <= -20, "{id} {}: {b:?}", m.id);
            }
        }
        for m in &def.moves {
            assert!(m.frames.push.iter().all(|&b| b == def.pushbox), "{id} {} body pops", m.id);
        }
    }
}

#[test]
fn walking_ramps_up_and_friction_brings_it_to_rest() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        for (stick, top) in [(6, def.walk_forward), (4, -def.walk_back)] {
            let mut bout = Bout::mirror(id, 160);
            let mut speeds = Vec::new();
            for _ in 0..12 {
                bout.step(pad(stick, 0), NEUTRAL);
                speeds.push(bout.p1().velocity.x.raw * top.signum());
            }
            assert!(speeds[0] > 0 && speeds[0] < top.abs(), "{id}: no ramp {speeds:?}");
            assert!(speeds.is_sorted() && speeds[5] == top.abs(), "{id}: {speeds:?}");

            let released_at = bout.p1().position.x.raw;
            let mut last = top.abs();
            let mut ticks = 0;
            while bout.p1().velocity.x.raw != 0 {
                bout.wait(1);
                let speed = bout.p1().velocity.x.raw * top.signum();
                assert!(speed < last && speed >= 0, "{id}: {speed} after {last}");
                last = speed;
                ticks += 1;
            }
            let slid = (bout.p1().position.x.raw - released_at).abs();
            assert!((2..=6).contains(&ticks), "{id} stops in {ticks} ticks");
            assert!(slid < 4 * PX, "{id} slides {slid}");
        }
    }
}

#[test]
fn double_tap_dashes_and_backdashes_ease_into_neutral() {
    for (stick, kind, ticks) in [
        (6, Kind::DashForward, GroundMotion::DASH_FORWARD_TICKS),
        (4, Kind::DashBack, GroundMotion::DASH_BACK_TICKS),
    ] {
        let mut bout = Bout::mirror("solis", 160);
        let start = bout.p1().position.x.raw;
        for s in [stick, 0, stick] {
            bout.step(pad(s, 0), NEUTRAL);
        }
        assert_eq!(bout.p1().kind, kind);
        let length = bout.until(NEUTRAL, NEUTRAL, "dash end", |s| is_free(&s.fighters[0]));
        assert_eq!(length, ticks);
        assert!(bout.p1().velocity.x.raw.abs() <= 2 * PX, "abrupt stop");
        bout.wait(6);
        assert_eq!(bout.p1().velocity.x.raw, 0);
        let travelled = (bout.p1().position.x.raw - start).abs() / PX;
        assert!((30..=70).contains(&travelled), "{kind:?} covers {travelled} px");
    }
    // Holding, or tapping too slowly, only walks.
    let mut bout = Bout::mirror("solis", 160);
    for tick in 0..60 {
        let stick = if tick % 20 < 15 { 6 } else { 0 };
        bout.step(pad(stick, 0), NEUTRAL);
        assert!(!FighterStateMachine::is_dash(bout.p1().kind), "walk became a dash");
    }
}

#[test]
fn a_strike_out_of_a_dash_keeps_its_momentum() {
    let travel = |dash: bool| {
        let mut bout = Bout::mirror("kestrel", 280);
        if dash {
            for s in [6, 0, 6, 0, 0, 0, 0, 0] {
                bout.step(pad(s, 0), NEUTRAL);
            }
            assert_eq!(bout.p1().kind, Kind::DashForward);
        }
        let start = bout.p1().position.x.raw;
        bout.step(press(HP), NEUTRAL);
        assert_eq!(bout.p1().active_move_id, "norm_hp");
        bout.until(NEUTRAL, NEUTRAL, "recovery", |s| is_free(&s.fighters[0]));
        bout.p1().position.x.raw - start
    };
    let (standing, dashing) = (travel(false), travel(true));
    assert!(dashing > standing + 3 * PX, "{dashing} vs {standing}");
    assert!(dashing < standing + 12 * PX, "icy: {dashing} vs {standing}");
}

#[test]
fn backdash_slips_an_attack_at_the_start_only() {
    let kestrel = load("kestrel");
    for (tick, hit) in [(1, false), (GroundMotion::BACKDASH_INVULNERABLE_TICKS + 1, true)] {
        let mut bout = Bout::new(&kestrel, &kestrel, 44);
        let jab = normal(&kestrel, "_lp");
        let f = &mut bout.snap.fighters;
        FighterStateMachine::begin_attack(&mut f[0], jab);
        f[0].state_tick = jab.startup - 1;
        f[1].kind = Kind::DashBack;
        f[1].state_tick = tick - 1;
        bout.wait(1);
        assert_eq!(bout.count(GameEventKind::Hit) == 1, hit, "backdash tick {tick}");
    }
}

#[test]
fn jumps_travel_in_the_direction_held_and_land_softly() {
    for (stick, sign) in [(8, 0), (9, 1), (7, -1)] {
        let mut bout = Bout::mirror("solis", 60);
        let start = bout.p1().position.x.raw;
        if sign > 0 {
            bout.place(-150, 150);
        }
        let start = if sign > 0 { -150 * PX } else { start };
        bout.step(pad(stick, 0), NEUTRAL);
        assert_eq!(bout.p1().kind, Kind::JumpStartup);
        bout.until(NEUTRAL, NEUTRAL, "takeoff", |s| s.fighters[0].kind == Kind::Airborne);
        bout.until(NEUTRAL, NEUTRAL, "landing", |s| s.fighters[0].kind == Kind::Landing);
        let travelled = bout.p1().position.x.raw - start;
        assert_eq!(travelled.signum(), sign);
        assert!(sign == 0 || travelled.abs() > 70 * PX, "{travelled}");
        assert_eq!(bout.p1().position.y.raw, 0);
    }
}

#[test]
fn jump_attacks_hit_a_standing_opponent_and_end_on_landing() {
    for id in SHIPPED_FIGHTER_IDS {
        let mut bout = Bout::mirror(id, 110);
        bout.step(pad(9, 0), NEUTRAL);
        bout.until(NEUTRAL, NEUTRAL, "descent", |s| {
            let f = &s.fighters[0];
            f.kind == Kind::Airborne && f.velocity.y.raw > 2 * PX
        });
        bout.step(press(LK), NEUTRAL);
        assert_eq!(bout.p1().kind, Kind::AttackStartup, "{id}");
        bout.until(NEUTRAL, NEUTRAL, "landing", |s| s.fighters[0].kind == Kind::Landing);
        assert_eq!(bout.count(GameEventKind::Hit), 1, "{id}");
        assert_eq!(bout.p2().kind, Kind::Hitstun, "{id}: a jump-in should leave time to follow up");
        assert!(bout.p1().active_move_id.is_empty());
    }
}

/// The throw chord's leniency is for standing normals: in the air it must not start a grounded throw,
/// which would hang the fighter in place until it recovered.
#[test]
fn an_air_normal_never_becomes_a_throw() {
    for id in SHIPPED_FIGHTER_IDS {
        let jump = |second: u8| {
            let mut bout = Bout::mirror(id, 160);
            bout.step(pad(8, 0), NEUTRAL);
            bout.until(NEUTRAL, NEUTRAL, "takeoff", |s| s.fighters[0].kind == Kind::Airborne);
            bout.wait(2);
            bout.step(press(LP), NEUTRAL);
            let jab = bout.p1().active_move_id.clone();
            assert!(jab.ends_with("norm_lp"), "{id}: {jab}");
            let mut heights = Vec::new();
            bout.step(press(second), NEUTRAL);
            while bout.p1().kind != Kind::Landing {
                assert_eq!(bout.p1().active_move_id, jab, "{id} at tick {}", heights.len());
                heights.push(bout.p1().position.y.raw);
                bout.wait(1);
            }
            heights
        };
        assert_eq!(jump(LP | LK), jump(LP), "{id}: the chord changed the jump arc");
    }
}

#[test]
fn fighters_turn_around_after_landing_recovery_and_dashes() {
    // Jumping over the opponent: both face each other again once P1 lands.
    let mut bout = Bout::mirror("kestrel", 50);
    bout.step(pad(9, 0), NEUTRAL);
    bout.until(NEUTRAL, NEUTRAL, "takeoff", |s| s.fighters[0].kind == Kind::Airborne);
    bout.until(NEUTRAL, NEUTRAL, "landing", |s| s.fighters[0].kind == Kind::Landing);
    assert!(bout.p1().position.x.raw > bout.p2().position.x.raw, "no cross-up");
    assert!(!bout.p1().facing_right && bout.p2().facing_right);
    // Commands follow the new facing: forward is now left.
    bout.wait(4);
    for (stick, buttons) in [(2, 0), (1, 0), (4, LK)] {
        bout.step(pad(stick, buttons), NEUTRAL);
    }
    assert_eq!(bout.p1().active_move_id, "sp_rime_lk");

    // Mid-attack and mid-dash the facing is locked; it corrects on the first free tick.
    for inputs in [&[(0u8, HP)][..], &[(6, 0), (0, 0), (6, 0)][..]] {
        let mut bout = Bout::mirror("kestrel", 160);
        for &(stick, buttons) in inputs {
            bout.step(pad(stick, buttons), NEUTRAL);
        }
        bout.place(100, -100);
        while !is_free(bout.p1()) {
            assert!(bout.p1().facing_right, "turned in {:?}", bout.p1().kind);
            bout.wait(1);
        }
        assert!(!bout.p1().facing_right, "still facing away after recovery");
    }
}

#[test]
fn landing_on_someone_separates_without_teleporting() {
    let mut bout = Bout::mirror("solis", 60);
    bout.snap.fighters[0].position = fight_core::Vec2::new(
        Fixed::from_pixels(28),
        Fixed::from_pixels(-60),
    );
    bout.snap.fighters[0].kind = Kind::Airborne;
    for _ in 0..40 {
        let before = [bout.p1().position.x.raw, bout.p2().position.x.raw];
        bout.wait(1);
        let moved = [bout.p1().position.x.raw, bout.p2().position.x.raw];
        for (now, then) in moved.iter().zip(before) {
            assert!((now - then).abs() <= 20 * PX, "teleported {} px", (now - then) / PX);
        }
    }
    assert!((bout.p1().position.x.raw - bout.p2().position.x.raw).abs() >= 40 * PX);
}

// ---- Input ---------------------------------------------------------------------------------

/// Waits until P1 is `early` ticks from being free, presses LP, and reports whether it came out on
/// the first free tick.
fn comes_out(bout: &mut Bout, early: i32, ticks_left: impl Fn(&FighterState) -> i32) -> bool {
    bout.until(NEUTRAL, NEUTRAL, "buffer moment", |s| {
        s.rules.hitstop_remaining == 0 && ticks_left(&s.fighters[0]) == early
    });
    bout.step(press(LP), NEUTRAL);
    for _ in 0..early {
        bout.wait(1);
    }
    let f = bout.p1();
    f.kind == Kind::AttackStartup && f.active_move_id.ends_with("norm_lp") && f.state_tick == 0
}

#[test]
fn presses_are_buffered_out_of_every_busy_state() {
    let kestrel = load("kestrel");
    let total = {
        let m = normal(&kestrel, "_hp");
        m.startup + m.active + m.recovery
    };
    let last = FighterConstants::INPUT_BUFFER_TICKS - 1;
    for early in 0..=last + 1 {
        let expected = early <= last;
        // Recovery of a whiffed heavy.
        let mut bout = Bout::mirror("kestrel", 160);
        bout.step(press(HP), NEUTRAL);
        let ok = comes_out(&mut bout, early, |f| {
            if f.kind == Kind::Idle { 0 } else { total - f.state_tick }
        });
        assert_eq!(ok, expected, "recovery, {early} early");

        // Hitstun and blockstun.
        for (guard, kind) in [(0, Kind::Hitstun), (4, Kind::BlockstunStand)] {
            let mut bout = Bout::mirror("kestrel", 50);
            bout.step(pad(guard, 0), press(LP));
            bout.until(pad(guard, 0), NEUTRAL, "stun", |s| s.fighters[0].kind == kind);
            let ok = comes_out(&mut bout, early, |f| if f.kind == kind { f.timer } else { 0 });
            assert_eq!(ok, expected, "{kind:?}, {early} early");
        }

        // Landing.
        if early < FighterConstants::LANDING_TICKS {
            let mut bout = Bout::mirror("kestrel", 160);
            bout.step(pad(8, 0), NEUTRAL);
            bout.until(NEUTRAL, NEUTRAL, "landing", |s| s.fighters[0].kind == Kind::Landing);
            let ok = comes_out(&mut bout, early, |f| match f.kind {
                Kind::Landing => FighterConstants::LANDING_TICKS - f.timer,
                _ => 0,
            });
            assert!(ok, "landing, {early} early");
        }
    }
}

#[test]
fn hitstop_does_not_use_up_the_buffer() {
    let mut bout = Bout::mirror("kestrel", 44);
    bout.step(press(HP), NEUTRAL);
    bout.until_contact(NEUTRAL);
    assert!(bout.snap.rules.hitstop_remaining > FighterConstants::INPUT_BUFFER_TICKS);
    for &(stick, buttons) in QCF_HK {
        bout.step(pad(stick, buttons), NEUTRAL);
    }
    bout.until(NEUTRAL, NEUTRAL, "thaw", |s| s.rules.hitstop_remaining == 0);
    assert_eq!(bout.p1().active_move_id, "norm_hp");
    bout.wait(1);
    assert_eq!(bout.p1().active_move_id, "sp_rime_hk");
}

#[test]
fn specials_and_dashes_buffer_too() {
    for (inputs, check) in [
        (QCF_HK, "sp_rime_hk"),
        (&[(6, 0), (0, 0), (6, 0)][..], ""),
    ] {
        let mut bout = Bout::mirror("kestrel", 200);
        bout.step(press(LP), NEUTRAL);
        bout.until(NEUTRAL, NEUTRAL, "late recovery", |s| s.fighters[0].state_tick == 8);
        for &(stick, buttons) in inputs {
            bout.step(pad(stick, buttons), NEUTRAL);
        }
        bout.wait(3);
        if check.is_empty() {
            assert_eq!(bout.p1().kind, Kind::DashForward);
        } else {
            assert_eq!(bout.p1().active_move_id, check);
        }
    }
}

#[test]
fn holding_a_button_attacks_once() {
    let mut bout = Bout::mirror("kestrel", 200);
    let mut starts = 0;
    for _ in 0..90 {
        bout.step(press(LP), NEUTRAL);
        starts += usize::from(bout.p1().kind == Kind::AttackStartup && bout.p1().state_tick == 0);
    }
    assert_eq!(starts, 1);
}

#[test]
fn a_stray_motion_never_swallows_a_button() {
    // Kestrel has no 623+K, so walking forward into a crouch and kicking must still kick.
    let mut bout = Bout::mirror("kestrel", 160);
    for stick in [6, 2, 3] {
        bout.step(pad(stick, 0), NEUTRAL);
    }
    bout.step(press(LK), NEUTRAL);
    assert_eq!(bout.p1().active_move_id, "norm_lk");
    // Walking forward into 236 is the 236 special, not 623.
    let mut bout = Bout::mirror("solis", 160);
    for (stick, buttons) in [(6, 0), (6, 0), (2, 0), (3, 0), (6, LP)] {
        bout.step(pad(stick, buttons), NEUTRAL);
    }
    assert_eq!(bout.p1().active_move_id, "sp_sunflare_lp");
}

// ---- Throws and knockdowns -----------------------------------------------------------------

#[test]
fn throws_deal_their_damage_and_knock_down() {
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        let throw = def.moves.iter().find(|m| m.input_kind == MoveInputKind::ThrowMove).unwrap();
        // One button a tick late still counts as the chord.
        for late in [false, true] {
            for gap in [40, 46] {
                let mut bout = Bout::mirror(id, gap);
                if late {
                    bout.step(press(LP), NEUTRAL);
                }
                bout.step(press(LP | LK), NEUTRAL);
                bout.until(NEUTRAL, NEUTRAL, "throw", |s| s.fighters[1].kind == Kind::BeingThrown);
                assert_eq!(def.health - bout.p2().health, throw.damage, "{id} at {gap}");
                bout.until(NEUTRAL, NEUTRAL, "knockdown", |s| s.fighters[1].kind == Kind::Knockdown);
                bout.until(NEUTRAL, NEUTRAL, "thrower recovery", |s| is_free(&s.fighters[0]));
                assert!(!is_free(bout.p2()), "{id}: the thrower moves first");
            }
        }
    }
}

#[test]
fn simultaneous_throws_break_and_strikes_beat_throws() {
    let mut bout = Bout::new(&load("kestrel"), &load("ilse"), 44);
    bout.step(press(LP | LK), press(LP | LK));
    bout.wait(30);
    assert!(bout.events.is_empty(), "{:?}", bout.events);
    assert!(bout.p2().position.x.raw - bout.p1().position.x.raw > 80 * PX, "no shove");
    // Kestrel's jab and throw startup differ, so line both up on the same active tick.
    let kestrel = load("kestrel");
    let mut bout = Bout::mirror("kestrel", 44);
    let throw = kestrel.moves.iter().find(|m| m.input_kind == MoveInputKind::ThrowMove).unwrap();
    for (f, m) in bout.snap.fighters.iter_mut().zip([throw, normal(&kestrel, "_lp")]) {
        FighterStateMachine::begin_attack(f, m);
        f.state_tick = m.startup - 1;
    }
    bout.wait(1);
    assert_eq!((bout.p1().kind, bout.p2().kind), (Kind::Hitstun, Kind::AttackActive));
}

/// Starts both moves so that they reach their first active tick together, then plays that tick.
fn clash(p1: (&FighterDef, &MoveDef), p2: (&FighterDef, &MoveDef)) -> Bout {
    let mut bout = Bout::new(p1.0, p2.0, 44);
    for (f, m) in bout.snap.fighters.iter_mut().zip([p1.1, p2.1]) {
        FighterStateMachine::begin_attack(f, m);
        f.state_tick = m.startup - 1;
    }
    bout.wait(1);
    bout
}

/// Returns where both fighters end up.
fn assert_grabs_broke(bout: &mut Bout, what: &str) -> [i32; 2] {
    assert_eq!((bout.p1().kind, bout.p2().kind), (Kind::BlockstunStand, Kind::BlockstunStand), "{what}");
    assert_eq!(bout.p1().timer, bout.p2().timer, "{what}: one side recovers first");
    bout.wait(30);
    assert!(bout.events.is_empty(), "{what}: {:?}", bout.events);
    let (x1, x2) = (bout.p1().position.x.raw, bout.p2().position.x.raw);
    assert!(x2 - x1 > 80 * PX, "{what}: no shove");
    [x1, x2]
}

#[test]
fn command_grabs_that_meet_break_whichever_slot_they_are_in() {
    let bruno = load("bruno");
    let [bellows, anvil] =
        ["sp_bellows", "super_anvil"].map(|id| bruno.moves.iter().find(|m| m.id == id).unwrap());
    for (p1, p2) in [(bellows, bellows), (anvil, anvil), (bellows, anvil)] {
        let what = format!("{} against {}", p1.id, p2.id);
        let [x1, x2] = assert_grabs_broke(&mut clash((&bruno, p1), (&bruno, p2)), &what);
        let swapped = assert_grabs_broke(&mut clash((&bruno, p2), (&bruno, p1)), &what);
        // Separating bodies by an odd distance rounds by one sub-pixel unit.
        let mirrored = (swapped[0] + x2).abs() <= 1 && (swapped[1] + x1).abs() <= 1;
        assert!(mirrored, "{what}: {:?} became {swapped:?} with the slots swapped", [x1, x2]);
    }
    // The same with real inputs.
    let mut bout = Bout::mirror("bruno", 44);
    for (p1, p2, buttons) in [(2, 2, 0), (3, 1, 0), (6, 4, LK)] {
        bout.step(pad(p1, buttons), pad(p2, buttons));
    }
    assert_eq!([bout.p1(), bout.p2()].map(|f| f.active_move_id.as_str()), ["sp_bellows"; 2]);
    bout.until(NEUTRAL, NEUTRAL, "break", |s| s.fighters[0].kind == Kind::BlockstunStand);
    assert_grabs_broke(&mut bout, "sp_bellows mirror");
}

#[test]
fn a_command_grab_beats_a_normal_throw_from_either_slot() {
    let bruno = load("bruno");
    for id in SHIPPED_FIGHTER_IDS {
        let other = load(id);
        let throw = other.moves.iter().find(|m| m.input_kind == MoveInputKind::ThrowMove).unwrap();
        for grab_id in ["sp_bellows", "super_anvil"] {
            let grab = bruno.moves.iter().find(|m| m.id == grab_id).unwrap();
            for grabber in [0, 1] {
                let (command, normal) = ((&bruno, grab), (&other, throw));
                let bout =
                    if grabber == 0 { clash(command, normal) } else { clash(normal, command) };
                let what = format!("{grab_id} in slot {grabber} against {id}");
                let [winner, loser] = [grabber, 1 - grabber].map(|i| &bout.snap.fighters[i]);
                assert_eq!((winner.kind, loser.kind), (Kind::Throwing, Kind::BeingThrown), "{what}");
                assert_eq!(winner.health, bruno.health, "{what}");
                assert_eq!(loser.health, other.health - grab.damage, "{what}");
                let expected = [(GameEventKind::ThrowHit, grab_id.to_string(), grab.damage)];
                assert_eq!(bout.events, expected, "{what}");
            }
        }
    }
}

/// Grabs are unblockable and do not scale, so one that caught the last tick of hitstun would be an
/// inescapable combo. The defender always gets one tick to jump away first.
#[test]
fn grabs_never_combo_out_of_hitstun() {
    const BELLOWS: &[(u8, u8)] = &[(2, 0), (3, 0), (6, LK)];
    let bruno = load("bruno");
    for (inputs, grab) in [(SUPER_LP, "super_anvil"), (BELLOWS, "sp_bellows")] {
        let (mut earliest, mut grabs) = (i32::MAX, 0);
        // Every delay between the jab connecting and the grab coming out.
        for delay in 0..30 {
            for escape in [false, true] {
                let mut bout = Bout::mirror("bruno", 42);
                bout.snap.fighters[0].meter = MatchRules::METER_CAP;
                bout.step(press(LP), NEUTRAL);
                bout.until_contact(NEUTRAL);
                assert_eq!(bout.p2().kind, Kind::Hitstun);
                let mut queue = inputs.iter();
                let mut free_ticks = 0;
                for tick in 0..90 {
                    let next = if tick < delay { None } else { queue.next() };
                    let input = next.map_or(NEUTRAL, |&(stick, buttons)| pad(stick, buttons));
                    // The defender mashes up from the moment they are hit.
                    bout.step(input, if escape { pad(8, 0) } else { NEUTRAL });
                    if bout.snap.events.iter().any(|e| e.kind == GameEventKind::ThrowHit) {
                        assert_eq!(bout.p1().active_move_id, grab);
                        assert!(!escape, "{grab} after {delay} caught a jumping defender");
                        earliest = earliest.min(free_ticks);
                        grabs += 1;
                        break;
                    }
                    free_ticks += i32::from(is_free(bout.p2()));
                }
                assert!(escape || bout.p2().health < bruno.health);
            }
        }
        assert!(grabs > 0, "{grab} never connected at all");
        // The tick hitstun ends counts as one: the defender first acts on the tick after it.
        assert_eq!(earliest, 1, "{grab} must wait for the first actionable tick");
    }
}

#[test]
fn a_throw_keeps_hold_when_a_projectile_lands_on_the_same_tick() {
    let ilse = load("ilse");
    let throw = ilse.moves.iter().find(|m| m.input_kind == MoveInputKind::ThrowMove).unwrap();
    let bead = ilse.moves.iter().find(|m| m.id == "sp_prayer_lp").unwrap().projectile.unwrap();
    let mut bout = Bout::mirror("ilse", 44);
    FighterStateMachine::begin_attack(&mut bout.snap.fighters[0], throw);
    bout.snap.fighters[0].state_tick = throw.startup - 1;
    let impact = ProjectileImpact { hitstun: 20, hitstop: 8, ..Default::default() };
    let position = bout.p2().position;
    let projectile =
        ProjectileLogic::make_projectile(1, PlayerSlot::P1, true, bead, position, impact);
    bout.snap.projectiles.push(projectile);
    bout.wait(1);
    assert_eq!(bout.count(GameEventKind::ThrowHit), 1);
    assert_eq!(bout.count(GameEventKind::Hit), 0, "{:?}", bout.events);
    assert_eq!((bout.p1().kind, bout.p2().kind), (Kind::Throwing, Kind::BeingThrown));
    assert_eq!(bout.p2().health, ilse.health - throw.damage);
    bout.until(NEUTRAL, NEUTRAL, "knockdown", |s| s.fighters[1].kind == Kind::Knockdown);
}

#[test]
fn a_downed_fighter_cannot_be_hit_and_gets_up_able_to_block() {
    let mut bout = Bout::mirror("kestrel", 44);
    bout.step(press(LP | LK), NEUTRAL);
    bout.until(NEUTRAL, NEUTRAL, "knockdown", |s| s.fighters[1].kind == Kind::Knockdown);
    let health = bout.p2().health;
    let mut tick = 0;
    while !is_free(bout.p2()) {
        // Keep walking in and jabbing while P2 holds back.
        let attack = if tick % 8 == 0 { LP } else { 0 };
        bout.step(pad(6, attack), pad(6, 0));
        assert_eq!(bout.p2().health, health, "hit while down");
        tick += 1;
    }
    bout.step(pad(6, 0), pad(6, 0));
    assert_eq!(bout.p2().kind, Kind::WalkBack);
}

/// Meaties and frame traps: whatever tick the next attack lands on, holding back blocks it.
#[test]
fn holding_back_blocks_on_the_first_tick_after_getup_and_blockstun() {
    for id in SHIPPED_FIGHTER_IDS {
        // Knock P2 down in the corner, then attack once, `delay` ticks later.
        for delay in 0..45 {
            let mut bout = Bout::mirror(id, 44);
            bout.place_in_right_corner(44);
            bout.step(press(LP | LK), NEUTRAL);
            bout.until(NEUTRAL, NEUTRAL, "knockdown", |s| s.fighters[1].kind == Kind::Knockdown);
            let health = bout.p2().health;
            bout.place_in_right_corner(44);
            for tick in 0..70 {
                bout.step(press(if tick == delay { HP } else { 0 }), pad(6, 0));
            }
            assert_eq!(bout.p2().health, health, "{id}: meaty after {delay} was unblockable");
        }
        // A blockstring with every possible gap.
        for delay in 0..40 {
            let mut bout = Bout::mirror(id, 44);
            bout.place_in_right_corner(44);
            for tick in 0..90 {
                let buttons = if tick == 0 || tick == delay { LP } else { 0 };
                bout.step(press(buttons), pad(6, 0));
            }
            assert_eq!(bout.count(GameEventKind::Hit), 0, "{id}: gap {delay} broke the guard");
        }
    }
}

// ---- Armor and counters --------------------------------------------------------------------

#[test]
fn guard_protocol_turns_a_strike_around_and_armor_absorbs_one() {
    let (rook, kestrel) = (load("rook"), load("kestrel"));
    let mut bout = Bout::new(&rook, &kestrel, 44);
    for (stick, buttons) in [(2, 0), (1, 0), (4, LP)] {
        bout.step(pad(stick, buttons), if buttons != 0 { press(LP) } else { NEUTRAL });
    }
    assert_eq!(bout.p1().active_move_id, "sp_guard_protocol");
    bout.until_contact(NEUTRAL);
    assert_eq!(bout.p2().kind, Kind::Hitstun);
    assert!(bout.p2().active_move_id.is_empty());
    assert_eq!(bout.p1().health, rook.health);
    assert_eq!(bout.p1().kind, Kind::AttackRecovery);
    assert!(kestrel.health - bout.p2().health >= normal(&rook, "_hp").damage);

    let mut bout = Bout::new(&rook, &kestrel, 60);
    for (stick, buttons) in [(2, 0), (3, 0), (6, HP)] {
        bout.step(pad(stick, buttons), if buttons != 0 { press(LP) } else { NEUTRAL });
    }
    bout.until_contact(NEUTRAL);
    // The absorbed jab freezes both fighters exactly as long as a blocked one.
    let jab = normal(&kestrel, "_lp");
    let expected = HitstopRules::ticks(jab.hitstop, jab.strength, true, false);
    assert_eq!(bout.snap.rules.hitstop_remaining, expected);
    let frozen = [bout.p1().state_tick, bout.p2().state_tick];
    bout.wait(expected as usize);
    assert_eq!([bout.p1().state_tick, bout.p2().state_tick], frozen, "thawed early");
    assert_eq!(bout.snap.rules.hitstop_remaining, 0);
    bout.wait(1);
    assert_eq!([bout.p1().state_tick, bout.p2().state_tick], frozen.map(|t| t + 1));
    assert_eq!(bout.count(GameEventKind::ArmorAbsorb), 1);
    bout.until(NEUTRAL, NEUTRAL, "armored punch", |s| s.fighters[1].health < kestrel.health);
    assert_eq!(bout.p1().health, rook.health, "the jab must be absorbed");
    assert_eq!(bout.p1().armor_remaining, 0);
}
// Use the same grounded jab geometry for both strengths, changing only in-memory data.
fn anti_air_trace(strength: StrikeStrength, mirrored: bool) -> Vec<GameSnapshot> {
    let shipped = load("kestrel");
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
    assert!(jab.projectile.is_none());
    let startup = jab.startup;
    let mut bout = Bout::new(&def, &def, 56);
    if mirrored {
        reflect_air_hit(&mut bout.snap);
    }
    // Gravity precedes integration. Start high enough to fall to -20 on the
    // first active frame, without intervening in the simulation during startup.
    let steps = startup + 1;
    let defender = &mut bout.snap.fighters[1];
    defender.kind = Kind::Airborne;
    defender.position.y = Fixed::new(-20 * PX - def.gravity * steps * (steps + 1) / 2);
    let mut trace = vec![bout.snap.clone()];
    for tick in 0..steps {
        bout.step(if tick == 0 { press(LP) } else { NEUTRAL }, NEUTRAL);
        trace.push(bout.snap.clone());
    }
    let freeze = bout.snap.rules.hitstop_remaining;
    assert!(freeze > 0);
    for _ in 0..freeze + 21 {
        bout.wait(1);
        trace.push(bout.snap.clone());
    }
    trace
}

fn reflect_air_hit(s: &mut GameSnapshot) {
    for f in &mut s.fighters {
        f.position.x.raw = -f.position.x.raw;
        f.velocity.x.raw = -f.velocity.x.raw;
        f.momentum_x = -f.momentum_x;
        f.pushback_remaining = -f.pushback_remaining;
        f.facing_right = !f.facing_right;
    }
}

fn checked_air_hit(strength: StrikeStrength) -> Vec<GameSnapshot> {
    let trace = anti_air_trace(strength, false);
    for mirrored in [false, true] {
        let mut replay = anti_air_trace(strength, mirrored);
        let facing = if mirrored { "left" } else { "right" };
        for (a, b) in trace.iter().zip(&mut replay) {
            if mirrored {
                reflect_air_hit(b);
            }
            let tick = a.tick;
            assert_eq!(tick, b.tick, "{strength:?} facing {facing} tick {tick} snapshot tick");
            for (slot, (left, right)) in a.fighters.iter().zip(&b.fighters).enumerate() {
                macro_rules! fields {
                    ($($($field:ident).+),+) => {
                        $(assert_eq!(left.$($field).+, right.$($field).+,
                            "{:?} facing {} tick {} slot {} {}", strength, facing, tick, slot, stringify!($($field).+));)+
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
                    attack_contact
                );
            }
            assert_eq!(a.events, b.events, "{strength:?} facing {facing} tick {tick} events");
            assert_eq!(
                a.rules.hitstop_remaining, b.rules.hitstop_remaining,
                "{strength:?} facing {facing} tick {tick} hitstop_remaining"
            );
            assert_eq!(
                StateHash::hash(a),
                StateHash::hash(b),
                "{strength:?} facing {facing} tick {tick} hash"
            );
            assert_eq!(
                StateHash::canonical_bytes(a),
                StateHash::canonical_bytes(b),
                "{strength:?} facing {facing} tick {tick} canonical bytes"
            );
        }
        if let Some(missing) = trace.get(replay.len()) {
            panic!("{strength:?} facing {facing} tick {} missing sample", missing.tick);
        }
        if let Some(extra) = replay.get(trace.len()) {
            panic!("{strength:?} facing {facing} tick {} extra sample", extra.tick);
        }
    }
    let impact = trace.iter().position(|s| s.rules.hitstop_remaining > 0).expect("air hit");
    let before = &trace[impact - 1];
    assert_eq!(before.fighters[0].kind, Kind::AttackStartup);
    assert_eq!(before.fighters[1].kind, Kind::Airborne);
    assert!(before.fighters[1].active_move_id.is_empty());
    let contact = &trace[impact];
    assert_eq!(contact.fighters[0].position.y.raw, 0);
    assert!(contact.fighters[0].attack_contact);
    assert_eq!(contact.fighters[1].position.y.raw, -20 * PX);
    assert_eq!(contact.fighters[1].velocity.y.raw, -1280);
    let events: Vec<_> = contact.events.iter().map(|e| e.kind).collect();
    if strength == StrikeStrength::Heavy {
        assert_eq!(events, [GameEventKind::Hit, GameEventKind::Knockdown]);
        assert_eq!(contact.fighters[1].kind, Kind::Knockdown);
        assert_eq!(contact.fighters[1].timer, 21);
    } else {
        assert_eq!(events, [GameEventKind::Hit]);
        assert_eq!(contact.fighters[1].kind, Kind::Hitstun);
        assert_eq!(contact.fighters[1].timer, 6);
    }
    let count = |kind| trace.iter().flat_map(|s| &s.events).filter(|e| e.kind == kind).count();
    assert_eq!(count(GameEventKind::Hit), 1);
    assert_eq!(count(GameEventKind::Knockdown), usize::from(strength == StrikeStrength::Heavy));
    let freeze = contact.rules.hitstop_remaining as usize;
    for step in 1..=freeze {
        let s = &trace[impact + step];
        assert_eq!(s.rules.hitstop_remaining, (freeze - step) as i32);
        assert_eq!(s.fighters[1], contact.fighters[1], "hitstop step {step}");
    }
    // Index zero is the last frozen sample. Each following index counts unfrozen steps.
    trace.into_iter().skip(impact + freeze).collect()
}

#[test]
fn light_anti_air_recovers_in_the_air_on_step_six() {
    let trace = checked_air_hit(StrikeStrength::Light);
    for (step, s) in trace[..6].iter().enumerate() {
        assert_eq!(s.fighters[1].kind, Kind::Hitstun);
        assert_eq!(s.fighters[1].timer, 6 - step as i32);
    }
    assert_eq!(trace[6].fighters[1].kind, Kind::Airborne);
    assert_eq!(trace[6].fighters[1].position.y.raw, -29 * PX);
}

#[test]
fn heavy_anti_air_knocks_down_until_grounded() {
    let trace = checked_air_hit(StrikeStrength::Heavy);
    assert_eq!(trace[0].fighters[1].timer, 21);
    for s in &trace[..21] {
        assert_eq!(s.fighters[1].kind, Kind::Knockdown);
    }
    assert_eq!(trace[21].fighters[1].position.y.raw, 0);
    assert_eq!(trace[21].fighters[1].kind, Kind::Getup);

    // The natural fall ends before the default timer. Probe expiry in midair too.
    let mut falling = trace[0].fighters[1].clone();
    falling.timer = 1;
    FighterStateMachine::advance_timer_states(&mut falling);
    assert_eq!((falling.kind, falling.timer), (Kind::Knockdown, 1));
    falling.position.y = Fixed::ZERO;
    FighterStateMachine::advance_timer_states(&mut falling);
    assert_eq!(falling.kind, Kind::Getup);
}


#[test]
fn custom_jump_arc_matches_integer_step_sum_and_landing_ticks() {
    let mut def = load("solis");
    def.jump_velocity_y = -4096;
    def.gravity = 256;
    def.movement.jump_forward_x = 1280;
    def.movement.jump_back_x = 512;
    def.movement.landing_ticks = 7;
    def.movement.landing_keep_q8 = 192;

    for (stick, expected_vx) in [(9u8, 1280i32), (7u8, -512i32), (8u8, 0i32)] {
        let mut bout = Bout::new(&def, &def, 220);
        // Keep P1 clear of both stage walls ([-152, +152] px) and P2 across forward/back jumps.
        bout.place(-80, 140);
        let start_x = bout.p1().position.x.raw;

        // Expected integer step sum.
        let mut sim_x = i64::from(start_x);
        let mut sim_y = 0i64;
        let mut sim_vy = i64::from(def.jump_velocity_y);
        let mut expected_apex = 0i64;
        let mut expected_air_ticks = 0i32;

        // JumpStartup: 3 grounded lean ticks before takeoff on tick 4.
        for _ in 0..(FighterConstants::JUMP_STARTUP_TICKS - 1) {
            sim_x += i64::from(expected_vx / 2);
        }
        loop {
            sim_vy += i64::from(def.gravity);
            sim_x += i64::from(expected_vx);
            sim_y += sim_vy;
            expected_air_ticks += 1;
            expected_apex = expected_apex.min(sim_y);
            if sim_y >= 0 {
                break;
            }
        }

        // Drive the real simulation.
        bout.step(pad(stick, 0), NEUTRAL);
        assert_eq!(bout.p1().kind, Kind::JumpStartup);
        let mut actual_apex = 0i64;
        let mut actual_air_ticks = 0i32;
        for _ in 0..80 {
            if bout.p1().kind == Kind::Landing {
                break;
            }
            bout.wait(1);
            if bout.p1().kind == Kind::Airborne || bout.p1().kind == Kind::Landing {
                actual_air_ticks += 1;
                actual_apex = actual_apex.min(i64::from(bout.p1().position.y.raw));
            }
        }
        assert_eq!(bout.p1().kind, Kind::Landing);
        assert_eq!(actual_air_ticks, expected_air_ticks, "stick={stick}");
        assert_eq!(actual_apex, expected_apex, "stick={stick}");
        assert_eq!(i64::from(bout.p1().position.x.raw), sim_x, "stick={stick}");
        if stick == 8 {
            assert_eq!(bout.p1().position.x.raw, start_x, "neutral jump must stay at 0 X");
        }

        // First landing tick uses landing_keep_q8 (192).
        bout.wait(1);
        assert_eq!(bout.p1().kind, Kind::Landing);
        assert_eq!(
            bout.p1().velocity.x.raw,
            GroundMotion::friction_with(expected_vx, 192),
            "landing_keep_q8 mismatch for stick={stick}"
        );
        let rest = bout.until(NEUTRAL, NEUTRAL, "landing end", |s| s.fighters[0].kind == Kind::Idle);
        assert_eq!(rest + 1, def.movement.landing_ticks, "landing duration mismatch for stick={stick}");
    }
}

#[test]
fn custom_dashes_mirrored_against_walls_and_cancel_boundary() {
    let mut def = load("solis");
    def.movement.dash_forward_pct = vec![60, 100, 100, 90, 80, 70, 50, 35, 20, 10];
    def.movement.dash_back_pct =
        vec![60, 100, 100, 95, 85, 80, 75, 65, 55, 45, 35, 25, 15, 10, 0, 0, 0, 0];

    // Mirrored forward and back dashes (P1 facing right vs P2 facing left).
    for (p1_stick, p2_stick, kind, expected_len) in [
        (6u8, 4u8, Kind::DashForward, 10i32),
        (4u8, 6u8, Kind::DashBack, 18i32),
    ] {
        let mut bout = Bout::new(&def, &def, 360);
        let p1_start = bout.p1().position.x.raw;
        let p2_start = bout.p2().position.x.raw;
        for (s1, s2) in [(p1_stick, p2_stick), (0, 0), (p1_stick, p2_stick)] {
            bout.step(pad(s1, 0), pad(s2, 0));
        }
        assert_eq!(bout.p1().kind, kind);
        assert_eq!(bout.p2().kind, kind);
        let len = bout.until(NEUTRAL, NEUTRAL, "mirrored dash end", |s| {
            is_free(&s.fighters[0]) && is_free(&s.fighters[1])
        });
        assert_eq!(len, expected_len, "{kind:?}");
        let p1_dx = bout.p1().position.x.raw - p1_start;
        let p2_dx = bout.p2().position.x.raw - p2_start;
        assert_eq!(p1_dx, -p2_dx, "mirrored {kind:?} displacement mismatch");
        assert_ne!(p1_dx, 0);
    }

    // Backdash against left wall stays in bounds and finishes at exact curve length.
    let (left, right) = StageBoundsLoader::play_bounds("stage1", &ContentPaths::repo_root()).unwrap();
    let mut wall = Bout::new(&def, &def, 200);
    wall.place(left + 12, right - 12);
    for s in [4u8, 0, 4] {
        wall.step(pad(s, 0), NEUTRAL);
    }
    assert_eq!(wall.p1().kind, Kind::DashBack);
    let mut ticks = 0;
    while !is_free(wall.p1()) {
        assert!(wall.p1().position.x.raw >= Fixed::from_pixels(left).raw);
        wall.wait(1);
        ticks += 1;
        assert!(ticks <= 24);
    }
    assert_eq!(ticks, 18);

    // Forward dash cancel boundary at tick 4 (DASH_ATTACK_TICK).
    let mut cancel = Bout::new(&def, &def, 240);
    for s in [6u8, 0, 6] {
        cancel.step(pad(s, 0), NEUTRAL);
    }
    assert_eq!(cancel.p1().kind, Kind::DashForward);
    assert_eq!(cancel.p1().state_tick, 0);
    cancel.wait(3);
    assert_eq!(cancel.p1().state_tick, 3);
    // Pressing LP when state_tick == 3 cannot cancel yet, but buffers until tick 4.
    cancel.step(press(LP), NEUTRAL);
    assert_eq!(cancel.p1().kind, Kind::DashForward, "cancelled before tick 4");
    assert_eq!(cancel.p1().state_tick, GroundMotion::DASH_ATTACK_TICK);
    cancel.step(NEUTRAL, NEUTRAL);
    assert_eq!(cancel.p1().kind, Kind::AttackStartup, "must cancel at tick 4");
}

#[test]
fn hitstop_holds_custom_dash_and_buffered_landing() {
    let mut def = load("solis");
    def.movement.dash_back_pct =
        vec![60, 100, 100, 95, 85, 80, 75, 65, 55, 45, 35, 25, 15, 10, 0, 0, 0, 0];
    def.movement.landing_ticks = 6;

    // Hitstop freezes a custom backdash in place without advancing state_tick.
    let mut bout = Bout::new(&def, &def, 300);
    for s in [4u8, 0, 4] {
        bout.step(pad(s, 0), NEUTRAL);
    }
    bout.wait(5);
    assert_eq!(bout.p1().kind, Kind::DashBack);
    let frozen_tick = bout.p1().state_tick;
    let frozen_x = bout.p1().position.x.raw;
    bout.snap.rules.hitstop_remaining = 4;
    for _ in 0..4 {
        bout.wait(1);
        assert_eq!(bout.p1().state_tick, frozen_tick);
        assert_eq!(bout.p1().position.x.raw, frozen_x);
    }
    let left = bout.until(NEUTRAL, NEUTRAL, "dash resume", |s| is_free(&s.fighters[0]));
    assert_eq!(frozen_tick + left, 18);

    // Hitstop holds Landing, and a button buffered on the final landing tick fires after Landing.
    let mut jump = Bout::new(&def, &def, 300);
    jump.step(pad(8, 0), NEUTRAL);
    jump.until(NEUTRAL, NEUTRAL, "touchdown", |s| s.fighters[0].kind == Kind::Landing);
    jump.wait(2);
    assert_eq!(jump.p1().kind, Kind::Landing);
    let frozen_timer = jump.p1().timer;
    jump.snap.rules.hitstop_remaining = 3;
    for _ in 0..3 {
        jump.wait(1);
        assert_eq!(jump.p1().kind, Kind::Landing);
        assert_eq!(jump.p1().timer, frozen_timer);
    }
    // Advance to the last tick of Landing (timer == landing_ticks - 1 = 5), then buffer LP.
    while jump.p1().timer < def.movement.landing_ticks - 1 {
        jump.wait(1);
        assert_eq!(jump.p1().kind, Kind::Landing);
    }
    jump.step(press(LP), NEUTRAL);
    assert_eq!(jump.p1().kind, Kind::Idle, "landing finishes on timer == landing_ticks");
    jump.step(NEUTRAL, NEUTRAL);
    assert_eq!(jump.p1().kind, Kind::AttackStartup, "buffered LP fires right after landing");
}

#[test]
fn per_state_keep_coefficients_apply_by_state_kind() {
    let mut def = load("solis");
    def.movement.idle_keep_q8 = 0;
    def.movement.crouch_keep_q8 = 224;
    def.movement.attack_keep_q8 = 192;

    // Idle keep 0 snaps to 0 on the first neutral tick.
    let mut idle_bout = Bout::new(&def, &def, 300);
    for _ in 0..8 {
        idle_bout.step(pad(6, 0), NEUTRAL);
    }
    let top = idle_bout.p1().velocity.x.raw;
    assert_eq!(top, def.walk_forward);
    idle_bout.step(NEUTRAL, NEUTRAL);
    assert_eq!(idle_bout.p1().kind, Kind::Idle);
    assert_eq!(idle_bout.p1().velocity.x.raw, 0);

    // Crouch keep 224 retains 224/256 of momentum.
    let mut crouch_bout = Bout::new(&def, &def, 300);
    for _ in 0..8 {
        crouch_bout.step(pad(6, 0), NEUTRAL);
    }
    crouch_bout.step(pad(2, 0), NEUTRAL);
    assert_eq!(crouch_bout.p1().kind, Kind::Crouch);
    assert_eq!(crouch_bout.p1().velocity.x.raw, GroundMotion::friction_with(top, 224));

    // Attack keep 192 retains 192/256 of momentum on startup.
    let mut atk_bout = Bout::new(&def, &def, 300);
    for _ in 0..8 {
        atk_bout.step(pad(6, 0), NEUTRAL);
    }
    atk_bout.step(press(LP), NEUTRAL);
    assert_eq!(atk_bout.p1().kind, Kind::AttackStartup);
    assert_eq!(atk_bout.p1().momentum_x, GroundMotion::friction_with(top, 192));
}

// ---- Wider stages and corner fixtures (WP-7) -----------------------------------------------

fn mirror_direction(d: Direction) -> Direction {
    match d {
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
        Direction::UpLeft => Direction::UpRight,
        Direction::UpRight => Direction::UpLeft,
        Direction::DownLeft => Direction::DownRight,
        Direction::DownRight => Direction::DownLeft,
        other => other,
    }
}

fn mirror_frame(f: InputFrame) -> InputFrame {
    InputFrame::new(mirror_direction(f.direction), f.buttons)
}

#[test]
fn corner_fixtures_match_original_trial_and_mirrored_pairs() {
    let kestrel = load("kestrel");

    // Original stage1 (+-172) and trial stage1 (+-188) right-corner and mirrored left-corner pairs.
    let mut original_bout = Bout::with_bounds(&kestrel, &kestrel, 42, -172, 172);
    assert_eq!(original_bout.place_in_right_corner(43), (105, 148));
    assert_eq!(original_bout.place_in_right_corner(44), (104, 148));
    assert_eq!(original_bout.place_in_left_corner(43), (-148, -105));
    assert_eq!(original_bout.place_in_left_corner(44), (-148, -104));

    let mut trial_bout = Bout::with_bounds(&kestrel, &kestrel, 42, -188, 188);
    assert_eq!(trial_bout.place_in_right_corner(43), (121, 164));
    assert_eq!(trial_bout.place_in_right_corner(44), (120, 164));
    assert_eq!(trial_bout.place_in_left_corner(43), (-164, -121));
    assert_eq!(trial_bout.place_in_left_corner(44), (-164, -120));

    // Asymmetric pushbox must use facing-adjusted right/left extents.
    let asym = Hitbox::new(-16, -90, 40, 90); // right extent +24 facing right, +16 facing left
    assert_eq!(corner_pair_right(188, asym, false, 44), (124, 168));
    assert_eq!(corner_pair_right(188, asym, true, 44), (116, 160));
    assert_eq!(corner_pair_left(-188, asym, true, 44), (-168, -124));
    assert_eq!(corner_pair_left(-188, asym, false, 44), (-160, -116));

    // Verify trial stage1 (+-188) right-corner AND mirrored left-corner getup/blockstring behavior.
    for (left, right) in [(-172, 172), (-188, 188)] {
        // Right corner getup reposition asserts 4 px clearance & 44 px gap both before and after.
        let mut right_getup = Bout::mirror_with_bounds("kestrel", 44, left, right);
        right_getup.place_in_right_corner(44);
        right_getup.step(press(LP | LK), NEUTRAL);
        right_getup.until(NEUTRAL, NEUTRAL, "knockdown", |s| s.fighters[1].kind == Kind::Knockdown);
        let hp = right_getup.p2().health;
        right_getup.place_in_right_corner(44);
        for tick in 0..70 {
            right_getup.step(press(if tick == 20 { HP } else { 0 }), pad(6, 0));
        }
        assert_eq!(right_getup.p2().health, hp, "right corner meaty on ({left}, {right})");

        // Mirrored left corner: P2 throws P1 and attacks on getup while P1 holds back (Left = 4).
        let mut left_getup = Bout::mirror_with_bounds("kestrel", 44, left, right);
        left_getup.place_in_left_corner(44);
        left_getup.step(NEUTRAL, press(LP | LK));
        left_getup.until(NEUTRAL, NEUTRAL, "left knockdown", |s| {
            s.fighters[0].kind == Kind::Knockdown
        });
        let hp = left_getup.p1().health;
        left_getup.place_in_left_corner(44);
        for tick in 0..70 {
            left_getup.step(pad(4, 0), press(if tick == 20 { HP } else { 0 }));
        }
        assert_eq!(left_getup.p1().health, hp, "left corner meaty on ({left}, {right})");

        // Mirrored left-corner blockstring with 44 px gap.
        let mut left_block = Bout::mirror_with_bounds("kestrel", 44, left, right);
        left_block.place_in_left_corner(44);
        for tick in 0..90 {
            let buttons = if tick == 0 || tick == 12 { LP } else { 0 };
            left_block.step(pad(4, 0), press(buttons));
        }
        assert_eq!(
            left_block.count(GameEventKind::Hit),
            0,
            "left corner blockstring broke guard on ({left}, {right})"
        );
    }
}

#[test]
fn wider_stage_walls_exercise_extremes_dashes_swaps_air_impacts_trades_and_overlap() {
    let kestrel = load("kestrel");
    let kuroi = load("kuroi");
    let rook = load("rook");
    let solis = load("solis");

    // Proposed trial wall bounds for all four stages.
    let trial_walls = [
        ("stage1", -188, 188),
        ("stage2", -208, 208),
        ("stage3", -200, 200),
        ("stage4", -212, 212),
    ];

    let assert_body_edges_in_bounds = |bout: &Bout, defs: [&FighterDef; 2], label: &str| {
        SnapshotInvariants::check(&bout.snap, defs, bout.play_left_px, bout.play_right_px)
            .unwrap_or_else(|e| panic!("{label}: {e}"));
        for slot in 0..2 {
            let body = bout.world_pushbox(slot);
            assert!(
                body.left >= bout.play_left_px * PX,
                "{label} slot {slot} crossed left wall: {} < {}",
                body.left,
                bout.play_left_px * PX
            );
            assert!(
                body.right <= bout.play_right_px * PX,
                "{label} slot {slot} crossed right wall: {} > {}",
                body.right,
                bout.play_right_px * PX
            );
        }
    };

    // 1. All walls + high-speed forward/back dashes reaching exact extreme centers (+-192 at +-212).
    for (stage, left, right) in trial_walls {
        let mut bout = Bout::with_bounds(&kuroi, &kuroi, 160, left, right);
        // Backdash P1 into left wall and P2 into right wall, then walk outward to pin both walls.
        for tick in 0..110 {
            let (p1, p2) = match tick % 20 {
                0 | 2 => (pad(4, 0), pad(6, 0)),
                1 => (NEUTRAL, NEUTRAL),
                _ => (pad(4, 0), pad(6, 0)),
            };
            bout.step(p1, p2);
            assert_body_edges_in_bounds(&bout, [&kuroi, &kuroi], &format!("{stage} backdash"));
        }
        assert_eq!(bout.p1().position.x, Fixed::from_pixels(left + 20), "{stage} left center");
        assert_eq!(bout.p2().position.x, Fixed::from_pixels(right - 20), "{stage} right center");
        assert_eq!(bout.world_pushbox(0).left, left * PX, "{stage} left edge");
        assert_eq!(bout.world_pushbox(1).right, right * PX, "{stage} right edge");
        if stage == "stage4" {
            assert_eq!(bout.p1().position.x, Fixed::from_pixels(-192));
            assert_eq!(bout.p2().position.x, Fixed::from_pixels(192));
        }

        // High-speed forward dash into opposite wall after side swap.
        let mut dash_bout = Bout::with_bounds(&kuroi, &kuroi, 120, left, right);
        dash_bout.place(right - 70, left + 20);
        dash_bout.wait(2);
        // P1 is now right of P2 (facing left); P2 is at left wall (facing right).
        // P1 backdashes right into the right wall; P2 dashes forward right.
        for s in [6, 0, 6] {
            dash_bout.step(pad(s, 0), pad(s, 0));
            assert_body_edges_in_bounds(&dash_bout, [&kuroi, &kuroi], &format!("{stage} fwd dash"));
        }
        for _ in 0..25 {
            dash_bout.step(pad(6, 0), pad(6, 0));
            assert_body_edges_in_bounds(&dash_bout, [&kuroi, &kuroi], &format!("{stage} dash pin"));
        }
        assert_eq!(dash_bout.world_pushbox(0).right, right * PX, "{stage} pinned right edge");

        // 2. Corner trades at both walls for every trial stage.
        let push = normal(&kestrel, "_hp").pushback_hit * PX;
        let run_trade = |p1_px: i32| -> [i32; 2] {
            let mut tb = Bout::with_bounds(&kestrel, &kestrel, 44, left, right);
            tb.place(p1_px, p1_px + 44);
            tb.step(press(HP), press(HP));
            tb.until_contact(NEUTRAL);
            assert_eq!(tb.count(GameEventKind::Hit), 2, "{stage} not a trade");
            let start = [tb.p1().position.x.raw, tb.p2().position.x.raw];
            tb.until(NEUTRAL, NEUTRAL, "trade slides", |s| {
                s.rules.hitstop_remaining == 0
                    && s.fighters.iter().all(|f| f.pushback_remaining == 0)
            });
            assert_body_edges_in_bounds(&tb, [&kestrel, &kestrel], &format!("{stage} trade"));
            [tb.p1().position.x.raw - start[0], tb.p2().position.x.raw - start[1]]
        };
        let [p1, p2] = run_trade(left + 20);
        assert_eq!(p2 - p1, 2 * push, "{stage} trade total push");
        assert!((-4 * PX..=0).contains(&p1), "{stage} P1 cornered: {p1}");
        assert_eq!(
            run_trade(right - 20 - 44),
            [-p2, -p1],
            "{stage} P2 cornered trade must mirror P1 cornered"
        );
    }

    // 3. Side swap (jump cross-up) near wider +-212 walls.
    let mut swap = Bout::with_bounds(&kestrel, &kestrel, 50, -212, 212);
    swap.place(110, 160);
    swap.step(pad(9, 0), NEUTRAL);
    swap.until(NEUTRAL, NEUTRAL, "swap takeoff", |s| s.fighters[0].kind == Kind::Airborne);
    swap.until(NEUTRAL, NEUTRAL, "swap landing", |s| s.fighters[0].kind == Kind::Landing);
    assert_body_edges_in_bounds(&swap, [&kestrel, &kestrel], "side swap");
    assert!(swap.p1().position.x.raw > swap.p2().position.x.raw, "crossed over near wall");
    assert!(!swap.p1().facing_right && swap.p2().facing_right, "facing flipped after swap");

    // 4. Air-hit launch (AIR_HIT_POP) and airborne corner wall impact on +-212 walls.
    for (p1_x, p2_x, attacker_slot) in [(138, 184, 0usize), (-184, -138, 1usize)] {
        let mut air = Bout::with_bounds(&rook, &rook, 44, -212, 212);
        air.place(p1_x, p2_x);
        let defender = 1 - attacker_slot;
        air.snap.fighters[defender].kind = Kind::Airborne;
        air.snap.fighters[defender].position.y = Fixed::from_pixels(-12);
        air.snap.fighters[defender].velocity.y = Fixed::from_pixels(-4);
        let attack = if attacker_slot == 0 { (press(HP), NEUTRAL) } else { (NEUTRAL, press(HP)) };
        air.step(attack.0, attack.1);
        for _ in 0..80 {
            air.wait(1);
            assert_body_edges_in_bounds(&air, [&rook, &rook], "air launch/wall impact");
            assert!(air.snap.fighters[defender].position.y.raw <= 0, "floor must stay <= 0");
        }
        assert!(air.count(GameEventKind::Hit) >= 1, "air hit should connect");
        assert_eq!(air.snap.fighters[defender].position.y, Fixed::ZERO, "landed cleanly on floor");
    }

    // 5. Equal anchors at midscreen, left wall, and right wall on +-212 walls.
    for anchor_px in [0, -192, 192] {
        let mut eq = Bout::with_bounds(&solis, &solis, 0, -212, 212);
        eq.place(anchor_px, anchor_px);
        for _ in 0..10 {
            let before = [eq.p1().position.x.raw, eq.p2().position.x.raw];
            eq.wait(1);
            assert_body_edges_in_bounds(&eq, [&solis, &solis], "equal anchors");
            let after = [eq.p1().position.x.raw, eq.p2().position.x.raw];
            let sep_delta = ((after[1] - after[0]) - (before[1] - before[0])).abs();
            assert!(
                sep_delta <= 20 * PX,
                "equal anchor {anchor_px} exceeded 20 px separation cap: {sep_delta}"
            );
        }
        assert!(
            (eq.p2().position.x.raw - eq.p1().position.x.raw).abs() >= 40 * PX,
            "equal anchors at {anchor_px} did not fully separate"
        );
    }

    // 6. Landing overlap at midscreen, left wall, and right wall on +-212 walls.
    for (ground_px, drop_px) in [(30, 28), (-192, -190), (192, 190)] {
        let mut land = Bout::with_bounds(&solis, &solis, 60, -212, 212);
        land.snap.fighters[1].position = fight_core::Vec2::new(Fixed::from_pixels(ground_px), Fixed::ZERO);
        land.snap.fighters[0].position =
            fight_core::Vec2::new(Fixed::from_pixels(drop_px), Fixed::from_pixels(-60));
        land.snap.fighters[0].kind = Kind::Airborne;
        for _ in 0..45 {
            let before = [land.p1().position.x.raw, land.p2().position.x.raw];
            land.wait(1);
            assert_body_edges_in_bounds(&land, [&solis, &solis], "landing overlap");
            let after = [land.p1().position.x.raw, land.p2().position.x.raw];
            for (now, then) in after.iter().zip(before) {
                assert!(
                    (now - then).abs() <= 20 * PX,
                    "landing overlap at {ground_px} teleported {} px",
                    (now - then) / PX
                );
            }
        }
        assert!(
            (land.p1().position.x.raw - land.p2().position.x.raw).abs() >= 40 * PX,
            "landing overlap at {ground_px} did not separate"
        );
    }

    // 7. Step-by-step mirror trace comparison across +-212 walls (dash, attack, corner pushback).
    let mut trace_a = Bout::with_bounds(&kestrel, &kestrel, 160, -212, 212);
    let mut trace_b = Bout::with_bounds(&kestrel, &kestrel, 160, -212, 212);
    let mut script: Vec<(InputFrame, InputFrame)> = Vec::new();
    // P1 backdashes to left wall, walks forward, jumps forward, then dashes and strikes.
    script.extend([
        (pad(4, 0), NEUTRAL),
        (NEUTRAL, NEUTRAL),
        (pad(4, 0), NEUTRAL),
    ]);
    script.extend(vec![(pad(4, 0), pad(6, 0)); 25]);
    script.extend([(pad(6, 0), NEUTRAL), (NEUTRAL, NEUTRAL), (pad(6, 0), NEUTRAL)]);
    script.extend(vec![(pad(6, 0), pad(4, 0)); 20]);
    script.push((pad(9, 0), NEUTRAL));
    script.extend(vec![(NEUTRAL, NEUTRAL); 35]);
    script.push((press(HP), NEUTRAL));
    script.extend(vec![(NEUTRAL, NEUTRAL); 25]);

    for (tick, &(a_p1, a_p2)) in script.iter().enumerate() {
        trace_a.step(a_p1, a_p2);
        trace_b.step(mirror_frame(a_p2), mirror_frame(a_p1));
        assert_body_edges_in_bounds(&trace_a, [&kestrel, &kestrel], "mirror trace A");
        assert_body_edges_in_bounds(&trace_b, [&kestrel, &kestrel], "mirror trace B");
        let (a0, a1) = (trace_a.p1(), trace_a.p2());
        let (b0, b1) = (trace_b.p1(), trace_b.p2());
        assert_eq!(a0.position.x.raw, -b1.position.x.raw, "tick {tick} p1/p2 mirror x");
        assert_eq!(a1.position.x.raw, -b0.position.x.raw, "tick {tick} p2/p1 mirror x");
        assert_eq!(a0.position.y.raw, b1.position.y.raw, "tick {tick} p1/p2 mirror y");
        assert_eq!(a1.position.y.raw, b0.position.y.raw, "tick {tick} p2/p1 mirror y");
        assert_eq!(a0.velocity.x.raw, -b1.velocity.x.raw, "tick {tick} p1/p2 mirror vx");
        assert_eq!(a1.velocity.x.raw, -b0.velocity.x.raw, "tick {tick} p2/p1 mirror vx");
        assert_eq!(a0.facing_right, !b1.facing_right, "tick {tick} p1/p2 facing");
        assert_eq!(a1.facing_right, !b0.facing_right, "tick {tick} p2/p1 facing");
        assert_eq!(a0.kind, b1.kind, "tick {tick} p1/p2 kind");
        assert_eq!(a1.kind, b0.kind, "tick {tick} p2/p1 kind");
    }
}

/// Legacy slide control: the shipped fighter with every optional slide profile removed.
fn wp8_legacy_slide_bout(id: &str, gap: i32) -> Bout {
    let mut def = load(id);
    for m in &mut def.moves {
        m.slide_hit = None;
        m.slide_block = None;
    }
    Bout::new(&def, &def, gap)
}

#[test]
fn configured_slide_kestrel_hit_and_block_match_authored_distance() {
    let mut attacker = load("kestrel");
    let mv = attacker.moves.iter_mut().find(|m| m.id.ends_with("norm_hp")).unwrap();
    mv.slide_hit = Some(fight_core::SlideProfile { ticks: 20, keep_q8: 224 });
    mv.slide_block = Some(fight_core::SlideProfile { ticks: 18, keep_q8: 216 });
    let defender = load("kestrel");

    for (guard, expected_px, expected_profile) in [
        (0, 22, (20, 20, 224)),
        (6, 24, (18, 18, 216)),
    ] {
        let mut legacy = wp8_legacy_slide_bout("kestrel", 50);
        legacy.step(press(HP), pad(guard, 0));
        legacy.until_contact(pad(guard, 0));
        let mut legacy_steps = Vec::new();
        while legacy.snap.rules.hitstop_remaining > 0 || legacy.p2().pushback_remaining != 0 {
            let before = legacy.p2().position.x.raw;
            let frozen = legacy.snap.rules.hitstop_remaining > 0;
            legacy.wait(1);
            if !frozen {
                legacy_steps.push(legacy.p2().position.x.raw - before);
            }
        }

        let mut bout = Bout::new(&attacker, &defender, 50);
        bout.step(press(HP), pad(guard, 0));
        bout.until_contact(pad(guard, 0));
        let slide = |f: &fight_core::FighterState| (f.slide_total_ticks, f.slide_ticks_left, f.slide_keep_q8);
        assert_eq!(slide(bout.p2()), expected_profile);
        let start = bout.p2().position.x.raw;
        let mut steps = Vec::new();
        let mut last = i32::MAX;
        while bout.snap.rules.hitstop_remaining > 0 || bout.p2().pushback_remaining != 0 {
            let before = bout.p2().position.x.raw;
            let before_slide = slide(bout.p2());
            let frozen = bout.snap.rules.hitstop_remaining > 0;
            bout.wait(1);
            let moved = bout.p2().position.x.raw - before;
            if frozen {
                assert_eq!(moved, 0);
                assert_eq!(slide(bout.p2()), before_slide);
            } else {
                assert!(moved > 0 && moved <= last, "nonincreasing step: {moved} after {last}");
                last = moved;
                steps.push(moved);
            }
        }
        assert!(!steps.is_empty());
        assert_eq!(steps.iter().sum::<i32>(), expected_px * PX);
        assert_eq!(bout.p2().position.x.raw - start, expected_px * PX);
        assert!(*steps.last().unwrap() <= steps[0]);
        assert_ne!(steps, legacy_steps);
        assert_eq!(slide(bout.p2()), (0, 0, 0));
        assert!(!fight_core::StateHash::canonical_bytes(&bout.snap).windows(4).any(|w| w == b"AFP1"));
    }
}

#[test]
fn configured_slide_kestrel_mirrored_directions() {
    let mut attacker = load("kestrel");
    let mv = attacker.moves.iter_mut().find(|m| m.id.ends_with("norm_hp")).unwrap();
    mv.slide_hit = Some(fight_core::SlideProfile { ticks: 20, keep_q8: 224 });
    mv.slide_block = Some(fight_core::SlideProfile { ticks: 18, keep_q8: 216 });
    let defender = load("kestrel");

    for (p2_guard, p1_guard, expected_px) in [(0, 0, 22), (6, 4, 24)] {
        let mut fwd = Bout::new(&attacker, &defender, 50);
        fwd.step(press(HP), pad(p2_guard, 0));
        fwd.until_contact(pad(p2_guard, 0));
        let mut fwd_steps = Vec::new();
        while fwd.snap.rules.hitstop_remaining > 0 || fwd.p2().pushback_remaining != 0 {
            let before = fwd.p2().position.x.raw;
            let frozen = fwd.snap.rules.hitstop_remaining > 0;
            fwd.wait(1);
            if !frozen {
                fwd_steps.push(fwd.p2().position.x.raw - before);
            }
        }

        let mut rev = Bout::new(&defender, &attacker, 50);
        rev.step(pad(p1_guard, 0), press(HP));
        for _ in 0..60 {
            if rev.snap.rules.hitstop_remaining > 0 || rev.p1().pushback_remaining != 0 {
                break;
            }
            rev.step(pad(p1_guard, 0), NEUTRAL);
        }
        assert!(rev.p1().pushback_remaining < 0, "expected P1 to be pushed left");
        let rev_start = rev.p1().position.x.raw;
        let mut rev_steps = Vec::new();
        while rev.snap.rules.hitstop_remaining > 0 || rev.p1().pushback_remaining != 0 {
            let before = rev.p1().position.x.raw;
            let frozen = rev.snap.rules.hitstop_remaining > 0;
            rev.wait(1);
            if !frozen {
                rev_steps.push(rev.p1().position.x.raw - before);
            }
        }

        let neg_fwd: Vec<i32> = fwd_steps.iter().map(|s| -s).collect();
        assert_eq!(rev_steps, neg_fwd);
        assert_eq!(rev.p1().position.x.raw - rev_start, -(expected_px * PX));
        assert_eq!(
            (rev.p1().slide_total_ticks, rev.p1().slide_ticks_left, rev.p1().slide_keep_q8),
            (0, 0, 0)
        );
    }
}

#[test]
fn configured_slide_continues_after_stun_and_guard_release() {
    let mut legacy_attacker = load("kestrel");
    let lm = legacy_attacker.moves.iter_mut().find(|m| m.id.ends_with("norm_hp")).unwrap();
    lm.hitstun = 3;
    lm.blockstun = 3;

    let mut cfg_attacker = legacy_attacker.clone();
    let cm = cfg_attacker.moves.iter_mut().find(|m| m.id.ends_with("norm_hp")).unwrap();
    cm.slide_hit = Some(fight_core::SlideProfile { ticks: 20, keep_q8: 224 });
    cm.slide_block = Some(fight_core::SlideProfile { ticks: 18, keep_q8: 216 });
    let defender = load("kestrel");

    for (guard, stun_kind) in [(0, Kind::Hitstun), (6, Kind::BlockstunStand)] {
        let mut legacy = Bout::new(&legacy_attacker, &defender, 50);
        let mut cfg = Bout::new(&cfg_attacker, &defender, 50);
        legacy.step(press(HP), pad(guard, 0));
        cfg.step(press(HP), pad(guard, 0));
        legacy.until_contact(pad(guard, 0));
        cfg.until_contact(pad(guard, 0));

        assert_eq!(cfg.p2().kind, stun_kind);
        assert_eq!((cfg.p2().kind, cfg.p2().timer), (legacy.p2().kind, legacy.p2().timer));

        let mut saw_slide_after_stun = false;
        let mut moved_after_stun = 0;
        while cfg.snap.rules.hitstop_remaining > 0 || cfg.p2().pushback_remaining != 0 {
            let before = cfg.p2().position.x.raw;
            let frozen = cfg.snap.rules.hitstop_remaining > 0;
            legacy.wait(1);
            cfg.wait(1);
            assert_eq!((cfg.p2().kind, cfg.p2().timer), (legacy.p2().kind, legacy.p2().timer));
            if !frozen && is_free(cfg.p2()) && cfg.p2().kind != stun_kind {
                moved_after_stun += cfg.p2().position.x.raw - before;
                if cfg.p2().pushback_remaining != 0 && cfg.p2().slide_ticks_left > 0 {
                    saw_slide_after_stun = true;
                }
            }
        }
        assert!(saw_slide_after_stun, "configured slide must continue after stun ends");
        assert!(moved_after_stun > 0, "defender must keep sliding after leaving stun");
        assert_eq!(
            (cfg.p2().slide_total_ticks, cfg.p2().slide_ticks_left, cfg.p2().slide_keep_q8),
            (0, 0, 0)
        );
    }
}

#[test]
fn configured_slide_corner_and_trade_recoil() {
    let mut attacker = load("kestrel");
    let mv = attacker.moves.iter_mut().find(|m| m.id.ends_with("norm_hp")).unwrap();
    mv.slide_hit = Some(fight_core::SlideProfile { ticks: 20, keep_q8: 224 });
    mv.slide_block = Some(fight_core::SlideProfile { ticks: 18, keep_q8: 216 });
    let defender = load("kestrel");
    let slide = |f: &FighterState| (f.slide_total_ticks, f.slide_ticks_left, f.slide_keep_q8);

    for (guard, expected_px, expected_profile) in [
        (0, 22, (20, 20, 224)),
        (6, 24, (18, 18, 216)),
    ] {
        let mut bout = Bout::new(&attacker, &defender, 50);
        bout.place_in_right_corner(50);
        bout.step(press(HP), pad(guard, 0));
        bout.until_contact(pad(guard, 0));
        assert!(bout.p1().pushback_remaining < 0, "attacker must get corner recoil");
        assert_eq!(slide(bout.p1()), expected_profile);
        let p1_start = bout.p1().position.x.raw;
        let p2_start = bout.p2().position.x.raw;
        let mut p1_steps = Vec::new();
        while bout.snap.rules.hitstop_remaining > 0
            || bout.p1().pushback_remaining != 0
            || bout.p2().pushback_remaining != 0
        {
            let before = bout.p1().position.x.raw;
            let frozen = bout.snap.rules.hitstop_remaining > 0;
            bout.wait(1);
            if !frozen {
                let moved = bout.p1().position.x.raw - before;
                if moved != 0 {
                    p1_steps.push(moved);
                }
            }
        }
        assert!(!p1_steps.is_empty());
        assert!(p1_steps.iter().all(|&s| s < 0));
        assert!(p1_steps.windows(2).all(|w| w[1].abs() <= w[0].abs()));
        let sep = (bout.p2().position.x.raw - p2_start) - (bout.p1().position.x.raw - p1_start);
        assert_eq!(sep, expected_px * PX);
        assert_eq!(slide(bout.p1()), (0, 0, 0));
        assert_eq!(slide(bout.p2()), (0, 0, 0));
    }

    for in_corner in [false, true] {
        let mut bout = Bout::new(&attacker, &attacker, 50);
        if in_corner {
            bout.place_in_right_corner(50);
        }
        bout.step(press(HP), press(HP));
        bout.until(NEUTRAL, NEUTRAL, "trade contact", |s| s.rules.hitstop_remaining > 0);
        assert_eq!(bout.count(GameEventKind::Hit), 2);
        assert!(bout.p1().pushback_remaining < 0);
        assert_eq!(slide(bout.p1()), (20, 20, 224));
        if !in_corner {
            assert!(bout.p2().pushback_remaining > 0);
            assert_eq!(slide(bout.p2()), (20, 20, 224));
        }
        bout.until(NEUTRAL, NEUTRAL, "trade slides finish", |s| {
            s.rules.hitstop_remaining == 0 && s.fighters.iter().all(|f| f.pushback_remaining == 0)
        });
        for f in &bout.snap.fighters {
            assert_eq!(slide(f), (0, 0, 0));
        }
        assert!(!StateHash::canonical_bytes(&bout.snap).windows(4).any(|w| w == b"AFP1"));
    }
}

#[test]
fn configured_slide_interrupted_by_fresh_contacts() {
    let mut cfg_attacker = load("kestrel");
    let mv = cfg_attacker.moves.iter_mut().find(|m| m.id.ends_with("norm_hp")).unwrap();
    mv.slide_hit = Some(fight_core::SlideProfile { ticks: 20, keep_q8: 224 });
    let defender = load("kestrel");
    let slide = |f: &FighterState| (f.slide_total_ticks, f.slide_ticks_left, f.slide_keep_q8);

    // 1. Throw break clears an active configured slide and sets legacy pushback.
    let mut tb = Bout::new(&cfg_attacker, &defender, 50);
    tb.step(press(HP), NEUTRAL);
    tb.until_contact(NEUTRAL);
    assert_eq!(slide(tb.p2()), (20, 20, 224));
    fight_core::ThrowLogic::break_throw(&mut tb.snap.fighters[1], 1);
    assert_ne!(tb.p2().pushback_remaining, 0);
    assert_eq!(slide(tb.p2()), (0, 0, 0));

    // Find exact tick count until kestrel norm_hp contacts at gap 44.
    let mut probe = Bout::mirror("kestrel", 44);
    probe.step(press(HP), NEUTRAL);
    let ticks_to_contact =
        probe.until(NEUTRAL, NEUTRAL, "hp contact", |s| s.rules.hitstop_remaining > 0);
    assert!(ticks_to_contact >= 1);

    // 2. Legacy contact replaces an active configured slide and clears profile fields.
    let mut leg = wp8_legacy_slide_bout("kestrel", 44);
    leg.step(press(HP), NEUTRAL);
    leg.wait((ticks_to_contact - 1) as usize);
    assert_eq!(leg.snap.rules.hitstop_remaining, 0);
    {
        let p2 = &mut leg.snap.fighters[1];
        p2.pushback_remaining = 2 * PX;
        p2.slide_total_ticks = 20;
        p2.slide_ticks_left = 12;
        p2.slide_keep_q8 = 224;
    }
    leg.wait(1);
    assert!(leg.snap.rules.hitstop_remaining > 0);
    assert_eq!(leg.p2().pushback_remaining, 22 * PX);
    assert_eq!(slide(leg.p2()), (0, 0, 0));

    // 3. Configured contact replaces a prior configured slide and restarts its timers.
    let mut cfg = Bout::new(&cfg_attacker, &defender, 44);
    cfg.step(press(HP), NEUTRAL);
    cfg.wait((ticks_to_contact - 1) as usize);
    assert_eq!(cfg.snap.rules.hitstop_remaining, 0);
    {
        let p2 = &mut cfg.snap.fighters[1];
        p2.pushback_remaining = 2 * PX;
        p2.slide_total_ticks = 16;
        p2.slide_ticks_left = 7;
        p2.slide_keep_q8 = 192;
    }
    cfg.wait(1);
    assert!(cfg.snap.rules.hitstop_remaining > 0);
    assert_eq!(cfg.p2().pushback_remaining, 22 * PX);
    assert_eq!(slide(cfg.p2()), (20, 20, 224));
}

#[test]
fn configured_slide_early_multihit_and_late_wall() {
    let slide = |f: &FighterState| (f.slide_total_ticks, f.slide_ticks_left, f.slide_keep_q8);
    let defender = load("kestrel");

    // 1. Multi-hit: early hit keeps legacy quarter push; final hit uses configured slide.
    let mut multi = load("kestrel");
    {
        let mv = multi.moves.iter_mut().find(|m| m.id.ends_with("norm_hp")).unwrap();
        mv.slide_hit = Some(fight_core::SlideProfile { ticks: 20, keep_q8: 224 });
        assert!(mv.active >= 2);
        let first_idx = mv.frames.hit.iter().position(|b| b.w > 0).unwrap();
        if first_idx + 1 < mv.frames.hit.len() && mv.frames.hit[first_idx + 1].w == 0 {
            mv.frames.hit[first_idx + 1] = mv.frames.hit[first_idx];
        }
        mv.hits = vec![
            MoveHit { active_frame: 0, damage: 30, hitstun: 14, blockstun: 10, hitstop: 6, launch: None },
            MoveHit { active_frame: 1, damage: 60, hitstun: 18, blockstun: 14, hitstop: 10, launch: None },
        ];
    }
    let mut bout = Bout::new(&multi, &defender, 42);
    bout.step(press(HP), NEUTRAL);
    bout.until_contact(NEUTRAL);
    assert_eq!(bout.count(GameEventKind::Hit), 1);
    assert!(bout.p2().pushback_remaining > 0 && bout.p2().pushback_remaining < 22 * PX);
    assert_eq!(slide(bout.p2()), (0, 0, 0));

    bout.until(NEUTRAL, NEUTRAL, "first hitstop end", |s| s.rules.hitstop_remaining == 0);
    bout.until(NEUTRAL, NEUTRAL, "second hit contact", |s| s.rules.hitstop_remaining > 0);
    assert_eq!(bout.count(GameEventKind::Hit), 2);
    assert_eq!(bout.p2().pushback_remaining, 22 * PX);
    assert_eq!(slide(bout.p2()), (20, 20, 224));

    // 2. Late wall: moving defender next to the right wall mid-slide adds no attacker recoil.
    let mut cfg = load("kestrel");
    let mv = cfg.moves.iter_mut().find(|m| m.id.ends_with("norm_hp")).unwrap();
    mv.slide_hit = Some(fight_core::SlideProfile { ticks: 20, keep_q8: 224 });
    let mut wall = Bout::new(&cfg, &defender, 50);
    wall.step(press(HP), NEUTRAL);
    wall.until_contact(NEUTRAL);
    wall.until(NEUTRAL, NEUTRAL, "hitstop end", |s| s.rules.hitstop_remaining == 0);
    wall.wait(1);
    assert!(wall.p2().pushback_remaining > 4 * PX && wall.p2().slide_ticks_left > 0);
    assert_eq!(wall.p1().pushback_remaining, 0);

    let (_, p2_wall_px) = corner_pair_right(
        wall.play_right_px,
        wall.pushboxes[1],
        wall.p2().facing_right,
        50,
    );
    wall.snap.fighters[1].position.x = Fixed::from_pixels(p2_wall_px);
    for _ in 0..40 {
        if wall.p2().pushback_remaining == 0 {
            break;
        }
        wall.wait(1);
        assert!(wall.world_pushbox(1).right <= wall.play_right_px * PX);
        assert_eq!(wall.p1().pushback_remaining, 0);
        assert_eq!(slide(wall.p1()), (0, 0, 0));
    }
    assert_eq!(wall.p2().pushback_remaining, 0);
    assert_eq!(wall.world_pushbox(1).right, wall.play_right_px * PX);
    assert_eq!(slide(wall.p2()), (0, 0, 0));
    assert!(!StateHash::canonical_bytes(&wall.snap).windows(4).any(|w| w == b"AFP1"));
}

#[test]
fn configured_slide_legacy_recoil_replaces_prior_profile() {
    let slide = |f: &FighterState| (f.slide_total_ticks, f.slide_ticks_left, f.slide_keep_q8);

    let mut probe = wp8_legacy_slide_bout("kestrel", 44);
    probe.place_in_right_corner(44);
    probe.step(press(HP), NEUTRAL);
    let ticks_to_contact =
        probe.until(NEUTRAL, NEUTRAL, "hp contact", |s| s.rules.hitstop_remaining > 0);
    assert!(ticks_to_contact >= 1);

    let mut bout = wp8_legacy_slide_bout("kestrel", 44);
    bout.place_in_right_corner(44);
    bout.step(press(HP), NEUTRAL);
    bout.wait((ticks_to_contact - 1) as usize);
    assert_eq!(bout.snap.rules.hitstop_remaining, 0);
    {
        let p1 = &mut bout.snap.fighters[0];
        p1.pushback_remaining = -2 * PX;
        p1.slide_total_ticks = 20;
        p1.slide_ticks_left = 2;
        p1.slide_keep_q8 = 224;
    }
    bout.wait(1);
    assert!(bout.snap.rules.hitstop_remaining > 0);
    assert!(bout.p1().pushback_remaining < -2 * PX, "attacker must receive corner recoil");
    assert_eq!(slide(bout.p1()), (0, 0, 0));
}

#[cfg(test)]
mod wp4_launch_tests {
    use super::*;
    use fight_core::{GuardLevel, LaunchProfile, LaunchVector, ProjectileSpawn, Vec2};

    fn configure_test_move(
        mv: &mut MoveDef,
        strength: StrikeStrength,
        hitstun: i32,
        hitstop: i32,
        launch: Option<LaunchProfile>,
    ) {
        mv.startup = 1;
        mv.active = 1;
        mv.recovery = 2;
        mv.hits.clear();
        mv.velocities.clear();
        mv.projectile = None;
        mv.counter = None;
        mv.armor_hits = 0;
        mv.guard_level = GuardLevel::Mid;
        mv.overhead = false;
        mv.unblockable = false;
        mv.whiffs_vs_airborne = false;
        mv.knockdown = false;
        mv.strength = strength;
        mv.damage = 10;
        mv.hitstun = hitstun;
        mv.pushback_hit = 10;
        mv.hitstop = hitstop;
        mv.slide_hit = None;
        mv.slide_block = None;
        mv.launch = launch;
        mv.frames.hit = vec![Hitbox::new(-200, -500, 400, 600); 1];
    }

    fn wp4_fighter(lp_launch: Option<LaunchProfile>, lp_hitstop: i32) -> FighterDef {
        let mut def = load("kestrel");
        def.gravity = 256;
        let lp = def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
        configure_test_move(lp, StrikeStrength::Light, 1, lp_hitstop, lp_launch);
        let hp = def.moves.iter_mut().find(|m| m.id == "norm_hp").unwrap();
        configure_test_move(hp, StrikeStrength::Heavy, 6, 0, None);
        let lk = def.moves.iter_mut().find(|m| m.id == "norm_lk").unwrap();
        configure_test_move(lk, StrikeStrength::Light, 1, lp_hitstop, lp_launch);
        def
    }

    fn start_move(bout: &mut Bout, def: &FighterDef, slot: usize, move_id: &str) {
        let mv = def
            .moves
            .iter()
            .find(|m| m.id == move_id)
            .expect("configured move");
        FighterStateMachine::begin_attack(&mut bout.snap.fighters[slot], mv);
        bout.snap.fighters[slot].state_tick = mv.startup - 1;
    }

    fn unfrozen_step_with(bout: &mut Bout, p1: InputFrame, p2: InputFrame) {
        while bout.snap.rules.hitstop_remaining > 0 {
            bout.wait(1);
        }
        bout.step(p1, p2);
    }

    fn unfrozen_step(bout: &mut Bout) {
        unfrozen_step_with(bout, NEUTRAL, NEUTRAL);
    }

    fn anti_air_with_launch(launch: Option<LaunchProfile>, mirrored: bool) -> Vec<GameSnapshot> {
        let mut def = load("kestrel");
        def.gravity = 256;
        let jab = def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
        jab.strength = StrikeStrength::Heavy;
        jab.knockdown = false;
        jab.hitstun = 6;
        jab.launch = None;
        jab.hits = vec![MoveHit {
            active_frame: 0,
            damage: jab.damage,
            hitstun: jab.hitstun,
            blockstun: jab.blockstun,
            hitstop: jab.hitstop,
            launch,
        }];
        let startup = jab.startup;
        let mut bout = Bout::new(&def, &def, 56);
        if mirrored {
            reflect_air_hit(&mut bout.snap);
        }
        let steps = startup + 1;
        let defender = &mut bout.snap.fighters[1];
        defender.kind = Kind::Airborne;
        defender.position.y = Fixed::new(-20 * PX - def.gravity * steps * (steps + 1) / 2);
        let mut trace = vec![bout.snap.clone()];
        for tick in 0..steps {
            bout.step(if tick == 0 { press(LP) } else { NEUTRAL }, NEUTRAL);
            trace.push(bout.snap.clone());
        }
        let freeze = bout.snap.rules.hitstop_remaining;
        assert!(freeze > 0);
        for _ in 0..freeze + 21 {
            bout.wait(1);
            trace.push(bout.snap.clone());
        }
        trace
    }

    #[test]
    fn wp4_launch_anti_air_override() {
        // Verify both WP-1 controls remain intact.
        let light_ctrl = checked_air_hit(StrikeStrength::Light);
        assert_eq!(light_ctrl[6].fighters[1].kind, Kind::Airborne);
        let heavy_ctrl = checked_air_hit(StrikeStrength::Heavy);
        assert_eq!(heavy_ctrl[0].fighters[1].kind, Kind::Knockdown);
        assert_eq!(heavy_ctrl[21].fighters[1].kind, Kind::Getup);

        // Explicit air launch overrides Heavy automatic air knockdown.
        let air_launch = Some(LaunchProfile {
            air: Some(LaunchVector { x: 512, y: -1536 }),
            gravity: Some(256),
            ..LaunchProfile::default()
        });
        for mirrored in [false, true] {
            let sign = if mirrored { -1 } else { 1 };
            let trace = anti_air_with_launch(air_launch, mirrored);
            let impact = trace
                .iter()
                .position(|s| s.rules.hitstop_remaining > 0)
                .expect("air launch contact");
            let contact = &trace[impact];
            let def = &contact.fighters[1];
            assert_eq!(def.velocity.x.raw, 512 * sign);
            assert_eq!(def.velocity.y.raw, -1536);
            assert!(def.launch_active);
            assert_eq!(def.juggle_count, 1);
            assert_eq!(def.launch_gravity, 256);
            assert_eq!(def.kind, Kind::Hitstun);
            assert_eq!(def.timer, 6);
            let events: Vec<_> = contact.events.iter().map(|e| e.kind).collect();
            assert_eq!(events, [GameEventKind::Hit]);
            assert_eq!(
                trace
                    .iter()
                    .flat_map(|s| &s.events)
                    .filter(|e| e.kind == GameEventKind::Knockdown)
                    .count(),
                0
            );

            let freeze = contact.rules.hitstop_remaining as usize;
            for step in 1..=freeze {
                assert_eq!(trace[impact + step].fighters[1], *def);
            }
            let first_unfrozen = &trace[impact + freeze + 1].fighters[1];
            assert_eq!(first_unfrozen.velocity.x.raw, 512 * sign);
            assert_eq!(first_unfrozen.velocity.y.raw, -1280);
            assert_eq!(first_unfrozen.position.x.raw, def.position.x.raw + 512 * sign);
            assert_eq!(first_unfrozen.position.y.raw, def.position.y.raw - 1280);
            assert!(first_unfrozen.launch_active);
            assert_eq!(first_unfrozen.kind, Kind::Hitstun);
        }

        // Ground-only launch vector does not apply to an airborne defender: matches WP-1 Heavy.
        let ground_only = Some(LaunchProfile {
            ground: Some(LaunchVector { x: 512, y: -1536 }),
            gravity: Some(256),
            ..LaunchProfile::default()
        });
        for mirrored in [false, true] {
            let expected = anti_air_trace(StrikeStrength::Heavy, mirrored);
            let actual = anti_air_with_launch(ground_only, mirrored);
            assert_eq!(actual.len(), expected.len());
            for (e, a) in expected.iter().zip(&actual) {
                assert_eq!(a.fighters[1], e.fighters[1]);
                assert_eq!(a.events, e.events);
                assert_eq!(StateHash::hash(a), StateHash::hash(e));
            }
        }
    }

    #[test]
    fn wp4_launch_one_tick_hitstun_bounces_once() {
        let launch = LaunchProfile {
            ground: Some(LaunchVector { x: 640, y: -2048 }),
            gravity: Some(256),
            bounce_y: -1024,
            ..LaunchProfile::default()
        };
        for hitstop in [0, 4] {
            let def = wp4_fighter(Some(launch), hitstop);
            let mut bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            let x0 = bout.p2().position.x.raw;
            assert!(bout.p1().position.x.raw < x0);

            start_move(&mut bout, &def, 0, "norm_lp");
            bout.wait(1);

            assert_eq!(bout.count(GameEventKind::Hit), 1, "hitstop={hitstop}");
            assert_eq!(bout.snap.rules.hitstop_remaining, hitstop);
            let contact = bout.p2().clone();
            assert_eq!(contact.position.x.raw, x0);
            assert_eq!(contact.position.y.raw, 0);
            assert_eq!(contact.velocity.x.raw, 640);
            assert_eq!(contact.velocity.y.raw, -2048);
            assert_eq!(contact.kind, Kind::Hitstun);
            assert_eq!(contact.timer, 1);
            assert!(contact.launch_active);
            assert_eq!(contact.juggle_count, 1);
            assert_eq!(contact.launch_gravity, 256);
            assert_eq!(contact.bounce_y, -1024);
            assert!(!contact.secondary_used);

            for rem in (0..hitstop).rev() {
                bout.wait(1);
                assert_eq!(bout.snap.rules.hitstop_remaining, rem);
                assert_eq!(*bout.p2(), contact, "hitstop={hitstop} rem={rem}");
            }

            let mut bounce_count = 0;
            let mut prev_x = x0;
            for step in 1..=22 {
                let p2_in = if step <= 21 { pad(4, 0) } else { NEUTRAL };
                unfrozen_step_with(&mut bout, NEUTRAL, p2_in);
                let p2 = bout.p2();
                assert_eq!(p2.kind, Kind::Hitstun, "hitstop={hitstop} step={step}");
                assert_eq!(p2.timer, 1, "hitstop={hitstop} step={step}");
                assert!(p2.active_move_id.is_empty(), "hitstop={hitstop} step={step}");
                if p2.position.y.raw == 0 && p2.velocity.y.raw < 0 {
                    bounce_count += 1;
                }
                match step {
                    1 => {
                        assert_eq!(p2.position.x.raw - prev_x, 640);
                        assert_eq!(p2.position.y.raw, -1792);
                        assert_eq!(p2.velocity.y.raw, -1792);
                        assert!(p2.launch_active);
                    }
                    2..=14 => {
                        assert!(p2.position.y.raw < 0);
                        assert!(p2.launch_active);
                        assert!(!p2.secondary_used);
                    }
                    15 => {
                        assert_eq!(p2.position.y.raw, 0);
                        assert_eq!(p2.velocity.x.raw, 320);
                        assert_eq!(p2.velocity.y.raw, -1024);
                        assert!(p2.launch_active);
                        assert!(p2.secondary_used);
                        assert_eq!(p2.bounce_y, 0);
                    }
                    16 => {
                        assert_eq!(p2.position.x.raw - prev_x, 320);
                        assert_eq!(p2.position.y.raw, -768);
                        assert_eq!(p2.velocity.y.raw, -768);
                        assert!(p2.launch_active);
                    }
                    17..=21 => {
                        assert!(p2.position.y.raw < 0);
                        assert!(p2.launch_active);
                        assert!(p2.secondary_used);
                    }
                    22 => {
                        assert_eq!(p2.position.y.raw, 0);
                        assert_eq!(p2.velocity.x.raw, 0);
                        assert_eq!(p2.velocity.y.raw, 0);
                        assert_eq!(p2.momentum_x, 0);
                        assert!(!p2.launch_active);
                        assert_eq!(p2.juggle_count, 0);
                        assert_eq!(p2.launch_gravity, 0);
                        assert_eq!(p2.bounce_y, 0);
                        assert!(!p2.secondary_used);
                    }
                    _ => unreachable!(),
                }
                prev_x = p2.position.x.raw;
            }
            assert_eq!(bounce_count, 1, "hitstop={hitstop}");

            unfrozen_step(&mut bout);
            assert_eq!(bout.p2().kind, Kind::Idle, "hitstop={hitstop}");
            assert_eq!(bout.p2().position.y.raw, 0);
            assert!(!bout.p2().launch_active);
            assert_eq!(bout.p2().velocity.x.raw, 0);
            assert_eq!(bout.p2().velocity.y.raw, 0);
        }
    }

    fn assert_launch_section2(
        snap: &GameSnapshot,
        slot: usize,
        expected: (bool, i32, i32, i32, i32, i32, bool),
    ) {
        let actual = &snap.fighters[slot];
        assert_eq!(
            (
                actual.launch_active,
                actual.juggle_count,
                actual.launch_gravity,
                actual.bounce_y,
                actual.wall_splat_ticks,
                actual.wall_hold_left,
                actual.secondary_used,
            ),
            expected
        );
        let bytes = StateHash::canonical_bytes(snap);
        let idx = bytes
            .windows(4)
            .position(|w| w == b"AFP1")
            .expect("expected AFP1 trailer");
        assert_eq!(bytes[idx + 4], 2, "expected hash section 2 tag");
        let mut clone = snap.clone();
        let f = &mut clone.fighters[slot];
        (
            f.launch_active,
            f.juggle_count,
            f.launch_gravity,
            f.bounce_y,
            f.wall_splat_ticks,
            f.wall_hold_left,
            f.secondary_used,
        ) = expected;
        assert_eq!(bytes, StateHash::canonical_bytes(&clone));
    }

    fn setup_bounce_interruption(use_projectile: bool, follow_hitstop: i32) -> (FighterDef, Bout) {
        let launch = LaunchProfile {
            ground: Some(LaunchVector { x: 640, y: -2048 }),
            gravity: Some(256),
            bounce_y: -1024,
            ..LaunchProfile::default()
        };
        let mut def = wp4_fighter(Some(launch), 0);
        let hp = def.moves.iter_mut().find(|m| m.id == "norm_hp").unwrap();
        configure_test_move(hp, StrikeStrength::Light, 6, follow_hitstop, None);
        let mut bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);

        start_move(&mut bout, &def, 0, "norm_lp");
        bout.wait(1);
        assert_eq!(bout.count(GameEventKind::Hit), 1);

        for _ in 1..=14 {
            unfrozen_step(&mut bout);
        }
        assert_eq!(bout.count(GameEventKind::Hit), 1);

        if use_projectile {
            let proj = ProjectileLogic::make_projectile(
                1,
                PlayerSlot::P1,
                true,
                ProjectileSpawn {
                    speed: 0,
                    lifetime: 10,
                    hitbox: Hitbox::new(-200, -500, 400, 600),
                    damage: 10,
                    max_on_screen: 1,
                    spawn_count: 1,
                    hits_airborne: true,
                },
                Vec2::new(bout.p2().position.x, Fixed::ZERO),
                ProjectileImpact {
                    hitstun: 6,
                    blockstun: 6,
                    pushback_hit: 10,
                    pushback_block: 10,
                    hitstop: follow_hitstop,
                    meter_gain: 0,
                    strength: StrikeStrength::Light,
                },
            );
            bout.snap.projectiles.push(proj);
        } else {
            start_move(&mut bout, &def, 0, "norm_hp");
        }

        bout.snap.events.clear();
        bout.sim.motion.apply(&[NEUTRAL, NEUTRAL], &mut bout.snap);
        bout.sim.fighter_step.step_fighters(&mut bout.snap);
        bout.sim.collision.resolve_movement(&mut bout.snap);
        assert_eq!(bout.p2().position.y.raw, 0);
        assert_eq!(bout.p2().velocity.x.raw, 320);
        assert_eq!(bout.p2().velocity.y.raw, -1024);
        assert!(bout.p2().launch_active);
        bout.sim.collision.resolve_hits(&mut bout.snap);
        bout.sim.match_direct.apply_rules(&mut bout.snap);

        (def, bout)
    }

    #[test]
    fn wp4_launch_bounce_interruption() {
        let expected_sec2 = (false, 1, 256, 0, 0, 0, true);
        for use_projectile in [false, true] {
            for follow_hitstop in [0, 4] {
                let (_, mut bout) = setup_bounce_interruption(use_projectile, follow_hitstop);
                let hits = bout
                    .snap
                    .events
                    .iter()
                    .filter(|e| e.kind == GameEventKind::Hit)
                    .count();
                assert_eq!(hits, 1, "proj={use_projectile} hs={follow_hitstop}");
                assert!(
                    bout.snap
                        .events
                        .iter()
                        .all(|e| e.kind != GameEventKind::Knockdown)
                );
                assert_eq!(bout.snap.rules.hitstop_remaining, follow_hitstop);

                let assert_interrupted = |snap: &GameSnapshot| {
                    let p2 = &snap.fighters[1];
                    assert_eq!(p2.kind, Kind::Hitstun);
                    assert_eq!(p2.position.y.raw, 0);
                    assert_eq!(p2.timer, 6);
                    assert!(p2.pushback_remaining > 0);
                    assert_eq!(p2.velocity.x.raw, 0);
                    assert_eq!(p2.velocity.y.raw, 0);
                    assert_eq!(p2.momentum_x, 0);
                    assert_launch_section2(snap, 1, expected_sec2);
                };
                assert_interrupted(&bout.snap);
                for rem in (0..follow_hitstop).rev() {
                    bout.wait(1);
                    assert_eq!(bout.snap.rules.hitstop_remaining, rem);
                    assert_interrupted(&bout.snap);
                }

                let x_before = bout.p2().position.x.raw;
                let push_before = bout.p2().pushback_remaining;
                let expected_slide = GroundMotion::slide_step(push_before);
                assert!(expected_slide > 0);
                unfrozen_step(&mut bout);
                assert_eq!(bout.p2().kind, Kind::Hitstun);
                assert_eq!(bout.p2().timer, 5);
                assert_eq!(bout.p2().position.y.raw, 0);
                assert_eq!(bout.p2().velocity.x.raw, 0);
                assert_eq!(bout.p2().velocity.y.raw, 0);
                assert_eq!(bout.p2().position.x.raw - x_before, expected_slide);
                assert_launch_section2(&bout.snap, 1, expected_sec2);

                for expected_timer in (1..=4).rev() {
                    unfrozen_step(&mut bout);
                    assert_eq!(bout.p2().kind, Kind::Hitstun);
                    assert_eq!(bout.p2().timer, expected_timer);
                    assert_eq!(bout.p2().position.y.raw, 0);
                    assert!(!bout.p2().launch_active);
                    assert_eq!(bout.p2().velocity.y.raw, 0);
                    assert_launch_section2(&bout.snap, 1, expected_sec2);
                }

                unfrozen_step(&mut bout);
                assert_eq!(bout.p2().kind, Kind::Idle);
                assert_eq!(bout.p2().position.y.raw, 0);
                assert!(!bout.p2().launch_active);
                assert_eq!(bout.p2().juggle_count, 0);
                assert_eq!(bout.p2().launch_gravity, 0);
                assert!(!bout.p2().secondary_used);
                assert!(
                    StateHash::canonical_bytes(&bout.snap)
                        .windows(4)
                        .all(|w| w != b"AFP1"),
                    "section 2 must be removed on recovery"
                );

                // Branch before recovery: relaunch with the same profile.
                let (def, mut branch) = setup_bounce_interruption(use_projectile, follow_hitstop);
                unfrozen_step(&mut branch);
                assert_eq!(branch.p2().kind, Kind::Hitstun);
                assert_eq!(branch.p2().timer, 5);
                start_move(&mut branch, &def, 0, "norm_lp");
                branch.wait(1);
                let p2 = branch.p2();
                assert!(p2.launch_active);
                assert_eq!(p2.juggle_count, 2);
                assert_eq!(p2.launch_gravity, 288);
                assert_eq!(p2.bounce_y, 0);
                assert!(p2.secondary_used);
                assert_eq!(p2.velocity.x.raw, 640);
                assert_eq!(p2.velocity.y.raw, -2048);

                let mut saw_air = false;
                for _ in 0..30 {
                    unfrozen_step(&mut branch);
                    let p2 = branch.p2();
                    if p2.position.y.raw < 0 {
                        saw_air = true;
                        assert!(p2.launch_active);
                    } else {
                        assert!(saw_air, "second launch must go airborne first");
                        assert_eq!(p2.velocity.x.raw, 0);
                        assert_eq!(p2.velocity.y.raw, 0);
                        assert!(!p2.launch_active);
                        assert_eq!(p2.juggle_count, 0);
                        assert_eq!(p2.launch_gravity, 0);
                        assert!(!p2.secondary_used);
                        break;
                    }
                }
                assert!(saw_air && !branch.p2().launch_active);
            }
        }
    }

    fn queue_projectile(
        owner: PlayerSlot,
        pos: Vec2,
        damage: i32,
        hitstop: i32,
        meter_gain: i32,
    ) -> fight_core::Projectile {
        ProjectileLogic::make_projectile(
            1,
            owner,
            owner == PlayerSlot::P1,
            ProjectileSpawn {
                speed: 0,
                lifetime: 10,
                hitbox: Hitbox::new(-200, -500, 400, 600),
                damage,
                max_on_screen: 1,
                spawn_count: 1,
                hits_airborne: true,
            },
            pos,
            ProjectileImpact {
                hitstun: 8,
                blockstun: 6,
                pushback_hit: 10,
                pushback_block: 10,
                hitstop,
                meter_gain,
                strength: StrikeStrength::Light,
            },
        )
    }

    #[test]
    fn wp4_launch_queue_priority() {
        let launch = LaunchProfile {
            ground: Some(LaunchVector { x: 640, y: -2048 }),
            air: Some(LaunchVector { x: 640, y: -2048 }),
            gravity: Some(256),
            bounce_y: -1024,
            ..LaunchProfile::default()
        };

        // 1. Ground launch + later projectile: both slot orders, with and without freeze.
        for (a_idx, d_idx, a_slot, sign) in [
            (0usize, 1usize, PlayerSlot::P1, 1i32),
            (1usize, 0usize, PlayerSlot::P2, -1i32),
        ] {
            for hitstop in [0, 4] {
                let mut def = wp4_fighter(Some(launch), hitstop);
                let lp = def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
                lp.hitstun = 10;
                lp.meter_gain = 0;
                let mut bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
                let hp0 = bout.snap.fighters[d_idx].health;
                let x0 = bout.snap.fighters[d_idx].position.x.raw;

                start_move(&mut bout, &def, a_idx, "norm_lp");
                bout.snap.projectiles.push(queue_projectile(
                    a_slot,
                    bout.snap.fighters[d_idx].position,
                    40,
                    9,
                    250,
                ));
                bout.wait(1);

                assert_eq!(bout.count(GameEventKind::Hit), 1);
                assert!(!bout.snap.projectiles[0].active, "projectile must stay consumed");
                assert_eq!(bout.snap.fighters[a_idx].meter, 0, "skipped projectile adds no meter");
                assert_eq!(bout.snap.rules.hitstop_remaining, hitstop);
                let contact = bout.snap.fighters[d_idx].clone();
                assert_eq!(contact.health, hp0 - 10);
                assert_eq!(contact.kind, Kind::Hitstun);
                assert_eq!(contact.timer, 10);
                assert_eq!(contact.velocity.x.raw, sign * 640);
                assert_eq!(contact.velocity.y.raw, -2048);
                assert_eq!(contact.pushback_remaining, 0);
                assert!(contact.launch_active);
                assert_eq!(contact.juggle_count, 1);
                assert_eq!(contact.launch_gravity, 256);
                assert_eq!(contact.bounce_y, -1024);

                for rem in (0..hitstop).rev() {
                    bout.wait(1);
                    assert_eq!(bout.snap.rules.hitstop_remaining, rem);
                    assert_eq!(bout.snap.fighters[d_idx], contact);
                }

                unfrozen_step(&mut bout);
                let d = &bout.snap.fighters[d_idx];
                assert_eq!(d.position.x.raw - x0, sign * 640);
                assert_eq!(d.position.y.raw, -1792);
                assert_eq!(d.velocity.y.raw, -1792);
                assert_eq!(d.juggle_count, 1);
            }
        }

        // 2. Starting aloft at count 3 (fourth attempt) + later projectile: both slots & freeze.
        for (a_idx, d_idx, a_slot, sign) in [
            (0usize, 1usize, PlayerSlot::P1, 1i32),
            (1usize, 0usize, PlayerSlot::P2, -1i32),
        ] {
            for hitstop in [0, 4] {
                let mut def = wp4_fighter(Some(launch), hitstop);
                let lp = def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
                lp.meter_gain = 0;
                let mut bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
                {
                    let d = &mut bout.snap.fighters[d_idx];
                    d.kind = Kind::Hitstun;
                    d.timer = 20;
                    d.combo_count = 3;
                    d.position.y = Fixed::from_pixels(-100);
                    d.velocity = Vec2::new(Fixed::new(sign * 320), Fixed::new(-512));
                    d.launch_active = true;
                    d.juggle_count = 3;
                    d.launch_gravity = 320;
                }
                let hp0 = bout.snap.fighters[d_idx].health;
                let expected_dmg = ComboScaling::damage(10, 4, false);

                start_move(&mut bout, &def, a_idx, "norm_lp");
                bout.snap.projectiles.push(queue_projectile(
                    a_slot,
                    bout.snap.fighters[d_idx].position,
                    40,
                    9,
                    250,
                ));
                bout.wait(1);

                assert_eq!(bout.count(GameEventKind::Hit), 1);
                assert_eq!(bout.count(GameEventKind::Knockdown), 1);
                assert!(!bout.snap.projectiles[0].active);
                assert_eq!(bout.snap.fighters[a_idx].meter, 0);
                assert_eq!(bout.snap.rules.hitstop_remaining, hitstop);
                let contact = bout.snap.fighters[d_idx].clone();
                assert_eq!(contact.health, hp0 - expected_dmg);
                assert_eq!(contact.kind, Kind::Knockdown);
                assert_eq!(contact.velocity.x.raw, 0);
                assert!(contact.velocity.y.raw >= 0, "no upward pop on 4th attempt");
                assert!(!contact.launch_active);
                assert_eq!(contact.bounce_y, 0);
                assert_eq!(contact.wall_splat_ticks, 0);
                assert_eq!(contact.wall_hold_left, 0);
                assert_eq!(contact.launch_gravity, 320);

                for rem in (0..hitstop).rev() {
                    bout.wait(1);
                    assert_eq!(bout.snap.rules.hitstop_remaining, rem);
                    assert_eq!(bout.snap.fighters[d_idx], contact);
                }

                let mut landed = false;
                for _ in 0..30 {
                    unfrozen_step(&mut bout);
                    let d = &bout.snap.fighters[d_idx];
                    assert_eq!(d.kind, Kind::Knockdown);
                    assert_eq!(d.velocity.x.raw, 0);
                    assert!(d.velocity.y.raw >= 0);
                    assert!(!d.launch_active);
                    if d.position.y.raw == 0 {
                        assert_eq!(d.juggle_count, 0);
                        assert_eq!(d.launch_gravity, 0);
                        assert!(!d.secondary_used);
                        landed = true;
                        break;
                    }
                }
                assert!(landed, "fourth-attempt knockdown must settle to ground");
            }
        }

        // 3. Opposite-slot trade with delayed recoil + skipped projectile on launched defender.
        {
            let mut def = wp4_fighter(Some(launch), 0);
            def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap().meter_gain = 0;
            let hp = def.moves.iter_mut().find(|m| m.id == "norm_hp").unwrap();
            configure_test_move(hp, StrikeStrength::Light, 6, 0, None);
            hp.damage = 15;
            hp.meter_gain = 0;

            let run_trade = |with_projectile: bool| {
                let mut bout = Bout::new(&def, &def, 56);
                bout.place_in_left_corner(56);
                start_move(&mut bout, &def, 0, "norm_lp");
                start_move(&mut bout, &def, 1, "norm_hp");
                if with_projectile {
                    bout.snap.projectiles.push(queue_projectile(
                        PlayerSlot::P1,
                        bout.p2().position,
                        40,
                        9,
                        250,
                    ));
                }
                bout.wait(1);
                bout
            };

            let init = Bout::new(&def, &def, 56);
            let p1_hp0 = init.p1().health;
            let p2_hp0 = init.p2().health;
            let control = run_trade(false);
            let bout = run_trade(true);

            assert_eq!(bout.count(GameEventKind::Hit), 2);
            assert!(!bout.snap.projectiles[0].active);
            assert_eq!(bout.snap.events, control.snap.events);
            assert_eq!(bout.snap.fighters, control.snap.fighters);
            assert_eq!(bout.p1().meter, control.p1().meter);
            assert_eq!(bout.p2().meter, control.p2().meter);
            assert_eq!(bout.snap.rules.hitstop_remaining, 0);
            assert_eq!(bout.p1().kind, Kind::Hitstun);
            assert_eq!(bout.p1().health, p1_hp0 - ComboScaling::damage(15, 1, true));
            assert_eq!(bout.p2().health, p2_hp0 - ComboScaling::damage(10, 1, true));
            assert!(bout.p2().launch_active);
            assert_eq!(bout.p2().juggle_count, 1);
            assert_eq!(bout.p2().velocity.x.raw, 640);
            assert_eq!(bout.p2().velocity.y.raw, -2048);
            assert!(bout.p2().pushback_remaining > 0, "trade delayed recoil preserved");
        }

        // 4. Legacy queue control: nonlaunch melee + projectile both resolve.
        {
            let mut def = wp4_fighter(None, 0);
            let lp = def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
            lp.hitstun = 10;
            lp.meter_gain = 0;
            let mut bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            let hp0 = bout.p2().health;

            start_move(&mut bout, &def, 0, "norm_lp");
            bout.snap.projectiles.push(queue_projectile(
                PlayerSlot::P1,
                bout.p2().position,
                40,
                4,
                250,
            ));
            bout.wait(1);

            assert_eq!(bout.count(GameEventKind::Hit), 2);
            assert!(!bout.snap.projectiles[0].active);
            assert_eq!(bout.p2().health, hp0 - 50);
            assert_eq!(bout.p1().meter, 250);
            assert_eq!(bout.snap.rules.hitstop_remaining, 4);
            assert!(!bout.p2().launch_active);
        }
    }

    #[test]
    fn wp4_launch_overrides_and_exclusions() {
        let ground_launch = LaunchProfile {
            ground: Some(LaunchVector { x: 640, y: -2048 }),
            air: None,
            gravity: Some(256),
            gravity_step: 32,
            bounce_y: -1024,
            wall_splat_ticks: 0,
        };
        let air_launch = LaunchProfile {
            ground: None,
            air: Some(LaunchVector { x: 320, y: -1536 }),
            gravity: Some(256),
            gravity_step: 32,
            bounce_y: 0,
            wall_splat_ticks: 0,
        };

        // 1. Air replacement + no push double-count.
        {
            let mut def = wp4_fighter(Some(ground_launch), 0);
            def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap().pushback_hit = 40;
            let lk = def.moves.iter_mut().find(|m| m.id == "norm_lk").unwrap();
            configure_test_move(lk, StrikeStrength::Light, 6, 0, Some(air_launch));

            let mut bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            bout.snap.fighters[1].pushback_remaining = 2048;
            start_move(&mut bout, &def, 0, "norm_lp");
            bout.wait(1);
            let x0 = bout.p2().position.x.raw;
            assert!(bout.p2().launch_active);
            assert_eq!(bout.p2().pushback_remaining, 0);
            assert_eq!(bout.p2().slide_ticks_left, 0);
            assert_eq!((bout.p2().velocity.x.raw, bout.p2().velocity.y.raw), (640, -2048));

            unfrozen_step(&mut bout);
            assert_eq!(bout.p2().position.x.raw - x0, 640, "no push double-count");
            assert_eq!(bout.p2().position.y.raw, -1792);

            start_move(&mut bout, &def, 0, "norm_lk");
            bout.wait(1);
            assert!(bout.p2().launch_active);
            assert_eq!(bout.p2().juggle_count, 2);
            assert_eq!(bout.p2().launch_gravity, 288);
            assert_eq!((bout.p2().velocity.x.raw, bout.p2().velocity.y.raw), (320, -1536));
            let x1 = bout.p2().position.x.raw;
            let y1 = bout.p2().position.y.raw;
            unfrozen_step(&mut bout);
            assert_eq!(bout.p2().position.x.raw - x1, 320);
            assert_eq!(bout.p2().position.y.raw - y1, -1248);
        }

        // 2. Per-hit overrides: early no-override ignores move launch; early explicit launches;
        //    final override replaces move-level launch in full.
        {
            let early_launch = LaunchProfile {
                ground: Some(LaunchVector { x: 256, y: -1280 }),
                air: None,
                gravity: Some(200),
                gravity_step: 16,
                bounce_y: 0,
                wall_splat_ticks: 0,
            };
            let final_override = LaunchProfile {
                ground: Some(LaunchVector { x: 384, y: -1408 }),
                air: Some(LaunchVector { x: 384, y: -1408 }),
                gravity: Some(300),
                gravity_step: 0,
                bounce_y: 0,
                wall_splat_ticks: 0,
            };
            let make_multihit = |h0: Option<LaunchProfile>, h1: Option<LaunchProfile>| {
                let mut def = wp4_fighter(Some(ground_launch), 0);
                let lp = def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
                lp.active = 3;
                lp.frames.hit = vec![Hitbox::new(-200, -500, 400, 600); 3];
                lp.hits = vec![
                    MoveHit { active_frame: 0, damage: 10, hitstun: 10, blockstun: 6, hitstop: 0, launch: h0 },
                    MoveHit { active_frame: 2, damage: 10, hitstun: 10, blockstun: 6, hitstop: 0, launch: h1 },
                ];
                def
            };

            // (a) Early hit without override does not use move launch; final hit inherits move launch.
            let def_a = make_multihit(None, None);
            let mut bout_a = Bout::with_bounds(&def_a, &def_a, 56, -2000, 2000);
            start_move(&mut bout_a, &def_a, 0, "norm_lp");
            bout_a.wait(1);
            assert!(!bout_a.p2().launch_active);
            assert_eq!(bout_a.p2().juggle_count, 0);
            assert!(bout_a.p2().pushback_remaining > 0);
            bout_a.wait(2);
            assert!(bout_a.p2().launch_active);
            assert_eq!((bout_a.p2().velocity.x.raw, bout_a.p2().velocity.y.raw), (640, -2048));
            assert_eq!(bout_a.p2().bounce_y, -1024);

            // (b) Early hit with explicit launch activates immediately.
            let def_b = make_multihit(Some(early_launch), None);
            let mut bout_b = Bout::with_bounds(&def_b, &def_b, 56, -2000, 2000);
            start_move(&mut bout_b, &def_b, 0, "norm_lp");
            bout_b.wait(1);
            assert!(bout_b.p2().launch_active);
            assert_eq!((bout_b.p2().velocity.x.raw, bout_b.p2().velocity.y.raw), (256, -1280));
            assert_eq!(bout_b.p2().launch_gravity, 200);
            assert_eq!(bout_b.p2().bounce_y, 0);

            // (c) Final hit override replaces move-level launch in full (clears move bounce_y & gravity).
            let def_c = make_multihit(None, Some(final_override));
            let mut bout_c = Bout::with_bounds(&def_c, &def_c, 56, -2000, 2000);
            start_move(&mut bout_c, &def_c, 0, "norm_lp");
            bout_c.wait(1);
            assert!(!bout_c.p2().launch_active);
            bout_c.wait(2);
            assert!(bout_c.p2().launch_active);
            assert_eq!((bout_c.p2().velocity.x.raw, bout_c.p2().velocity.y.raw), (384, -1408));
            assert_eq!(bout_c.p2().launch_gravity, 300);
            assert_eq!(bout_c.p2().bounce_y, 0);
        }

        // 3. Block, armor, throw, and projectile exclusions.
        {
            let def = wp4_fighter(Some(ground_launch), 0);

            // Block exclusion: P2 holds back (6 = away from P1 on the left).
            let mut blocked = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            start_move(&mut blocked, &def, 0, "norm_lp");
            blocked.step(NEUTRAL, pad(6, 0));
            assert_eq!(blocked.count(GameEventKind::Block), 1);
            assert!(!blocked.p2().launch_active);
            assert_eq!(blocked.p2().juggle_count, 0);

            // Armor exclusion: P2 absorbs with armor.
            let mut armored = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            armored.snap.fighters[1].armor_remaining = 1;
            start_move(&mut armored, &def, 0, "norm_lp");
            armored.wait(1);
            assert_eq!(armored.count(GameEventKind::ArmorAbsorb), 1);
            assert!(!armored.p2().launch_active);
            assert_eq!(armored.p2().juggle_count, 0);

            // Throw exclusion: ThrowAttack never launches even if launch is populated in memory.
            let mut throw_def = wp4_fighter(Some(ground_launch), 0);
            let lp = throw_def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap();
            lp.guard_level = GuardLevel::ThrowAttack;
            lp.frames.throw_boxes = vec![Hitbox::new(-200, -500, 400, 600); 1];
            let mut thrown = Bout::with_bounds(&throw_def, &throw_def, 56, -2000, 2000);
            start_move(&mut thrown, &throw_def, 0, "norm_lp");
            thrown.wait(1);
            assert_eq!(thrown.count(GameEventKind::ThrowHit), 1);
            assert_eq!(thrown.p2().kind, Kind::BeingThrown);
            assert!(!thrown.p2().launch_active);

            // Projectile exclusion: both spawned projectile and move with projectile config ignore launch.
            let mut proj_def = wp4_fighter(Some(ground_launch), 0);
            proj_def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap().projectile =
                Some(ProjectileSpawn {
                    speed: 0,
                    lifetime: 10,
                    hitbox: Hitbox::new(-200, -500, 400, 600),
                    damage: 10,
                    max_on_screen: 1,
                    spawn_count: 1,
                    hits_airborne: true,
                });
            let mut proj_bout = Bout::with_bounds(&proj_def, &proj_def, 56, -2000, 2000);
            start_move(&mut proj_bout, &proj_def, 0, "norm_lp");
            proj_bout.wait(1);
            assert!(proj_bout.count(GameEventKind::Hit) >= 1, "projectile case must land a hit");
            assert!(!proj_bout.p2().launch_active);
            assert_eq!(proj_bout.p2().juggle_count, 0);

            let mut only_proj_def = proj_def.clone();
            only_proj_def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap().frames.hit.clear();
            let mut only_proj = Bout::with_bounds(&only_proj_def, &only_proj_def, 56, -2000, 2000);
            start_move(&mut only_proj, &only_proj_def, 0, "norm_lp");
            only_proj.wait(1);
            assert_eq!(only_proj.count(GameEventKind::Hit), 1);
            assert!(only_proj.snap.events.iter().any(|e| e.kind == GameEventKind::Hit && e.move_id.starts_with("projectile_")));
            assert!(!only_proj.p2().launch_active);
            assert_eq!(only_proj.p2().juggle_count, 0);
        }
    }

    #[test]
    fn wp4_launch_walls_and_rehit() {
        let splat_launch = LaunchProfile {
            ground: Some(LaunchVector { x: 2048, y: -2048 }),
            air: Some(LaunchVector { x: 2048, y: -1536 }),
            gravity: Some(256),
            gravity_step: 32,
            bounce_y: 0,
            wall_splat_ticks: 4,
        };

        // 1. Signed right wall (+X) and signed left wall (-X): exact authored unfrozen hold ticks.
        for right_wall in [true, false] {
            let mut def = wp4_fighter(Some(splat_launch), 2);
            def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap().hitstun = 10;
            let mut bout = Bout::new(&def, &def, 56);
            let (attacker, defender) = if right_wall {
                bout.place_in_right_corner(56);
                (0usize, 1usize)
            } else {
                bout.place_in_left_corner(56);
                (1usize, 0usize)
            };

            start_move(&mut bout, &def, attacker, "norm_lp");
            bout.wait(1);
            let expected_vx = if right_wall { 2048 } else { -2048 };
            assert_eq!(bout.snap.fighters[defender].velocity.x.raw, expected_vx);
            assert_eq!(bout.snap.fighters[defender].wall_splat_ticks, 4);
            assert_eq!(bout.snap.fighters[defender].wall_hold_left, 0);

            // First unfrozen step arrives at wall, clamps, arms hold of 4 ticks.
            unfrozen_step(&mut bout);
            let f = &bout.snap.fighters[defender];
            assert!(f.launch_active);
            assert_eq!(f.wall_hold_left, 4);
            assert_eq!(f.wall_splat_ticks, 0);
            assert!(f.secondary_used);
            assert_eq!(f.velocity, Vec2::ZERO);
            assert_eq!(f.position.y.raw, -1792);
            let hold_pos = f.position;
            let hold_timer = f.timer;
            assert_eq!(hold_timer, 9);
            let box_w = bout.world_pushbox(defender);
            if right_wall {
                assert_eq!(box_w.right, bout.play_right_px * PX);
            } else {
                assert_eq!(box_w.left, bout.play_left_px * PX);
            }

            // Hold lasts exactly 4 unfrozen ticks with frozen stun timer and zero motion.
            for expected_left in (0..4).rev() {
                unfrozen_step(&mut bout);
                let f = &bout.snap.fighters[defender];
                assert_eq!(f.wall_hold_left, expected_left);
                assert_eq!(f.position, hold_pos);
                assert_eq!(f.velocity, Vec2::ZERO);
                assert_eq!(f.timer, hold_timer, "timer paused during wall hold");
            }

            // Next unfrozen tick resumes gravity from rest and decrements stun timer.
            unfrozen_step(&mut bout);
            let f = &bout.snap.fighters[defender];
            assert_eq!(f.wall_hold_left, 0);
            assert_eq!(f.timer, hold_timer - 1);
            assert_eq!(f.position.x, hold_pos.x);
            assert_eq!(f.velocity.x.raw, 0);
            assert_eq!(f.velocity.y.raw, 256);
            assert_eq!(f.position.y.raw, hold_pos.y.raw + 256);
        }

        // 2. Re-hit during wall hold cancels the hold (nonlaunch and launch re-hit).
        {
            let mut def = wp4_fighter(Some(splat_launch), 0);
            def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap().hitstun = 10;
            let hp = def.moves.iter_mut().find(|m| m.id == "norm_hp").unwrap();
            configure_test_move(hp, StrikeStrength::Light, 8, 0, None);

            // (a) Nonlaunch re-hit cancels hold and active launch while retaining count & used flag.
            let mut bout = Bout::new(&def, &def, 56);
            bout.place_in_right_corner(56);
            start_move(&mut bout, &def, 0, "norm_lp");
            bout.wait(1);
            unfrozen_step(&mut bout);
            unfrozen_step(&mut bout);
            assert_eq!(bout.p2().wall_hold_left, 3);
            start_move(&mut bout, &def, 0, "norm_hp");
            bout.wait(1);
            assert_eq!(bout.p2().wall_hold_left, 0);
            assert!(!bout.p2().launch_active);
            assert_eq!(bout.p2().juggle_count, 1);
            assert!(bout.p2().secondary_used);

            // (b) Launch re-hit cancels hold, replaces velocity, and does not splat a second time.
            let mut bout2 = Bout::new(&def, &def, 56);
            bout2.place_in_right_corner(56);
            start_move(&mut bout2, &def, 0, "norm_lp");
            bout2.wait(1);
            unfrozen_step(&mut bout2);
            unfrozen_step(&mut bout2);
            assert_eq!(bout2.p2().wall_hold_left, 3);
            start_move(&mut bout2, &def, 0, "norm_lk");
            bout2.wait(1);
            assert_eq!(bout2.p2().wall_hold_left, 0);
            assert!(bout2.p2().launch_active);
            assert_eq!(bout2.p2().juggle_count, 2);
            assert!(bout2.p2().secondary_used);
            assert_eq!(bout2.p2().wall_splat_ticks, 0);
            assert_eq!((bout2.p2().velocity.x.raw, bout2.p2().velocity.y.raw), (2048, -1536));
            unfrozen_step(&mut bout2);
            assert_eq!(bout2.p2().wall_hold_left, 0, "no second wall splat");
            assert_eq!(bout2.p2().velocity.x.raw, 0, "outward X still stopped at wall");
        }

        // 3. Floor wins simultaneous corner crossing (step 5 crosses both right wall and Y=0).
        {
            let corner_launch = LaunchProfile {
                ground: Some(LaunchVector { x: 220, y: -1024 }),
                air: None,
                gravity: Some(384),
                gravity_step: 0,
                bounce_y: 0,
                wall_splat_ticks: 4,
            };
            let mut def = wp4_fighter(Some(corner_launch), 0);
            def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap().hitstun = 10;
            let mut bout = Bout::new(&def, &def, 56);
            bout.place_in_right_corner(56);
            start_move(&mut bout, &def, 0, "norm_lp");
            bout.wait(1);

            for _ in 0..4 {
                unfrozen_step(&mut bout);
            }
            assert!(bout.p2().launch_active);
            assert_eq!(bout.p2().position.y.raw, -256);
            assert_eq!(bout.p2().wall_hold_left, 0);
            assert_eq!(bout.play_right_px * PX - bout.world_pushbox(1).right, 144);

            // Step 5: dx=+220 crosses wall (room 144 -> -76) AND dy=-256+896=+640 crosses floor.
            unfrozen_step(&mut bout);
            assert_eq!(bout.p2().position.y.raw, 0);
            assert!(!bout.p2().launch_active);
            assert_eq!(bout.p2().wall_hold_left, 0);
            assert!(!bout.p2().secondary_used);
            assert_eq!(bout.p2().velocity, Vec2::ZERO);
            assert_eq!(bout.world_pushbox(1).right, bout.play_right_px * PX);
        }
    }

    #[test]
    fn wp4_launch_gravity_ceiling_and_resets() {
        let launch_tuple = |f: &FighterState| {
            (
                f.launch_active,
                f.juggle_count,
                f.launch_gravity,
                f.bounce_y,
                f.wall_splat_ticks,
                f.wall_hold_left,
                f.secondary_used,
            )
        };
        let cleared = (false, 0, 0, 0, 0, 0, false);

        // 1. Omitted gravity clamps defender.gravity into [160, 384]; explicit overrides it.
        let omitted_profile = LaunchProfile {
            ground: Some(LaunchVector { x: 256, y: -1536 }),
            air: None,
            gravity: None,
            gravity_step: 32,
            bounce_y: 0,
            wall_splat_ticks: 0,
        };
        for (def_g, expected_g) in [(1, 160), (159, 160), (160, 160), (384, 384), (385, 384)] {
            let mut def = wp4_fighter(Some(omitted_profile), 0);
            def.gravity = def_g;
            let mut bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            start_move(&mut bout, &def, 0, "norm_lp");
            bout.wait(1);
            assert!(bout.p2().launch_active);
            assert_eq!(bout.p2().launch_gravity, expected_g, "defender gravity {def_g}");
        }

        let explicit_profile = LaunchProfile {
            ground: Some(LaunchVector { x: 256, y: -1536 }),
            air: None,
            gravity: Some(280),
            gravity_step: 32,
            bounce_y: 0,
            wall_splat_ticks: 0,
        };
        let mut def_exp = wp4_fighter(Some(explicit_profile), 0);
        def_exp.gravity = 1;
        let mut bout_exp = Bout::with_bounds(&def_exp, &def_exp, 56, -2000, 2000);
        start_move(&mut bout_exp, &def_exp, 0, "norm_lp");
        bout_exp.wait(1);
        assert_eq!(bout_exp.p2().launch_gravity, 280);

        // 2. 512 gravity cap across juggle contacts 1..=3.
        {
            let cap_profile = LaunchProfile {
                ground: Some(LaunchVector { x: 0, y: -2048 }),
                air: Some(LaunchVector { x: 0, y: -2048 }),
                gravity: Some(384),
                gravity_step: 128,
                bounce_y: 0,
                wall_splat_ticks: 0,
            };
            let def = wp4_fighter(Some(cap_profile), 0);
            let mut bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            for (expected_n, expected_g) in [(1, 384), (2, 512), (3, 512)] {
                start_move(&mut bout, &def, 0, "norm_lp");
                bout.wait(1);
                assert_eq!(bout.p2().juggle_count, expected_n);
                assert_eq!(bout.p2().launch_gravity, expected_g);
                unfrozen_step(&mut bout);
            }
        }

        // 3. Deliberate near-ceiling relaunch clamps once at -102400 and descends.
        {
            let ceil_profile = LaunchProfile {
                ground: Some(LaunchVector { x: 0, y: -2048 }),
                air: Some(LaunchVector { x: 0, y: -3072 }),
                gravity: Some(256),
                gravity_step: 0,
                bounce_y: 0,
                wall_splat_ticks: 0,
            };
            let mut def = wp4_fighter(Some(ceil_profile), 0);
            def.moves.iter_mut().find(|m| m.id == "norm_lk").unwrap().frames.hit =
                vec![Hitbox::new(-200, -700, 400, 800); 1];
            let mut bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            start_move(&mut bout, &def, 0, "norm_lp");
            bout.wait(1);
            unfrozen_step(&mut bout);
            bout.snap.fighters[1].position.y = Fixed::new(-99_000);
            start_move(&mut bout, &def, 0, "norm_lk");
            bout.wait(1);
            assert_eq!(bout.p2().position.y.raw, -100_536);
            assert_eq!(bout.p2().velocity.y.raw, -3072);

            // Clamps once at -102400 and zeroes upward speed.
            unfrozen_step(&mut bout);
            assert_eq!(bout.p2().position.y.raw, -102_400);
            assert_eq!(bout.p2().velocity.y.raw, 0);

            // Next unfrozen steps descend with positive gravity.
            unfrozen_step(&mut bout);
            assert_eq!(bout.p2().velocity.y.raw, 256);
            assert_eq!(bout.p2().position.y.raw, -102_144);
            unfrozen_step(&mut bout);
            assert_eq!(bout.p2().velocity.y.raw, 512);
            assert_eq!(bout.p2().position.y.raw, -101_632);
        }

        // 4. Legacy jump unchanged (both standard gravity and fallback gravity 1).
        {
            let base_def = load("kestrel");
            let mut opted_def = base_def.clone();
            opted_def.moves.iter_mut().find(|m| m.id == "norm_lp").unwrap().launch =
                Some(omitted_profile);
            let mut b_base = Bout::with_bounds(&base_def, &base_def, 80, -2000, 2000);
            let mut b_opt = Bout::with_bounds(&opted_def, &opted_def, 80, -2000, 2000);
            b_base.step(pad(8, 0), NEUTRAL);
            b_opt.step(pad(8, 0), NEUTRAL);
            for _ in 0..60 {
                b_base.wait(1);
                b_opt.wait(1);
                assert_eq!(b_opt.p1().position, b_base.p1().position);
                assert_eq!(b_opt.p1().velocity, b_base.p1().velocity);
                assert_eq!(b_opt.p1().kind, b_base.p1().kind);
                assert_eq!(launch_tuple(b_opt.p1()), cleared);
            }

            let mut g1_def = load("kestrel");
            g1_def.gravity = 1;
            let mut b_g1 = Bout::with_bounds(&g1_def, &g1_def, 80, -2000, 2000);
            b_g1.step(pad(8, 0), NEUTRAL);
            b_g1.until(NEUTRAL, NEUTRAL, "g1 airborne", |s| s.fighters[0].kind == Kind::Airborne);
            let vy0 = b_g1.p1().velocity.y.raw;
            b_g1.wait(1);
            assert_eq!(b_g1.p1().velocity.y.raw, vy0 + 1, "legacy jump uses raw gravity 1");
            assert_eq!(launch_tuple(b_g1.p1()), cleared);
        }

        // 5. KO, throw takeover, and round reset all clear launch state.
        {
            let reset_profile = LaunchProfile {
                ground: Some(LaunchVector { x: 256, y: -2048 }),
                air: Some(LaunchVector { x: 256, y: -1536 }),
                gravity: Some(256),
                gravity_step: 32,
                bounce_y: -1024,
                wall_splat_ticks: 0,
            };
            let def = wp4_fighter(Some(reset_profile), 0);

            // (a) KO clears launch state.
            let mut ko_bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            ko_bout.snap.rules.p1_rounds_won = 1;
            start_move(&mut ko_bout, &def, 0, "norm_lp");
            ko_bout.wait(1);
            unfrozen_step(&mut ko_bout);
            assert!(ko_bout.p2().launch_active);
            ko_bout.snap.fighters[1].health = 5;
            start_move(&mut ko_bout, &def, 0, "norm_lk");
            ko_bout.wait(1);
            assert_eq!(ko_bout.p2().kind, Kind::Ko);
            assert_eq!(launch_tuple(ko_bout.p2()), cleared);

            // (b) Throw takeover clears launch state.
            let mut throw_bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            start_move(&mut throw_bout, &def, 0, "norm_lp");
            throw_bout.wait(1);
            assert!(throw_bout.p2().launch_active);
            let throw_mv = def.moves.iter().find(|m| m.id == "norm_lp").unwrap();
            let mut attacker = throw_bout.p1().clone();
            let mut defender = throw_bout.p2().clone();
            fight_core::ThrowLogic::begin_throw_states(&mut attacker, &mut defender, throw_mv);
            assert_eq!(defender.kind, Kind::BeingThrown);
            assert_eq!(launch_tuple(&defender), cleared);

            // (c) Round reset clears launch state.
            let mut rr_bout = Bout::with_bounds(&def, &def, 56, -2000, 2000);
            start_move(&mut rr_bout, &def, 0, "norm_lp");
            rr_bout.wait(1);
            unfrozen_step(&mut rr_bout);
            assert!(rr_bout.p2().launch_active);
            rr_bout.snap.rules.round_tick = MatchRules::ROUND_TICK_LIMIT - 1;
            rr_bout.wait(1);
            assert_eq!(rr_bout.snap.rules.round_number, 2);
            assert_eq!(launch_tuple(rr_bout.p1()), cleared);
            assert_eq!(launch_tuple(rr_bout.p2()), cleared);
        }
    }
}

#[cfg(test)]
mod wp5_travel_tests {
    use super::*;
    use fight_core::{
        FighterLoader, FighterValidator, FrameVelocity, RootTravelOp, SheetFrameJSON, SlideProfile,
        VelocityJSON,
    };

    #[test]
    fn wp5_travel_wall_pin_with_opposing_slide_at_both_walls() {
        for dir in [1_i32, -1] {
            for room in [32_i32, 0] {
                for configured in [false, true] {
                    let mut def = load("kestrel");
                    let idx = def.moves.iter().position(|m| m.id == "sp_rime_lk").unwrap();
                    def.moves[idx].input_kind = MoveInputKind::Special;
                    for v in &mut def.moves[idx].velocities {
                        *v = FrameVelocity { x: 512, y: 0 };
                    }
                    def.moves[idx].frames.hit.clear();
                    def.moves[idx].hits.clear();
                    let (left, right) =
                        StageBoundsLoader::play_bounds("stage1", &ContentPaths::repo_root()).unwrap();
                    let (mut sim, mut snap) = common::roster_match(&def, &def, 1);
                    let facing_right = dir > 0;
                    let local = BoxMath::mirror_x(def.pushbox, facing_right);
                    let wall = if dir > 0 {
                        right * PX - (local.x + local.w) * PX
                    } else {
                        left * PX - local.x * PX
                    };
                    let start = wall - dir * room;
                    snap.fighters[0].position.x = Fixed::new(start);
                    snap.fighters[0].facing_right = facing_right;
                    snap.fighters[1].position.x = Fixed::new(-dir * 100 * PX);
                    snap.fighters[1].facing_right = !facing_right;
                    FighterStateMachine::begin_attack(&mut snap.fighters[0], &def.moves[idx]);
                    snap.fighters[0].momentum_x = 0;
                    if configured {
                        snap.fighters[0].pushback_remaining = -dir * 128;
                        FighterStateMachine::set_slide_profile(
                            &mut snap.fighters[0],
                            SlideProfile { ticks: 1, keep_q8: 128 },
                        );
                    } else {
                        snap.fighters[0].pushback_remaining = -dir * 128;
                    }
                    let s = GroundMotion::slide_step_for(&snap.fighters[0]);
                    assert_eq!(s, -dir * 128);
                    sim.step(&[NEUTRAL, NEUTRAL], &mut snap);
                    let f = &snap.fighters[0];
                    let v = i64::from(f.velocity.x.raw);
                    assert_eq!(v, i64::from(dir * 512));
                    assert_eq!(v + i64::from(s), i64::from(dir * 384));
                    let dx = i64::from(f.position.x.raw) - i64::from(start);
                    assert_eq!(dx, i64::from(dir * room));
                    assert_eq!(
                        GroundMotion::travel_credit(v, i64::from(s), dx),
                        i64::from(room),
                        "dir {dir}, room {room}, configured {configured}"
                    );
                }
            }
        }
    }
    #[test]
    fn wp5_travel_core_helpers_match_dash_and_lunge_curves() {
        let def = load("kestrel");
        for kind in [Kind::DashForward, Kind::DashBack] {
            let samples = GroundMotion::dash_samples(kind, &def);
            assert_eq!(samples.len() as i32, GroundMotion::dash_ticks(kind, &def));
            for (t, s) in samples.iter().enumerate() {
                assert_eq!(*s, GroundMotion::dash_speed(kind, t as i32, &def));
            }
            let sum: i64 = samples.iter().map(|s| i64::from(*s).abs()).sum();
            assert_eq!(GroundMotion::dash_travel_target(kind, &def), sum);
        }
        let mut m = def.moves.iter().find(|m| m.id == "norm_lp").unwrap().clone();
        let expected: i64 = m.velocities[..=m.startup as usize]
            .iter()
            .map(|v| i64::from(v.x).abs())
            .sum();
        assert_eq!(GroundMotion::lunge_travel_target(&m), Some(expected));
        m.velocities[0].x = -100;
        m.velocities[1].x = 100;
        assert_eq!(GroundMotion::lunge_travel_target(&m), None);
        m.velocities.clear();
        assert_eq!(GroundMotion::lunge_travel_target(&m), None);

        let ilse = load("ilse");
        let teleport = ilse.moves.iter().find(|m| m.id == "sp_vesper_lk").unwrap();
        assert!(GroundMotion::is_teleport_sample(teleport, 3));
        assert_eq!(GroundMotion::lunge_travel_target(teleport), None);

        // Same-direction slide is deducted; slide-only and reverse movement get no credit.
        assert_eq!(GroundMotion::travel_credit(512, 128, 640), 512);
        assert_eq!(GroundMotion::travel_credit(512, 128, 300), 172);
        assert_eq!(GroundMotion::travel_credit(0, 128, 128), 0);
        assert_eq!(GroundMotion::travel_credit(512, 0, -64), 0);
        assert_eq!(GroundMotion::travel_credit(-512, -128, -300), 172);
    }
    #[test]
    fn wp5_travel_velocity_loading_and_baking_in_both_validators() {
        let dir = ContentPaths::fighter_directory("ilse", &ContentPaths::repo_root());
        let original = FighterLoader::load_fighter_json(&dir).unwrap();
        let sheet_data = std::fs::read(dir.join(&original.sheet_meta)).unwrap();
        let sheet_value: serde_json::Value = serde_json::from_slice(&sheet_data).unwrap();
        let sheet_array = if sheet_value.is_array() {
            sheet_value
        } else {
            sheet_value["frames"].clone()
        };
        let sheet: Vec<SheetFrameJSON> = serde_json::from_value(sheet_array).unwrap();

        let ops = vec![
            vec![RootTravelOp::Set([512, 0])],
            vec![RootTravelOp::Add([256, 0])],
            vec![RootTravelOp::Offset([256, 0])],
            vec![RootTravelOp::Set([0, 0])],
        ];
        let baked = FighterValidator::bake_root_travel("ilse", "ilse_norm_lp", 4, &ops).unwrap();
        assert_eq!(
            baked.iter().map(|v| (v.x, v.y)).collect::<Vec<_>>(),
            vec![(512, 0), (768, 0), (1024, 0), (0, 0)]
        );
        assert!(FighterValidator::bake_root_travel("ilse", "m", 0, &[]).unwrap().is_empty());
        let err = FighterValidator::bake_root_travel(
            "ilse",
            "bad",
            1,
            &[vec![RootTravelOp::Set([40000, 0])]],
        )
        .unwrap_err();
        assert!(err.contains("ilse") && err.contains("bad") && err.contains("velocities[0]"));
        assert!(FighterValidator::bake_root_travel("ilse", "bad", 3, &ops).is_err());
        assert!(FighterValidator::bake_root_travel(
            "ilse",
            "bad",
            1,
            &[vec![RootTravelOp::Set([i64::MAX, 0]), RootTravelOp::Add([1, 0])]]
        )
        .is_err());

        for case in 0..5 {
            let mut json = FighterLoader::load_fighter_json(&dir).unwrap();
            let idx = json.moves.iter().position(|m| m.id == "ilse_norm_lp").unwrap();
            let total = (json.moves[idx].startup + json.moves[idx].active + json.moves[idx].recovery)
                as usize;
            match case {
                0 => json.moves[idx].velocities = None,
                1 => json.moves[idx].velocities = Some(Vec::new()),
                2 => {
                    let mut v: Vec<VelocityJSON> =
                        (0..total).map(|_| VelocityJSON { x: 0, y: 0 }).collect();
                    for (i, b) in baked.iter().enumerate() {
                        v[i] = VelocityJSON { x: b.x, y: b.y };
                    }
                    json.moves[idx].velocities = Some(v);
                }
                3 => {
                    let mut v: Vec<VelocityJSON> =
                        (0..total).map(|_| VelocityJSON { x: 0, y: 0 }).collect();
                    v[1].x = 9216;
                    json.moves[idx].velocities = Some(v);
                }
                _ => json.moves[idx].velocities = Some(vec![VelocityJSON { x: 1, y: 0 }]),
            }
            let native = FighterValidator::validate(&json, &sheet, &dir);
            let embedded = FighterValidator::validate_embedded(&json, &sheet);
            if case == 4 {
                assert!(native.is_err());
                assert!(embedded.is_err());
                continue;
            }
            let native = native.unwrap();
            let embedded = embedded.unwrap();
            assert_eq!(native.schema_version, 1);
            assert_eq!(embedded.schema_version, 1);
            let a = &native.moves[idx].velocities;
            assert_eq!(a, &embedded.moves[idx].velocities);
            match case {
                0 | 1 => assert!(a.is_empty()),
                2 => assert_eq!(&a[..4], &baked[..]),
                _ => assert_eq!(a[1].x, 9216),
            }
        }
    }
}

mod wp6_multi_box_and_whiff {
    use super::*;
    use fight_core::{
        CollisionMatchContext, CollisionResolver, CollisionResolving, FighterState, GuardLevel,
        Hitbox, HurtboxQueryKind, HurtboxSelector, MovePhaseMath, PlayerSlot, Projectile,
        ProjectileImpact, StageBounds, StrikeStrength, Vec2,
    };

    fn make_resolver_and_snap(p1_def: FighterDef, p2_def: FighterDef) -> (CollisionResolver, GameSnapshot) {
        let mut snap = GameSnapshot::default();
        snap.fighter_ids = vec![p1_def.id.clone(), p2_def.id.clone()];
        snap.fighter_start_health = vec![p1_def.health, p2_def.health];
        snap.fighters = vec![
            FighterState {
                position: Vec2::new(Fixed::from_pixels(-50), Fixed::ZERO),
                facing_right: true,
                health: p1_def.health,
                ..Default::default()
            },
            FighterState {
                position: Vec2::new(Fixed::from_pixels(50), Fixed::ZERO),
                facing_right: false,
                health: p2_def.health,
                ..Default::default()
            },
        ];
        let ctx = CollisionMatchContext::new(
            vec![p1_def, p2_def],
            StageBounds::PLAY_LEFT_PX,
            StageBounds::PLAY_RIGHT_PX,
        );
        (CollisionResolver::new(ctx), snap)
    }

    fn custom_whiff_kestrel() -> FighterDef {
        let mut def = load("kestrel");
        let idx = def.moves.iter().position(|m| m.id == "norm_hp").unwrap();
        let mv = &mut def.moves[idx];
        let total = MovePhaseMath::total_frames(mv) as usize;
        let rec = mv.recovery as usize;
        // Base hurtboxes stay compact around x in [-16, 16]; whiff extra extends limb tip to [55, 85].
        let base_head = Hitbox::new(-10, -90, 20, 20);
        let base_torso = Hitbox::new(-16, -68, 32, 46);
        let by_tick = vec![Some(vec![base_head, base_torso]); total];
        let mut whiff = vec![vec![Hitbox::new(55, -64, 30, 14)]; rec];
        // Make last recovery tick distinct so we can test first AND last recovery ticks.
        whiff[rec - 1] = vec![Hitbox::new(45, -64, 24, 14)];
        mv.frames.hurt_by_tick = Some(by_tick);
        mv.frames.whiff_by_recovery = Some(whiff);
        def
    }

    #[test]
    fn wp6_tip_only_whiff_punish_and_suppression_after_hit_block_and_melee_armor() {
        let p1_def = custom_whiff_kestrel();
        let p2_def = load("kestrel");
        let hp = p1_def.moves.iter().find(|m| m.id == "norm_hp").unwrap().clone();
        let lp = p2_def.moves.iter().find(|m| m.id == "norm_lp").unwrap().clone();
        let first_rec = hp.startup + hp.active;
        let last_rec = MovePhaseMath::total_frames(&hp) - 1;

        // Place P1 at x = -60 (facing right): base hurtbox right edge = -60 + 16 = -44.
        // Whiff extra on first_rec: [-60 + 55, -60 + 85] = [-5, 25], y in [-64, -50].
        // Place P2 at x = 60 (facing left): norm_lp hitbox mirrored = [60 - (x+w), 60 - x].
        let lp_hit = lp.frames.hit[0];
        let p2_x = 20 + lp_hit.x + lp_hit.w; // P2 hitbox left edge lands at x = 20 (inside [-5, 25], well outside [-76, -44]).

        let probe_melee = |state_tick: i32, attack_contact: bool| -> usize {
            let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), p2_def.clone());
            snap.fighters[0].position.x = Fixed::from_pixels(-60);
            snap.fighters[0].facing_right = true;
            snap.fighters[0].kind = Kind::AttackRecovery;
            snap.fighters[0].active_move_id = hp.id.clone();
            snap.fighters[0].state_tick = state_tick;
            snap.fighters[0].attack_contact = attack_contact;

            snap.fighters[1].position.x = Fixed::from_pixels(p2_x);
            snap.fighters[1].facing_right = false;
            snap.fighters[1].kind = Kind::AttackActive;
            snap.fighters[1].active_move_id = lp.id.clone();
            snap.fighters[1].state_tick = lp.startup;

            resolver.resolve_hits(&mut snap);
            snap.events.iter().filter(|e| e.kind == GameEventKind::Hit).count()
        };

        // Tip-only punish connects on whiff at first recovery tick, misses when attack_contact is true.
        assert_eq!(probe_melee(first_rec, false), 1, "tip-only melee whiff punish on first recovery tick");
        assert_eq!(probe_melee(first_rec, true), 0, "no whiff extras when attack_contact is true");

        // Also test last recovery tick with P2 reaching into [-60+45, -60+69] = [-15, 9].
        let probe_last = |attack_contact: bool| -> usize {
            let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), p2_def.clone());
            snap.fighters[0].position.x = Fixed::from_pixels(-60);
            snap.fighters[0].kind = Kind::AttackRecovery;
            snap.fighters[0].active_move_id = hp.id.clone();
            snap.fighters[0].state_tick = last_rec;
            snap.fighters[0].attack_contact = attack_contact;

            snap.fighters[1].position.x = Fixed::from_pixels(5 + lp_hit.x + lp_hit.w);
            snap.fighters[1].facing_right = false;
            snap.fighters[1].kind = Kind::AttackActive;
            snap.fighters[1].active_move_id = lp.id.clone();
            snap.fighters[1].state_tick = lp.startup;

            resolver.resolve_hits(&mut snap);
            snap.events.iter().filter(|e| e.kind == GameEventKind::Hit).count()
        };
        assert_eq!(probe_last(false), 1, "tip-only melee whiff punish on last recovery tick");
        assert_eq!(probe_last(true), 0, "no whiff extras on last recovery tick after contact");

        // Tip-only projectile whiff punish connects on whiff and misses after contact.
        let probe_proj = |attack_contact: bool| -> usize {
            let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), p2_def.clone());
            snap.fighters[0].position.x = Fixed::from_pixels(-60);
            snap.fighters[0].kind = Kind::AttackRecovery;
            snap.fighters[0].active_move_id = hp.id.clone();
            snap.fighters[0].state_tick = first_rec;
            snap.fighters[0].attack_contact = attack_contact;
            snap.projectiles.push(Projectile {
                id: 1,
                owner: PlayerSlot::P2,
                position: Vec2::new(Fixed::from_pixels(10), Fixed::ZERO),
                velocity: Vec2::new(Fixed::from_pixels(-4), Fixed::ZERO),
                hitbox: Hitbox::new(-4, -62, 8, 8),
                damage: 40,
                lifetime_ticks: 20,
                active: true,
                hits_airborne: true,
                impact: ProjectileImpact {
                    hitstun: 12,
                    blockstun: 8,
                    pushback_hit: 10,
                    pushback_block: 8,
                    hitstop: 4,
                    meter_gain: 20,
                    strength: StrikeStrength::Special,
                },
            });
            resolver.resolve_hits(&mut snap);
            snap.events.iter().filter(|e| e.kind == GameEventKind::Hit).count()
        };
        assert_eq!(probe_proj(false), 1, "tip-only projectile whiff punish");
        assert_eq!(probe_proj(true), 0, "projectile misses when whiff extras suppressed");

        // Full simulation check: owned hit, owned block, and melee armor absorb all set attack_contact
        // and suppress whiff extras in recovery.
        for mode in ["hit", "block", "melee_armor"] {
            let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), p2_def.clone());
            snap.fighters[0].position.x = Fixed::from_pixels(-20);
            snap.fighters[0].kind = Kind::AttackActive;
            snap.fighters[0].active_move_id = hp.id.clone();
            snap.fighters[0].state_tick = hp.startup;
            snap.fighters[0].attack_contact = false;

            snap.fighters[1].position.x = Fixed::from_pixels(20);
            snap.fighters[1].facing_right = false;
            match mode {
                "hit" => snap.fighters[1].kind = Kind::Idle,
                "block" => snap.fighters[1].kind = Kind::WalkBack,
                "melee_armor" => {
                    snap.fighters[1].kind = Kind::Idle;
                    snap.fighters[1].armor_remaining = 1;
                }
                _ => unreachable!(),
            }
            resolver.resolve_hits(&mut snap);
            let expected_event = match mode {
                "hit" => GameEventKind::Hit,
                "block" => GameEventKind::Block,
                "melee_armor" => GameEventKind::ArmorAbsorb,
                _ => unreachable!(),
            };
            assert_eq!(
                snap.events.iter().filter(|e| e.kind == expected_event).count(),
                1,
                "{mode} must emit {expected_event:?} (events: {:?})",
                snap.events
            );
            assert!(snap.fighters[0].attack_contact, "{mode} must set attack_contact");
            let mut rec_f = snap.fighters[0].clone();
            rec_f.kind = Kind::AttackRecovery;
            rec_f.state_tick = first_rec;
            let sel = HurtboxSelector::select(
                &rec_f,
                &p1_def,
                first_rec,
                rec_f.attack_contact,
                HurtboxQueryKind::Strike,
            );
            assert!(sel.whiff_extras.is_empty(), "{mode} must suppress whiff extras");
        }
    }

    #[test]
    fn wp6_projectile_armor_absorb_late_owned_contact_and_unrelated_normal() {
        let mut p1_def = load("solis");
        let proj_idx = p1_def.moves.iter().position(|m| m.id == "sp_sunflare_lp").unwrap();
        let proj_mv = &mut p1_def.moves[proj_idx];
        let proj_rec = proj_mv.recovery as usize;
        let whiff_box = Hitbox::new(60, -64, 24, 14);
        proj_mv.frames.whiff_by_recovery = Some(vec![vec![whiff_box]; proj_rec]);
        let proj_mv = proj_mv.clone();

        // Also give Solis's unrelated normal (norm_lp) whiff extras.
        let lp_idx = p1_def.moves.iter().position(|m| m.id == "solis_norm_lp").unwrap();
        let lp_rec = p1_def.moves[lp_idx].recovery as usize;
        p1_def.moves[lp_idx].frames.whiff_by_recovery = Some(vec![vec![whiff_box]; lp_rec]);
        let lp_mv = p1_def.moves[lp_idx].clone();

        let p2_def = load("bruno");

        // 1. Projectile armor absorption with prior=false and prior=true.
        for prior_contact in [false, true] {
            let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), p2_def.clone());
            snap.fighters[0].kind = Kind::AttackActive;
            snap.fighters[0].active_move_id = proj_mv.id.clone();
            snap.fighters[0].state_tick = proj_mv.startup + proj_mv.active - 1;
            snap.fighters[0].attack_contact = prior_contact;

            snap.fighters[1].position.x = Fixed::from_pixels(50);
            snap.fighters[1].kind = Kind::Idle;
            snap.fighters[1].armor_remaining = 2;

            snap.projectiles.push(Projectile {
                id: 1,
                owner: PlayerSlot::P1,
                position: Vec2::new(Fixed::from_pixels(45), Fixed::ZERO),
                velocity: Vec2::new(Fixed::from_pixels(4), Fixed::ZERO),
                hitbox: Hitbox::new(-10, -70, 20, 20),
                damage: 50,
                lifetime_ticks: 30,
                active: true,
                hits_airborne: true,
                impact: ProjectileImpact {
                    hitstun: 14,
                    blockstun: 10,
                    pushback_hit: 12,
                    pushback_block: 10,
                    hitstop: 4,
                    meter_gain: 25,
                    strength: StrikeStrength::Special,
                },
            });

            resolver.resolve_hits(&mut snap);
            assert!(!snap.projectiles[0].active, "prior={prior_contact}: projectile removed");
            assert_eq!(snap.fighters[1].armor_remaining, 1, "prior={prior_contact}: 1 armor charge spent");
            assert_eq!(
                snap.events.iter().filter(|e| e.kind == GameEventKind::ArmorAbsorb).count(),
                1,
                "prior={prior_contact}: 1 ArmorAbsorb event"
            );
            assert_eq!(
                snap.fighters[0].attack_contact, prior_contact,
                "prior={prior_contact}: projectile armor absorb leaves attack_contact unchanged"
            );

            // Step fighter across active exit via FighterStepper and check Whiff count & recovery extras.
            let mut stepper = fight_core::FighterStepper::new(std::collections::BTreeMap::from([
                (p1_def.id.clone(), p1_def.clone()),
                (p2_def.id.clone(), p2_def.clone()),
            ]));
            snap.events.clear();
            fight_core::FighterStepping::step_fighters(&mut stepper, &mut snap);
            assert!(snap.projectiles.is_empty(), "inactive projectile retained out");
            assert_eq!(snap.fighters[0].kind, Kind::AttackRecovery);
            let whiff_count = snap.events.iter().filter(|e| e.kind == GameEventKind::Whiff).count();
            assert_eq!(
                whiff_count,
                if prior_contact { 0 } else { 1 },
                "prior={prior_contact}: active-exit Whiff count"
            );
            let sel = HurtboxSelector::select(
                &snap.fighters[0],
                &p1_def,
                snap.fighters[0].state_tick,
                snap.fighters[0].attack_contact,
                HurtboxQueryKind::Strike,
            );
            if prior_contact {
                assert!(sel.whiff_extras.is_empty(), "prior=true suppresses recovery extras");
            } else {
                assert_eq!(sel.whiff_extras, vec![whiff_box], "prior=false exposes recovery extras");
            }
        }

        // 2. Late owned projectile contact (hit AND block) during recovery suppresses subsequent extras
        //    without altering the already-emitted Whiff event.
        for defend_kind in [Kind::Idle, Kind::WalkBack] {
            let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), p2_def.clone());
            snap.fighters[0].kind = Kind::AttackRecovery;
            snap.fighters[0].active_move_id = proj_mv.id.clone();
            snap.fighters[0].state_tick = proj_mv.startup + proj_mv.active;
            snap.fighters[0].attack_contact = false;
            // Record an earlier active-exit Whiff event to verify it is never altered.
            snap.events.push(fight_core::GameEvent {
                kind: GameEventKind::Whiff,
                tick: 10,
                attacker: PlayerSlot::P1,
                defender: PlayerSlot::P2,
                move_id: proj_mv.id.clone(),
                damage: 0,
            });
            // Before late projectile hits, extras are exposed.
            let before = HurtboxSelector::select(
                &snap.fighters[0],
                &p1_def,
                snap.fighters[0].state_tick,
                snap.fighters[0].attack_contact,
                HurtboxQueryKind::Strike,
            );
            assert_eq!(before.whiff_extras, vec![whiff_box]);

            snap.fighters[1].kind = defend_kind;
            snap.projectiles.push(Projectile {
                id: 2,
                owner: PlayerSlot::P1,
                position: Vec2::new(Fixed::from_pixels(45), Fixed::ZERO),
                velocity: Vec2::new(Fixed::from_pixels(4), Fixed::ZERO),
                hitbox: Hitbox::new(-10, -70, 20, 20),
                damage: 50,
                lifetime_ticks: 30,
                active: true,
                hits_airborne: true,
                impact: ProjectileImpact {
                    hitstun: 14,
                    blockstun: 10,
                    pushback_hit: 12,
                    pushback_block: 10,
                    hitstop: 4,
                    meter_gain: 25,
                    strength: StrikeStrength::Special,
                },
            });
            resolver.resolve_hits(&mut snap);
            let expected_contact_event = match defend_kind {
                Kind::Idle => GameEventKind::Hit,
                Kind::WalkBack => GameEventKind::Chip,
                _ => unreachable!(),
            };
            assert_eq!(
                snap.events.iter().filter(|e| e.kind == expected_contact_event).count(),
                1,
                "{defend_kind:?}: late owned projectile must emit {expected_contact_event:?} (events: {:?})",
                snap.events
            );
            assert!(!snap.projectiles[0].active, "{defend_kind:?}: late owned projectile consumed");
            assert!(snap.fighters[0].attack_contact, "{defend_kind:?}: late owned projectile sets attack_contact");
            assert_eq!(
                snap.events.iter().filter(|e| e.kind == GameEventKind::Whiff).count(),
                1,
                "earlier Whiff event untouched"
            );
            let after = HurtboxSelector::select(
                &snap.fighters[0],
                &p1_def,
                snap.fighters[0].state_tick,
                snap.fighters[0].attack_contact,
                HurtboxQueryKind::Strike,
            );
            assert!(after.whiff_extras.is_empty(), "{defend_kind:?}: subsequent extras suppressed");
        }

        // 3. Unrelated-normal projectile arrival: owns_contact is false, so normal's attack_contact stays false.
        let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), p2_def.clone());
        snap.fighters[0].kind = Kind::AttackRecovery;
        snap.fighters[0].active_move_id = lp_mv.id.clone();
        snap.fighters[0].state_tick = lp_mv.startup + lp_mv.active;
        snap.fighters[0].attack_contact = false;
        snap.fighters[1].kind = Kind::Idle;
        snap.projectiles.push(Projectile {
            id: 3,
            owner: PlayerSlot::P1,
            position: Vec2::new(Fixed::from_pixels(45), Fixed::ZERO),
            velocity: Vec2::new(Fixed::from_pixels(4), Fixed::ZERO),
            hitbox: Hitbox::new(-10, -70, 20, 20),
            damage: 50,
            lifetime_ticks: 30,
            active: true,
            hits_airborne: true,
            impact: ProjectileImpact {
                hitstun: 14,
                blockstun: 10,
                pushback_hit: 12,
                pushback_block: 10,
                hitstop: 4,
                meter_gain: 25,
                strength: StrikeStrength::Special,
            },
        });
        resolver.resolve_hits(&mut snap);
        assert!(!snap.projectiles[0].active, "unrelated-normal projectile must connect and be consumed");
        assert_eq!(
            snap.events.iter().filter(|e| e.kind == GameEventKind::Hit).count(),
            1,
            "unrelated-normal projectile must emit Hit (events: {:?})",
            snap.events
        );
        assert!(!snap.fighters[0].attack_contact, "unrelated normal does not own earlier projectile");
        let after_unrelated = HurtboxSelector::select(
            &snap.fighters[0],
            &p1_def,
            snap.fighters[0].state_tick,
            snap.fighters[0].attack_contact,
            HurtboxQueryKind::Strike,
        );
        assert_eq!(after_unrelated.whiff_extras, vec![whiff_box], "unrelated normal keeps whiff extras");
    }

    #[test]
    fn wp6_geometry_edge_touch_region_gaps_mirror_crossup_invuln_dual_overlap_and_throws() {
        let mut p1_def = load("kestrel");
        let hp_idx = p1_def.moves.iter().position(|m| m.id == "norm_hp").unwrap();
        let total = MovePhaseMath::total_frames(&p1_def.moves[hp_idx]) as usize;
        let startup = p1_def.moves[hp_idx].startup;
        let active = p1_def.moves[hp_idx].active;
        let rec = p1_def.moves[hp_idx].recovery as usize;

        // Two separated regions with an explicit 20 px vertical gap:
        // Head: x in [-10, 10], y in [-100, -80]
        // Torso: x in [-10, 10], y in [-60, -40]
        // Gap: y in [-80, -60]
        // Extended limb (asymmetric in +X): x in [30, 60], y in [-60, -40]
        let head = Hitbox::new(-10, -100, 20, 20);
        let torso = Hitbox::new(-10, -60, 20, 20);
        let limb = Hitbox::new(30, -60, 30, 20);
        p1_def.moves[hp_idx].frames.hurt_by_tick = Some(vec![Some(vec![head, torso, limb]); total]);
        p1_def.moves[hp_idx].frames.whiff_by_recovery =
            Some(vec![vec![Hitbox::new(60, -60, 20, 20)]; rec]);
        let hp_id = p1_def.moves[hp_idx].id.clone();

        let p2_def = load("kestrel");
        let probe_idx = p2_def.moves.iter().position(|m| m.id == "norm_lp").unwrap();
        let probe_startup = p2_def.moves[probe_idx].startup;
        let throw_mv = p2_def.moves.iter().find(|m| m.guard_level == GuardLevel::ThrowAttack).unwrap().clone();

        // Helper: run a single melee hit check with a custom P2 hitbox at P2 position.
        let melee_check = |p1_def: &FighterDef,
                           p1_x: i32,
                           p1_facing_right: bool,
                           p1_kind: Kind,
                           p1_tick: i32,
                           p2_x: i32,
                           p2_facing_right: bool,
                           p2_hit: Hitbox|
         -> (usize, i32) {
            let mut atk_def = p2_def.clone();
            atk_def.moves[probe_idx].frames.hit = vec![p2_hit; atk_def.moves[probe_idx].active as usize];
            let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), atk_def);
            let start_hp = snap.fighters[0].health;
            snap.fighters[0].position.x = Fixed::from_pixels(p1_x);
            snap.fighters[0].facing_right = p1_facing_right;
            snap.fighters[0].kind = p1_kind;
            snap.fighters[0].active_move_id = hp_id.clone();
            snap.fighters[0].state_tick = p1_tick;
            snap.fighters[0].strike_spent = true;

            snap.fighters[1].position.x = Fixed::from_pixels(p2_x);
            snap.fighters[1].facing_right = p2_facing_right;
            snap.fighters[1].kind = Kind::AttackActive;
            snap.fighters[1].active_move_id = "norm_lp".into();
            snap.fighters[1].state_tick = probe_startup;

            resolver.resolve_hits(&mut snap);
            let hits = snap
                .events
                .iter()
                .filter(|e| e.kind == GameEventKind::Hit && e.defender == PlayerSlot::P1)
                .count();
            (hits, start_hp - snap.fighters[0].health)
        };

        // 1. Edge touch (strict inequality): limb is [30, 60] at P1 x=0 -> box [60, 70] touches edge, must NOT hit.
        assert_eq!(melee_check(&p1_def, 0, true, Kind::AttackActive, startup, 0, true, Hitbox::new(60, -60, 10, 20)).0, 0);
        // 1 px overlap [59, 69] MUST hit.
        assert_eq!(melee_check(&p1_def, 0, true, Kind::AttackActive, startup, 0, true, Hitbox::new(59, -60, 10, 20)).0, 1);

        // 2. Gap between head [-100, -80] and torso [-60, -40]: box in [-78, -62] misses; touching head or torso hits.
        assert_eq!(melee_check(&p1_def, 0, true, Kind::AttackActive, startup, 0, true, Hitbox::new(-5, -78, 10, 16)).0, 0);
        assert_eq!(melee_check(&p1_def, 0, true, Kind::AttackActive, startup, 0, true, Hitbox::new(-5, -90, 10, 10)).0, 1);
        assert_eq!(melee_check(&p1_def, 0, true, Kind::AttackActive, startup, 0, true, Hitbox::new(-5, -55, 10, 10)).0, 1);

        // 3. Mirror (facing_right = false): limb [30, 60] mirrors via -x-w to [-60, -30].
        assert_eq!(melee_check(&p1_def, 0, false, Kind::AttackActive, startup, 0, true, Hitbox::new(35, -60, 10, 20)).0, 0);
        assert_eq!(melee_check(&p1_def, 0, false, Kind::AttackActive, startup, 0, true, Hitbox::new(-50, -60, 10, 20)).0, 1);

        // 4. Cross-up: P2 crosses behind P1 (P1 facing right at x=0, P2 at x=-30 facing right hitting P1's back).
        assert_eq!(melee_check(&p1_def, 0, true, Kind::AttackActive, startup, -30, true, Hitbox::new(22, -55, 10, 10)).0, 1);
        assert_eq!(melee_check(&p1_def, 0, true, Kind::AttackActive, startup, -30, true, Hitbox::new(5, -55, 10, 10)).0, 0);

        // 5. Explicit invulnerability blocks both melee and projectile even when overlapping all regions.
        let mut inv_def = p1_def.clone();
        inv_def.moves[hp_idx].invulnerable_frames = vec![startup];
        assert_eq!(melee_check(&inv_def, 0, true, Kind::AttackActive, startup, 0, true, Hitbox::new(-15, -105, 80, 70)).0, 0);
        {
            let (mut resolver, mut snap) = make_resolver_and_snap(inv_def.clone(), p2_def.clone());
            snap.fighters[0].position.x = Fixed::ZERO;
            snap.fighters[0].kind = Kind::AttackActive;
            snap.fighters[0].active_move_id = hp_id.clone();
            snap.fighters[0].state_tick = startup;
            snap.fighters[0].strike_spent = true;
            snap.projectiles.push(Projectile {
                id: 10,
                owner: PlayerSlot::P2,
                position: Vec2::ZERO,
                velocity: Vec2::new(Fixed::from_pixels(-4), Fixed::ZERO),
                hitbox: Hitbox::new(-15, -105, 80, 70),
                damage: 50,
                lifetime_ticks: 20,
                active: true,
                hits_airborne: true,
                impact: ProjectileImpact {
                    hitstun: 10,
                    blockstun: 8,
                    pushback_hit: 10,
                    pushback_block: 8,
                    hitstop: 4,
                    meter_gain: 20,
                    strength: StrikeStrength::Special,
                },
            });
            resolver.resolve_hits(&mut snap);
            assert!(snap.events.is_empty(), "invulnerable frame blocks projectile");
            assert!(snap.projectiles[0].active, "projectile passes through invulnerable defender");
        }

        // 6. Dual-region simultaneous overlap produces ONE hit and ONE damage on both melee and projectile paths.
        let single_hit = melee_check(&p1_def, 0, true, Kind::AttackActive, startup, 0, true, Hitbox::new(-5, -95, 10, 10));
        let dual_hit = melee_check(&p1_def, 0, true, Kind::AttackActive, startup, 0, true, Hitbox::new(-15, -105, 80, 70));
        assert_eq!(dual_hit.0, 1, "melee dual-region overlap produces one Hit");
        assert_eq!(dual_hit.1, single_hit.1, "melee dual-region overlap deals single damage");
        {
            let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), p2_def.clone());
            let start_hp = snap.fighters[0].health;
            snap.fighters[0].position.x = Fixed::ZERO;
            snap.fighters[0].kind = Kind::AttackActive;
            snap.fighters[0].active_move_id = hp_id.clone();
            snap.fighters[0].state_tick = startup;
            snap.fighters[0].strike_spent = true;
            snap.projectiles.push(Projectile {
                id: 11,
                owner: PlayerSlot::P2,
                position: Vec2::ZERO,
                velocity: Vec2::new(Fixed::from_pixels(-4), Fixed::ZERO),
                hitbox: Hitbox::new(-15, -105, 80, 70),
                damage: 50,
                lifetime_ticks: 20,
                active: true,
                hits_airborne: true,
                impact: ProjectileImpact {
                    hitstun: 10,
                    blockstun: 8,
                    pushback_hit: 10,
                    pushback_block: 8,
                    hitstop: 4,
                    meter_gain: 20,
                    strength: StrikeStrength::Special,
                },
            });
            resolver.resolve_hits(&mut snap);
            assert_eq!(snap.events.iter().filter(|e| e.kind == GameEventKind::Hit).count(), 1, "projectile dual-region overlap produces one Hit");
            // Counter hit (+20%) on 50 damage = 60, applied once.
            assert_eq!(start_hp - snap.fighters[0].health, 60, "projectile dual-region deals single damage");
            assert!(!snap.projectiles[0].active);
        }

        // 7. Throws are restricted to legacy body selection: cannot grab extended wrist during whiff recovery.
        {
            let (mut resolver, mut snap) = make_resolver_and_snap(p1_def.clone(), p2_def.clone());
            snap.fighters[0].position.x = Fixed::ZERO;
            snap.fighters[0].facing_right = true;
            snap.fighters[0].kind = Kind::AttackRecovery;
            snap.fighters[0].active_move_id = hp_id.clone();
            snap.fighters[0].state_tick = startup + active;
            snap.fighters[0].attack_contact = false;

            // Place P2 so throw box overlaps the extended whiff wrist [60, 80], not P1's legacy body.
            let tb = throw_mv.frames.throw_boxes[0];
            snap.fighters[1].position.x = Fixed::from_pixels(70 + tb.x + tb.w);
            snap.fighters[1].facing_right = false;
            snap.fighters[1].kind = Kind::AttackActive;
            snap.fighters[1].active_move_id = throw_mv.id.clone();
            snap.fighters[1].state_tick = throw_mv.startup;

            resolver.resolve_hits(&mut snap);
            assert_eq!(
                snap.events.iter().filter(|e| e.kind == GameEventKind::ThrowHit).count(),
                0,
                "throw must not grab extended whiff wrist"
            );
        }

        // 8. Pushbox size and hit activity are never extended by hurtByTick/whiffByRecovery.
        let orig_def = load("kestrel");
        let rec_fighter = FighterState {
            kind: Kind::AttackRecovery,
            active_move_id: hp_id.clone(),
            state_tick: startup + active,
            ..Default::default()
        };
        assert_eq!(
            CollisionResolver::resolved_pushbox(&rec_fighter, &p1_def),
            CollisionResolver::resolved_pushbox(&rec_fighter, &orig_def),
            "pushbox unchanged"
        );
        assert!(
            CollisionResolver::resolved_attack_boxes(&rec_fighter, &p1_def).0.is_empty(),
            "hit activity never extended into recovery"
        );
    }
}

#[test]
fn wp8_five_corner_setups_use_every_shipped_stage_wall() {
    let root = ContentPaths::repo_root();
    let setups = [
        ("combo", 43),
        ("random string", 43),
        ("getup placement", 44),
        ("getup reposition", 44),
        ("blockstring", 44),
    ];
    let mut checked = 0;
    for stage in StageBoundsLoader::SHIPPED_STAGE_IDS {
        let (left, right) = StageBoundsLoader::play_bounds(stage, &root).unwrap();
        for id in SHIPPED_FIGHTER_IDS {
            for (name, gap) in setups {
                let mut r = Bout::mirror_with_bounds(id, 42, left, right);
                let pair = r.place_in_right_corner(gap);
                assert_eq!(
                    pair,
                    (right - 20 - 4 - gap, right - 20 - 4),
                    "{stage} {id} {name}"
                );
                assert_eq!(
                    right * PX - r.world_pushbox(1).right,
                    4 * PX,
                    "{stage} {id} {name}"
                );
                assert_eq!(r.p2().position.x.raw - r.p1().position.x.raw, gap * PX);

                let mut l = Bout::mirror_with_bounds(id, 42, left, right);
                let mirrored = l.place_in_left_corner(gap);
                assert_eq!(
                    mirrored,
                    (left + 20 + 4, left + 20 + 4 + gap),
                    "{stage} {id} {name}"
                );
                assert_eq!(
                    l.world_pushbox(0).left - left * PX,
                    4 * PX,
                    "{stage} {id} {name}"
                );
                assert_eq!(l.p2().position.x.raw - l.p1().position.x.raw, gap * PX);
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 4 * 8 * 5);

    // The loaded stage1 entry point uses the shipped walls.
    let kestrel = load("kestrel");
    let mut shipped = Bout::new(&kestrel, &kestrel, 42);
    assert_eq!((shipped.play_left_px, shipped.play_right_px), (-188, 188));
    assert_eq!(shipped.place_in_right_corner(43), (121, 164));
    assert_eq!(shipped.place_in_right_corner(44), (120, 164));
    assert_eq!(shipped.place_in_left_corner(43), (-164, -121));
    assert_eq!(shipped.place_in_left_corner(44), (-164, -120));
}

/// Sorted release evidence from the real simulation. Every distance is raw Q8.
fn wp8_release_evidence() -> serde_json::Value {
    use fight_core::{CollisionResolver, GuardLevel, HurtboxQueryKind, HurtboxSelector};
    use serde_json::json;
    use std::collections::BTreeMap;

    let root = ContentPaths::repo_root();
    let mut summaries = BTreeMap::new();
    let mut ticks: BTreeMap<(String, String, String, String, i32), serde_json::Value> =
        BTreeMap::new();
    let mut movement = BTreeMap::new();

    for stage in StageBoundsLoader::SHIPPED_STAGE_IDS {
        let (left, right) = StageBoundsLoader::play_bounds(stage, &root).unwrap();
        for id in SHIPPED_FIGHTER_IDS {
            let def = load(id);
            for facing_right in [true, false] {
                let side = if facing_right { 1 } else { -1 };
                let facing = if facing_right { "right" } else { "left" };
                let setup = |gap: i32| {
                    let mut b = Bout::with_bounds(&def, &def, gap, left, right);
                    b.place(-side * (gap / 2), side * (gap - gap / 2));
                    b.snap.fighters[0].facing_right = facing_right;
                    b.snap.fighters[1].facing_right = !facing_right;
                    b.snap.fighters[0].meter = MatchRules::METER_CAP;
                    b
                };

                // Neutral jump and forward walk evidence for each profile.
                let mut j = setup(120);
                let start = j.p1().position;
                let mut apex = 0;
                let mut landed = None;
                let mut airborne = false;
                for t in 1..=120 {
                    let input = if t == 1 {
                        InputFrame::new(
                            if facing_right { Direction::UpRight } else { Direction::UpLeft },
                            0,
                        )
                    } else {
                        NEUTRAL
                    };
                    j.step(input, NEUTRAL);
                    apex = apex.max(-j.p1().position.y.raw);
                    if j.p1().position.y.raw < 0 {
                        airborne = true;
                    } else if airborne {
                        landed = Some(t);
                        break;
                    }
                }
                assert!(landed.is_some(), "{id} {stage} {facing}: jump did not land");
                movement.insert(
                    (id.to_string(), facing.to_string(), stage.to_string()),
                    json!({
                        "fighter": id, "facing": facing, "stage": stage,
                        "forwardJumpTravelRaw": (j.p1().position.x.raw - start.x.raw) * side,
                        "forwardJumpApexRaw": apex,
                        "forwardJumpLandingTick": landed,
                    }),
                );

                for m in &def.moves {
                    let mut outcomes = BTreeMap::new();
                    for mode in ["hit", "block", "whiff"] {
                        let gap = if mode == "whiff" { 2 * (right - 24) } else { 44 };
                        let mut b = setup(gap);
                        FighterStateMachine::begin_attack(&mut b.snap.fighters[0], m);
                        let start_x = b.p1().position.x.raw;
                        let guard = if mode == "block" {
                            let d = match (m.guard_level == GuardLevel::Low, facing_right) {
                                (true, true) => Direction::DownRight,
                                (true, false) => Direction::DownLeft,
                                (false, true) => Direction::Right,
                                (false, false) => Direction::Left,
                            };
                            InputFrame::new(d, 0)
                        } else {
                            NEUTRAL
                        };
                        let mut first_active = None;
                        let mut last_active = None;
                        let mut recovery = None;
                        let mut contact = None;
                        let mut contact_kind = String::new();
                        let mut free_at: [Option<i32>; 2] = [None, None];
                        let mut apex = 0;
                        let mut launches = 0;
                        let mut slide = 0;
                        let mut min_wall = i32::MAX;
                        let mut min_gap = i32::MAX;
                        let mut vulnerable_reach: Option<i32> = None;
                        let mut end_tick = 0;
                        let limit = (m.startup + m.active + m.recovery + 180).max(240);

                        for t in 0..=limit {
                            let before = b.snap.fighters.clone();
                            if t > 0 {
                                b.step(NEUTRAL, guard);
                            }
                            end_tick = t;
                            let a = b.p1().clone();
                            let d = b.p2().clone();
                            let own = a.active_move_id == m.id
                                && FighterStateMachine::is_attack_state(a.kind);
                            if own {
                                match a.kind {
                                    Kind::AttackActive => {
                                        first_active.get_or_insert(t);
                                        last_active = Some(t);
                                    }
                                    Kind::AttackRecovery => {
                                        recovery.get_or_insert(t);
                                    }
                                    _ => {}
                                }
                            }
                            if t > 0 && contact.is_none() {
                                if let Some(e) = b.snap.events.iter().find(|e| {
                                    e.attacker == PlayerSlot::P1
                                        && matches!(
                                            e.kind,
                                            GameEventKind::Hit
                                                | GameEventKind::Block
                                                | GameEventKind::Chip
                                                | GameEventKind::ThrowHit
                                        )
                                }) {
                                    contact = Some(t);
                                    contact_kind = format!("{:?}", e.kind);
                                }
                            }
                            if d.launch_active
                                && (!before[1].launch_active || d.juggle_count > before[1].juggle_count)
                            {
                                launches += 1;
                            }
                            if t > 0 && before[1].pushback_remaining != 0 {
                                slide += (d.position.x.raw - before[1].position.x.raw) * side;
                            }
                            apex = apex.max(-a.position.y.raw).max(-d.position.y.raw);
                            let bodies = [0usize, 1].map(|i| {
                                let f = &b.snap.fighters[i];
                                BoxMath::world_box(
                                    f.position.x.raw,
                                    f.position.y.raw,
                                    CollisionResolver::resolved_pushbox(f, &def),
                                    f.facing_right,
                                )
                            });
                            let mut wall = i32::MAX;
                            for body in bodies {
                                wall = wall
                                    .min(body.left - left * PX)
                                    .min(right * PX - body.right);
                            }
                            assert!(wall >= 0, "{id} {} {stage} {facing}: body escaped", m.id);
                            min_wall = min_wall.min(wall);
                            let separation = if facing_right {
                                bodies[1].left - bodies[0].right
                            } else {
                                bodies[0].left - bodies[1].right
                            };
                            min_gap = min_gap.min(separation);
                            let reach = HurtboxSelector::select(
                                &a,
                                &def,
                                a.state_tick,
                                a.attack_contact,
                                HurtboxQueryKind::Strike,
                            )
                            .all()
                            .into_iter()
                            .filter(|h| h.w > 0 && h.h > 0)
                            .map(|h| if a.facing_right { h.x + h.w } else { -h.x })
                            .max();
                            if own {
                                if let Some(r) = reach {
                                    vulnerable_reach =
                                        Some(vulnerable_reach.map_or(r, |v| v.max(r)));
                                }
                            }
                            if mode == "whiff" && (own || t == 0) {
                                ticks.insert(
                                    (
                                        id.to_string(),
                                        m.id.clone(),
                                        facing.to_string(),
                                        stage.to_string(),
                                        t,
                                    ),
                                    json!({
                                        "fighter": id, "move": m.id, "facing": facing,
                                        "stage": stage, "tick": t,
                                        "state": format!("{:?}", a.kind),
                                        "moveTick": a.state_tick,
                                        "travelRaw": (a.position.x.raw - start_x) * side,
                                        "yRaw": a.position.y.raw,
                                        "wallClearanceRaw": wall,
                                        "pushboxGapRaw": separation,
                                        "vulnerableReachPx": reach,
                                    }),
                                );
                            }
                            if contact.is_some() && t > contact.unwrap() {
                                for (i, f) in [&a, &d].into_iter().enumerate() {
                                    if is_free(f) {
                                        free_at[i].get_or_insert(t);
                                    }
                                }
                            }
                            if t > 0
                                && !own
                                && is_free(&a)
                                && (is_free(&d) || contact.is_none() && t > m.startup + m.active + m.recovery + 60)
                                && d.pushback_remaining == 0
                            {
                                break;
                            }
                        }
                        if mode == "hit"
                            && m.input_kind == MoveInputKind::Normal
                            && m.guard_level != GuardLevel::ThrowAttack
                        {
                            assert_eq!(
                                contact, first_active,
                                "{id} {} {stage} {facing}: normal must connect on its first active tick",
                                m.id
                            );
                            assert!(contact.is_some());
                        }
                        if mode == "whiff" {
                            assert!(
                                contact.is_none(),
                                "{id} {} {stage} {facing}: whiff trial made contact",
                                m.id
                            );
                        }
                        let adv = match free_at {
                            [Some(a), Some(d)] => Some(d - a),
                            _ => None,
                        };
                        outcomes.insert(
                            mode,
                            json!({
                                "firstActive": first_active,
                                "lastActive": last_active,
                                "recovery": recovery,
                                "contactTick": contact,
                                "contact": contact_kind,
                                "advantage": adv,
                                "travelRaw": (b.p1().position.x.raw - start_x) * side,
                                "apexRaw": apex,
                                "defenderSlideRaw": slide,
                                "launchCount": launches,
                                "minWallClearanceRaw": min_wall,
                                "minPushboxGapRaw": min_gap,
                                "vulnerableReachPx": vulnerable_reach,
                                "endTick": end_tick,
                                "finalHash": format!("{:#018x}", StateHash::hash(&b.snap)),
                            }),
                        );
                    }
                    summaries.insert(
                        (id.to_string(), m.id.clone(), facing.to_string(), stage.to_string()),
                        json!({
                            "fighter": id, "move": m.id, "facing": facing, "stage": stage,
                            "migrated": m.frames.hurt_by_tick.is_some(),
                            "outcomes": outcomes,
                        }),
                    );
                }
            }
        }
    }
    json!({
        "schemaVersion": 1,
        "movement": movement.into_values().collect::<Vec<_>>(),
        "moves": summaries.into_values().collect::<Vec<_>>(),
        "ticks": ticks.into_values().collect::<Vec<_>>(),
    })
}

#[test]
fn wp8_sorted_release_evidence_report() {
    let report = wp8_release_evidence();
    let moves = report["moves"].as_array().unwrap();
    let expected: usize = SHIPPED_FIGHTER_IDS
        .iter()
        .map(|id| load(id).moves.len())
        .sum::<usize>()
        * 2
        * 4;
    assert_eq!(moves.len(), expected);
    let launches: i64 = moves
        .iter()
        .map(|m| m["outcomes"]["hit"]["launchCount"].as_i64().unwrap())
        .sum();
    assert!(launches > 0, "the shipped Kestrel launcher must launch");
    println!(
        "WP8-EVIDENCE move_rows={} tick_rows={} launch_count={launches}",
        moves.len(),
        report["ticks"].as_array().unwrap().len()
    );
    if let Some(path) = std::env::var_os("WP8_EVIDENCE_OUT") {
        let path = std::path::PathBuf::from(path);
        assert!(path.is_absolute() && !path.starts_with(ContentPaths::repo_root()));
        std::fs::write(path, serde_json::to_vec(&report).unwrap()).expect("write evidence");
    }
}

#[test]
fn polish_23_migrated_moves_preserve_invuln_throws_whiff_and_mirroring() {
    use fight_core::{HurtboxQueryKind, HurtboxSelector, MovePhaseMath};

    let mut total_moves = 0usize;
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        let mut legacy_def = def.clone();
        for m in &mut legacy_def.moves {
            m.frames.hurt_by_tick = None;
            m.frames.whiff_by_recovery = None;
        }

        total_moves += def.moves.len();
        for m in &def.moves {
            let hurt_by_tick = m
                .frames
                .hurt_by_tick
                .as_deref()
                .unwrap_or_else(|| panic!("{id}/{} missing hurt_by_tick", m.id));
            let whiff_by_recovery = m
                .frames
                .whiff_by_recovery
                .as_deref()
                .unwrap_or_else(|| panic!("{id}/{} missing whiff_by_recovery", m.id));

            for b in hurt_by_tick
                .iter()
                .flatten()
                .flat_map(|boxes| boxes.iter().copied())
                .chain(
                    whiff_by_recovery
                        .iter()
                        .flat_map(|boxes| boxes.iter().copied()),
                )
            {
                assert_eq!(
                    BoxMath::world_box(0, 0, b, false),
                    BoxMath::world_box(0, 0, Hitbox::new(-b.x - b.w, b.y, b.w, b.h), true),
                    "{id}/{} mirroring mismatch for {b:?}",
                    m.id
                );
            }

            let total_frames = MovePhaseMath::total_frames(m);
            for t in 0..total_frames {
                let phase = MovePhaseMath::attack_phase(t, m).unwrap_or_else(|| {
                    panic!("{id}/{} tick {t} out of attack phase range", m.id)
                });
                let kind = MovePhaseMath::attack_kind(phase);
                let state = FighterState {
                    kind,
                    active_move_id: m.id.clone(),
                    state_tick: t,
                    facing_right: true,
                    ..Default::default()
                };

                assert_eq!(
                    HurtboxSelector::select(&state, &def, t, false, HurtboxQueryKind::Throw).all(),
                    HurtboxSelector::select(&state, &legacy_def, t, false, HurtboxQueryKind::Throw)
                        .all(),
                    "{id}/{} tick {t} throw hurtbox diverged from legacy",
                    m.id
                );

                let strike_whiff =
                    HurtboxSelector::select(&state, &def, t, false, HurtboxQueryKind::Strike);
                let strike_contact =
                    HurtboxSelector::select(&state, &def, t, true, HurtboxQueryKind::Strike);

                if m.invulnerable_frames.contains(&t) {
                    assert!(
                        strike_whiff.explicitly_invulnerable && strike_whiff.all().is_empty(),
                        "{id}/{} tick {t} must be explicitly invulnerable on whiff strike query",
                        m.id
                    );
                    assert!(
                        strike_contact.explicitly_invulnerable && strike_contact.all().is_empty(),
                        "{id}/{} tick {t} must be explicitly invulnerable on contact strike query",
                        m.id
                    );
                }

                assert!(
                    strike_contact.whiff_extras.is_empty(),
                    "{id}/{} tick {t} must not expose whiff_extras after attack_contact",
                    m.id
                );
                if t < m.startup + m.active {
                    assert!(
                        strike_whiff.whiff_extras.is_empty(),
                        "{id}/{} tick {t} must not expose whiff_extras before recovery",
                        m.id
                    );
                }
            }
        }
    }
    assert_eq!(total_moves, 83, "expected 83 shipped moves across 8 fighters");

    for (fighter_id, move_id, invuln_range) in [
        ("bruno", "super_anvil", 0..=5),
        ("kuroi", "sp_ghostwire_lk", 1..=3),
        ("kuroi", "sp_ghostwire_hk", 1..=3),
        ("vesper", "sp_hollow_lk", 2..=6),
        ("vesper", "sp_hollow_hk", 2..=6),
    ] {
        let def = load(fighter_id);
        let m = def
            .moves
            .iter()
            .find(|m| m.id == move_id)
            .unwrap_or_else(|| panic!("{fighter_id}/{move_id} not found"));
        for t in invuln_range {
            assert!(
                m.invulnerable_frames.contains(&t),
                "{fighter_id}/{move_id} missing invulnerable frame {t}"
            );
            let phase = MovePhaseMath::attack_phase(t, m).unwrap_or_else(|| {
                panic!("{fighter_id}/{move_id} invuln tick {t} out of attack phase range")
            });
            let state = FighterState {
                kind: MovePhaseMath::attack_kind(phase),
                active_move_id: m.id.clone(),
                state_tick: t,
                facing_right: true,
                ..Default::default()
            };
            let sel = HurtboxSelector::select(&state, &def, t, false, HurtboxQueryKind::Strike);
            assert!(
                sel.explicitly_invulnerable && sel.all().is_empty(),
                "{fighter_id}/{move_id} tick {t} strike query must be invulnerable"
            );
        }
    }
}

#[test]
fn polish_fix1_recovery_hurt_regions_are_head_and_torso_for_all_83_moves() {
    let mut moves = 0usize;
    let mut authored = 0usize;
    for id in SHIPPED_FIGHTER_IDS {
        let def = load(id);
        for m in &def.moves {
            moves += 1;
            let hurt = m.frames.hurt_by_tick.as_deref().unwrap_or_else(|| panic!("{id}/{} missing hurt_by_tick", m.id));
            let whiff = m.frames.whiff_by_recovery.as_deref().unwrap_or_else(|| panic!("{id}/{} missing whiff_by_recovery", m.id));
            let start = (m.startup + m.active) as usize;
            let end = start + m.recovery as usize;
            for t in start..end {
                let Some(regions) = hurt.get(t).and_then(|e| e.as_ref()) else { continue };
                authored += 1;
                assert_eq!(regions.len(), 2, "{id}/{} recovery tick {t} must have exactly two regions", m.id);
                let r = t - start;
                if let Some(extras) = whiff.get(r) {
                    for extra in extras {
                        assert!(!regions.contains(extra), "{id}/{} tick {t} whiff box repeats a hurtByTick box", m.id);
                    }
                }
            }
        }
    }
    assert_eq!(moves, 83);
    assert!(authored > 0);
}
