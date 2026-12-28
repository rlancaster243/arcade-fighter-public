use serde::{Deserialize, Serialize};

/// Fixed-point Q8: 256 raw units = 1 logical unit (typically 1 px).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Fixed {
    pub raw: i32,
}

impl Fixed {
    pub const SCALE: i32 = 256;
    pub const ZERO: Self = Self { raw: 0 };
    pub const ONE: Self = Self { raw: 256 };

    pub const fn new(raw: i32) -> Self {
        Self { raw }
    }

    pub const fn from_pixels(pixels: i32) -> Self {
        Self {
            raw: pixels.wrapping_mul(Self::SCALE),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: Fixed,
    pub y: Fixed,
}

impl Vec2 {
    pub const ZERO: Self = Self {
        x: Fixed::ZERO,
        y: Fixed::ZERO,
    };

    pub const fn new(x: Fixed, y: Fixed) -> Self {
        Self { x, y }
    }
}

/// SplitMix64 PRNG; state is part of `GameSnapshot` for determinism.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeededRNG {
    pub state: u64,
}

impl SeededRNG {
    pub const fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    pub fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn next_bounded(&mut self, upper: u64) -> u64 {
        if upper == 0 {
            return 0;
        }
        self.next() % upper
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Button {
    LightPunch = 0,
    HeavyPunch = 1,
    LightKick = 2,
    HeavyKick = 3,
}

impl Button {
    pub const ALL: [Button; 4] = [
        Button::LightPunch,
        Button::HeavyPunch,
        Button::LightKick,
        Button::HeavyKick,
    ];

    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::LightPunch),
            1 => Some(Self::HeavyPunch),
            2 => Some(Self::LightKick),
            3 => Some(Self::HeavyKick),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(i8)]
pub enum Direction {
    #[default]
    Neutral = 0,
    DownLeft = 1,
    Down = 2,
    DownRight = 3,
    Left = 4,
    Right = 6,
    UpLeft = 7,
    Up = 8,
    UpRight = 9,
}

impl Direction {
    pub const fn from_raw(raw: i8) -> Option<Self> {
        match raw {
            0 => Some(Self::Neutral),
            1 => Some(Self::DownLeft),
            2 => Some(Self::Down),
            3 => Some(Self::DownRight),
            4 => Some(Self::Left),
            6 => Some(Self::Right),
            7 => Some(Self::UpLeft),
            8 => Some(Self::Up),
            9 => Some(Self::UpRight),
            _ => None,
        }
    }
}

/// Per-player input for one simulation tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct InputFrame {
    pub direction: Direction,
    pub buttons: u8,
}

impl InputFrame {
    pub const fn new(direction: Direction, buttons: u8) -> Self {
        Self { direction, buttons }
    }

    pub const fn pressed(&self, button: Button) -> bool {
        (self.buttons & (1u8 << (button as u8))) != 0
    }

    pub fn set(&mut self, button: Button, pressed: bool) {
        let mask = 1u8 << (button as u8);
        if pressed {
            self.buttons |= mask;
        } else {
            self.buttons &= !mask;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum PlayerSlot {
    P1 = 0,
    P2 = 1,
}

impl PlayerSlot {
    pub const ALL: [PlayerSlot; 2] = [PlayerSlot::P1, PlayerSlot::P2];

    pub const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::P1),
            1 => Some(Self::P2),
            _ => None,
        }
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn opponent(self) -> Self {
        match self {
            Self::P1 => Self::P2,
            Self::P2 => Self::P1,
        }
    }
}

/// Integer axis-aligned box relative to fighter anchor; faces right when stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Hitbox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Hitbox {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum GuardLevel {
    High = 0,
    #[default]
    Mid = 1,
    Low = 2,
    ThrowAttack = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum MoveInputKind {
    #[default]
    Normal = 0,
    Special = 1,
    SuperMove = 2,
    ThrowMove = 3,
}

/// How hard an attack hits. Orders the chain routes (a normal chains into any stronger normal, then
/// into a special, then into a super) and scales hitstop.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[repr(u8)]
pub enum StrikeStrength {
    #[default]
    Light = 0,
    Medium = 1,
    Heavy = 2,
    Special = 3,
    Super = 4,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct MoveFrameBoxes {
    pub hit: Vec<Hitbox>,
    pub hurt: Vec<Hitbox>,
    pub push: Vec<Hitbox>,
    pub throw_boxes: Vec<Hitbox>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hurt_by_tick: Option<Vec<Option<Vec<Hitbox>>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whiff_by_recovery: Option<Vec<Vec<Hitbox>>>,
}

pub const DEFAULT_LAUNCH_GRAVITY_STEP: i32 = 32;

const fn default_launch_gravity_step() -> i32 {
    DEFAULT_LAUNCH_GRAVITY_STEP
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct LaunchVector {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LaunchProfile {
    #[serde(default)]
    pub ground: Option<LaunchVector>,
    #[serde(default)]
    pub air: Option<LaunchVector>,
    #[serde(default)]
    pub gravity: Option<i32>,
    #[serde(default = "default_launch_gravity_step")]
    pub gravity_step: i32,
    #[serde(default)]
    pub bounce_y: i32,
    #[serde(default)]
    pub wall_splat_ticks: i32,
}

impl Default for LaunchProfile {
    fn default() -> Self {
        Self {
            ground: None,
            air: None,
            gravity: None,
            gravity_step: DEFAULT_LAUNCH_GRAVITY_STEP,
            bounce_y: 0,
            wall_splat_ticks: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MoveHit {
    pub active_frame: i32,
    pub damage: i32,
    pub hitstun: i32,
    pub blockstun: i32,
    pub hitstop: i32,
    #[serde(default)]
    pub launch: Option<LaunchProfile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FrameVelocity {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProjectileSpawn {
    pub speed: i32,
    pub lifetime: i32,
    pub hitbox: Hitbox,
    pub damage: i32,
    pub max_on_screen: i32,
    pub spawn_count: i32,
    pub hits_airborne: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CounterWindow {
    pub start_tick: i32,
    pub end_tick: i32,
    pub follow_up_move_id: String,
}

/// Optional exponential decay profile for melee pushback slides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct SlideProfile {
    pub ticks: i32,
    pub keep_q8: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct MoveDef {
    pub id: String,
    pub name: String,
    pub input_kind: MoveInputKind,
    pub startup: i32,
    pub active: i32,
    pub recovery: i32,
    pub frames: MoveFrameBoxes,
    pub damage: i32,
    pub chip: i32,
    pub hitstun: i32,
    pub blockstun: i32,
    pub pushback_hit: i32,
    pub pushback_block: i32,
    pub meter_gain: i32,
    pub hitstop: i32,
    pub guard_level: GuardLevel,
    /// Only valid with [`GuardLevel::Mid`]: beats a crouching guard, so it must be blocked standing.
    /// Unlike [`GuardLevel::High`], it does not whiff over crouching defenders.
    pub overhead: bool,
    pub unblockable: bool,
    pub armor_hits: i32,
    pub projectile: Option<ProjectileSpawn>,
    pub velocities: Vec<FrameVelocity>,
    pub invulnerable_frames: Vec<i32>,
    pub whiffs_vs_airborne: bool,
    pub counter: Option<CounterWindow>,
    pub hits: Vec<MoveHit>,
    pub strength: StrikeStrength,
    /// The last hit of the move knocks down instead of causing hitstun.
    pub knockdown: bool,
    #[serde(default)]
    pub slide_hit: Option<SlideProfile>,
    #[serde(default)]
    pub slide_block: Option<SlideProfile>,
    #[serde(default)]
    pub launch: Option<LaunchProfile>,
}

impl MoveDef {
    /// Returns whether `active_index` is the final hit of this move, matching collision resolution.
    pub fn is_final_hit(&self, active_index: i32) -> bool {
        self.hits.iter().all(|h| h.active_frame <= active_index)
    }

    /// Selects the effective launch profile for a hit on `active_index`.
    /// Per-hit launch replaces the move-level launch in full; move-level launch applies on final
    /// hits only.
    pub fn launch_for_hit(&self, active_index: i32) -> Option<LaunchProfile> {
        if self.hits.is_empty() {
            return self.launch;
        }
        let spec = self.hits.iter().find(|h| h.active_frame == active_index)?;
        if spec.launch.is_some() {
            spec.launch
        } else if self.is_final_hit(active_index) {
            self.launch
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum FighterStateKind {
    #[default]
    Idle = 0,
    WalkForward = 1,
    WalkBack = 2,
    Crouch = 3,
    JumpStartup = 4,
    Airborne = 5,
    Landing = 6,
    AttackStartup = 7,
    AttackActive = 8,
    AttackRecovery = 9,
    Hitstun = 10,
    BlockstunStand = 11,
    BlockstunCrouch = 12,
    Knockdown = 13,
    Getup = 14,
    ThrowStartup = 15,
    Throwing = 16,
    BeingThrown = 17,
    Ko = 18,
    Win = 19,
    DashForward = 20,
    DashBack = 21,
}

impl FighterStateKind {
    pub fn from_swift_name(name: &str) -> Option<Self> {
        match name.trim() {
            "idle" => Some(Self::Idle),
            "walkForward" => Some(Self::WalkForward),
            "walkBack" => Some(Self::WalkBack),
            "crouch" => Some(Self::Crouch),
            "jumpStartup" => Some(Self::JumpStartup),
            "airborne" => Some(Self::Airborne),
            "landing" => Some(Self::Landing),
            "attackStartup" => Some(Self::AttackStartup),
            "attackActive" => Some(Self::AttackActive),
            "attackRecovery" => Some(Self::AttackRecovery),
            "hitstun" => Some(Self::Hitstun),
            "blockstunStand" => Some(Self::BlockstunStand),
            "blockstunCrouch" => Some(Self::BlockstunCrouch),
            "knockdown" => Some(Self::Knockdown),
            "getup" => Some(Self::Getup),
            "throwStartup" => Some(Self::ThrowStartup),
            "throwing" => Some(Self::Throwing),
            "beingThrown" => Some(Self::BeingThrown),
            "ko" => Some(Self::Ko),
            "win" => Some(Self::Win),
            "dashForward" => Some(Self::DashForward),
            "dashBack" => Some(Self::DashBack),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HurtboxSet {
    pub state: FighterStateKind,
    pub boxes: Vec<Hitbox>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MovementParams {
    pub walk_accel_q8: i32,
    pub idle_keep_q8: i32,
    pub crouch_keep_q8: i32,
    pub attack_keep_q8: i32,
    pub landing_keep_q8: i32,
    pub dash_forward_pct: Vec<i32>,
    pub dash_back_pct: Vec<i32>,
    pub jump_forward_x: i32,
    pub jump_back_x: i32,
    pub landing_ticks: i32,
}

impl MovementParams {
    pub const LEGACY_WALK_ACCEL_Q8: i32 = 128;
    pub const LEGACY_KEEP_Q8: i32 = 128;
    pub const LEGACY_LANDING_TICKS: i32 = 3;
    pub const LEGACY_DASH_FORWARD_PCT: [i32; 14] =
        [50, 90, 100, 100, 100, 95, 90, 80, 70, 55, 40, 30, 20, 15];
    pub const LEGACY_DASH_BACK_PCT: [i32; 16] =
        [60, 100, 100, 95, 85, 75, 60, 50, 40, 30, 20, 10, 0, 0, 0, 0];

    pub const fn legacy_jump_forward_x(walk_forward: i32) -> i32 {
        704 + walk_forward / 4
    }

    pub const fn legacy_jump_back_x(walk_back: i32) -> i32 {
        640 + walk_back / 4
    }

    pub fn legacy(walk_forward: i32, walk_back: i32) -> Self {
        Self {
            walk_accel_q8: Self::LEGACY_WALK_ACCEL_Q8,
            idle_keep_q8: Self::LEGACY_KEEP_Q8,
            crouch_keep_q8: Self::LEGACY_KEEP_Q8,
            attack_keep_q8: Self::LEGACY_KEEP_Q8,
            landing_keep_q8: Self::LEGACY_KEEP_Q8,
            dash_forward_pct: Self::LEGACY_DASH_FORWARD_PCT.to_vec(),
            dash_back_pct: Self::LEGACY_DASH_BACK_PCT.to_vec(),
            jump_forward_x: Self::legacy_jump_forward_x(walk_forward),
            jump_back_x: Self::legacy_jump_back_x(walk_back),
            landing_ticks: Self::LEGACY_LANDING_TICKS,
        }
    }
}

impl Default for MovementParams {
    fn default() -> Self {
        Self::legacy(3 * Fixed::SCALE, 2 * Fixed::SCALE)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FighterDef {
    pub schema_version: i32,
    pub id: String,
    pub display_name: String,
    pub archetype: String,
    pub game_plan: String,
    pub health: i32,
    pub walk_forward: i32,
    pub walk_back: i32,
    pub jump_velocity_y: i32,
    pub gravity: i32,
    #[serde(default)]
    pub movement: MovementParams,
    pub pushbox: Hitbox,
    pub hurtboxes: Vec<HurtboxSet>,
    pub sprite_sheet_path: String,
    pub moves: Vec<MoveDef>,
}

impl FighterDef {
    pub fn fallback(id: &str) -> Self {
        let walk_forward = 3 * Fixed::SCALE;
        let walk_back = 2 * Fixed::SCALE;
        Self {
            schema_version: 1,
            id: id.to_string(),
            display_name: id.to_string(),
            archetype: "balanced".to_string(),
            game_plan: "fallback".to_string(),
            health: 1000,
            walk_forward,
            walk_back,
            jump_velocity_y: -14 * Fixed::SCALE,
            gravity: 1,
            movement: MovementParams::legacy(walk_forward, walk_back),
            pushbox: Hitbox::new(-20, -90, 40, 90),
            hurtboxes: Vec::new(),
            sprite_sheet_path: String::new(),
            moves: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FighterState {
    pub kind: FighterStateKind,
    pub timer: i32,
    pub position: Vec2,
    pub velocity: Vec2,
    pub facing_right: bool,
    pub health: i32,
    pub meter: i32,
    pub active_move_id: String,
    pub executing_move_id: String,
    pub state_tick: i32,
    pub attack_contact: bool,
    pub strike_spent: bool,
    pub armor_remaining: i32,
    /// Latest command waiting for a chance to come out: a move id or a dash command.
    pub buffered_move_id: String,
    /// Unfrozen ticks the buffered command stays live.
    pub buffer_ticks: i32,
    /// Ground speed in Q8 px/tick (world X) that friction is still wearing down. Walks and dashes
    /// feed it; attacks inherit it, so a strike out of a run keeps moving.
    pub momentum_x: i32,
    /// Signed Q8 distance (world X) this fighter still has to slide from the last contact.
    pub pushback_remaining: i32,
    /// Attacks that have hit this fighter in the current combo.
    pub combo_count: i32,
    /// Total ticks for the active configured pushback slide, or 0 for legacy decay.
    #[serde(default)]
    pub slide_total_ticks: i32,
    /// Remaining unfrozen ticks for the active configured pushback slide, or 0 for legacy decay.
    #[serde(default)]
    pub slide_ticks_left: i32,
    /// Per-tick retention factor (Q8, 128..=255) for the active configured pushback slide, or 0 for legacy decay.
    #[serde(default)]
    pub slide_keep_q8: i32,
    /// Whether an explicit launch reaction currently owns this fighter's Hitstun/air trajectory.
    #[serde(default)]
    pub launch_active: bool,
    /// Number of accepted launch contacts in the current continuous launch reaction.
    #[serde(default)]
    pub juggle_count: i32,
    /// Active per-tick launch gravity (Q8 px/tick^2) retained across juggle contacts until reset.
    #[serde(default)]
    pub launch_gravity: i32,
    /// Armed floor-bounce upward Y velocity (Q8 px/tick, negative), or 0 when unarmed/spent.
    #[serde(default)]
    pub bounce_y: i32,
    /// Armed wall-splat hold duration in unfrozen ticks, or 0 when unarmed/spent.
    #[serde(default)]
    pub wall_splat_ticks: i32,
    /// Remaining unfrozen ticks of an active wall-splat hold.
    #[serde(default)]
    pub wall_hold_left: i32,
    /// Whether this launch reaction has already consumed its one secondary effect (bounce or wall splat).
    #[serde(default)]
    pub secondary_used: bool,
}

impl Default for FighterState {
    fn default() -> Self {
        Self {
            kind: FighterStateKind::Idle,
            timer: 0,
            position: Vec2::ZERO,
            velocity: Vec2::ZERO,
            facing_right: true,
            health: 1000,
            meter: 0,
            active_move_id: String::new(),
            executing_move_id: String::new(),
            state_tick: 0,
            attack_contact: false,
            strike_spent: false,
            armor_remaining: 0,
            buffered_move_id: String::new(),
            buffer_ticks: 0,
            momentum_x: 0,
            pushback_remaining: 0,
            combo_count: 0,
            slide_total_ticks: 0,
            slide_ticks_left: 0,
            slide_keep_q8: 0,
            launch_active: false,
            juggle_count: 0,
            launch_gravity: 0,
            bounce_y: 0,
            wall_splat_ticks: 0,
            wall_hold_left: 0,
            secondary_used: false,
        }
    }
}

/// Contact data a projectile carries from the move that fired it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct ProjectileImpact {
    pub hitstun: i32,
    pub blockstun: i32,
    pub pushback_hit: i32,
    pub pushback_block: i32,
    pub hitstop: i32,
    pub meter_gain: i32,
    pub strength: StrikeStrength,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Projectile {
    pub id: u32,
    pub owner: PlayerSlot,
    pub position: Vec2,
    pub velocity: Vec2,
    pub hitbox: Hitbox,
    pub damage: i32,
    pub lifetime_ticks: i32,
    pub active: bool,
    pub hits_airborne: bool,
    pub impact: ProjectileImpact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum GameEventKind {
    #[default]
    None = 0,
    Hit = 1,
    Block = 2,
    Chip = 3,
    ThrowHit = 4,
    Knockdown = 5,
    RoundStart = 6,
    RoundEnd = 7,
    MatchWin = 8,
    TimeOver = 9,
    Whiff = 10,
    /// Armor took the hit: no damage and no stun. A melee hit still freezes both fighters.
    ArmorAbsorb = 11,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GameEvent {
    pub kind: GameEventKind,
    pub tick: i32,
    pub attacker: PlayerSlot,
    pub defender: PlayerSlot,
    pub move_id: String,
    pub damage: i32,
}

impl Default for GameEvent {
    fn default() -> Self {
        Self {
            kind: GameEventKind::None,
            tick: 0,
            attacker: PlayerSlot::P1,
            defender: PlayerSlot::P2,
            move_id: String::new(),
            damage: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MatchRules {
    pub round_number: i32,
    pub p1_rounds_won: i32,
    pub p2_rounds_won: i32,
    pub round_tick: i32,
    pub hitstop_remaining: i32,
    pub round_over: bool,
    pub match_over: bool,
    pub winner: Option<PlayerSlot>,
}

impl MatchRules {
    /// Ticks per round at 60 Hz (99 s).
    pub const ROUND_TICK_LIMIT: i32 = 5940;
    pub const ROUNDS_TO_WIN: i32 = 2;
    pub const MAX_ROUNDS: i32 = 5;
    pub const SUPER_METER_COST: i32 = 1000;
    pub const METER_CAP: i32 = 1000;

    pub fn display_seconds(&self) -> i32 {
        let remaining = Self::ROUND_TICK_LIMIT - self.round_tick;
        let sec = (remaining + 59) / 60;
        sec.max(0)
    }
}

impl Default for MatchRules {
    fn default() -> Self {
        Self {
            round_number: 1,
            p1_rounds_won: 0,
            p2_rounds_won: 0,
            round_tick: 0,
            hitstop_remaining: 0,
            round_over: false,
            match_over: false,
            winner: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GameSnapshot {
    pub tick: i32,
    pub rng: SeededRNG,
    pub fighters: Vec<FighterState>,
    pub projectiles: Vec<Projectile>,
    pub rules: MatchRules,
    pub events: Vec<GameEvent>,
    pub fighter_ids: Vec<String>,
    pub fighter_start_health: Vec<i32>,
}

impl Default for GameSnapshot {
    fn default() -> Self {
        Self {
            tick: 0,
            rng: SeededRNG::new(1),
            fighters: Vec::new(),
            projectiles: Vec::new(),
            rules: MatchRules::default(),
            events: Vec::new(),
            fighter_ids: Vec::new(),
            fighter_start_health: Vec::new(),
        }
    }
}

impl GameSnapshot {
    pub fn state_hash(&self) -> u64 {
        crate::state_hash::StateHash::hash(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Difficulty {
    Easy = 0,
    Normal = 1,
    Hard = 2,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Normal => "normal",
            Self::Hard => "hard",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "easy" | "0" => Some(Self::Easy),
            "normal" | "1" => Some(Self::Normal),
            "hard" | "2" => Some(Self::Hard),
            _ => None,
        }
    }
}

pub trait AIController: Send + Sync {
    fn inputs(&self, slot: PlayerSlot, snapshot: &GameSnapshot, rng: &mut SeededRNG) -> InputFrame;
}

pub trait MotionParsing: Send + Sync {
    fn apply(&mut self, inputs: &[InputFrame], snapshot: &mut GameSnapshot);
}

pub trait FighterStepping: Send + Sync {
    fn step_fighters(&mut self, snapshot: &mut GameSnapshot);
}

pub trait CollisionResolving: Send + Sync {
    fn resolve_movement(&mut self, snapshot: &mut GameSnapshot);
    fn resolve_hits(&mut self, snapshot: &mut GameSnapshot);
}

pub trait MatchDirecting: Send + Sync {
    fn apply_rules(&mut self, snapshot: &mut GameSnapshot);
}
