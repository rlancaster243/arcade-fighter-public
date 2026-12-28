use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

use crate::contracts::{
    CounterWindow, DEFAULT_LAUNCH_GRAVITY_STEP, Direction, FighterDef, FighterStateKind,
    FrameVelocity, GuardLevel, Hitbox, InputFrame, LaunchProfile, LaunchVector, MoveDef,
    MoveFrameBoxes, MoveHit, MoveInputKind, MovementParams, ProjectileSpawn, SlideProfile,
    StrikeStrength,
};
use crate::simulation::{Simulation, SimulationBootstrap};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FighterLoadError {
    #[error("wrong schema version: {0}")]
    WrongSchemaVersion(i32),
    #[error("duplicate move id: {0}")]
    DuplicateMoveID(String),
    #[error("negative frame count: {0}")]
    NegativeFrameCount(String),
    #[error("frame box count mismatch: {0}")]
    FrameBoxCountMismatch(String),
    #[error("missing sprite name: {0}")]
    MissingSpriteName(String),
    #[error("unblockable non-throw: {0}")]
    UnblockableNonThrow(String),
    #[error("overhead without mid guard: {0}")]
    OverheadNonMid(String),
    #[error("overhead on a projectile move: {0}")]
    OverheadProjectile(String),
    #[error("empty game plan")]
    EmptyGamePlan,
    #[error("invalid guard: {0}")]
    InvalidGuard(String),
    #[error("unknown state: {0}")]
    UnknownState(String),
    #[error("file not found: {0}")]
    FileNotFound(String),
    #[error("decode failed: {0}")]
    DecodeFailed(String),
    #[error("missing sheet file")]
    MissingSheetFile,
    #[error("negative armor hits: {0}")]
    NegativeArmorHits(String),
    #[error("invalid projectile lifetime: {0}")]
    InvalidProjectileLifetime(String),
    #[error("invalid projectile spawn count: {0}")]
    InvalidProjectileSpawnCount(String),
    #[error("invalid projectile max on screen: {0}")]
    InvalidProjectileMaxOnScreen(String),
    #[error("invalid projectile damage: {0}")]
    InvalidProjectileDamage(String),
    #[error("invalid projectile hitbox: {0}")]
    InvalidProjectileHitbox(String),
    #[error("velocity frame count mismatch: {0}")]
    VelocityFrameCount(String),
    #[error("invalid invulnerable frame: {0}")]
    InvalidInvulnerableFrame(String),
    #[error("whiffs vs airborne non-throw: {0}")]
    WhiffsVsAirborneNonThrow(String),
    #[error("invalid counter window: {0}")]
    InvalidCounterWindow(String),
    #[error("missing counter follow-up: {0}")]
    MissingCounterFollowUp(String),
    #[error("invalid multi-hit: {0}")]
    InvalidMultiHit(String),
    #[error("unknown strength: {0}")]
    UnknownStrength(String),
    #[error("negative walk speed")]
    NegativeWalkSpeed,
    #[error("invalid movement parameter: {0}")]
    InvalidMovement(String),
    #[error("invalid slide profile: {0}")]
    InvalidSlideProfile(String),
    #[error("invalid launch profile: {0}")]
    InvalidLaunchProfile(String),
    #[error("invalid hurtbox profile: {0}")]
    InvalidHurtboxProfile(String),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FighterJSON {
    pub schema_version: i32,
    pub id: String,
    pub display_name: String,
    pub archetype: String,
    pub game_plan: String,
    pub health: i32,
    pub walk_forward: i32,
    pub walk_back: i32,
    #[serde(default)]
    pub movement: Option<MovementJSON>,
    pub jump: JumpJSON,
    pub pushbox: BoxJSON,
    pub hurtboxes: Vec<HurtboxJSON>,
    pub sprite_sheet: String,
    pub sheet_meta: String,
    pub moves: Vec<MoveJSON>,
}

#[derive(Debug, Deserialize)]
pub struct BoxJSON {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MovementJSON {
    #[serde(default)]
    pub walk_accel_q8: Option<i32>,
    #[serde(default)]
    pub idle_keep_q8: Option<i32>,
    #[serde(default)]
    pub crouch_keep_q8: Option<i32>,
    #[serde(default)]
    pub attack_keep_q8: Option<i32>,
    #[serde(default)]
    pub landing_keep_q8: Option<i32>,
    #[serde(default)]
    pub dash_forward_pct: Option<Vec<i32>>,
    #[serde(default)]
    pub dash_back_pct: Option<Vec<i32>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JumpJSON {
    pub velocity_y: i32,
    pub gravity: i32,
    #[serde(default)]
    pub forward_x: Option<i32>,
    #[serde(default)]
    pub back_x: Option<i32>,
    #[serde(default)]
    pub landing_ticks: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct HurtboxJSON {
    pub state: String,
    pub boxes: Vec<BoxJSON>,
}

#[derive(Debug, Deserialize)]
pub struct MoveInputJSON {
    pub button: Option<String>,
    pub stance: Option<String>,
    pub motion: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveFramesJSON {
    pub hit: Option<Vec<BoxJSON>>,
    pub hurt: Option<Vec<BoxJSON>>,
    pub push: Option<Vec<BoxJSON>>,
    #[serde(rename = "throw")]
    pub throw_boxes: Option<Vec<BoxJSON>>,
    #[serde(default)]
    pub hurt_by_tick: Option<serde_json::Value>,
    #[serde(default)]
    pub whiff_by_recovery: Option<serde_json::Value>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct VelocityJSON {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectileJSON {
    pub speed: i32,
    pub lifetime: i32,
    pub hitbox: BoxJSON,
    pub damage: i32,
    pub max_on_screen: i32,
    pub spawn_count: i32,
    pub hits_airborne: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CounterJSON {
    pub start_tick: i32,
    pub end_tick: i32,
    #[serde(rename = "followUpMoveID")]
    pub follow_up_move_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HitJSON {
    pub active_frame: i32,
    pub damage: i32,
    pub hitstun: i32,
    pub blockstun: i32,
    pub hitstop: i32,
    #[serde(default)]
    pub launch: Option<LaunchProfileJSON>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveJSON {
    pub id: String,
    pub name: String,
    pub sprite: Option<String>,
    pub input: MoveInputJSON,
    pub startup: i32,
    pub active: i32,
    pub recovery: i32,
    pub frames: MoveFramesJSON,
    pub damage: i32,
    pub chip: i32,
    pub hitstun: i32,
    pub blockstun: i32,
    pub pushback_hit: i32,
    pub pushback_block: i32,
    pub meter_gain: i32,
    pub hitstop: i32,
    #[serde(rename = "guard")]
    pub guard_kind: String,
    pub overhead: Option<bool>,
    pub unblockable: Option<bool>,
    pub armor_hits: Option<i32>,
    pub projectile: Option<ProjectileJSON>,
    pub velocities: Option<Vec<VelocityJSON>>,
    pub invulnerable_frames: Option<Vec<i32>>,
    pub whiffs_vs_airborne: Option<bool>,
    pub counter: Option<CounterJSON>,
    pub hits: Option<Vec<HitJSON>>,
    pub strength: Option<String>,
    pub knockdown: Option<bool>,
    #[serde(default)]
    pub slide_hit: Option<SlideProfileJSON>,
    #[serde(default)]
    pub slide_block: Option<SlideProfileJSON>,
    #[serde(default)]
    pub launch: Option<LaunchProfileJSON>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlideProfileJSON {
    pub ticks: i32,
    pub keep_q8: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchVectorJSON {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchProfileJSON {
    #[serde(default)]
    pub ground: Option<LaunchVectorJSON>,
    #[serde(default)]
    pub air: Option<LaunchVectorJSON>,
    #[serde(default)]
    pub gravity: Option<i32>,
    #[serde(default)]
    pub gravity_step: Option<i32>,
    #[serde(default)]
    pub bounce_y: Option<i32>,
    #[serde(default)]
    pub wall_splat_ticks: Option<i32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetFrameJSON {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub anchor_x: i32,
    pub anchor_y: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScaledSheetJSON {
    #[allow(dead_code)]
    texel_scale: Option<i32>,
    frames: Vec<SheetFrameJSON>,
}

pub struct SheetJSONShape;

impl SheetJSONShape {
    pub fn is_bare_array(data: &[u8]) -> bool {
        for &b in data {
            match b {
                0x20 | 0x09 | 0x0A | 0x0D => continue,
                _ => return b == b'[',
            }
        }
        false
    }
}

fn map_box(b: &BoxJSON) -> Hitbox {
    Hitbox::new(b.x, b.y, b.w, b.h)
}

fn parse_guard(raw: &str) -> Result<GuardLevel, FighterLoadError> {
    match raw.to_ascii_lowercase().as_str() {
        "high" => Ok(GuardLevel::High),
        "mid" => Ok(GuardLevel::Mid),
        "low" => Ok(GuardLevel::Low),
        "throw" => Ok(GuardLevel::ThrowAttack),
        _ => Err(FighterLoadError::InvalidGuard(raw.to_string())),
    }
}

fn parse_state_kind(raw: &str) -> Result<FighterStateKind, FighterLoadError> {
    FighterStateKind::from_swift_name(raw)
        .ok_or_else(|| FighterLoadError::UnknownState(raw.trim().to_string()))
}

fn classify_move_input(input: &MoveInputJSON) -> MoveInputKind {
    if input.motion.as_deref() == Some("236236") {
        return MoveInputKind::SuperMove;
    }
    if input.motion.is_some() {
        return MoveInputKind::Special;
    }
    if input.button.is_none() && input.stance.is_none() {
        return MoveInputKind::Normal;
    }
    if input.stance.as_deref() == Some("throw") {
        return MoveInputKind::ThrowMove;
    }
    MoveInputKind::Normal
}

/// Explicit `strength`, or the default for the input: LP light, LK medium, HP/HK heavy.
fn strike_strength(move_json: &MoveJSON) -> Result<StrikeStrength, FighterLoadError> {
    if let Some(raw) = move_json.strength.as_deref() {
        return match raw {
            "light" => Ok(StrikeStrength::Light),
            "medium" => Ok(StrikeStrength::Medium),
            "heavy" => Ok(StrikeStrength::Heavy),
            "special" => Ok(StrikeStrength::Special),
            "super" => Ok(StrikeStrength::Super),
            _ => Err(FighterLoadError::UnknownStrength(format!(
                "{}: {raw}",
                move_json.id
            ))),
        };
    }
    Ok(match classify_move_input(&move_json.input) {
        MoveInputKind::SuperMove => StrikeStrength::Super,
        MoveInputKind::Special => StrikeStrength::Special,
        MoveInputKind::ThrowMove => StrikeStrength::Heavy,
        MoveInputKind::Normal => match move_json.input.button.as_deref() {
            Some("HP" | "HK") => StrikeStrength::Heavy,
            Some("LK") => StrikeStrength::Medium,
            _ => StrikeStrength::Light,
        },
    })
}

/// Offline authoring operation for baking a move's `velocities` root-travel curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootTravelOp {
    /// Replaces the current authored velocity `[vx, vy]` (raw Q8 per tick).
    Set([i64; 2]),
    /// Adds `[dvx, dvy]` to the current authored velocity for this and subsequent ticks.
    Add([i64; 2]),
    /// Adds a one-tick local displacement `[ox, oy]` without changing the authored velocity.
    Offset([i64; 2]),
}

pub struct FighterValidator;

impl FighterValidator {
    pub fn validate(
        fighter: &FighterJSON,
        sheet: &[SheetFrameJSON],
        fighter_dir: &Path,
    ) -> Result<FighterDef, FighterLoadError> {
        Self::validate_inner(fighter, sheet, Some(fighter_dir))
    }

    pub fn validate_embedded(
        fighter: &FighterJSON,
        sheet: &[SheetFrameJSON],
    ) -> Result<FighterDef, FighterLoadError> {
        Self::validate_inner(fighter, sheet, None)
    }

    fn validate_movement(fighter: &FighterJSON) -> Result<MovementParams, FighterLoadError> {
        let mut params = MovementParams::legacy(fighter.walk_forward, fighter.walk_back);
        let id = &fighter.id;
        let err = |field: &str, msg: String| {
            FighterLoadError::InvalidMovement(format!("{id}: {field} {msg}"))
        };

        if let Some(m) = &fighter.movement {
            if let Some(v) = m.walk_accel_q8 {
                if !(1..=256).contains(&v) {
                    return Err(err("movement.walkAccelQ8", format!("must be in 1..=256 (got {v})")));
                }
                params.walk_accel_q8 = v;
            }
            for (field, opt, target) in [
                ("movement.idleKeepQ8", m.idle_keep_q8, &mut params.idle_keep_q8),
                ("movement.crouchKeepQ8", m.crouch_keep_q8, &mut params.crouch_keep_q8),
                ("movement.attackKeepQ8", m.attack_keep_q8, &mut params.attack_keep_q8),
                ("movement.landingKeepQ8", m.landing_keep_q8, &mut params.landing_keep_q8),
            ] {
                if let Some(v) = opt {
                    if !(0..=255).contains(&v) {
                        return Err(err(field, format!("must be in 0..=255 (got {v})")));
                    }
                    *target = v;
                }
            }
            if let Some(curve) = &m.dash_forward_pct {
                if !(7..=32).contains(&curve.len()) {
                    return Err(err(
                        "movement.dashForwardPct",
                        format!("length must be in 7..=32 (got {})", curve.len()),
                    ));
                }
                for (i, &v) in curve.iter().enumerate() {
                    if !(0..=100).contains(&v) {
                        return Err(err(
                            "movement.dashForwardPct",
                            format!("sample[{i}] must be in 0..=100 (got {v})"),
                        ));
                    }
                }
                if !curve.contains(&100) {
                    return Err(err(
                        "movement.dashForwardPct",
                        "must contain at least one 100 peak".to_string(),
                    ));
                }
                params.dash_forward_pct = curve.clone();
            }
            if let Some(curve) = &m.dash_back_pct {
                if !(11..=32).contains(&curve.len()) {
                    return Err(err(
                        "movement.dashBackPct",
                        format!("length must be in 11..=32 (got {})", curve.len()),
                    ));
                }
                for (i, &v) in curve.iter().enumerate() {
                    if !(0..=100).contains(&v) {
                        return Err(err(
                            "movement.dashBackPct",
                            format!("sample[{i}] must be in 0..=100 (got {v})"),
                        ));
                    }
                }
                if !curve.contains(&100) {
                    return Err(err(
                        "movement.dashBackPct",
                        "must contain at least one 100 peak".to_string(),
                    ));
                }
                let n = curve.len();
                if curve[n - 5] <= 0 || curve[n - 4..].iter().any(|&v| v != 0) {
                    return Err(err(
                        "movement.dashBackPct",
                        "must end in exactly four zeros immediately preceded by a positive sample"
                            .to_string(),
                    ));
                }
                params.dash_back_pct = curve.clone();
            }
        }

        if let Some(v) = fighter.jump.forward_x {
            if !(0..=2048).contains(&v) {
                return Err(err("jump.forwardX", format!("must be in 0..=2048 (got {v})")));
            }
            params.jump_forward_x = v;
        }
        if let Some(v) = fighter.jump.back_x {
            if !(0..=2048).contains(&v) {
                return Err(err("jump.backX", format!("must be in 0..=2048 (got {v})")));
            }
            params.jump_back_x = v;
        }
        if let Some(v) = fighter.jump.landing_ticks {
            if !(1..=12).contains(&v) {
                return Err(err("jump.landingTicks", format!("must be in 1..=12 (got {v})")));
            }
            params.landing_ticks = v;
        }

        Ok(params)
    }

    fn validate_inner(
        fighter: &FighterJSON,
        _sheet: &[SheetFrameJSON],
        fighter_dir: Option<&Path>,
    ) -> Result<FighterDef, FighterLoadError> {
        if fighter.schema_version != 1 {
            return Err(FighterLoadError::WrongSchemaVersion(fighter.schema_version));
        }
        if fighter.game_plan.trim().is_empty() {
            return Err(FighterLoadError::EmptyGamePlan);
        }
        if fighter.walk_forward < 0 || fighter.walk_back < 0 {
            return Err(FighterLoadError::NegativeWalkSpeed);
        }

        let mut seen_move_ids = HashSet::new();
        let mut moves = Vec::with_capacity(fighter.moves.len());

        for (move_idx, move_json) in fighter.moves.iter().enumerate() {
            if !seen_move_ids.insert(move_json.id.clone()) {
                return Err(FighterLoadError::DuplicateMoveID(move_json.id.clone()));
            }
            if move_json.startup < 0 || move_json.active < 0 || move_json.recovery < 0 {
                return Err(FighterLoadError::NegativeFrameCount(move_json.id.clone()));
            }
            let guard_level = parse_guard(&move_json.guard_kind)?;
            let unblockable = move_json.unblockable.unwrap_or(false);
            if unblockable && guard_level != GuardLevel::ThrowAttack {
                return Err(FighterLoadError::UnblockableNonThrow(move_json.id.clone()));
            }
            let overhead = move_json.overhead.unwrap_or(false);
            if overhead && guard_level != GuardLevel::Mid {
                return Err(FighterLoadError::OverheadNonMid(move_json.id.clone()));
            }
            // Projectiles always hit as a plain mid, so the flag would be silently ignored.
            if overhead && move_json.projectile.is_some() {
                return Err(FighterLoadError::OverheadProjectile(move_json.id.clone()));
            }
            let armor_hits = move_json.armor_hits.unwrap_or(0);
            if armor_hits < 0 {
                return Err(FighterLoadError::NegativeArmorHits(move_json.id.clone()));
            }
            let whiffs_vs_airborne = move_json.whiffs_vs_airborne.unwrap_or(false);
            if whiffs_vs_airborne && guard_level != GuardLevel::ThrowAttack {
                return Err(FighterLoadError::WhiffsVsAirborneNonThrow(
                    move_json.id.clone(),
                ));
            }

            let projectile = Self::validate_projectile(move_json)?;
            let velocities = Self::validate_velocities(move_json)?;
            let invulnerable_frames = Self::validate_invulnerable_frames(move_json)?;
            let input_kind = classify_move_input(&move_json.input);
            let hits =
                Self::validate_hits(&fighter.id, move_idx, move_json, guard_level, input_kind)?;
            let counter = Self::validate_counter_window(move_json)?;
            let (slide_hit, slide_block) =
                Self::validate_slide_profiles(&fighter.id, move_idx, move_json, guard_level, input_kind)?;
            let launch = Self::validate_move_launch(
                &fighter.id,
                move_idx,
                move_json,
                guard_level,
                input_kind,
                &hits,
            )?;

            let hit_slice = move_json.frames.hit.as_deref().unwrap_or(&[]);
            let hurt_slice = move_json.frames.hurt.as_deref().unwrap_or(&[]);
            let push_slice = move_json.frames.push.as_deref().unwrap_or(&[]);
            let throw_slice = move_json.frames.throw_boxes.as_deref().unwrap_or(&[]);

            Self::validate_box_count(hit_slice, move_json.active, &move_json.id, "hit")?;
            Self::validate_box_count(hurt_slice, move_json.active, &move_json.id, "hurt")?;
            Self::validate_box_count(push_slice, move_json.active, &move_json.id, "push")?;
            if guard_level == GuardLevel::ThrowAttack {
                Self::validate_box_count(throw_slice, move_json.active, &move_json.id, "throw")?;
            }
            let (hurt_by_tick, whiff_by_recovery) =
                Self::validate_hurtbox_profiles(&fighter.id, move_idx, move_json)?;

            let frames = MoveFrameBoxes {
                hit: hit_slice.iter().map(map_box).collect(),
                hurt: hurt_slice.iter().map(map_box).collect(),
                push: push_slice.iter().map(map_box).collect(),
                throw_boxes: throw_slice.iter().map(map_box).collect(),
                hurt_by_tick,
                whiff_by_recovery,
            };

            moves.push(MoveDef {
                id: move_json.id.clone(),
                name: move_json.name.clone(),
                input_kind,
                startup: move_json.startup,
                active: move_json.active,
                recovery: move_json.recovery,
                frames,
                damage: move_json.damage,
                chip: move_json.chip,
                hitstun: move_json.hitstun,
                blockstun: move_json.blockstun,
                pushback_hit: move_json.pushback_hit,
                pushback_block: move_json.pushback_block,
                meter_gain: move_json.meter_gain,
                hitstop: move_json.hitstop,
                guard_level,
                overhead,
                unblockable,
                armor_hits,
                projectile,
                velocities,
                invulnerable_frames,
                whiffs_vs_airborne,
                counter,
                hits,
                strength: strike_strength(move_json)?,
                knockdown: move_json.knockdown.unwrap_or(false),
                slide_hit,
                slide_block,
                launch,
            });
        }

        let move_ids: HashSet<&str> = moves.iter().map(|m| m.id.as_str()).collect();
        for m in &moves {
            if let Some(counter) = &m.counter {
                if !move_ids.contains(counter.follow_up_move_id.as_str()) {
                    return Err(FighterLoadError::MissingCounterFollowUp(m.id.clone()));
                }
            }
        }

        if let Some(dir) = fighter_dir {
            let sprite_path = dir.join(&fighter.sprite_sheet);
            if !sprite_path.exists() {
                return Err(FighterLoadError::FileNotFound(fighter.sprite_sheet.clone()));
            }
        }

        let mut hurtboxes = Vec::with_capacity(fighter.hurtboxes.len());
        for hb in &fighter.hurtboxes {
            hurtboxes.push(crate::contracts::HurtboxSet {
                state: parse_state_kind(&hb.state)?,
                boxes: hb.boxes.iter().map(map_box).collect(),
            });
        }

        let movement = Self::validate_movement(fighter)?;

        Ok(FighterDef {
            schema_version: fighter.schema_version,
            id: fighter.id.clone(),
            display_name: fighter.display_name.clone(),
            archetype: fighter.archetype.clone(),
            game_plan: fighter.game_plan.clone(),
            health: fighter.health,
            walk_forward: fighter.walk_forward,
            walk_back: fighter.walk_back,
            jump_velocity_y: fighter.jump.velocity_y,
            gravity: fighter.jump.gravity,
            movement,
            pushbox: map_box(&fighter.pushbox),
            hurtboxes,
            sprite_sheet_path: fighter.sprite_sheet.clone(),
            moves,
        })
    }

    fn validate_box_count(
        boxes: &[BoxJSON],
        expected: i32,
        move_id: &str,
        phase: &str,
    ) -> Result<(), FighterLoadError> {
        if expected == 0 && boxes.is_empty() {
            return Ok(());
        }
        if boxes.len() as i32 != expected {
            return Err(FighterLoadError::FrameBoxCountMismatch(format!(
                "{move_id}.{phase}"
            )));
        }
        Ok(())
    }

    fn validate_hurtbox_profiles(
        fighter_id: &str,
        move_idx: usize,
        move_json: &MoveJSON,
    ) -> Result<(Option<Vec<Option<Vec<Hitbox>>>>, Option<Vec<Vec<Hitbox>>>), FighterLoadError> {
        let err = |field: &str, detail: String| {
            FighterLoadError::InvalidHurtboxProfile(format!(
                "{fighter_id}: moves[{move_idx}] ({}): {field}: {detail}",
                move_json.id
            ))
        };

        if let Some(unknown_key) = move_json.frames.extra.keys().next() {
            return Err(err(
                &format!("frames.{unknown_key}"),
                "unknown member".to_string(),
            ));
        }

        let parse_strict_box =
            |field: &str, val: &serde_json::Value| -> Result<Hitbox, FighterLoadError> {
                let Some(obj) = val.as_object() else {
                    return Err(err(field, "must be a box object {x,y,w,h}".to_string()));
                };
                for key in obj.keys() {
                    if !matches!(key.as_str(), "x" | "y" | "w" | "h") {
                        return Err(err(
                            &format!("{field}.{key}"),
                            "unknown member".to_string(),
                        ));
                    }
                }
                let parse_axis = |axis: &str, min: i64, max: i64| -> Result<i32, FighterLoadError> {
                    let Some(v) = obj.get(axis) else {
                        return Err(err(
                            &format!("{field}.{axis}"),
                            "missing required field".to_string(),
                        ));
                    };
                    let Some(n) = v.as_i64() else {
                        return Err(err(
                            &format!("{field}.{axis}"),
                            format!("must be an integer (got {v})"),
                        ));
                    };
                    if !(min..=max).contains(&n) {
                        return Err(err(
                            &format!("{field}.{axis}"),
                            format!("must be in {min}..={max} (got {n})"),
                        ));
                    }
                    Ok(n as i32)
                };
                let x = parse_axis("x", -1024, 1024)?;
                let y = parse_axis("y", -1024, 1024)?;
                let w = parse_axis("w", 1, 1024)?;
                let h = parse_axis("h", 1, 1024)?;
                Ok(Hitbox::new(x, y, w, h))
            };

        let total = i64::from(move_json.startup)
            + i64::from(move_json.active)
            + i64::from(move_json.recovery);

        let hurt_by_tick = match move_json.frames.hurt_by_tick.as_ref() {
            None | Some(serde_json::Value::Null) => None,
            Some(val) => {
                let Some(ticks) = val.as_array() else {
                    return Err(err("frames.hurtByTick", "must be an array".to_string()));
                };
                if !(1..=600).contains(&total) {
                    return Err(err(
                        "frames.hurtByTick",
                        format!("move total ticks must be in 1..=600 (got {total})"),
                    ));
                }
                let count = i64::try_from(ticks.len()).unwrap_or(i64::MAX);
                if count != total {
                    return Err(err(
                        "frames.hurtByTick",
                        format!("length must equal total move ticks {total} (got {count})"),
                    ));
                }
                let mut out = Vec::with_capacity(ticks.len());
                for (tick_idx, entry) in ticks.iter().enumerate() {
                    match entry {
                        serde_json::Value::Null => out.push(None),
                        serde_json::Value::Array(boxes) => {
                            if !(1..=8).contains(&boxes.len()) {
                                return Err(err(
                                    &format!("frames.hurtByTick[{tick_idx}]"),
                                    format!("must contain 1..=8 boxes (got {})", boxes.len()),
                                ));
                            }
                            let mut mapped = Vec::with_capacity(boxes.len());
                            for (box_idx, b) in boxes.iter().enumerate() {
                                mapped.push(parse_strict_box(
                                    &format!("frames.hurtByTick[{tick_idx}][{box_idx}]"),
                                    b,
                                )?);
                            }
                            out.push(Some(mapped));
                        }
                        _ => {
                            return Err(err(
                                &format!("frames.hurtByTick[{tick_idx}]"),
                                "must be null or an array of 1..=8 boxes".to_string(),
                            ));
                        }
                    }
                }
                Some(out)
            }
        };

        let whiff_by_recovery = match move_json.frames.whiff_by_recovery.as_ref() {
            None | Some(serde_json::Value::Null) => None,
            Some(val) => {
                let Some(rec_ticks) = val.as_array() else {
                    return Err(err("frames.whiffByRecovery", "must be an array".to_string()));
                };
                if !(1..=600).contains(&total) {
                    return Err(err(
                        "frames.whiffByRecovery",
                        format!("move total ticks must be in 1..=600 (got {total})"),
                    ));
                }
                let recovery = i64::from(move_json.recovery);
                let count = i64::try_from(rec_ticks.len()).unwrap_or(i64::MAX);
                if count != recovery {
                    return Err(err(
                        "frames.whiffByRecovery",
                        format!("length must equal recovery {recovery} (got {count})"),
                    ));
                }
                let mut out = Vec::with_capacity(rec_ticks.len());
                for (rec_idx, entry) in rec_ticks.iter().enumerate() {
                    let Some(boxes) = entry.as_array() else {
                        return Err(err(
                            &format!("frames.whiffByRecovery[{rec_idx}]"),
                            "must be an array of 0..=4 boxes".to_string(),
                        ));
                    };
                    if boxes.len() > 4 {
                        return Err(err(
                            &format!("frames.whiffByRecovery[{rec_idx}]"),
                            format!("must contain 0..=4 boxes (got {})", boxes.len()),
                        ));
                    }
                    let mut mapped = Vec::with_capacity(boxes.len());
                    for (box_idx, b) in boxes.iter().enumerate() {
                        mapped.push(parse_strict_box(
                            &format!("frames.whiffByRecovery[{rec_idx}][{box_idx}]"),
                            b,
                        )?);
                    }
                    out.push(mapped);
                }
                Some(out)
            }
        };

        Ok((hurt_by_tick, whiff_by_recovery))
    }

    fn validate_projectile(move_json: &MoveJSON) -> Result<Option<ProjectileSpawn>, FighterLoadError> {
        let Some(p) = &move_json.projectile else {
            return Ok(None);
        };
        if p.lifetime <= 0 {
            return Err(FighterLoadError::InvalidProjectileLifetime(move_json.id.clone()));
        }
        if p.spawn_count <= 0 || p.spawn_count > move_json.active {
            return Err(FighterLoadError::InvalidProjectileSpawnCount(
                move_json.id.clone(),
            ));
        }
        if p.max_on_screen <= 0 {
            return Err(FighterLoadError::InvalidProjectileMaxOnScreen(
                move_json.id.clone(),
            ));
        }
        if p.damage < 0 {
            return Err(FighterLoadError::InvalidProjectileDamage(move_json.id.clone()));
        }
        if p.hitbox.w <= 0 || p.hitbox.h <= 0 {
            return Err(FighterLoadError::InvalidProjectileHitbox(move_json.id.clone()));
        }
        Ok(Some(ProjectileSpawn {
            speed: p.speed,
            lifetime: p.lifetime,
            hitbox: map_box(&p.hitbox),
            damage: p.damage,
            max_on_screen: p.max_on_screen,
            spawn_count: p.spawn_count,
            hits_airborne: p.hits_airborne,
        }))
    }

    /// Offline authoring baker that turns per-tick root-travel ops into `FrameVelocity` samples.
    pub fn bake_root_travel(
        fighter_id: &str,
        move_id: &str,
        length: usize,
        ops: &[Vec<RootTravelOp>],
    ) -> Result<Vec<FrameVelocity>, String> {
        const MIN_BAKED_RAW: i64 = -32_768;
        const MAX_BAKED_RAW: i64 = 32_768;

        if ops.is_empty() {
            return Ok(Vec::new());
        }
        if !(1..=600).contains(&length) {
            return Err(format!(
                "{fighter_id}: move {move_id}: velocities[0]: length must be in 1..=600 (got {length})"
            ));
        }
        if ops.len() != length {
            return Err(format!(
                "{fighter_id}: move {move_id}: velocities[0]: op count {} does not match move length {length}",
                ops.len()
            ));
        }

        let mut vel_x: i64 = 0;
        let mut vel_y: i64 = 0;
        let mut prev_target_x: i64 = 0;
        let mut prev_target_y: i64 = 0;
        let mut baked = Vec::with_capacity(length);

        for (idx, tick_ops) in ops.iter().enumerate() {
            let mut offset_x: i64 = 0;
            let mut offset_y: i64 = 0;
            for &op in tick_ops {
                match op {
                    RootTravelOp::Set([x, y]) => {
                        vel_x = x;
                        vel_y = y;
                    }
                    RootTravelOp::Add([dx, dy]) => {
                        vel_x = vel_x.checked_add(dx).ok_or_else(|| {
                            format!("{fighter_id}: move {move_id}: velocities[{idx}].x velocity add overflow")
                        })?;
                        vel_y = vel_y.checked_add(dy).ok_or_else(|| {
                            format!("{fighter_id}: move {move_id}: velocities[{idx}].y velocity add overflow")
                        })?;
                    }
                    RootTravelOp::Offset([ox, oy]) => {
                        offset_x = offset_x.checked_add(ox).ok_or_else(|| {
                            format!("{fighter_id}: move {move_id}: velocities[{idx}].x offset add overflow")
                        })?;
                        offset_y = offset_y.checked_add(oy).ok_or_else(|| {
                            format!("{fighter_id}: move {move_id}: velocities[{idx}].y offset add overflow")
                        })?;
                    }
                }
            }

            let step_x = vel_x.checked_add(offset_x).ok_or_else(|| {
                format!("{fighter_id}: move {move_id}: velocities[{idx}].x step overflow")
            })?;
            let step_y = vel_y.checked_add(offset_y).ok_or_else(|| {
                format!("{fighter_id}: move {move_id}: velocities[{idx}].y step overflow")
            })?;
            let target_x = prev_target_x.checked_add(step_x).ok_or_else(|| {
                format!("{fighter_id}: move {move_id}: velocities[{idx}].x cumulative target overflow")
            })?;
            let target_y = prev_target_y.checked_add(step_y).ok_or_else(|| {
                format!("{fighter_id}: move {move_id}: velocities[{idx}].y cumulative target overflow")
            })?;
            let sample_x = target_x.checked_sub(prev_target_x).ok_or_else(|| {
                format!("{fighter_id}: move {move_id}: velocities[{idx}].x difference overflow")
            })?;
            let sample_y = target_y.checked_sub(prev_target_y).ok_or_else(|| {
                format!("{fighter_id}: move {move_id}: velocities[{idx}].y difference overflow")
            })?;
            prev_target_x = target_x;
            prev_target_y = target_y;

            if !(MIN_BAKED_RAW..=MAX_BAKED_RAW).contains(&sample_x) {
                return Err(format!(
                    "{fighter_id}: move {move_id}: velocities[{idx}].x out of range {MIN_BAKED_RAW}..={MAX_BAKED_RAW} (got {sample_x})"
                ));
            }
            if !(MIN_BAKED_RAW..=MAX_BAKED_RAW).contains(&sample_y) {
                return Err(format!(
                    "{fighter_id}: move {move_id}: velocities[{idx}].y out of range {MIN_BAKED_RAW}..={MAX_BAKED_RAW} (got {sample_y})"
                ));
            }
            let x = i32::try_from(sample_x).map_err(|_| {
                format!("{fighter_id}: move {move_id}: velocities[{idx}].x overflows i32 (got {sample_x})")
            })?;
            let y = i32::try_from(sample_y).map_err(|_| {
                format!("{fighter_id}: move {move_id}: velocities[{idx}].y overflows i32 (got {sample_y})")
            })?;
            baked.push(FrameVelocity { x, y });
        }

        Ok(baked)
    }

    fn validate_velocities(move_json: &MoveJSON) -> Result<Vec<FrameVelocity>, FighterLoadError> {
        let Some(samples) = &move_json.velocities else {
            return Ok(Vec::new());
        };
        if samples.is_empty() {
            return Ok(Vec::new());
        }
        let total = i64::from(move_json.startup)
            + i64::from(move_json.active)
            + i64::from(move_json.recovery);
        let sample_count = i64::try_from(samples.len()).unwrap_or(i64::MAX);
        if total < 0 || sample_count != total {
            return Err(FighterLoadError::VelocityFrameCount(move_json.id.clone()));
        }
        Ok(samples
            .iter()
            .map(|v| FrameVelocity { x: v.x, y: v.y })
            .collect())
    }

    fn validate_invulnerable_frames(move_json: &MoveJSON) -> Result<Vec<i32>, FighterLoadError> {
        let Some(frames) = &move_json.invulnerable_frames else {
            return Ok(Vec::new());
        };
        let total = move_json.startup + move_json.active + move_json.recovery;
        let mut seen = HashSet::new();
        for &f in frames {
            if f < 0 || f >= total || !seen.insert(f) {
                return Err(FighterLoadError::InvalidInvulnerableFrame(
                    move_json.id.clone(),
                ));
            }
        }
        Ok(frames.clone())
    }

    fn validate_counter_window(
        move_json: &MoveJSON,
    ) -> Result<Option<CounterWindow>, FighterLoadError> {
        let Some(c) = &move_json.counter else {
            return Ok(None);
        };
        let total = move_json.startup + move_json.active + move_json.recovery;
        if c.start_tick < 0 || c.end_tick <= c.start_tick || c.end_tick > total {
            return Err(FighterLoadError::InvalidCounterWindow(move_json.id.clone()));
        }
        if c.follow_up_move_id.is_empty() {
            return Err(FighterLoadError::MissingCounterFollowUp(
                move_json.id.clone(),
            ));
        }
        Ok(Some(CounterWindow {
            start_tick: c.start_tick,
            end_tick: c.end_tick,
            follow_up_move_id: c.follow_up_move_id.clone(),
        }))
    }

    fn validate_hits(
        fighter_id: &str,
        move_idx: usize,
        move_json: &MoveJSON,
        guard_level: GuardLevel,
        input_kind: MoveInputKind,
    ) -> Result<Vec<MoveHit>, FighterLoadError> {
        let Some(hits) = &move_json.hits else {
            return Ok(Vec::new());
        };
        let mut seen = HashSet::new();
        let mut mapped = Vec::with_capacity(hits.len());
        for (hit_idx, h) in hits.iter().enumerate() {
            if h.active_frame < 0
                || h.active_frame >= move_json.active
                || !seen.insert(h.active_frame)
            {
                return Err(FighterLoadError::InvalidMultiHit(move_json.id.clone()));
            }
            if h.damage < 0 || h.hitstun < 0 || h.blockstun < 0 || h.hitstop < 0 {
                return Err(FighterLoadError::InvalidMultiHit(move_json.id.clone()));
            }
            let launch = match h.launch.as_ref() {
                Some(raw) => {
                    let field = format!("hits[{hit_idx}].launch");
                    let profile = Self::validate_launch_profile(
                        fighter_id,
                        move_idx,
                        move_json,
                        guard_level,
                        input_kind,
                        &field,
                        raw,
                    )?;
                    if h.hitstun <= 0 {
                        return Err(FighterLoadError::InvalidLaunchProfile(format!(
                            "{fighter_id}: moves[{move_idx}] ({}): hits[{hit_idx}].hitstun: must be > 0 for launch-configured hits (got {})",
                            move_json.id, h.hitstun
                        )));
                    }
                    Some(profile)
                }
                None => None,
            };
            mapped.push(MoveHit {
                active_frame: h.active_frame,
                damage: h.damage,
                hitstun: h.hitstun,
                blockstun: h.blockstun,
                hitstop: h.hitstop,
                launch,
            });
        }
        Ok(mapped)
    }

    fn validate_launch_profile(
        fighter_id: &str,
        move_idx: usize,
        move_json: &MoveJSON,
        guard_level: GuardLevel,
        input_kind: MoveInputKind,
        field: &str,
        raw: &LaunchProfileJSON,
    ) -> Result<LaunchProfile, FighterLoadError> {
        let err = |sub: &str, detail: String| {
            FighterLoadError::InvalidLaunchProfile(format!(
                "{fighter_id}: moves[{move_idx}] ({}): {sub}: {detail}",
                move_json.id
            ))
        };
        if move_json.projectile.is_some() {
            return Err(err(
                field,
                "launch profiles are not allowed on projectile moves".to_string(),
            ));
        }
        if guard_level == GuardLevel::ThrowAttack || input_kind == MoveInputKind::ThrowMove {
            return Err(err(
                field,
                "launch profiles are not allowed on throw moves".to_string(),
            ));
        }
        if raw.ground.is_none() && raw.air.is_none() {
            return Err(err(
                field,
                "must specify at least one of ground or air".to_string(),
            ));
        }
        let check_vec = |name: &str, v: Option<&LaunchVectorJSON>| -> Result<Option<LaunchVector>, FighterLoadError> {
            let Some(v) = v else {
                return Ok(None);
            };
            if !(0..=2048).contains(&v.x) {
                return Err(err(
                    &format!("{field}.{name}.x"),
                    format!("must be in 0..=2048 (got {})", v.x),
                ));
            }
            if !(-3072..=-1024).contains(&v.y) {
                return Err(err(
                    &format!("{field}.{name}.y"),
                    format!("must be in -3072..=-1024 (got {})", v.y),
                ));
            }
            Ok(Some(LaunchVector { x: v.x, y: v.y }))
        };
        let ground = check_vec("ground", raw.ground.as_ref())?;
        let air = check_vec("air", raw.air.as_ref())?;
        if let Some(g) = raw.gravity {
            if !(160..=384).contains(&g) {
                return Err(err(
                    &format!("{field}.gravity"),
                    format!("must be in 160..=384 (got {g})"),
                ));
            }
        }
        let gravity_step = raw.gravity_step.unwrap_or(DEFAULT_LAUNCH_GRAVITY_STEP);
        if !(0..=128).contains(&gravity_step) {
            return Err(err(
                &format!("{field}.gravityStep"),
                format!("must be in 0..=128 (got {gravity_step})"),
            ));
        }
        let bounce_y = raw.bounce_y.unwrap_or(0);
        if bounce_y != 0 && !(-1536..=-768).contains(&bounce_y) {
            return Err(err(
                &format!("{field}.bounceY"),
                format!("must be 0 or in -1536..=-768 (got {bounce_y})"),
            ));
        }
        let wall_splat_ticks = raw.wall_splat_ticks.unwrap_or(0);
        if !(0..=12).contains(&wall_splat_ticks) {
            return Err(err(
                &format!("{field}.wallSplatTicks"),
                format!("must be in 0..=12 (got {wall_splat_ticks})"),
            ));
        }
        if bounce_y != 0 && wall_splat_ticks != 0 {
            return Err(err(
                field,
                "at most one secondary effect (bounceY or wallSplatTicks) may be nonzero".to_string(),
            ));
        }
        Ok(LaunchProfile {
            ground,
            air,
            gravity: raw.gravity,
            gravity_step,
            bounce_y,
            wall_splat_ticks,
        })
    }

    fn validate_move_launch(
        fighter_id: &str,
        move_idx: usize,
        move_json: &MoveJSON,
        guard_level: GuardLevel,
        input_kind: MoveInputKind,
        hits: &[MoveHit],
    ) -> Result<Option<LaunchProfile>, FighterLoadError> {
        let err = |field: &str, detail: String| {
            FighterLoadError::InvalidLaunchProfile(format!(
                "{fighter_id}: moves[{move_idx}] ({}): {field}: {detail}",
                move_json.id
            ))
        };
        let move_launch = match move_json.launch.as_ref() {
            Some(raw) => Some(Self::validate_launch_profile(
                fighter_id,
                move_idx,
                move_json,
                guard_level,
                input_kind,
                "launch",
                raw,
            )?),
            None => None,
        };
        let knockdown = move_json.knockdown.unwrap_or(false);
        if hits.is_empty() {
            if move_launch.is_some() {
                if move_json.hitstun <= 0 {
                    return Err(err(
                        "hitstun",
                        format!("must be > 0 for launch-configured moves (got {})", move_json.hitstun),
                    ));
                }
                if knockdown {
                    return Err(err(
                        "knockdown",
                        "cannot combine launch with explicit final knockdown: true".to_string(),
                    ));
                }
            }
        } else {
            let max_active = hits.iter().map(|h| h.active_frame).max().unwrap();
            let (final_idx, final_hit) = hits
                .iter()
                .enumerate()
                .find(|(_, h)| h.active_frame == max_active)
                .unwrap();
            if final_hit.launch.is_none() && move_launch.is_some() && final_hit.hitstun <= 0 {
                return Err(err(
                    &format!("hits[{final_idx}].hitstun"),
                    format!(
                        "must be > 0 for launch-configured final hit (got {})",
                        final_hit.hitstun
                    ),
                ));
            }
            if (final_hit.launch.is_some() || move_launch.is_some()) && knockdown {
                let field = if final_hit.launch.is_some() {
                    format!("hits[{final_idx}].launch")
                } else {
                    "launch".to_string()
                };
                return Err(err(
                    &field,
                    "cannot combine launch with explicit final knockdown: true".to_string(),
                ));
            }
        }
        Ok(move_launch)
    }

    fn validate_slide_profiles(
        fighter_id: &str,
        move_idx: usize,
        move_json: &MoveJSON,
        guard_level: GuardLevel,
        input_kind: MoveInputKind,
    ) -> Result<(Option<SlideProfile>, Option<SlideProfile>), FighterLoadError> {
        if move_json.slide_hit.is_none() && move_json.slide_block.is_none() {
            return Ok((None, None));
        }
        let err = |field: &str, detail: String| {
            FighterLoadError::InvalidSlideProfile(format!(
                "{fighter_id}: moves[{move_idx}] ({}): {field}: {detail}",
                move_json.id
            ))
        };
        let first_field = if move_json.slide_hit.is_some() { "slideHit" } else { "slideBlock" };
        if move_json.projectile.is_some() {
            return Err(err(
                first_field,
                "slide profiles are not allowed on projectile moves".to_string(),
            ));
        }
        if guard_level == GuardLevel::ThrowAttack || input_kind == MoveInputKind::ThrowMove {
            return Err(err(
                first_field,
                "slide profiles are not allowed on throw moves".to_string(),
            ));
        }
        let check_profile = |field: &str,
                             raw: Option<&SlideProfileJSON>|
         -> Result<Option<SlideProfile>, FighterLoadError> {
            let Some(p) = raw else {
                return Ok(None);
            };
            if !(1..=32).contains(&p.ticks) {
                return Err(err(
                    &format!("{field}.ticks"),
                    format!("must be in 1..=32 (got {})", p.ticks),
                ));
            }
            if !(128..=255).contains(&p.keep_q8) {
                return Err(err(
                    &format!("{field}.keepQ8"),
                    format!("must be in 128..=255 (got {})", p.keep_q8),
                ));
            }
            Ok(Some(SlideProfile { ticks: p.ticks, keep_q8: p.keep_q8 }))
        };
        let slide_hit = check_profile("slideHit", move_json.slide_hit.as_ref())?;
        let slide_block = check_profile("slideBlock", move_json.slide_block.as_ref())?;
        if !(0..=512).contains(&move_json.pushback_hit) {
            return Err(err(
                "pushbackHit",
                format!("must be in 0..=512 for slide-configured moves (got {})", move_json.pushback_hit),
            ));
        }
        if !(0..=512).contains(&move_json.pushback_block) {
            return Err(err(
                "pushbackBlock",
                format!(
                    "must be in 0..=512 for slide-configured moves (got {})",
                    move_json.pushback_block
                ),
            ));
        }
        Ok((slide_hit, slide_block))
    }
}

/// Every selectable fighter shipped under `Content/Fighters/`, in roster order (excludes `greybox`).
pub const SHIPPED_FIGHTER_IDS: [&str; 8] = [
    "kestrel", "bruno", "ilse", "rook", "solis", "vance", "vesper", "kuroi",
];

fn embedded_fighter_files(id: &str) -> Option<(&'static [u8], &'static [u8])> {
    match id {
        "kestrel" => Some((
            include_bytes!("../../../../Content/Fighters/kestrel/kestrel.contentbundle/fighter.json"),
            include_bytes!("../../../../Content/Fighters/kestrel/kestrel.contentbundle/sheet.json"),
        )),
        "bruno" => Some((
            include_bytes!("../../../../Content/Fighters/bruno/bruno.contentbundle/fighter.json"),
            include_bytes!("../../../../Content/Fighters/bruno/bruno.contentbundle/sheet.json"),
        )),
        "ilse" => Some((
            include_bytes!("../../../../Content/Fighters/ilse/ilse.contentbundle/fighter.json"),
            include_bytes!("../../../../Content/Fighters/ilse/ilse.contentbundle/sheet.json"),
        )),
        "rook" => Some((
            include_bytes!("../../../../Content/Fighters/rook/rook.contentbundle/fighter.json"),
            include_bytes!("../../../../Content/Fighters/rook/rook.contentbundle/sheet.json"),
        )),
        "solis" => Some((
            include_bytes!("../../../../Content/Fighters/solis/solis.contentbundle/fighter.json"),
            include_bytes!("../../../../Content/Fighters/solis/solis.contentbundle/sheet.json"),
        )),
        "vance" => Some((
            include_bytes!("../../../../Content/Fighters/vance/vance.contentbundle/fighter.json"),
            include_bytes!("../../../../Content/Fighters/vance/vance.contentbundle/sheet.json"),
        )),
        "vesper" => Some((
            include_bytes!("../../../../Content/Fighters/vesper/vesper.contentbundle/fighter.json"),
            include_bytes!("../../../../Content/Fighters/vesper/vesper.contentbundle/sheet.json"),
        )),
        "kuroi" => Some((
            include_bytes!("../../../../Content/Fighters/kuroi/kuroi.contentbundle/fighter.json"),
            include_bytes!("../../../../Content/Fighters/kuroi/kuroi.contentbundle/sheet.json"),
        )),
        "greybox" => Some((
            include_bytes!("../../../../Content/Fighters/greybox/greybox.contentbundle/fighter.json"),
            include_bytes!("../../../../Content/Fighters/greybox/greybox.contentbundle/sheet.json"),
        )),
        _ => None,
    }
}

fn embedded_stage_bytes(stage_id: &str) -> Option<&'static [u8]> {
    match stage_id {
        "stage1" => Some(include_bytes!(
            "../../../../Content/Stages/stage1/stage1.contentbundle/stage.json"
        )),
        "stage2" => Some(include_bytes!(
            "../../../../Content/Stages/stage2/stage2.contentbundle/stage.json"
        )),
        "stage3" => Some(include_bytes!(
            "../../../../Content/Stages/stage3/stage3.contentbundle/stage.json"
        )),
        "stage4" => Some(include_bytes!(
            "../../../../Content/Stages/stage4/stage4.contentbundle/stage.json"
        )),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn fighter_id_from_directory(directory: &Path) -> Option<String> {
    let name = directory.file_name()?.to_str()?;
    Some(name.strip_suffix(".contentbundle").unwrap_or(name).to_string())
}

pub struct FighterLoader;

impl FighterLoader {
    pub fn load_fighter_from_slices(
        fighter_data: &[u8],
        sheet_data: &[u8],
        fighter_dir: Option<&Path>,
    ) -> Result<FighterDef, FighterLoadError> {
        let fighter: FighterJSON = serde_json::from_slice(fighter_data)
            .map_err(|e| FighterLoadError::DecodeFailed(e.to_string()))?;
        let sheet: Vec<SheetFrameJSON> = if SheetJSONShape::is_bare_array(sheet_data) {
            serde_json::from_slice(sheet_data)
                .map_err(|e| FighterLoadError::DecodeFailed(format!("sheet: {e}")))?
        } else {
            let scaled: ScaledSheetJSON = serde_json::from_slice(sheet_data)
                .map_err(|e| FighterLoadError::DecodeFailed(format!("sheet: {e}")))?;
            scaled.frames
        };

        let names: HashSet<&str> = sheet.iter().map(|s| s.name.as_str()).collect();
        for m in &fighter.moves {
            if let Some(sprite) = &m.sprite {
                if !sprite.is_empty() && !names.contains(sprite.as_str()) {
                    return Err(FighterLoadError::MissingSpriteName(sprite.clone()));
                }
            }
        }

        match fighter_dir {
            Some(dir) => FighterValidator::validate(&fighter, &sheet, dir),
            None => FighterValidator::validate_embedded(&fighter, &sheet),
        }
    }

    pub fn load_embedded_fighter(id: &str) -> Result<FighterDef, FighterLoadError> {
        let Some((fighter_data, sheet_data)) = embedded_fighter_files(id) else {
            return Err(FighterLoadError::FileNotFound(format!("embedded fighter {id}")));
        };
        Self::load_fighter_from_slices(fighter_data, sheet_data, None)
    }

    pub fn load_embedded_fighter_json(id: &str) -> Result<FighterJSON, FighterLoadError> {
        let Some((fighter_data, _)) = embedded_fighter_files(id) else {
            return Err(FighterLoadError::FileNotFound(format!("embedded fighter {id}")));
        };
        let fighter: FighterJSON = serde_json::from_slice(fighter_data)
            .map_err(|e| FighterLoadError::DecodeFailed(e.to_string()))?;
        for (move_idx, move_json) in fighter.moves.iter().enumerate() {
            FighterValidator::validate_hurtbox_profiles(&fighter.id, move_idx, move_json)?;
        }
        Ok(fighter)
    }

    pub fn load_fighter(directory: &Path) -> Result<FighterDef, FighterLoadError> {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(id) = fighter_id_from_directory(directory) {
                return Self::load_embedded_fighter(&id);
            }
            return Err(FighterLoadError::FileNotFound(directory.display().to_string()));
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let fighter_url = directory.join("fighter.json");
            let data = fs::read(&fighter_url).map_err(|e| {
                FighterLoadError::FileNotFound(format!("{}: {e}", fighter_url.display()))
            })?;
            let fighter: FighterJSON = serde_json::from_slice(&data)
                .map_err(|e| FighterLoadError::DecodeFailed(e.to_string()))?;

            let sheet_url = directory.join(&fighter.sheet_meta);
            if !sheet_url.exists() {
                return Err(FighterLoadError::MissingSheetFile);
            }
            let sheet_data =
                fs::read(&sheet_url).map_err(|_| FighterLoadError::MissingSheetFile)?;
            Self::load_fighter_from_slices(&data, &sheet_data, Some(directory))
        }
    }

    pub fn load_fighter_json(directory: &Path) -> Result<FighterJSON, FighterLoadError> {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(id) = fighter_id_from_directory(directory) {
                return Self::load_embedded_fighter_json(&id);
            }
            return Err(FighterLoadError::FileNotFound(directory.display().to_string()));
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let fighter_url = directory.join("fighter.json");
            let data = fs::read(&fighter_url).map_err(|e| {
                FighterLoadError::FileNotFound(format!("{}: {e}", fighter_url.display()))
            })?;
            let fighter: FighterJSON = serde_json::from_slice(&data)
                .map_err(|e| FighterLoadError::DecodeFailed(e.to_string()))?;
            for (move_idx, move_json) in fighter.moves.iter().enumerate() {
                FighterValidator::validate_hurtbox_profiles(&fighter.id, move_idx, move_json)?;
            }
            Ok(fighter)
        }
    }
}

pub struct ContentPaths;

impl ContentPaths {
    pub fn repo_root_from(start: &Path) -> PathBuf {
        let mut dir = if start.is_file() {
            start.parent().unwrap_or(start).to_path_buf()
        } else {
            start.to_path_buf()
        };
        for _ in 0..12 {
            let greybox = dir.join("Content/Fighters/greybox/greybox.contentbundle/fighter.json");
            if greybox.exists() {
                return dir;
            }
            if !dir.pop() {
                break;
            }
        }
        start.to_path_buf()
    }

    pub fn repo_root() -> PathBuf {
        if let Ok(cwd) = std::env::current_dir() {
            let root = Self::repo_root_from(&cwd);
            if root
                .join("Content/Fighters/greybox/greybox.contentbundle/fighter.json")
                .exists()
            {
                return root;
            }
        }
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        Self::repo_root_from(&manifest)
    }

    pub fn fighter_directory(id: &str, repo_root: &Path) -> PathBuf {
        repo_root.join(format!("Content/Fighters/{id}/{id}.contentbundle"))
    }

    pub fn stage_directory(id: &str, repo_root: &Path) -> PathBuf {
        repo_root.join(format!("Content/Stages/{id}/{id}.contentbundle"))
    }

    pub fn replays_directory(repo_root: &Path) -> PathBuf {
        repo_root.join("Fixtures/Replays")
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum StageBoundsError {
    #[error("could not read stage.json for {0}: {1}")]
    StageFileUnreadable(String, String),
    #[error("invalid stage.json for {0}")]
    InvalidStageJSON(String),
    #[error("stage {0} has no leftBound/rightBound or cameraBounds play space")]
    MissingPlayBounds(String),
    #[error("stage {0} has invalid play bounds: {1}")]
    InvalidPlayBounds(String, String),
}

pub struct StageBoundsLoader;

impl StageBoundsLoader {
    pub const SHIPPED_STAGE_IDS: [&'static str; 4] = ["stage1", "stage2", "stage3", "stage4"];
    const ARENA_CENTER_PX: i64 = 192;
    pub const MAX_PLAY_BOUND_PX: i32 = 4096;
    pub const SPAWN_OFFSET_PX: i32 = 80;
    pub const SPAWN_BODY_HALF_WIDTH_PX: i32 = 20;
    const MAX_SPAWN_LEFT_BOUND_PX: i64 =
        -(Self::SPAWN_OFFSET_PX as i64 + Self::SPAWN_BODY_HALF_WIDTH_PX as i64);
    const MIN_SPAWN_RIGHT_BOUND_PX: i64 =
        Self::SPAWN_OFFSET_PX as i64 + Self::SPAWN_BODY_HALF_WIDTH_PX as i64;

    pub fn stage_id(setup_index: usize) -> &'static str {
        let clamped = setup_index.min(Self::SHIPPED_STAGE_IDS.len() - 1);
        Self::SHIPPED_STAGE_IDS[clamped]
    }

    pub fn load_embedded_stage_json(
        stage_id: &str,
    ) -> Result<serde_json::Value, StageBoundsError> {
        let Some(data) = embedded_stage_bytes(stage_id) else {
            return Err(StageBoundsError::StageFileUnreadable(
                stage_id.to_string(),
                "not embedded".to_string(),
            ));
        };
        let val: serde_json::Value = serde_json::from_slice(data)
            .map_err(|_| StageBoundsError::InvalidStageJSON(stage_id.to_string()))?;
        if !val.is_object() {
            return Err(StageBoundsError::InvalidStageJSON(stage_id.to_string()));
        }
        Ok(val)
    }

    pub fn load_stage_json(
        stage_id: &str,
        repo_root: &Path,
    ) -> Result<serde_json::Value, StageBoundsError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = repo_root;
            Self::load_embedded_stage_json(stage_id)
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = ContentPaths::stage_directory(stage_id, repo_root).join("stage.json");
            let data = fs::read(&path).map_err(|e| {
                StageBoundsError::StageFileUnreadable(stage_id.to_string(), e.to_string())
            })?;
            let val: serde_json::Value = serde_json::from_slice(&data)
                .map_err(|_| StageBoundsError::InvalidStageJSON(stage_id.to_string()))?;
            if !val.is_object() {
                return Err(StageBoundsError::InvalidStageJSON(stage_id.to_string()));
            }
            Ok(val)
        }
    }

    pub fn play_bounds(
        stage_id: &str,
        repo_root: &Path,
    ) -> Result<(i32, i32), StageBoundsError> {
        let json = Self::load_stage_json(stage_id, repo_root)?;
        Self::play_bounds_from_json(&json, stage_id)
    }

    fn validate_bound_pair(
        left_raw: i64,
        right_raw: i64,
        stage_id: &str,
    ) -> Result<(i32, i32), StageBoundsError> {
        let invalid = |reason: &str| {
            StageBoundsError::InvalidPlayBounds(stage_id.to_string(), reason.to_string())
        };
        let sim_left = left_raw
            .checked_sub(Self::ARENA_CENTER_PX)
            .ok_or_else(|| invalid("left bound underflow"))?;
        let sim_right = right_raw
            .checked_sub(Self::ARENA_CENTER_PX)
            .ok_or_else(|| invalid("right bound underflow"))?;
        if sim_left >= sim_right {
            return Err(invalid("bounds must satisfy left < right"));
        }
        let max_bound = Self::MAX_PLAY_BOUND_PX as i64;
        if !(-max_bound..=max_bound).contains(&sim_left)
            || !(-max_bound..=max_bound).contains(&sim_right)
        {
            return Err(invalid("bounds must lie within +-4096 px"));
        }
        if sim_left > Self::MAX_SPAWN_LEFT_BOUND_PX || sim_right < Self::MIN_SPAWN_RIGHT_BOUND_PX {
            return Err(invalid("bounds lack room for both spawn bodies"));
        }
        let left_px = i32::try_from(sim_left).map_err(|_| invalid("left bound out of i32 range"))?;
        let right_px =
            i32::try_from(sim_right).map_err(|_| invalid("right bound out of i32 range"))?;
        Ok((left_px, right_px))
    }

    pub fn play_bounds_from_json(
        json: &serde_json::Value,
        stage_id: &str,
    ) -> Result<(i32, i32), StageBoundsError> {
        let Some(obj) = json.as_object() else {
            return Err(StageBoundsError::InvalidStageJSON(stage_id.to_string()));
        };
        let invalid = |reason: &str| {
            StageBoundsError::InvalidPlayBounds(stage_id.to_string(), reason.to_string())
        };

        let left_val = obj.get("leftBound");
        let right_val = obj.get("rightBound");
        match (left_val, right_val) {
            (Some(l), Some(r)) => {
                let left = l
                    .as_i64()
                    .ok_or_else(|| invalid("leftBound must be an i64 integer"))?;
                let right = r
                    .as_i64()
                    .ok_or_else(|| invalid("rightBound must be an i64 integer"))?;
                return Self::validate_bound_pair(left, right, stage_id);
            }
            (Some(_), None) | (None, Some(_)) => {
                return Err(invalid("incomplete leftBound/rightBound pair"));
            }
            (None, None) => {}
        }

        if let Some(camera_val) = obj.get("cameraBounds") {
            let Some(camera) = camera_val.as_object() else {
                return Err(invalid("cameraBounds must be an object"));
            };
            match (camera.get("left"), camera.get("right")) {
                (Some(l), Some(r)) => {
                    let left = l
                        .as_i64()
                        .ok_or_else(|| invalid("cameraBounds.left must be an i64 integer"))?;
                    let right = r
                        .as_i64()
                        .ok_or_else(|| invalid("cameraBounds.right must be an i64 integer"))?;
                    return Self::validate_bound_pair(left, right, stage_id);
                }
                (Some(_), None) | (None, Some(_)) => {
                    return Err(invalid("incomplete cameraBounds.left/right pair"));
                }
                (None, None) => {}
            }
        }
        Err(StageBoundsError::MissingPlayBounds(stage_id.to_string()))
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayInputCodable {
    pub direction: i8,
    pub buttons: u8,
}

impl ReplayInputCodable {
    pub fn to_frame(&self) -> InputFrame {
        InputFrame::new(
            Direction::from_raw(self.direction).unwrap_or(Direction::Neutral),
            self.buttons,
        )
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayTickInput {
    pub p1: ReplayInputCodable,
    pub p2: ReplayInputCodable,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ReplayFixture {
    pub seed: u64,
    pub fighters: Vec<String>,
    pub inputs: Vec<ReplayTickInput>,
}

impl ReplayFixture {
    pub fn input_frames(&self, index: usize) -> [InputFrame; 2] {
        if let Some(t) = self.inputs.get(index) {
            [t.p1.to_frame(), t.p2.to_frame()]
        } else {
            [InputFrame::default(), InputFrame::default()]
        }
    }
}

pub struct ReplayRunner;

impl ReplayRunner {
    pub fn load(path: &Path) -> Result<ReplayFixture, String> {
        let data = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_slice(&data).map_err(|e| e.to_string())
    }

    pub fn run(fixture: &ReplayFixture, max_ticks: usize) -> Vec<u64> {
        let mut sim = Simulation::default();
        let mut snap = SimulationBootstrap::greybox_match(fixture.seed);
        snap.fighter_ids = fixture.fighters.clone();
        let limit = fixture.inputs.len().min(max_ticks);
        let mut hashes = Vec::with_capacity(limit + 1);
        for i in 0..limit {
            hashes.push(snap.state_hash());
            let frames = fixture.input_frames(i);
            sim.step(&frames, &mut snap);
        }
        hashes.push(snap.state_hash());
        hashes
    }
}
