use serde::{Deserialize, Serialize};

/// Immutable, engine-agnostic render snapshot handed from `app-logic` to `render-bevy`.
/// `render-api` has zero `bevy` dependency so simulation and presentation stay cleanly decoupled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderSnapshot {
    pub tick: i32,
    pub fx_tick: i32,
    pub stage_id: String,
    pub hitstop_remaining: i32,
    pub camera: CameraSnapshot,
    pub fighters: Vec<FighterRenderState>,
    pub projectiles: Vec<ProjectileRenderState>,
    pub sparks: Vec<SparkRenderEvent>,
    pub hud: HudRenderState,
    pub round: RoundRenderState,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct CameraSnapshot {
    /// Camera horizontal scroll in scene pixels.
    pub scroll_x: i32,
    /// Camera vertical scroll in scene pixels (>= 0).
    pub scroll_y: i32,
    /// Screen-shake offset in scene pixels (X, Y).
    pub shake_x: f32,
    pub shake_y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FighterSkinId {
    #[default]
    Primary,
    Alternate,
}

/// What a fighter's body is doing, reduced to what animation needs to tell apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum MotionPhase {
    #[default]
    Neutral,
    WalkForward,
    WalkBack,
    DashForward,
    DashBack,
    Crouch,
    JumpStartup,
    Airborne,
    Landing,
    /// Any attack, from its first startup frame to its last recovery frame.
    Strike,
    /// A throw that has connected.
    Throwing,
    Thrown,
    Hitstun,
    BlockStand,
    BlockCrouch,
    Knockdown,
    Getup,
    Ko,
    Win,
}

impl MotionPhase {
    /// On the receiving end of a contact.
    pub const fn is_struck(self) -> bool {
        matches!(
            self,
            Self::Thrown
                | Self::Hitstun
                | Self::BlockStand
                | Self::BlockCrouch
                | Self::Knockdown
                | Self::Ko
        )
    }

    /// States that end a round. The simulation may stop on them, so its ticks cannot animate them.
    pub const fn is_final(self) -> bool {
        matches!(self, Self::Ko | Self::Win)
    }
}

/// Frame data and state timing for syncing animation with the simulation. Every tick count holds
/// still during hitstop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MotionRenderState {
    pub phase: MotionPhase,
    /// Changes each time a new motion begins, even when the same move or reaction starts over.
    pub serial: u32,
    /// Ticks since the motion began. A strike's hitbox is live from `startup` for `active` ticks.
    pub tick: i32,
    /// Ticks left in the motion, or 0 when it has no fixed length. Strikes use their frame data.
    pub remaining: i32,
    /// Frame data of the current strike; all zero when the move is unknown.
    pub startup: i32,
    pub active: i32,
    pub recovery: i32,
    /// The current strike is a heavy normal or stronger.
    pub heavy: bool,
    /// Authored walk speed in Q8 px per tick while walking, otherwise 0.
    pub walk_speed: i32,
    /// Vertical speed in Q8 px per tick; positive is up.
    pub rise_speed: i32,
    /// Magnitude of jump launch speed in Q8 px per tick; 0 means legacy 3584.
    #[serde(default)]
    pub launch_speed_raw: i32,
    /// Remaining wall-splat hold ticks while pinned to the stage edge; 0 when not held.
    #[serde(default)]
    pub wall_hold_left: i32,
    /// True while an active launch reaction owns the fighter motion.
    #[serde(default)]
    pub launch_active: bool,
    /// Nonnegative accumulated credited travel in Q8 px for walks, dashes, and grounded lunges.
    #[serde(default)]
    pub travel_raw: i32,
    /// Target travel distance in Q8 px (one default stride for walks).
    #[serde(default)]
    pub travel_target_raw: i32,
    /// True when `travel_raw` and `travel_target_raw` carry valid tracking for this motion.
    #[serde(default)]
    pub travel_valid: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FighterRenderState {
    pub slot: u8,
    pub fighter_id: String,
    pub skin: FighterSkinId,
    /// World X in scene pixels (384x216 logical space).
    pub scene_x: i32,
    /// World Y in scene pixels (floor at 32, y-up).
    pub scene_y: i32,
    /// Raw Q8 sim X for 2.5D world-space conversion.
    pub sim_x_raw: i32,
    /// Raw Q8 sim Y for 2.5D world-space conversion.
    pub sim_y_raw: i32,
    pub facing_right: bool,
    /// Primary pose key from `SpriteSelection` (e.g. `idle_0`, `walk_2`, `kestrel_norm_lp_1`).
    pub pose_key: String,
    /// Ordered fallback pose keys from `SpriteSelection`.
    pub pose_fallbacks: Vec<String>,
    pub pose_tick: i32,
    /// 0.0 (no flash) ..= 1.0 (peak white hit flash).
    pub hit_flash_blend: f32,
    pub health: i32,
    pub health_cap: i32,
    pub meter: i32,
    pub meter_cap: i32,
    pub active_move_id: String,
    #[serde(default)]
    pub motion: MotionRenderState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectileRenderState {
    pub id: u32,
    pub owner_slot: u8,
    pub scene_x: i32,
    pub scene_y: i32,
    pub sim_x_raw: i32,
    pub sim_y_raw: i32,
    pub moving_right: bool,
    pub damage: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SparkKind {
    Hit,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SparkRenderEvent {
    pub tick: i32,
    pub kind: SparkKind,
    pub scene_x: i32,
    pub scene_y: i32,
    pub heavy: bool,
    pub defender_slot: u8,
    pub scale: f32,
    pub streak_count: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HudRenderState {
    pub p1_health: i32,
    pub p2_health: i32,
    pub p1_health_cap: i32,
    pub p2_health_cap: i32,
    pub p1_damage_trail: i32,
    pub p2_damage_trail: i32,
    pub p1_meter: i32,
    pub p2_meter: i32,
    pub meter_cap: i32,
    pub timer_seconds: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RoundRenderState {
    pub round_number: i32,
    pub p1_rounds_won: i32,
    pub p2_rounds_won: i32,
    pub round_over: bool,
    pub match_over: bool,
    pub winner_slot: Option<u8>,
}
