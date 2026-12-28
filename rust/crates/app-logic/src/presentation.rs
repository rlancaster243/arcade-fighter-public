use std::collections::BTreeMap;

use fight_core::{
    FighterConstants, FighterDef, FighterState, FighterStateKind, Fixed, GameEvent, GameEventKind,
    GameSnapshot, GroundMotion, MatchRules, Projectile, RosterStartHealth, StrikeStrength,
};
use render_api::{
    CameraSnapshot, FighterRenderState, FighterSkinId, HudRenderState, MotionPhase,
    MotionRenderState, ProjectileRenderState, RenderSnapshot, RoundRenderState, SparkKind,
    SparkRenderEvent,
};

pub struct SceneConstants;

impl SceneConstants {
    pub const WIDTH: i32 = 384;
    pub const HEIGHT: i32 = 216;
    pub const TICKS_PER_SECOND: i32 = 60;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IntRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub struct WorldToScene;

impl WorldToScene {
    pub const FLOOR_Y: i32 = 32;

    pub const fn point(sim_x: i32, sim_y: i32) -> (i32, i32) {
        (
            sim_x / Fixed::SCALE + SceneConstants::WIDTH / 2,
            Self::FLOOR_Y - sim_y / Fixed::SCALE,
        )
    }

    pub const fn projectile_centre(p: &Projectile) -> (i32, i32) {
        let cx = p.position.x.raw + (p.hitbox.x + p.hitbox.w / 2) * Fixed::SCALE;
        let cy = p.position.y.raw + (p.hitbox.y + p.hitbox.h / 2) * Fixed::SCALE;
        Self::point(cx, cy)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewScale {
    pub scale: i32,
    pub viewport_width: i32,
    pub viewport_height: i32,
    pub content_offset_x: i32,
    pub content_offset_y: i32,
    pub content_width: i32,
    pub content_height: i32,
}

pub struct ViewScaleMath;

impl ViewScaleMath {
    pub fn largest_integer_scale(viewport_width: i32, viewport_height: i32) -> ViewScale {
        let w = viewport_width.max(1);
        let h = viewport_height.max(1);
        let scale = (w / SceneConstants::WIDTH)
            .min(h / SceneConstants::HEIGHT)
            .max(1);
        let content_width = SceneConstants::WIDTH * scale;
        let content_height = SceneConstants::HEIGHT * scale;
        let content_offset_x = ((w - content_width) / 2).max(0);
        let content_offset_y = ((h - content_height) / 2).max(0);
        ViewScale {
            scale,
            viewport_width: w,
            viewport_height: h,
            content_offset_x,
            content_offset_y,
            content_width,
            content_height,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FightCamera {
    pub scroll_x: i32,
    pub scroll_y: i32,
}

impl FightCamera {
    pub const FIGHTER_HEADROOM: i32 = 100;
    pub const ARENA_WIDTH: i32 = SceneConstants::WIDTH * 2;
    pub const VISIBLE_WIDTH: i32 = SceneConstants::WIDTH;
}

pub struct FightCameraMath;

impl FightCameraMath {
    pub fn compute(snapshot: &GameSnapshot) -> FightCamera {
        if snapshot.fighters.len() < 2 {
            return FightCamera::default();
        }
        let p1x = snapshot.fighters[0].position.x.raw / Fixed::SCALE;
        let p2x = snapshot.fighters[1].position.x.raw / Fixed::SCALE;
        let mid = (p1x + p2x) / 2;
        let half_visible = FightCamera::VISIBLE_WIDTH / 2;
        let max_scroll = (FightCamera::ARENA_WIDTH - FightCamera::VISIBLE_WIDTH).max(0);
        let scroll_x = (mid - half_visible).clamp(0, max_scroll);
        let top_y = snapshot
            .fighters
            .iter()
            .map(|f| {
                WorldToScene::point(f.position.x.raw, f.position.y.raw).1
                    + FightCamera::FIGHTER_HEADROOM
            })
            .max()
            .unwrap_or(0);
        let scroll_y = (top_y - SceneConstants::HEIGHT).max(0);
        FightCamera { scroll_x, scroll_y }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FXClock {
    now: i32,
    last_snapshot_tick: Option<i32>,
    carry: f64,
    wall_credit: i32,
}

impl FXClock {
    const MAX_REFUND: i32 = 2;

    pub const fn now(&self) -> i32 {
        self.now
    }

    pub fn advance(&mut self, snapshot_tick: i32, dt: f64) -> i32 {
        let Some(last) = self.last_snapshot_tick else {
            self.last_snapshot_tick = Some(snapshot_tick);
            return self.now;
        };
        if snapshot_tick > last {
            let refund = if self.wall_credit <= Self::MAX_REFUND {
                self.wall_credit
            } else {
                0
            };
            let delta = ((snapshot_tick - last).min(60) - refund).max(0);
            self.now = self.now.wrapping_add(delta);
            self.carry = 0.0;
            self.wall_credit = 0;
        } else if snapshot_tick < last {
            self.now = self.now.wrapping_add(1);
            self.carry = 0.0;
            self.wall_credit = 0;
        } else {
            self.carry += dt.clamp(0.0, 0.1) * 60.0;
            let whole = self.carry as i32;
            self.now = self.now.wrapping_add(whole);
            self.wall_credit = self.wall_credit.wrapping_add(whole);
            self.carry -= f64::from(whole);
        }
        self.last_snapshot_tick = Some(snapshot_tick);
        self.now
    }
}

#[derive(Debug, Clone, Default)]
pub struct FXEventInbox {
    pending: Vec<GameEvent>,
    last_tick: i32,
    last_snapshot_tick: i32,
}

impl FXEventInbox {
    pub fn new() -> Self {
        Self {
            pending: Vec::new(),
            last_tick: -1,
            last_snapshot_tick: -1,
        }
    }

    pub fn receive(&mut self, snapshot: &GameSnapshot) {
        if snapshot.tick < self.last_snapshot_tick {
            self.last_tick = -1;
        }
        self.last_snapshot_tick = snapshot.tick;
        let mut newest: Option<i32> = None;
        for e in &snapshot.events {
            if e.tick > self.last_tick {
                self.pending.push(e.clone());
                newest = Some(newest.map_or(e.tick, |cur| cur.max(e.tick)));
            }
        }
        if let Some(n) = newest {
            self.last_tick = n;
        }
    }

    pub fn drain(&mut self) -> Vec<GameEvent> {
        std::mem::take(&mut self.pending)
    }
}

#[derive(Debug, Clone, Default)]
pub struct HitFlashTracker {
    start_tick: BTreeMap<usize, i32>,
}

impl HitFlashTracker {
    pub const FLASH_TICKS: i32 = 3;

    pub fn trigger(&mut self, slot: usize, tick: i32) {
        self.start_tick.insert(slot, tick);
    }

    pub fn blend(&self, slot: usize, tick: i32) -> f32 {
        let Some(&start) = self.start_tick.get(&slot) else {
            return 0.0;
        };
        let age = tick - start;
        if !(0..Self::FLASH_TICKS).contains(&age) {
            return 0.0;
        }
        (1.0 - 0.15 * (age as f32)).clamp(0.0, 1.0)
    }
}

pub struct CombatPresentation;

impl CombatPresentation {
    /// Stands in for strike strength when the move is unknown, as projectiles always are.
    pub const HEAVY_DAMAGE_THRESHOLD: i32 = 85;

    /// Whether a hit gets heavy feedback. This goes by the move's strength, because combo scaling can
    /// leave a heavy finisher with less damage than a jab.
    pub fn is_heavy(
        event: &GameEvent,
        snapshot: &GameSnapshot,
        definitions: &BTreeMap<String, FighterDef>,
    ) -> bool {
        if event.kind != GameEventKind::Hit {
            return false;
        }
        let move_def = snapshot
            .fighter_ids
            .get(event.attacker.index())
            .and_then(|id| definitions.get(id))
            .and_then(|def| def.moves.iter().find(|m| m.id == event.move_id));
        if let Some(move_def) = move_def {
            return move_def.strength >= StrikeStrength::Heavy;
        }
        event.damage >= Self::HEAVY_DAMAGE_THRESHOLD
            && !(event.move_id.ends_with("norm_lp") || event.move_id.ends_with("norm_lk"))
    }

    pub fn sparks_from_events(
        events: &[GameEvent],
        snapshot: &GameSnapshot,
        definitions: &BTreeMap<String, FighterDef>,
    ) -> Vec<SparkRenderEvent> {
        let mut out = Vec::new();
        for e in events {
            let defender_idx = e.defender.index();
            let Some(f) = snapshot.fighters.get(defender_idx) else {
                continue;
            };
            let (x, y) = WorldToScene::point(f.position.x.raw, f.position.y.raw);
            let spark_y = y + 56;
            match e.kind {
                GameEventKind::Hit => {
                    let heavy = Self::is_heavy(e, snapshot, definitions);
                    out.push(SparkRenderEvent {
                        tick: e.tick,
                        kind: SparkKind::Hit,
                        scene_x: x,
                        scene_y: spark_y,
                        heavy,
                        defender_slot: e.defender as u8,
                        scale: if heavy { 1.6 } else { 1.0 },
                        streak_count: if heavy { 10 } else { 8 },
                    });
                }
                GameEventKind::Block | GameEventKind::Chip => {
                    out.push(SparkRenderEvent {
                        tick: e.tick,
                        kind: SparkKind::Block,
                        scene_x: x,
                        scene_y: spark_y,
                        heavy: false,
                        defender_slot: e.defender as u8,
                        scale: 0.7,
                        streak_count: 6,
                    });
                }
                _ => {}
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HUDDamageTrail {
    pub p1_trail: i32,
    pub p2_trail: i32,
}

impl HUDDamageTrail {
    pub fn update(&mut self, p1_health: i32, p2_health: i32) {
        self.p1_trail = Self::step(self.p1_trail, p1_health);
        self.p2_trail = Self::step(self.p2_trail, p2_health);
    }

    fn step(trail: i32, actual: i32) -> i32 {
        if trail <= actual {
            actual
        } else {
            (trail - 6).max(actual)
        }
    }
}

pub struct FighterSkin;

impl FighterSkin {
    pub fn resolve(fighter_ids: &[String]) -> [FighterSkinId; 2] {
        let same = fighter_ids.len() >= 2 && fighter_ids[0] == fighter_ids[1];
        [
            FighterSkinId::Primary,
            if same {
                FighterSkinId::Alternate
            } else {
                FighterSkinId::Primary
            },
        ]
    }
}

pub struct StageArt;

impl StageArt {
    pub const MAX_PARALLAX_Q8: i32 = 1024;

    pub const fn layer_offset_x(scroll_x: i32, parallax_q8: i32) -> i32 {
        -(scroll_x * parallax_q8) / 256
    }
}

pub struct SpriteSelection;

impl SpriteSelection {
    const IDLE_RATE: i32 = 10;
    const WALK_RATE: i32 = 6;
    const DASH_RATE: i32 = 3;
    const HIT_RATE: i32 = 6;
    const WIN_RATE: i32 = 12;
    const DOWN_FALL_TICKS: i32 = 8;

    pub fn candidates(fighter: &FighterState, tick: i32) -> Vec<String> {
        let t = tick.max(0);
        let mut c: Vec<String> = match fighter.kind {
            FighterStateKind::Idle => vec![format!("idle_{}", (t / Self::IDLE_RATE) % 4)],
            FighterStateKind::WalkForward => vec![format!("walk_{}", (t / Self::WALK_RATE) % 6)],
            FighterStateKind::WalkBack => vec![format!("walk_{}", 5 - (t / Self::WALK_RATE) % 6)],
            FighterStateKind::DashForward => {
                vec![format!("walk_{}", (fighter.state_tick / Self::DASH_RATE) % 6)]
            }
            FighterStateKind::DashBack => {
                vec![format!("walk_{}", 5 - (fighter.state_tick / Self::DASH_RATE) % 6)]
            }
            FighterStateKind::Crouch => vec!["crouch_0".to_string()],
            FighterStateKind::JumpStartup => vec!["jump_0".to_string()],
            FighterStateKind::Airborne => {
                let vy = fighter.velocity.y.raw;
                let apex_band = 3 * Fixed::SCALE;
                let key = if vy < -apex_band {
                    "jump_1"
                } else if vy > apex_band {
                    "jump_3"
                } else {
                    "jump_2"
                };
                vec![key.to_string()]
            }
            FighterStateKind::Landing => vec!["land_0".to_string(), "crouch_0".to_string()],
            FighterStateKind::AttackStartup => Self::move_frame(fighter, 0),
            FighterStateKind::AttackActive => Self::move_frame(fighter, 1),
            FighterStateKind::AttackRecovery => Self::move_frame(fighter, 2),
            FighterStateKind::Hitstun if fighter.launch_active => {
                if fighter.wall_hold_left > 0 {
                    vec!["hit_0".to_string()]
                } else if fighter.velocity.y.raw > 0 {
                    vec!["jump_3".to_string(), "hit_0".to_string()]
                } else {
                    vec!["hit_0".to_string()]
                }
            }
            FighterStateKind::Hitstun => vec![
                format!("hit_{}", (fighter.timer.max(0) / Self::HIT_RATE) % 2),
                "hit_0".to_string(),
            ],
            FighterStateKind::BlockstunStand => vec!["block_0".to_string()],
            FighterStateKind::BlockstunCrouch => vec!["block_1".to_string(), "block_0".to_string()],
            FighterStateKind::Knockdown => {
                let primary = if fighter.timer
                    > FighterConstants::DEFAULT_KNOCKDOWN_TICKS - Self::DOWN_FALL_TICKS
                {
                    "down_0"
                } else {
                    "down_1"
                };
                vec![primary.to_string(), "down_1".to_string()]
            }
            FighterStateKind::Getup => vec!["getup_0".to_string(), "crouch_0".to_string()],
            FighterStateKind::ThrowStartup => {
                let mut v = Self::move_frame(fighter, 0);
                v.push("throw_0".to_string());
                v
            }
            FighterStateKind::Throwing => {
                let mut v = Self::move_frame(fighter, 1);
                v.push("throw_0".to_string());
                v
            }
            FighterStateKind::BeingThrown => vec!["thrown_0".to_string(), "hit_1".to_string()],
            FighterStateKind::Ko => vec!["ko_0".to_string(), "down_1".to_string()],
            FighterStateKind::Win => vec![
                format!("win_{}", (t / Self::WIN_RATE) % 2),
                "win_0".to_string(),
            ],
        };
        c.push("idle_0".to_string());
        c
    }

    fn move_frame(fighter: &FighterState, phase: i32) -> Vec<String> {
        if fighter.active_move_id.is_empty() {
            Vec::new()
        } else {
            vec![format!("{}_{phase}", fighter.active_move_id)]
        }
    }
}

/// The motion a fighter was last seen in, so a restart of the same one can be told apart.
#[derive(Debug, Clone, Default)]
struct MotionTrack {
    serial: u32,
    phase: MotionPhase,
    move_id: String,
    state_tick: i32,
    snapshot_tick: i32,
    travel_tick: i32,
    initialized: bool,
    previous_x_raw: i32,
    previous_slide: [i32; 4], // pushback_remaining, slide_total_ticks, slide_ticks_left, slide_keep_q8
    prior_freeze: bool,
    travel_raw: i32,
    travel_target_raw: i32,
    travel_valid: bool,
    fighter_id: String,
    round_number: i32,
    last_state_tick: i32,
    last_kind: fight_core::FighterStateKind,
    last_move_id: String,
}

/// Turns simulation state into [`MotionRenderState`], looking frame data up by roster id.
#[derive(Debug, Clone, Default)]
struct MotionTracker {
    definitions: BTreeMap<String, FighterDef>,
    tracks: [MotionTrack; 2],
}

impl MotionTracker {
    const fn phase(kind: FighterStateKind) -> MotionPhase {
        match kind {
            FighterStateKind::Idle => MotionPhase::Neutral,
            FighterStateKind::WalkForward => MotionPhase::WalkForward,
            FighterStateKind::WalkBack => MotionPhase::WalkBack,
            FighterStateKind::DashForward => MotionPhase::DashForward,
            FighterStateKind::DashBack => MotionPhase::DashBack,
            FighterStateKind::Crouch => MotionPhase::Crouch,
            FighterStateKind::JumpStartup => MotionPhase::JumpStartup,
            FighterStateKind::Airborne => MotionPhase::Airborne,
            FighterStateKind::Landing => MotionPhase::Landing,
            FighterStateKind::AttackStartup
            | FighterStateKind::AttackActive
            | FighterStateKind::AttackRecovery
            | FighterStateKind::ThrowStartup => MotionPhase::Strike,
            FighterStateKind::Throwing => MotionPhase::Throwing,
            FighterStateKind::BeingThrown => MotionPhase::Thrown,
            FighterStateKind::Hitstun => MotionPhase::Hitstun,
            FighterStateKind::BlockstunStand => MotionPhase::BlockStand,
            FighterStateKind::BlockstunCrouch => MotionPhase::BlockCrouch,
            FighterStateKind::Knockdown => MotionPhase::Knockdown,
            FighterStateKind::Getup => MotionPhase::Getup,
            FighterStateKind::Ko => MotionPhase::Ko,
            FighterStateKind::Win => MotionPhase::Win,
        }
    }

    fn remaining(fighter: &FighterState, def: Option<&FighterDef>) -> i32 {
        let left = match fighter.kind {
            FighterStateKind::DashForward => {
                let total = def.map_or(GroundMotion::DASH_FORWARD_TICKS, |d| {
                    GroundMotion::dash_ticks(fighter.kind, d)
                });
                total - fighter.state_tick
            }
            FighterStateKind::DashBack => {
                let total = def.map_or(GroundMotion::DASH_BACK_TICKS, |d| {
                    GroundMotion::dash_ticks(fighter.kind, d)
                });
                total - fighter.state_tick
            }
            // These two count their timer up; the rest count down.
            FighterStateKind::JumpStartup => FighterConstants::JUMP_STARTUP_TICKS - fighter.timer,
            FighterStateKind::Landing => {
                let total =
                    def.map_or(FighterConstants::LANDING_TICKS, |d| d.movement.landing_ticks);
                total - fighter.timer
            }
            _ => fighter.timer,
        };
        left.max(0)
    }

    #[allow(dead_code)]
    fn travel_spec(fighter: &FighterState, def: Option<&FighterDef>) -> (i32, i64) {
        let Some(def) = def else {
            return (0, 0);
        };
        if fighter.launch_active || fighter.position.y.raw < 0 {
            return (0, 0);
        }
        match fighter.kind {
            FighterStateKind::WalkForward | FighterStateKind::WalkBack => {
                let v = i64::from(fighter.velocity.x.raw);
                let mut commanded = if fighter.facing_right { 1_i64 } else { -1_i64 };
                if fighter.kind == FighterStateKind::WalkBack {
                    commanded = -commanded;
                }
                if v * commanded < 0 {
                    (36864, 0)
                } else {
                    (36864, v)
                }
            }
            FighterStateKind::DashForward | FighterStateKind::DashBack => {
                let target = GroundMotion::dash_travel_target(fighter.kind, def)
                    .clamp(0, i64::from(i32::MAX)) as i32;
                (target, i64::from(fighter.velocity.x.raw))
            }
            FighterStateKind::AttackStartup
            | FighterStateKind::AttackActive
            | FighterStateKind::AttackRecovery => {
                let Some(move_def) = def
                    .moves
                    .iter()
                    .find(|m| m.id == fighter.active_move_id)
                else {
                    return (0, 0);
                };
                let Some(target) = GroundMotion::lunge_travel_target(move_def) else {
                    return (0, 0);
                };
                let target = target.clamp(0, i64::from(i32::MAX)) as i32;
                let has_authored_x = usize::try_from(fighter.state_tick)
                    .ok()
                    .and_then(|idx| move_def.velocities.get(idx))
                    .is_some_and(|sample| sample.x != 0);
                let v = if !has_authored_x
                    || GroundMotion::is_teleport_sample(move_def, fighter.state_tick)
                {
                    0
                } else {
                    i64::from(fighter.velocity.x.raw)
                };
                (target, v)
            }
            _ => (0, 0),
        }
    }

    fn serial(&mut self, slot: usize, phase: MotionPhase, snapshot: &GameSnapshot) -> u32 {
        let fighter = &snapshot.fighters[slot];
        let Some(track) = self.tracks.get_mut(slot) else {
            return 0;
        };
        // A fresh hit restarts the reaction even if the last one had not advanced a tick yet.
        let struck_again = phase.is_struck()
            && snapshot.tick != track.snapshot_tick
            && snapshot.events.iter().any(|e| {
                e.defender.index() == slot
                    && matches!(
                        e.kind,
                        GameEventKind::Hit
                            | GameEventKind::Block
                            | GameEventKind::Chip
                            | GameEventKind::ThrowHit
                    )
            });
        if phase != track.phase
            || fighter.active_move_id != track.move_id
            || fighter.state_tick < track.state_tick
            || struck_again
        {
            track.serial = track.serial.wrapping_add(1);
            track.phase = phase;
            track.move_id.clone_from(&fighter.active_move_id);
        }
        track.state_tick = fighter.state_tick;
        track.snapshot_tick = snapshot.tick;
        track.serial
    }

    fn travel(&mut self, slot: usize, snapshot: &GameSnapshot, changed: bool) -> (i32, i32, bool) {
        if slot >= 2 {
            return (0, 0, false);
        }
        let fighter = &snapshot.fighters[slot];
        let id = snapshot.fighter_ids.get(slot).cloned().unwrap_or_default();
        let def = snapshot
            .fighter_ids
            .get(slot)
            .and_then(|fighter_id| self.definitions.get(fighter_id));
        let has_def = def.is_some();
        let (target, v) = Self::travel_spec(fighter, def);
        let walking = matches!(
            Self::phase(fighter.kind),
            MotionPhase::WalkForward | MotionPhase::WalkBack
        );
        let track = &mut self.tracks[slot];
        if track.initialized
            && snapshot.tick == track.travel_tick
            && id == track.fighter_id
            && snapshot.rules.round_number == track.round_number
            && fighter.position.x.raw == track.previous_x_raw
            && fighter.kind == track.last_kind
            && fighter.state_tick == track.last_state_tick
            && fighter.active_move_id == track.last_move_id
        {
            return (track.travel_raw, track.travel_target_raw, track.travel_valid);
        }
        let consecutive = i64::from(snapshot.tick) == i64::from(track.travel_tick) + 1;
        if !track.initialized {
            track.travel_raw = 0;
            track.travel_valid =
                target > 0 && (fighter.state_tick == 0 || (walking && fighter.state_tick == 1));
        } else if !consecutive
            || id != track.fighter_id
            || snapshot.rules.round_number != track.round_number
            || !has_def
        {
            track.travel_raw = 0;
            track.travel_valid = false;
        } else {
            if changed {
                track.travel_raw = 0;
                track.travel_valid = target > 0;
            }
            if target == 0 {
                track.travel_valid = false;
            }
            if track.travel_valid && !track.prior_freeze {
                let a = track.previous_slide;
                let prev = fight_core::FighterState {
                    pushback_remaining: a[0],
                    slide_total_ticks: a[1],
                    slide_ticks_left: a[2],
                    slide_keep_q8: a[3],
                    ..Default::default()
                };
                let s = i64::from(GroundMotion::slide_step_for(&prev));
                let dx = i64::from(fighter.position.x.raw) - i64::from(track.previous_x_raw);
                let credit = GroundMotion::travel_credit(v, s, dx);
                track.travel_raw =
                    (i64::from(track.travel_raw) + credit).clamp(0, i64::from(i32::MAX)) as i32;
            }
        }
        track.initialized = true;
        track.travel_tick = snapshot.tick;
        track.previous_x_raw = fighter.position.x.raw;
        track.previous_slide = [
            fighter.pushback_remaining,
            fighter.slide_total_ticks,
            fighter.slide_ticks_left,
            fighter.slide_keep_q8,
        ];
        track.prior_freeze = snapshot.rules.hitstop_remaining > 0;
        track.fighter_id = id;
        track.round_number = snapshot.rules.round_number;
        track.last_state_tick = fighter.state_tick;
        track.last_kind = fighter.kind;
        track.last_move_id.clone_from(&fighter.active_move_id);
        track.travel_target_raw = target;
        (track.travel_raw, track.travel_target_raw, track.travel_valid)
    }

    fn motion(&mut self, slot: usize, snapshot: &GameSnapshot) -> MotionRenderState {
        let fighter = &snapshot.fighters[slot];
        let phase = Self::phase(fighter.kind);
        let prev_serial = self.tracks.get(slot).map(|t| t.serial);
        let serial = self.serial(slot, phase, snapshot);
        let changed = prev_serial != Some(serial);
        let (travel_raw, travel_target_raw, travel_valid) = self.travel(slot, snapshot, changed);
        let def = snapshot
            .fighter_ids
            .get(slot)
            .and_then(|id| self.definitions.get(id));
        let strike = matches!(phase, MotionPhase::Strike | MotionPhase::Throwing);
        let current = def
            .filter(|_| strike)
            .and_then(|d| d.moves.iter().find(|m| m.id == fighter.active_move_id));
        MotionRenderState {
            phase,
            serial,
            tick: fighter.state_tick.max(0),
            remaining: Self::remaining(fighter, def),
            startup: current.map_or(0, |m| m.startup),
            active: current.map_or(0, |m| m.active),
            recovery: current.map_or(0, |m| m.recovery),
            heavy: current.is_some_and(|m| m.strength >= StrikeStrength::Heavy),
            walk_speed: match phase {
                MotionPhase::WalkForward => def.map_or(0, |d| d.walk_forward),
                MotionPhase::WalkBack => def.map_or(0, |d| d.walk_back),
                _ => 0,
            },
            rise_speed: -fighter.velocity.y.raw,
            launch_speed_raw: def.map_or(0, |d| {
                i64::from(d.jump_velocity_y).abs().min(i64::from(i32::MAX)) as i32
            }),
            wall_hold_left: fighter.wall_hold_left,
            launch_active: fighter.launch_active,
            travel_raw,
            travel_target_raw,
            travel_valid,
        }
    }
}

/// Stateful presentation bridge that emits immutable `RenderSnapshot` values for `render-bevy`.
#[derive(Debug, Clone)]
pub struct RenderSnapshotBuilder {
    pub fx_clock: FXClock,
    pub inbox: FXEventInbox,
    pub hit_flash: HitFlashTracker,
    pub damage_trail: HUDDamageTrail,
    motion: MotionTracker,
}

impl Default for RenderSnapshotBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderSnapshotBuilder {
    pub fn new() -> Self {
        Self {
            fx_clock: FXClock::default(),
            inbox: FXEventInbox::new(),
            hit_flash: HitFlashTracker::default(),
            damage_trail: HUDDamageTrail::default(),
            motion: MotionTracker::default(),
        }
    }

    /// Supplies the frame data that animation and hit feedback go by, keyed by roster id. Without it
    /// strikes report no frame counts, renderers play their clips at a fixed speed, and only damage
    /// tells a heavy hit from a light one.
    #[must_use]
    pub fn with_definitions(mut self, definitions: BTreeMap<String, FighterDef>) -> Self {
        self.motion.definitions = definitions;
        self
    }

    /// The frame data given to [`Self::with_definitions`], for feedback decided outside the builder.
    pub const fn definitions(&self) -> &BTreeMap<String, FighterDef> {
        &self.motion.definitions
    }

    pub fn build(&mut self, snapshot: &GameSnapshot, stage_id: &str, dt: f64) -> RenderSnapshot {
        let fx_tick = self.fx_clock.advance(snapshot.tick, dt);
        self.inbox.receive(snapshot);
        let events = self.inbox.drain();
        let sparks =
            CombatPresentation::sparks_from_events(&events, snapshot, &self.motion.definitions);

        let mut shake_x = 0.0f32;
        let mut shake_y = 0.0f32;
        for s in &sparks {
            if s.heavy {
                self.hit_flash.trigger(s.defender_slot as usize, fx_tick);
                shake_x = 4.0;
                shake_y = -2.0;
            }
        }

        let (p1_cap, p2_cap) = RosterStartHealth::caps(snapshot);
        let p1_hp = snapshot.fighters.first().map_or(0, |f| f.health);
        let p2_hp = snapshot.fighters.get(1).map_or(0, |f| f.health);
        self.damage_trail.update(p1_hp, p2_hp);

        let skins = FighterSkin::resolve(&snapshot.fighter_ids);
        let fighters = snapshot
            .fighters
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (scene_x, scene_y) = WorldToScene::point(f.position.x.raw, f.position.y.raw);
                let mut poses = SpriteSelection::candidates(f, snapshot.tick);
                let pose_key = poses.remove(0);
                FighterRenderState {
                    slot: i as u8,
                    fighter_id: snapshot
                        .fighter_ids
                        .get(i)
                        .cloned()
                        .unwrap_or_else(|| "greybox".to_string()),
                    skin: *skins.get(i).unwrap_or(&FighterSkinId::Primary),
                    scene_x,
                    scene_y,
                    sim_x_raw: f.position.x.raw,
                    sim_y_raw: f.position.y.raw,
                    facing_right: f.facing_right,
                    pose_key,
                    pose_fallbacks: poses,
                    pose_tick: if f.launch_active && f.wall_hold_left > 0 {
                        0
                    } else {
                        f.state_tick
                    },
                    hit_flash_blend: self.hit_flash.blend(i, fx_tick),
                    health: f.health,
                    health_cap: if i == 0 { p1_cap } else { p2_cap },
                    meter: f.meter,
                    meter_cap: MatchRules::METER_CAP,
                    active_move_id: f.active_move_id.clone(),
                    motion: self.motion.motion(i, snapshot),
                }
            })
            .collect();

        let projectiles = snapshot
            .projectiles
            .iter()
            .filter(|p| p.active)
            .map(|p| {
                let (scene_x, scene_y) = WorldToScene::projectile_centre(p);
                ProjectileRenderState {
                    id: p.id,
                    owner_slot: p.owner as u8,
                    scene_x,
                    scene_y,
                    sim_x_raw: p.position.x.raw,
                    sim_y_raw: p.position.y.raw,
                    moving_right: p.velocity.x.raw >= 0,
                    damage: p.damage,
                }
            })
            .collect();

        let cam = FightCameraMath::compute(snapshot);

        RenderSnapshot {
            tick: snapshot.tick,
            fx_tick,
            stage_id: stage_id.to_string(),
            hitstop_remaining: snapshot.rules.hitstop_remaining,
            camera: CameraSnapshot {
                scroll_x: cam.scroll_x,
                scroll_y: cam.scroll_y,
                shake_x,
                shake_y,
            },
            fighters,
            projectiles,
            sparks,
            hud: HudRenderState {
                p1_health: p1_hp,
                p2_health: p2_hp,
                p1_health_cap: p1_cap,
                p2_health_cap: p2_cap,
                p1_damage_trail: self.damage_trail.p1_trail,
                p2_damage_trail: self.damage_trail.p2_trail,
                p1_meter: snapshot.fighters.first().map_or(0, |f| f.meter),
                p2_meter: snapshot.fighters.get(1).map_or(0, |f| f.meter),
                meter_cap: MatchRules::METER_CAP,
                timer_seconds: snapshot.rules.display_seconds(),
            },
            round: RoundRenderState {
                round_number: snapshot.rules.round_number,
                p1_rounds_won: snapshot.rules.p1_rounds_won,
                p2_rounds_won: snapshot.rules.p2_rounds_won,
                round_over: snapshot.rules.round_over,
                match_over: snapshot.rules.match_over,
                winner_slot: snapshot.rules.winner.map(|w| w as u8),
            },
        }
    }
}
