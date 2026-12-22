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
    Fight,
    Ko,
    DoubleKo,
    TimeOver,
    Wins(u8),
    Draw,
}

impl BannerCue {
    pub fn text(self) -> String {
        match self {
            Self::Round(n) => format!("ROUND {n}"),
            Self::FinalRound => "FINAL ROUND".into(),
            Self::Fight => "FIGHT!".into(),
            Self::Ko => "K.O.!".into(),
            Self::DoubleKo => "DOUBLE K.O.!".into(),
            Self::TimeOver => "TIME OVER".into(),
            Self::Wins(slot) => format!("P{} WINS!", slot + 1),
            Self::Draw => "DRAW GAME".into(),
        }
    }

    /// Seconds on screen. Match verdicts stay up until the match view is left.
    pub fn duration(self) -> f32 {
        match self {
            Self::Round(_) | Self::FinalRound => 1.0,
            Self::Fight => 0.7,
            Self::Ko | Self::DoubleKo | Self::TimeOver => 1.0,
            Self::Wins(_) | Self::Draw => f32::INFINITY,
        }
    }

    pub fn is_finish(self) -> bool {
        matches!(self, Self::Ko | Self::DoubleKo | Self::TimeOver)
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
    last_round: Option<RoundRenderState>,
    /// Tick at which the round clock entered its final displayed second.
    final_second: Option<i32>,
}

impl BannerDirector {
    pub fn current(&self) -> Option<(BannerCue, f32)> {
        self.queue.front().map(|&cue| (cue, self.age))
    }

    pub fn start_match(&mut self, frame: &HudFrame) {
        self.play([Self::round_cue(&frame.round), BannerCue::Fight]);
        self.remember(frame);
    }

    pub fn observe(&mut self, frame: &HudFrame) {
        if let Some(last) = self.last_round {
            let now = &frame.round;
            if now.match_over && !last.match_over {
                let (p1, p2) = (frame.hud.p1_health, frame.hud.p2_health);
                let finish = if p1 <= 0 && p2 <= 0 {
                    BannerCue::DoubleKo
                } else if p1 > 0 && p2 > 0 {
                    BannerCue::TimeOver
                } else {
                    BannerCue::Ko
                };
                let verdict = now.winner_slot.map_or(BannerCue::Draw, BannerCue::Wins);
                self.play([finish, verdict]);
            } else if now.round_number > last.round_number {
                let drawn = (now.p1_rounds_won, now.p2_rounds_won)
                    == (last.p1_rounds_won, last.p2_rounds_won);
                // The finishing snapshot already shows the next round's full health, so a timeout
                // is recognized by the last displayed second having (almost) fully elapsed.
                let timed_out = self.final_second.is_some_and(|t| frame.tick - t >= 58);
                let finish = match (timed_out, drawn) {
                    (true, _) => BannerCue::TimeOver,
                    (false, true) => BannerCue::DoubleKo,
                    (false, false) => BannerCue::Ko,
                };
                self.play([finish, Self::round_cue(now), BannerCue::Fight]);
            }
        }
        self.remember(frame);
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

    /// True while the K.O. / TIME OVER beat plays, before the verdict.
    pub fn finish_playing(&self) -> bool {
        self.queue.front().is_some_and(|c| c.is_finish())
    }

    fn play<const N: usize>(&mut self, cues: [BannerCue; N]) {
        self.queue = cues.into();
        self.age = 0.0;
    }

    fn remember(&mut self, frame: &HudFrame) {
        self.last_round = Some(frame.round);
        self.final_second = (frame.hud.timer_seconds == 1)
            .then(|| self.final_second.unwrap_or(frame.tick));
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
            for (side, bar) in self.bars.iter_mut().enumerate() {
                bar.ease(BarMotion::targets(frame, side), dt);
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
        if frame.round.round_number != prev.round.round_number {
            self.combos = Default::default();
            return;
        }
        for attacker in 0..2 {
            let defender = 1 - attacker;
            let d = &frame.sides[defender];
            self.combos[attacker].observe(HitSample {
                hits: d.hits_taken,
                health_lost: prev.health(defender) - frame.health(defender),
                blocked: d.blocked,
                reeling: d.reeling,
                super_move: frame.sides[attacker].super_active,
            });
        }
    }

    /// The result modal waits for the K.O. beat, unless the player is already navigating it.
    pub fn menu_revealed(&self) -> bool {
        match self.menu.screen {
            MenuScreen::InMatch(_) => false,
            MenuScreen::Result(_) => !self.banner.finish_playing() || self.menu.cursor != 0,
            _ => true,
        }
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
    use super::*;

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
        assert_eq!(drain(&mut b), [BannerCue::Round(1), BannerCue::Fight]);
        assert!(b.current().is_none());
    }

    #[test]
    fn banner_sequences_ko_into_next_and_final_round() {
        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 1, (0, 0)));
        b.observe(&frame(900, 2, (1, 0)));
        assert_eq!(
            drain(&mut b),
            [BannerCue::Ko, BannerCue::Round(2), BannerCue::Fight]
        );
        b.observe(&frame(1800, 3, (1, 1)));
        assert_eq!(
            drain(&mut b),
            [BannerCue::Ko, BannerCue::FinalRound, BannerCue::Fight]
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

    #[test]
    fn banner_ends_match_with_finish_then_verdict() {
        let mut over = frame(2000, 2, (2, 0));
        over.round.match_over = true;
        over.round.winner_slot = Some(0);
        over.hud.p2_health = 0;

        let mut b = BannerDirector::default();
        b.start_match(&frame(0, 2, (1, 0)));
        b.observe(&over);
        assert!(b.finish_playing());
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
        for cue in [BannerCue::Fight, BannerCue::Ko, BannerCue::Wins(1)] {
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
    fn new_round_resets_combo() {
        let mut menu = MenuShellState::default();
        let setup = super::super::tests::arcade_setup();
        menu.screen = MenuScreen::InMatch(setup);
        let mut ui = ArcadeUiState::default();
        let mut f = frame(0, 1, (0, 0));
        ui.advance(&menu, Some(&f), 0.0);
        for tick in 1..=2 {
            f.tick = tick;
            f.hud.p2_health -= 70;
            f.sides[1].hits_taken = 1;
            f.sides[1].reeling = true;
            ui.advance(&menu, Some(&f), 0.0);
            // Re-rendering the same snapshot must not count its spark twice.
            ui.advance(&menu, Some(&f), 0.0);
        }
        assert_eq!(ui.combos[0].label().as_deref(), Some("2 HIT!"));
        assert_eq!(ui.combos[1].label(), None);

        let mut next = frame(3, 2, (1, 0));
        next.sides[1].hits_taken = 1;
        ui.advance(&menu, Some(&next), 0.0);
        assert_eq!(ui.combos[0], ComboTracker::default());
        assert_eq!(ui.banner.current().unwrap().0, BannerCue::Ko);
    }
}
