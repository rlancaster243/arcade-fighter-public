//! Engine-free UI state: the Update -> PostUpdate bridge, bar smoothing, the combo counter, and
//! the center-banner sequencer. All timing is fed in as `dt`, so nothing here touches a clock.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use app_logic::{MatchMode, MenuScreen, MenuShellState};
use bevy::prelude::Resource;
use fight_core::MatchRules;
use render_api::{HudRenderState, RenderSnapshot, RoundRenderState, SparkKind};

// ---------------------------------------------------------------------------------------------
// Bridge
// ---------------------------------------------------------------------------------------------

/// One fighter's slice of a `HudFrame`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SideFrame {
    pub fighter_id: String,
    /// In hitstun or being thrown, i.e. a combo on this fighter is still alive.
    pub reeling: bool,
    pub super_active: bool,
    /// Clean-hit sparks taken in this snapshot.
    pub hits_taken: u32,
    pub blocked: bool,
}

/// The parts of a `RenderSnapshot` the HUD needs, without pose or projectile payloads.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HudFrame {
    pub tick: i32,
    /// Upcoming ticks on which the round clock stands still.
    pub hitstop: i32,
    pub stage_id: String,
    pub hud: HudRenderState,
    pub round: RoundRenderState,
    pub sides: [SideFrame; 2],
}

impl HudFrame {
    pub fn from_snapshot(snap: &RenderSnapshot) -> Self {
        let side = |slot: usize| {
            let fighter = snap.fighters.get(slot);
            let sparks = |kind| {
                snap.sparks
                    .iter()
                    .filter(|s| s.kind == kind && usize::from(s.defender_slot) == slot)
                    .count()
            };
            SideFrame {
                fighter_id: fighter.map(|f| f.fighter_id.clone()).unwrap_or_default(),
                reeling: fighter.is_some_and(|f| {
                    f.pose_key.starts_with("hit_") || f.pose_key.starts_with("thrown_")
                }),
                super_active: fighter.is_some_and(|f| f.active_move_id.contains("super")),
                // One spark is one landed hit. `streak_count` is only the spark's ray count.
                hits_taken: sparks(SparkKind::Hit) as u32,
                blocked: sparks(SparkKind::Block) > 0,
            }
        };
        Self {
            tick: snap.tick,
            hitstop: snap.hitstop_remaining,
            stage_id: snap.stage_id.clone(),
            hud: snap.hud,
            round: snap.round,
            sides: [side(0), side(1)],
        }
    }

    pub fn health(&self, side: usize) -> i32 {
        [self.hud.p1_health, self.hud.p2_health][side]
    }

    pub fn health_cap(&self, side: usize) -> i32 {
        [self.hud.p1_health_cap, self.hud.p2_health_cap][side]
    }

    pub fn trail(&self, side: usize) -> i32 {
        [self.hud.p1_damage_trail, self.hud.p2_damage_trail][side]
    }

    pub fn meter(&self, side: usize) -> i32 {
        [self.hud.p1_meter, self.hud.p2_meter][side]
    }

    pub fn wins(&self, side: usize) -> i32 {
        [self.round.p1_rounds_won, self.round.p2_rounds_won][side]
    }
}

/// Latest menu + match view published by `update_ui_overlay` (Update) for the PostUpdate systems.
#[derive(Debug)]
pub struct UiBridgeState {
    pub menu: Option<MenuShellState>,
    pub frame: Option<HudFrame>,
}

static BRIDGE: Mutex<UiBridgeState> = Mutex::new(UiBridgeState {
    menu: None,
    frame: None,
});

pub fn bridge() -> MutexGuard<'static, UiBridgeState> {
    // The payload is plain data, so a panic elsewhere cannot leave it logically broken.
    BRIDGE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn publish(menu: &MenuShellState, snapshot: Option<&RenderSnapshot>) {
    let mut b = bridge();
    if b.menu.as_ref() != Some(menu) {
        b.menu = Some(menu.clone());
    }
    b.frame = snapshot.map(HudFrame::from_snapshot);
}

// ---------------------------------------------------------------------------------------------
// Bars
// ---------------------------------------------------------------------------------------------

pub fn ratio(cur: i32, cap: i32) -> f32 {
    if cap <= 0 {
        0.0
    } else {
        (cur as f32 / cap as f32).clamp(0.0, 1.0)
    }
}

/// Frame-rate independent exponential approach.
fn approach(current: f32, target: f32, rate: f32, dt: f32) -> f32 {
    let next = target + (current - target) * (-rate * dt).exp();
    if (next - target).abs() < 0.0005 {
        target
    } else {
        next
    }
}

/// Displayed bar fractions (0..=1), eased toward the simulation's values.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BarMotion {
    pub health: f32,
    pub trail: f32,
    pub meter: f32,
}

impl BarMotion {
    fn targets(frame: &HudFrame, side: usize) -> Self {
        let cap = frame.health_cap(side);
        Self {
            health: ratio(frame.health(side), cap),
            trail: ratio(frame.trail(side), cap),
            meter: ratio(frame.meter(side), frame.hud.meter_cap),
        }
    }

    fn ease(&mut self, target: Self, dt: f32) {
        self.health = approach(self.health, target.health, 26.0, dt);
        self.trail = approach(self.trail, target.trail, 9.0, dt).max(self.health);
        self.meter = approach(self.meter, target.meter, 14.0, dt);
    }
}

// ---------------------------------------------------------------------------------------------
// Combo counter
// ---------------------------------------------------------------------------------------------

/// What happened to one defender in one new simulation snapshot.
#[derive(Debug, Clone, Copy, Default)]
pub struct HitSample {
    pub hits: u32,
    pub health_lost: i32,
    pub blocked: bool,
    pub reeling: bool,
    pub super_move: bool,
}

/// Counts hits landed on one defender while they never leave hitstun, then holds and fades.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ComboTracker {
    count: u32,
    damage: i32,
    used_super: bool,
    /// Further hits extend this combo instead of starting a new one.
    open: bool,
    since_hit: f32,
}

impl ComboTracker {
    pub const HOLD: f32 = 1.1;
    pub const FADE: f32 = 0.35;

    pub fn observe(&mut self, s: HitSample) {
        // Throws emit no spark and slow frames can skip a snapshot, so an unexplained health drop
        // counts as one hit. Chip damage arrives with a block spark and is not a hit.
        let landed = match s.hits {
            0 if s.health_lost > 0 && !s.blocked => 1,
            n => n,
        };
        if landed == 0 {
            if !s.reeling {
                self.open = false;
            }
            return;
        }
        if !self.open {
            *self = Self {
                open: true,
                ..Self::default()
            };
        }
        self.count += landed;
        self.damage += s.health_lost.max(0);
        self.used_super |= s.super_move;
        self.since_hit = 0.0;
    }

    /// Ends the combo without hiding it: it keeps its normal hold and fade, and the next hit starts
    /// a new count.
    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn advance(&mut self, dt: f32) {
        if self.count == 0 {
            return;
        }
        self.since_hit += dt;
        if self.since_hit >= Self::HOLD + Self::FADE {
            *self = Self::default();
        }
    }

    /// Callout text, only once there is an actual combo (2+ hits).
    pub fn label(&self) -> Option<String> {
        (self.count >= 2).then(|| {
            let suffix = if self.used_super { " SUPER!" } else { "" };
            format!("{} HIT!{suffix}", self.count)
        })
    }

    pub fn damage(&self) -> i32 {
        self.damage
    }

    pub fn alpha(&self) -> f32 {
        (1.0 - (self.since_hit - Self::HOLD) / Self::FADE).clamp(0.0, 1.0)
    }

    /// Scale pop that restarts on every hit.
    pub fn scale(&self) -> f32 {
        1.0 + 0.45 * (1.0 - self.since_hit / 0.16).clamp(0.0, 1.0)
    }
}

// ---------------------------------------------------------------------------------------------
// Center banner
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerCue {
    Round(i32),
    FinalRound,
    /// `opening` is true for the match intro, false between rounds.
    Fight {
        opening: bool,
    },
    Ko,
    DoubleKo,
    TimeOver,
    RoundWins(u8),
    RoundDraw,
    Wins(u8),
    Draw,
}

impl BannerCue {
    pub fn text(self) -> String {
        match self {
            Self::Round(n) => format!("ROUND {n}"),
            Self::FinalRound => "FINAL ROUND".into(),
            Self::Fight { .. } => "FIGHT!".into(),
            Self::Ko => "K.O.".into(),
            Self::DoubleKo => "DOUBLE K.O.".into(),
            Self::TimeOver => "TIME OVER".into(),
            Self::RoundWins(slot) => format!("P{} WINS ROUND", slot + 1),
            Self::RoundDraw => "ROUND DRAW".into(),
            Self::Wins(slot) => format!("P{} WINS!", slot + 1),
            Self::Draw => "DRAW GAME".into(),
        }
    }

    /// Seconds on screen. The fighters are live behind every banner, so cues stay brief: 1.0s for
    /// the match intro, <= 2.0s for a whole round transition. Match verdicts stay up until the
    /// match view is left.
    pub fn duration(self) -> f32 {
        match self {
            Self::Round(1) => 0.80,
            Self::Round(_) | Self::FinalRound => 0.40,
            Self::Fight { opening: true } => 0.70,
            Self::Fight { opening: false } => 0.30,
            Self::Ko | Self::DoubleKo | Self::TimeOver => 0.40,
            Self::RoundWins(_) | Self::RoundDraw => 0.85,
            Self::Wins(_) | Self::Draw => f32::INFINITY,
        }
    }

    /// Slam-in scale with a small settle, then a slight grow on the way out.
    pub fn scale(self, age: f32) -> f32 {
        const SLAM: f32 = 0.16;
        if age < SLAM {
            let t = age / SLAM;
            return 1.9 + (0.95 - 1.9) * t * t;
        }
        let settle = 0.95 + 0.05 * ((age - SLAM) / 0.08).clamp(0.0, 1.0);
        settle + 0.12 * self.exit(age)
    }

    pub fn alpha(self, age: f32) -> f32 {
        (age / 0.08).clamp(0.0, 1.0) * (1.0 - self.exit(age))
    }

    /// Horizontal ribbon opening, 0..=1.
    pub fn ribbon(self, age: f32) -> f32 {
        let t = (age / 0.14).clamp(0.0, 1.0);
        1.0 - (1.0 - t) * (1.0 - t)
    }

    fn exit(self, age: f32) -> f32 {
        const OUT: f32 = 0.16;
        (1.0 - (self.duration() - age) / OUT).clamp(0.0, 1.0)
    }
}

/// Turns round-state edges into a timed queue of banner cues.
///
/// The simulation starts the next round on the same tick the previous one ends, so a non-final
/// round never shows `round_over`; its end is only visible as a `round_number` step.
#[derive(Debug, Clone, Default)]
pub struct BannerDirector {
    queue: VecDeque<BannerCue>,
    age: f32,
    last: Option<LastFrame>,
    /// Round-clock ticks elapsed since the clock entered its displayed second.
    second_ticks: i32,
    /// Whether each fighter's health was seen at zero during the current round.
    saw_zero_health: [bool; 2],
}

#[derive(Debug, Clone, Copy)]
struct LastFrame {
    tick: i32,
    hitstop: i32,
    timer_seconds: i32,
    round: RoundRenderState,
}

impl LastFrame {
    /// Ticks the round clock ran between this frame and `tick`; it stands still during hitstop.
    fn clock_ticks_until(&self, tick: i32) -> i32 {
        let elapsed = (tick - self.tick).max(0);
        elapsed - self.hitstop.clamp(0, elapsed)
    }
}

impl BannerDirector {
    const TICKS_PER_SECOND: i32 = 60;
    /// Clock ticks into the final second from which a round end counts as a timeout.
    const TIMEOUT_TICKS: i32 = 58;

    pub fn current(&self) -> Option<(BannerCue, f32)> {
        self.queue.front().map(|&cue| (cue, self.age))
    }

    pub fn start_match(&mut self, frame: &HudFrame) {
        self.play([
            Self::round_cue(&frame.round),
            BannerCue::Fight { opening: true },
        ]);
        self.remember(frame);
    }

    pub fn observe(&mut self, frame: &HudFrame) {
        if let Some(last) = self.last {
            let now = &frame.round;
            if now.match_over && !last.round.match_over {
                // The final round is never reset, so its last health values are still visible.
                let down = [0, 1].map(|s| self.saw_zero_health[s] || frame.health(s) <= 0);
                let finish = match down {
                    [true, true] => BannerCue::DoubleKo,
                    [false, false] => BannerCue::TimeOver,
                    _ => BannerCue::Ko,
                };
                let verdict = now.winner_slot.map_or(BannerCue::Draw, BannerCue::Wins);
                self.play([finish, verdict]);
            } else if now.round_number > last.round.round_number {
                let finish = self.round_finish(&last, frame);
                let p1_delta = now.p1_rounds_won.saturating_sub(last.round.p1_rounds_won);
                let p2_delta = now.p2_rounds_won.saturating_sub(last.round.p2_rounds_won);
                let round_verdict = match (p1_delta, p2_delta) {
                    (1, 0) => BannerCue::RoundWins(0),
                    (0, 1) => BannerCue::RoundWins(1),
                    _ => BannerCue::RoundDraw,
                };
                self.play([
                    finish,
                    round_verdict,
                    Self::round_cue(now),
                    BannerCue::Fight { opening: false },
                ]);
            }
        }
        self.remember(frame);
    }

    /// How the round before `frame` ended. `frame` already shows the next round's full health, so
    /// this works from what was seen earlier plus the hits that landed on the final tick.
    fn round_finish(&self, last: &LastFrame, frame: &HudFrame) -> BannerCue {
        match self.saw_zero_health {
            [true, true] => return BannerCue::DoubleKo,
            [false, false] => {}
            _ => return BannerCue::Ko,
        }
        let hit_on_final_tick = frame.sides.iter().any(|s| s.hits_taken > 0);
        let timed_out = !hit_on_final_tick
            && last.timer_seconds == 1
            && self.second_ticks + last.clock_ticks_until(frame.tick) >= Self::TIMEOUT_TICKS;
        let wins = |r: &RoundRenderState| (r.p1_rounds_won, r.p2_rounds_won);
        if timed_out {
            BannerCue::TimeOver
        } else if wins(&frame.round) == wins(&last.round) {
            BannerCue::DoubleKo
        } else {
            BannerCue::Ko
        }
    }

    pub fn advance(&mut self, dt: f32) {
        self.age += dt;
        while let Some(cue) = self.queue.front() {
            let duration = cue.duration();
            if self.age < duration {
                return;
            }
            self.age -= duration;
            self.queue.pop_front();
        }
        self.age = 0.0;
    }

    fn play<const N: usize>(&mut self, cues: [BannerCue; N]) {
        self.queue = cues.into();
        self.age = 0.0;
    }

    fn remember(&mut self, frame: &HudFrame) {
        let same_round = self
            .last
            .filter(|l| l.round.round_number == frame.round.round_number);
        if same_round.is_none() {
            self.saw_zero_health = [false; 2];
        }
        for (side, saw) in self.saw_zero_health.iter_mut().enumerate() {
            *saw |= frame.health(side) <= 0;
        }
        // Followed through every second, so a slow frame that first sees the final second late
        // still knows how much of it has gone by.
        self.second_ticks = same_round.map_or(0, |last| {
            let ran = last.clock_ticks_until(frame.tick);
            let seconds = last.timer_seconds - frame.hud.timer_seconds;
            let ticks = self.second_ticks + ran - seconds * Self::TICKS_PER_SECOND;
            if seconds > 0 {
                // The step happened within these `ran` ticks, which also corrects any drift.
                ticks.clamp(0, (ran - 1).max(0))
            } else {
                ticks
            }
        });
        self.last = Some(LastFrame {
            tick: frame.tick,
            hitstop: frame.hitstop,
            timer_seconds: frame.hud.timer_seconds,
            round: frame.round,
        });
    }

    fn round_cue(round: &RoundRenderState) -> BannerCue {
        let match_point = MatchRules::ROUNDS_TO_WIN - 1;
        if (round.p1_rounds_won == match_point && round.p2_rounds_won == match_point)
            || round.round_number >= MatchRules::MAX_ROUNDS
        {
            BannerCue::FinalRound
        } else {
            BannerCue::Round(round.round_number)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Aggregate
// ---------------------------------------------------------------------------------------------

/// Everything the PostUpdate UI systems render from.
#[derive(Resource, Default)]
pub struct ArcadeUiState {
    pub menu: MenuShellState,
    pub frame: Option<HudFrame>,
    pub bars: [BarMotion; 2],
    /// Indexed by attacker: `combos[0]` is P1's combo on P2.
    pub combos: [ComboTracker; 2],
    pub banner: BannerDirector,
    was_in_match: bool,
}

impl ArcadeUiState {
    pub fn advance(&mut self, menu: &MenuShellState, frame: Option<&HudFrame>, dt: f32) {
        if self.menu != *menu {
            self.menu = menu.clone();
        }
        let fighting = matches!(menu.screen, MenuScreen::InMatch(_));
        let paused = matches!(menu.screen, MenuScreen::MatchPaused(_));
        let in_match_view = fighting || paused || matches!(menu.screen, MenuScreen::Result(_));

        let Some(frame) = frame else {
            self.frame = None;
            return;
        };

        let restarted = self.frame.as_ref().is_some_and(|f| frame.tick < f.tick);
        let entered = fighting && !self.was_in_match;
        self.was_in_match = fighting || paused;

        if entered || restarted || self.frame.is_none() {
            self.bars = [0, 1].map(|s| BarMotion::targets(frame, s));
            self.combos = Default::default();
            self.banner = BannerDirector::default();
            // Abandoning a match from pause and re-entering resumes it mid-round; no intro then.
            if fighting && frame.tick <= 30 {
                self.banner.start_match(frame);
            }
        } else if let Some(prev) = self.frame.take()
            && in_match_view
            && frame.tick != prev.tick
        {
            self.observe_step(&prev, frame);
        }

        if !paused {
            let finished = matches!(menu.screen, MenuScreen::Result(_));
            for (side, bar) in self.bars.iter_mut().enumerate() {
                let mut target = BarMotion::targets(frame, side);
                if finished {
                    // The simulation has stopped, so its trail value never catches up by itself.
                    target.trail = target.health;
                }
                bar.ease(target, dt);
            }
            for combo in &mut self.combos {
                combo.advance(dt);
            }
            self.banner.advance(dt);
        }
        self.frame = Some(frame.clone());
    }

    fn observe_step(&mut self, prev: &HudFrame, frame: &HudFrame) {
        self.banner.observe(frame);
        let new_round = frame.round.round_number != prev.round.round_number;
        for attacker in 0..2 {
            let defender = 1 - attacker;
            let d = &frame.sides[defender];
            if new_round {
                // Sparks here are the finishing blow; health has already been refilled, so it took
                // whatever was left. The finished combo then holds and fades like any other.
                if d.hits_taken > 0 {
                    self.combos[attacker].observe(HitSample {
                        hits: d.hits_taken,
                        health_lost: prev.health(defender),
                        super_move: prev.sides[attacker].super_active,
                        ..Default::default()
                    });
                }
                self.combos[attacker].close();
                continue;
            }
            self.combos[attacker].observe(HitSample {
                hits: d.hits_taken,
                health_lost: prev.health(defender) - frame.health(defender),
                blocked: d.blocked,
                reeling: d.reeling,
                super_move: frame.sides[attacker].super_active,
            });
        }
    }

    /// Every menu that takes input is visible, including the result modal during the K.O. beat.
    pub fn menu_revealed(&self) -> bool {
        !matches!(self.menu.screen, MenuScreen::InMatch(_))
    }
}

/// Whether the P2 slot is CPU-controlled on the current screen.
pub fn p2_is_cpu(menu: &MenuShellState) -> bool {
    match &menu.screen {
        MenuScreen::InMatch(s) | MenuScreen::MatchPaused(s) | MenuScreen::RematchPrompt(s) => {
            s.mode == MatchMode::Arcade
        }
        MenuScreen::Result(r) => r.setup.mode == MatchMode::Arcade,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use app_logic::RenderSnapshotBuilder;
    use fight_core::{
        GameEvent, GameEventKind, MatchDirecting, MatchDirector, PlayerSlot, SimulationBootstrap,
    };

    use super::*;

    const OPENING_FIGHT: BannerCue = BannerCue::Fight { opening: true };
    const NEXT_FIGHT: BannerCue = BannerCue::Fight { opening: false };

    fn hit(health_lost: i32) -> HitSample {
        HitSample {
            hits: 1,
            health_lost,
            reeling: true,
            ..Default::default()
        }
    }

    fn stun() -> HitSample {
        HitSample {
            reeling: true,
            ..Default::default()
        }
    }

    #[test]
    fn combo_counts_hits_while_defender_reels() {
        let mut c = ComboTracker::default();
        c.observe(hit(70));
        assert_eq!(c.label(), None, "a single hit is not a combo");
        c.observe(stun());
        c.observe(hit(70));
        assert_eq!(c.label().as_deref(), Some("2 HIT!"));
        c.observe(HitSample {
            super_move: true,
            ..hit(100)
        });
        assert_eq!(c.label().as_deref(), Some("3 HIT! SUPER!"));
        assert_eq!(c.damage(), 240);
    }

    #[test]
    fn combo_drops_when_defender_recovers_but_stays_displayed() {
        let mut c = ComboTracker::default();
        c.observe(hit(50));
        c.observe(hit(50));
        c.observe(HitSample::default());
        assert_eq!(c.label().as_deref(), Some("2 HIT!"));
        c.observe(hit(50));
        assert_eq!(c.label(), None, "the next hit starts over at one");
    }

    #[test]
    fn combo_counts_sparkless_damage_but_not_chip() {
        let mut c = ComboTracker::default();
        c.observe(hit(50));
        c.observe(HitSample {
            hits: 0,
            ..hit(120)
        });
        assert_eq!(c.label().as_deref(), Some("2 HIT!"));
        c.observe(HitSample {
            health_lost: 8,
            blocked: true,
            reeling: true,
            ..Default::default()
        });
        assert_eq!(c.label().as_deref(), Some("2 HIT!"));
    }

    #[test]
    fn combo_holds_fades_then_clears() {
        let mut c = ComboTracker::default();
        c.observe(hit(1));
        c.observe(hit(1));
        assert!(c.scale() > 1.3);
        c.advance(ComboTracker::HOLD);
        assert!(c.alpha() > 0.99);
        c.advance(ComboTracker::FADE * 0.5);
        assert!((0.3..0.7).contains(&c.alpha()));
        c.advance(ComboTracker::FADE);
        assert_eq!(c, ComboTracker::default());
    }

    pub fn frame(tick: i32, round: i32, wins: (i32, i32)) -> HudFrame {
        HudFrame {
            tick,
            hud: HudRenderState {
                p1_health: 1000,
                p2_health: 1000,
                p1_health_cap: 1000,
                p2_health_cap: 1000,
                p1_damage_trail: 1000,
                p2_damage_trail: 1000,
                meter_cap: 1000,
                timer_seconds: 99,
                ..Default::default()
            },
            round: RoundRenderState {
                round_number: round,
                p1_rounds_won: wins.0,
                p2_rounds_won: wins.1,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Plays the queue out, returning every cue in order. Verdicts never expire.
    fn drain(b: &mut BannerDirector) -> Vec<BannerCue> {
        let mut seen = Vec::new();
        for _ in 0..600 {
            let Some((cue, _)) = b.current() else { break };
            if seen.last() != Some(&cue) {
                seen.push(cue);
            }
            b.advance(1.0 / 60.0);
        }
        seen
    }

    #[test]
    fn banner_plays_round_one_then_fight_then_clears() {
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 1, (0, 0)));
        assert_eq!(drain(&mut b), [BannerCue::Round(1), OPENING_FIGHT]);
        assert!(b.current().is_none());
    }

    #[test]
    fn banner_sequences_ko_into_next_and_final_round() {
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 1, (0, 0)));
        b.observe(&frame(900, 2, (1, 0)));
        assert_eq!(
            drain(&mut b),
            [
                BannerCue::Ko,
                BannerCue::RoundWins(0),
                BannerCue::Round(2),
                NEXT_FIGHT,
            ]
        );
        b.observe(&frame(1800, 3, (1, 1)));
        assert_eq!(
            drain(&mut b),
            [
                BannerCue::Ko,
                BannerCue::RoundWins(1),
                BannerCue::FinalRound,
                NEXT_FIGHT,
            ]
        );
    }

    #[test]
    fn banner_detects_double_ko_and_time_over_between_rounds() {
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 1, (0, 0)));
        b.observe(&frame(900, 2, (0, 0)));
        assert_eq!(b.current().unwrap().0, BannerCue::DoubleKo);

        let mut late = frame(6000, 2, (0, 0));
        late.hud.timer_seconds = 1;
        b.observe(&late);
        late.tick = 6059;
        b.observe(&late);
        b.observe(&frame(6060, 3, (1, 0)));
        assert_eq!(b.current().unwrap().0, BannerCue::TimeOver);
    }

    /// K.O. at zero health on `timer == 1`, then hitstop carries the tick count past 58 before the
    /// round changes.
    #[test]
    fn late_ko_during_hitstop_is_not_time_over() {
        for (p1, p2, wins, expected) in [
            (1000, 0, (1, 0), BannerCue::Ko),
            (0, 1000, (0, 1), BannerCue::Ko),
            (0, 0, (0, 0), BannerCue::DoubleKo),
        ] {
            let mut b = BannerDirector::default();
            b.start_match(&frame(0, 1, (0, 0)));
            let mut late = frame(5880, 1, (0, 0));
            late.hud.timer_seconds = 1;
            b.observe(&late);
            late.tick = 5930;
            late.hud.p1_health = p1;
            late.hud.p2_health = p2;
            b.observe(&late);
            for tick in 5931..=5945 {
                late.tick = tick;
                b.observe(&late);
            }
            b.observe(&frame(5946, 2, wins));
            assert_eq!(b.current().unwrap().0, expected);

            // The latch belongs to that round only: the next one can still time out.
            let mut late = frame(11_900, 2, wins);
            late.hud.timer_seconds = 1;
            b.observe(&late);
            b.observe(&frame(11_960, 3, (1, 1)));
            assert_eq!(b.current().unwrap().0, BannerCue::TimeOver);
        }
    }

    /// Runs the real round rules through the final second, with 20 ticks of hitstop from an
    /// earlier hit, and returns the banner shown when the round changes.
    fn finish_in_final_second(lethal_clock_tick: Option<i32>, spark: bool) -> BannerCue {
        let mut sim = SimulationBootstrap::greybox_match(7);
        let mut director = MatchDirector::default();
        let mut builder = RenderSnapshotBuilder::new();
        let mut b = BannerDirector::default();
        sim.rules.round_tick = MatchRules::ROUND_TICK_LIMIT - 70;
        sim.fighters[1].health = 300;
        let mut stopped = false;
        for _ in 0..200 {
            sim.events.clear();
            let left = MatchRules::ROUND_TICK_LIMIT - sim.rules.round_tick;
            if left == 40 && !stopped {
                sim.rules.hitstop_remaining = 20;
                stopped = true;
            }
            if lethal_clock_tick == Some(left) {
                sim.fighters[1].health = 0;
                if spark {
                    sim.events.push(GameEvent {
                        kind: GameEventKind::Hit,
                        tick: sim.tick,
                        attacker: PlayerSlot::P1,
                        defender: PlayerSlot::P2,
                        move_id: String::new(),
                        damage: 300,
                    });
                }
            }
            director.apply_rules(&mut sim);
            let snap = builder.build(&sim, "stage1", 1.0 / 60.0);
            b.observe(&HudFrame::from_snapshot(&snap));
            if sim.rules.round_number == 2 {
                assert!(
                    sim.fighters[1].health > 0,
                    "health is refilled on the same tick"
                );
                return b.current().unwrap().0;
            }
        }
        panic!("round never ended");
    }

    #[test]
    fn real_round_rules_label_late_finishes_correctly() {
        // A throw (no spark) with 10 clock ticks left, 70 snapshot ticks into the final second.
        assert_eq!(finish_in_final_second(Some(10), false), BannerCue::Ko);
        // A hit on the very last clock ticks.
        assert_eq!(finish_in_final_second(Some(2), true), BannerCue::Ko);
        assert_eq!(finish_in_final_second(Some(1), true), BannerCue::Ko);
        assert_eq!(finish_in_final_second(None, false), BannerCue::TimeOver);
    }

    /// A slow frame hides the start of the final second; the real rules then time the round out, or
    /// a sparkless throw ends it early.
    #[test]
    fn hitch_into_final_second_keeps_the_finish_label() {
        let finish = |hidden: std::ops::Range<i32>, lethal_left: Option<i32>| {
            let mut sim = SimulationBootstrap::greybox_match(7);
            let mut director = MatchDirector::default();
            let mut builder = RenderSnapshotBuilder::new();
            let mut b = BannerDirector::default();
            sim.rules.round_tick = MatchRules::ROUND_TICK_LIMIT - 200;
            sim.fighters[1].health = 300;
            for _ in 0..300 {
                sim.events.clear();
                let left = MatchRules::ROUND_TICK_LIMIT - sim.rules.round_tick;
                if lethal_left == Some(left) {
                    sim.fighters[1].health = 0;
                }
                director.apply_rules(&mut sim);
                let snap = builder.build(&sim, "stage1", 1.0 / 60.0);
                if !hidden.contains(&left) {
                    b.observe(&HudFrame::from_snapshot(&snap));
                }
                if sim.rules.round_number == 2 {
                    return b.current().unwrap().0;
                }
            }
            panic!("round never ended");
        };
        assert_eq!(finish(48..63, None), BannerCue::TimeOver);
        assert_eq!(finish(48..63, Some(10)), BannerCue::Ko);
    }

    #[test]
    fn banner_timing_is_brisk() {
        let total = |cues: &[BannerCue]| cues.iter().map(|c| c.duration()).sum::<f32>();
        assert!((total(&[BannerCue::Round(1), OPENING_FIGHT]) - 1.5).abs() < 0.001);
        assert!(
            total(&[
                BannerCue::Ko,
                BannerCue::RoundWins(0),
                BannerCue::Round(2),
                NEXT_FIGHT,
            ]) <= 2.001
        );
        assert!(
            total(&[
                BannerCue::DoubleKo,
                BannerCue::RoundDraw,
                BannerCue::FinalRound,
                NEXT_FIGHT,
            ]) <= 2.001
        );
        assert_eq!(BannerCue::Ko.text(), "K.O.");
        assert_eq!(BannerCue::DoubleKo.text(), "DOUBLE K.O.");
        assert_eq!(BannerCue::RoundWins(0).text(), "P1 WINS ROUND");
        assert_eq!(BannerCue::RoundWins(1).text(), "P2 WINS ROUND");
        assert_eq!(BannerCue::RoundDraw.text(), "ROUND DRAW");
    }

    #[test]
    fn banner_shows_p1_round_winner_cue_on_ko() {
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 1, (0, 0)));
        b.observe(&frame(900, 2, (1, 0)));
        let cues = drain(&mut b);
        assert_eq!(
            cues,
            [
                BannerCue::Ko,
                BannerCue::RoundWins(0),
                BannerCue::Round(2),
                NEXT_FIGHT,
            ]
        );
        assert!(b.current().is_none());
        assert_eq!(BannerCue::RoundWins(0).text(), "P1 WINS ROUND");
        let dur = BannerCue::RoundWins(0).duration();
        assert!(dur.is_finite() && dur >= 0.8);
        assert!(cues.iter().map(|c| c.duration()).sum::<f32>() <= 2.0);
    }

    #[test]
    fn banner_shows_p2_round_winner_cue_on_ko() {
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 1, (0, 0)));
        b.observe(&frame(900, 2, (0, 1)));
        let cues = drain(&mut b);
        assert_eq!(
            cues,
            [
                BannerCue::Ko,
                BannerCue::RoundWins(1),
                BannerCue::Round(2),
                NEXT_FIGHT,
            ]
        );
        assert!(b.current().is_none());
        assert_eq!(BannerCue::RoundWins(1).text(), "P2 WINS ROUND");
        let dur = BannerCue::RoundWins(1).duration();
        assert!(dur.is_finite() && dur >= 0.8);
        assert!(cues.iter().map(|c| c.duration()).sum::<f32>() <= 2.0);
    }

    #[test]
    fn banner_shows_round_winner_cue_on_timeout_between_rounds() {
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 1, (0, 0)));
        let mut late = frame(5880, 1, (0, 0));
        late.hud.timer_seconds = 1;
        b.observe(&late);
        late.tick = 5939;
        b.observe(&late);
        b.observe(&frame(5940, 2, (1, 0)));
        let cues = drain(&mut b);
        assert_eq!(
            cues,
            [
                BannerCue::TimeOver,
                BannerCue::RoundWins(0),
                BannerCue::Round(2),
                NEXT_FIGHT,
            ]
        );
        assert!(b.current().is_none());
        let dur = BannerCue::RoundWins(0).duration();
        assert!(dur.is_finite() && dur >= 0.8);
        assert!(cues.iter().map(|c| c.duration()).sum::<f32>() <= 2.0);
    }

    #[test]
    fn banner_shows_round_draw_cue_on_double_ko_between_rounds() {
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 1, (0, 0)));
        b.observe(&frame(900, 2, (0, 0)));
        let cues = drain(&mut b);
        assert_eq!(
            cues,
            [
                BannerCue::DoubleKo,
                BannerCue::RoundDraw,
                BannerCue::Round(2),
                NEXT_FIGHT,
            ]
        );
        assert!(b.current().is_none());
        assert_eq!(BannerCue::RoundDraw.text(), "ROUND DRAW");
        let dur = BannerCue::RoundDraw.duration();
        assert!(dur.is_finite() && dur >= 0.8);
        assert!(cues.iter().map(|c| c.duration()).sum::<f32>() <= 2.0);
    }

    #[test]
    fn banner_ends_match_with_finish_then_verdict() {
        let mut over = frame(2000, 2, (2, 0));
        over.round.match_over = true;
        over.round.winner_slot = Some(0);
        over.hud.p2_health = 0;

        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 2, (1, 0)));
        b.observe(&over);
        assert_eq!(drain(&mut b), [BannerCue::Ko, BannerCue::Wins(0)]);
        assert_eq!(b.current().unwrap().0.text(), "P1 WINS!");

        over.hud.p2_health = 400;
        over.hud.timer_seconds = 0;
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 2, (1, 0)));
        b.observe(&over);
        assert_eq!(drain(&mut b), [BannerCue::TimeOver, BannerCue::Wins(0)]);

        over.hud.p1_health = 0;
        over.hud.p2_health = 0;
        over.round.winner_slot = None;
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 5, (1, 1)));
        b.observe(&over);
        assert_eq!(drain(&mut b), [BannerCue::DoubleKo, BannerCue::Draw]);
    }

    #[test]
    fn banner_pose_is_finite_and_bounded() {
        for cue in [OPENING_FIGHT, NEXT_FIGHT, BannerCue::Ko, BannerCue::Wins(1)] {
            for i in 0..120 {
                let age = i as f32 / 60.0;
                assert!((0.9..=2.0).contains(&cue.scale(age)));
                assert!((0.0..=1.0).contains(&cue.alpha(age)));
                assert!((0.0..=1.0).contains(&cue.ribbon(age)));
            }
        }
    }

    #[test]
    fn trail_lags_health_and_never_undercuts_it() {
        let mut bar = BarMotion {
            health: 1.0,
            trail: 1.0,
            meter: 0.0,
        };
        let target = BarMotion {
            health: 0.5,
            trail: 0.5,
            meter: 1.0,
        };
        bar.ease(target, 1.0 / 60.0);
        assert!(bar.trail > bar.health && bar.health > 0.5);
        for _ in 0..240 {
            bar.ease(target, 1.0 / 60.0);
            assert!(bar.trail >= bar.health);
        }
        assert_eq!(bar, target);
    }

    #[test]
    fn result_screen_drains_the_loser_trail_but_pause_freezes_it() {
        let setup = super::super::tests::arcade_setup();
        let mut menu = MenuShellState {
            screen: MenuScreen::InMatch(setup.clone()),
            ..Default::default()
        };
        let dt = 1.0 / 60.0;
        let mut ui = ArcadeUiState::default();
        ui.advance(&menu, Some(&frame(0, 2, (1, 0))), dt);

        // The simulation stops here, with its own trail still far behind health.
        let mut over = frame(1, 2, (2, 0));
        over.hud.p2_health = 0;
        over.hud.p2_damage_trail = 900;
        over.round.match_over = true;
        over.round.winner_slot = Some(0);

        menu.screen = MenuScreen::MatchPaused(setup.clone());
        let before = ui.bars;
        for _ in 0..240 {
            ui.advance(&menu, Some(&over), dt);
        }
        assert_eq!(ui.bars, before, "pause holds every bar");

        menu.screen = MenuScreen::Result(app_logic::MatchResultSummary {
            setup,
            winner: Some(PlayerSlot::P1),
            p1_rounds_won: 2,
            p2_rounds_won: 0,
        });
        ui.advance(&menu, Some(&over), dt);
        assert!(ui.bars[1].trail > 0.5, "drains smoothly instead of snapping");
        for _ in 0..240 {
            let last = ui.bars[1].trail;
            ui.advance(&menu, Some(&over), dt);
            assert!(ui.bars[1].trail <= last && ui.bars[1].trail >= ui.bars[1].health);
        }
        assert_eq!((ui.bars[1].health, ui.bars[1].trail), (0.0, 0.0));
        assert_eq!(ui.bars[0].trail, 1.0, "the winner's full bar is untouched");
    }

    #[test]
    fn finishing_combo_survives_the_round_transition_then_decays() {
        let menu = MenuShellState {
            screen: MenuScreen::InMatch(super::super::tests::arcade_setup()),
            ..Default::default()
        };
        let mut ui = ArcadeUiState::default();
        let mut f = frame(0, 1, (0, 0));
        ui.advance(&menu, Some(&f), 0.0);
        for tick in 1..=2 {
            f.tick = tick;
            f.hud.p2_health -= 400;
            f.sides[1].hits_taken = 1;
            f.sides[1].reeling = true;
            ui.advance(&menu, Some(&f), 0.0);
            // Re-rendering the same snapshot must not count its spark twice.
            ui.advance(&menu, Some(&f), 0.0);
        }
        assert_eq!(ui.combos[0].label().as_deref(), Some("2 HIT!"));
        assert_eq!(ui.combos[1].label(), None);

        // The finishing blow arrives together with the next round's refilled health.
        let mut next = frame(3, 2, (1, 0));
        next.sides[1].hits_taken = 1;
        ui.advance(&menu, Some(&next), 0.0);
        assert_eq!(ui.banner.current().unwrap().0, BannerCue::Ko);
        assert_eq!(ui.combos[0].label().as_deref(), Some("3 HIT!"));
        assert_eq!(ui.combos[0].damage(), 1000);
        assert_eq!(ui.combos[1].label(), None);

        // It holds, fades, and clears on the usual timer.
        next.sides[1].hits_taken = 0;
        let mut step = |ui: &mut ArcadeUiState, dt: f32| {
            next.tick += 1;
            ui.advance(&menu, Some(&next), dt);
        };
        step(&mut ui, ComboTracker::HOLD);
        assert!(ui.combos[0].label().is_some() && ui.combos[0].alpha() > 0.99);
        step(&mut ui, ComboTracker::FADE * 0.5);
        assert!((0.3..0.7).contains(&ui.combos[0].alpha()));
        step(&mut ui, ComboTracker::FADE);
        assert_eq!(ui.combos[0], ComboTracker::default());
    }

    #[test]
    fn next_round_hit_or_rematch_replaces_the_finished_combo() {
        let menu = MenuShellState {
            screen: MenuScreen::InMatch(super::super::tests::arcade_setup()),
            ..Default::default()
        };
        let mut ui = ArcadeUiState::default();
        ui.advance(&menu, Some(&frame(0, 1, (0, 0))), 0.0);
        ui.combos[0].observe(hit(50));
        ui.combos[0].observe(hit(50));
        let mut next = frame(1, 2, (1, 0));
        ui.advance(&menu, Some(&next), 0.0);
        let finished = ui.combos[0];
        assert_eq!(finished.label().as_deref(), Some("2 HIT!"));

        next.tick = 2;
        next.hud.p2_health -= 30;
        next.sides[1].hits_taken = 1;
        next.sides[1].reeling = true;
        ui.advance(&menu, Some(&next), 0.0);
        assert_eq!(ui.combos[0].label(), None, "a new count starts at one");
        assert_eq!(ui.combos[0].damage(), 30);

        ui.combos[0] = finished;
        ui.advance(&menu, Some(&frame(0, 1, (0, 0))), 0.0);
        assert_eq!(ui.combos[0], ComboTracker::default(), "rematch");
    }
}
