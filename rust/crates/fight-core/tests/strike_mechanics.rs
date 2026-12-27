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
        let mut legacy = Bout::mirror("kestrel", 50);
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
    let mut leg = Bout::mirror("kestrel", 44);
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
            MoveHit { active_frame: 0, damage: 30, hitstun: 14, blockstun: 10, hitstop: 6 },
            MoveHit { active_frame: 1, damage: 60, hitstun: 18, blockstun: 14, hitstop: 10 },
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

    let mut probe = Bout::mirror("kestrel", 44);
    probe.place_in_right_corner(44);
    probe.step(press(HP), NEUTRAL);
    let ticks_to_contact =
        probe.until(NEUTRAL, NEUTRAL, "hp contact", |s| s.rules.hitstop_remaining > 0);
    assert!(ticks_to_contact >= 1);

    let mut bout = Bout::mirror("kestrel", 44);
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
