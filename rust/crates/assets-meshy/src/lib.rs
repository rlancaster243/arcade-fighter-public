use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Fixed simulation rate in Hz used for deterministic animation clip sampling.
pub const SIM_TICK_HZ: f32 = 60.0;

/// Default Meshy asset root on the development box when no override is supplied.
pub const DEFAULT_MESHY_ASSETS_DIR: &str = "/workspace/arcade-fighter-assets/meshy";

/// Default Tripo3D asset root on the development box when no override is supplied.
pub const DEFAULT_TRIPO3D_ASSETS_DIR: &str = "/workspace/arcade-fighter-assets/tripo3d/models";

/// Environment variable overriding the Meshy asset directory.
pub const ASSETS_DIR_ENV_VAR: &str = "ARCADE_FIGHTER_ASSETS_DIR";

/// Normalized engine-facing manifest for Meshy-generated 3D fighter and stage `.glb` assets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshyManifest {
    pub schema_version: u32,
    pub fighters: Vec<FighterAssetEntry>,
    pub stages: Vec<StageAssetEntry>,
}

/// Root-motion stripping contract for Meshy humanoid rigs.
/// Meshy combat clips bake Hips X/Z translation (armature scale 0.01, channels in cm).
/// Stripping Hips X/Z keeps `fight-core` in sole control of fighter world position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RootMotionConfig {
    #[serde(default = "default_true")]
    pub strip_hips_xz: bool,
    #[serde(default = "default_root_bone")]
    pub root_bone: String,
}

impl Default for RootMotionConfig {
    fn default() -> Self {
        Self {
            strip_hips_xz: true,
            root_bone: default_root_bone(),
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_root_bone() -> String {
    "Hips".to_string()
}

fn default_model_height_m() -> f32 {
    1.70
}

fn default_clip_fps() -> f32 {
    30.0
}

fn default_playback_speed() -> f32 {
    1.0
}

/// Extracted PBR texture set sharing identical UVs with the rigged mesh (used for P1/P2 skin swap).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FighterPbrTextures {
    pub basecolor: String,
    pub metallic_roughness: String,
    pub normal: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FighterAssetEntry {
    pub fighter_id: String,
    #[serde(default)]
    pub display_name: String,
    /// Rigged bind-pose `.glb` path (20k tris, 24-bone biped rooted at `Hips`, facing `+Z`).
    /// Empty when no rig has been authored yet; see [`FighterAssetEntry::is_procedural`].
    pub glb_path: String,
    /// Separate animation bundle `.glb` files (`*_anims_anim1.glb`, `*_anims_anim2.glb`).
    #[serde(default)]
    pub anim_glb_paths: Vec<String>,
    /// Extracted PBR textures for P1 primary skin.
    #[serde(default)]
    pub p1_textures: Option<FighterPbrTextures>,
    /// Extracted PBR textures for P2 alternate skin (identical UVs — swap material textures on the single rig).
    #[serde(default)]
    pub p2_textures: Option<FighterPbrTextures>,
    /// Fallback PBR tint when P2 texture images are unavailable.
    #[serde(default)]
    pub alt_material_tint: Option<[f32; 4]>,
    pub scale: f32,
    /// Yaw offset (radians) to rotate a `+Z`-facing Meshy rig onto `+X` fight facing.
    pub facing_yaw_rad: f32,
    /// Authored rig height in meters (kestrel=1.70, bruno=1.90, ilse=1.80, rook=1.85).
    #[serde(default = "default_model_height_m")]
    pub model_height_m: f32,
    /// Vertical offset in meters to seat the rig's feet cleanly on `y = 0`.
    #[serde(default)]
    pub feet_offset_y: f32,
    #[serde(default)]
    pub root_motion: RootMotionConfig,
    /// Maps `SpriteSelection` pose keys and semantic roles to glTF animation clips.
    pub clip_map: BTreeMap<String, AnimationClipMapping>,
    pub placeholder: PlaceholderMeshDescriptor,
}

impl FighterAssetEntry {
    /// True when the entry references no files at all, so renderers draw the articulated fallback
    /// rig from `model_height_m` and the tints.
    pub fn is_procedural(&self) -> bool {
        self.glb_path.is_empty()
            && self.anim_glb_paths.is_empty()
            && self.p1_textures.is_none()
            && self.p2_textures.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagePropEntry {
    pub id: String,
    pub glb_path: String,
    #[serde(default)]
    pub bbox_m: [f32; 3],
    #[serde(default)]
    pub position: [f32; 3],
    #[serde(default)]
    pub rotation_y_rad: f32,
    #[serde(default = "default_playback_speed")]
    pub scale: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageAssetEntry {
    pub stage_id: String,
    #[serde(default)]
    pub display_name: String,
    /// Distant 30k-tri backdrop diorama `.glb` placed behind `z = 0`.
    pub glb_path: String,
    #[serde(default)]
    pub backdrop_bbox_m: [f32; 3],
    /// Modular ~8k-tri stage props arranged along the 2D fight plane.
    #[serde(default)]
    pub prop_glbs: Vec<StagePropEntry>,
    pub scale: f32,
    pub floor_y: f32,
    pub placeholder: PlaceholderMeshDescriptor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationClipMapping {
    pub clip_name: String,
    /// Path to the `.glb` containing this clip (`*_anims_anim1.glb` or `*_anims_anim2.glb`).
    #[serde(default)]
    pub source_glb: Option<String>,
    pub looping: bool,
    #[serde(default = "default_playback_speed")]
    pub playback_speed: f32,
    #[serde(default = "default_clip_fps")]
    pub clip_fps: f32,
    /// Authored clip duration in seconds from Meshy manifest (used as fallback if glTF clip duration not yet loaded).
    #[serde(default)]
    pub duration_secs: Option<f32>,
    /// Starting normalized fraction `0.0..=1.0` (e.g. `0.72` for `land_0` tail of `Regular_Jump`, `0.99` for `ko_0`).
    #[serde(default)]
    pub start_fraction: f32,
    /// Whether Hips X/Z translation must be stripped when playing this clip.
    #[serde(default = "default_true")]
    pub strip_hips_xz: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceholderMeshDescriptor {
    pub half_extents: [f32; 3],
    pub color_rgba: [f32; 4],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestSource {
    File(PathBuf),
    BuiltinDefault,
}

/// Loaded manifest paired with the resolved on-disk asset root directory (if any).
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedMeshyAssets {
    pub manifest: MeshyManifest,
    pub asset_root: Option<PathBuf>,
    pub source: ManifestSource,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("unsupported manifest schema version: {0}")]
    UnsupportedSchemaVersion(u32),
    #[error("duplicate fighter asset id: {0}")]
    DuplicateFighterId(String),
    #[error("duplicate stage asset id: {0}")]
    DuplicateStageId(String),
    #[error("invalid scale for {0}")]
    InvalidScale(String),
    #[error("missing required pose clip '{1}' for fighter '{0}'")]
    MissingRequiredPose(String, String),
    #[error("missing asset file for {0}: {1}")]
    MissingAssetFile(String, String),
    #[error("io error: {0}")]
    Io(String),
    #[error("json decode error: {0}")]
    Decode(String),
}

/// Canonical base pose keys emitted by `SpriteSelection` that every rigged fighter must map.
pub const REQUIRED_BASE_POSES: [&str; 6] = [
    "idle_0",
    "walk_0",
    "crouch_0",
    "jump_0",
    "hit_0",
    "block_0",
];

// --- Raw schema matching Game Dev Pro's `/workspace/arcade-fighter-assets/meshy/manifest.json` ---

#[derive(Debug, Deserialize)]
struct RawMeshyManifest {
    schema: u32,
    fighters: BTreeMap<String, RawFighterEntry>,
    stages: BTreeMap<String, RawStageEntry>,
}

#[derive(Debug, Deserialize)]
struct RawFighterEntry {
    #[serde(default)]
    display_name: String,
    #[serde(default = "default_model_height_m")]
    height_m: f32,
    files: RawFighterFiles,
    #[serde(default)]
    texture_images: Option<RawFighterTextureSets>,
    animation_clips: BTreeMap<String, RawAnimationClip>,
}

#[derive(Debug, Deserialize)]
struct RawFighterFiles {
    rigged_bind_pose: RawGlbInfo,
    #[serde(default)]
    animations_1: Option<RawGlbInfo>,
    #[serde(default)]
    animations_2: Option<RawGlbInfo>,
}

#[derive(Debug, Deserialize)]
struct RawGlbInfo {
    path: String,
    #[serde(default)]
    bbox_m_xyz: [f32; 3],
}

#[derive(Debug, Deserialize)]
struct RawFighterTextureSets {
    #[serde(default)]
    p1: Option<RawTexturePaths>,
    #[serde(default)]
    p2: Option<RawTexturePaths>,
}

#[derive(Debug, Deserialize)]
struct RawTexturePaths {
    basecolor: String,
    metallic_roughness: String,
    normal: String,
}

#[derive(Debug, Deserialize)]
struct RawAnimationClip {
    clip_name: String,
    file: String,
    #[serde(default)]
    duration_s: f32,
    #[serde(default = "default_true")]
    strip_hips_xz: bool,
    #[serde(rename = "loop", default)]
    looping: bool,
}

#[derive(Debug, Deserialize)]
struct RawStageEntry {
    #[serde(default)]
    display_name: String,
    backdrop: RawGlbInfo,
    #[serde(default)]
    props: BTreeMap<String, RawGlbInfo>,
}

fn default_fighter_colors(id: &str) -> ([f32; 4], [f32; 4]) {
    match id {
        "kestrel" => ([0.86, 0.28, 0.24, 1.0], [0.35, 0.72, 0.96, 1.0]),
        "bruno" => ([0.24, 0.54, 0.86, 1.0], [0.92, 0.48, 0.22, 1.0]),
        "ilse" => ([0.88, 0.70, 0.22, 1.0], [0.72, 0.36, 0.88, 1.0]),
        "rook" => ([0.28, 0.76, 0.48, 1.0], [0.92, 0.32, 0.56, 1.0]),
        "solis" => ([0.98, 0.56, 0.04, 1.0], [0.90, 0.90, 0.84, 1.0]),
        "vance" => ([0.10, 0.58, 0.56, 1.0], [0.76, 0.62, 0.50, 1.0]),
        "vesper" => ([0.46, 0.20, 0.72, 1.0], [0.66, 0.86, 0.30, 1.0]),
        "kuroi" => ([0.12, 0.26, 0.50, 1.0], [0.50, 0.06, 0.12, 1.0]),
        _ => ([0.65, 0.65, 0.68, 1.0], [0.35, 0.42, 0.52, 1.0]),
    }
}

/// Shipped fighters without authored Meshy `.glb` files yet: id, display name, height in meters.
/// A manifest that lists one of these ids replaces the built-in entry.
const PROCEDURAL_FIGHTERS: [(&str, &str, f32); 4] = [
    ("solis", "Solis Drax", 1.78),
    ("vance", "Vance Reyes", 1.88),
    ("vesper", "Vesper Nyx", 1.68),
    ("kuroi", "Kuroi Ren", 1.74),
];

/// Builds an entry that references no files. The empty `glb_path` matters on `wasm32`, where
/// `meshy_asset_uri` cannot check for existence: any other path would yield a URI that 404s and
/// leaves the fighter invisible instead of drawing the fallback rig.
fn procedural_fighter(id: &str, display_name: &str, height_m: f32) -> FighterAssetEntry {
    let (color, alt_tint) = default_fighter_colors(id);
    FighterAssetEntry {
        fighter_id: id.to_string(),
        display_name: display_name.to_string(),
        glb_path: String::new(),
        anim_glb_paths: Vec::new(),
        p1_textures: None,
        p2_textures: None,
        alt_material_tint: Some(alt_tint),
        scale: 1.0,
        facing_yaw_rad: std::f32::consts::FRAC_PI_2,
        model_height_m: height_m,
        feet_offset_y: 0.0,
        root_motion: RootMotionConfig::default(),
        clip_map: pilot_combat_clip_map(None),
        placeholder: PlaceholderMeshDescriptor {
            half_extents: [0.42, height_m * 0.5, 0.32],
            color_rgba: color,
        },
    }
}

fn default_stage_color(id: &str) -> [f32; 4] {
    match id {
        "stage1" => [0.18, 0.24, 0.32, 1.0],
        "stage2" => [0.26, 0.22, 0.20, 1.0],
        "stage3" => [0.12, 0.16, 0.24, 1.0],
        "stage4" => [0.42, 0.31, 0.19, 1.0],
        _ => [0.22, 0.22, 0.25, 1.0],
    }
}

fn clip(
    clip_name: &str,
    source_glb: Option<&str>,
    looping: bool,
    speed: f32,
    duration_secs: Option<f32>,
    start_fraction: f32,
    strip_hips_xz: bool,
) -> AnimationClipMapping {
    AnimationClipMapping {
        clip_name: clip_name.to_string(),
        source_glb: source_glb.map(str::to_string),
        looping,
        playback_speed: speed,
        clip_fps: 30.0,
        duration_secs,
        start_fraction,
        strip_hips_xz,
    }
}

fn build_clip_map_from_raw(raw_clips: &BTreeMap<String, RawAnimationClip>) -> BTreeMap<String, AnimationClipMapping> {
    let mut map = BTreeMap::new();

    let insert_role = |map: &mut BTreeMap<String, AnimationClipMapping>,
                       role: &str,
                       keys: &[&str],
                       speed: f32,
                       start_fraction: f32,
                       override_loop: Option<bool>| {
        if let Some(rc) = raw_clips.get(role) {
            let dur = (rc.duration_s > 0.0).then_some(rc.duration_s);
            let looping = override_loop.unwrap_or(rc.looping);
            let mapping = clip(
                &rc.clip_name,
                Some(&rc.file),
                looping,
                speed,
                dur,
                start_fraction,
                rc.strip_hips_xz,
            );
            for &k in keys {
                map.insert(k.to_string(), mapping.clone());
            }
        }
    };

    insert_role(&mut map, "idle", &["idle", "idle_0"], 1.0, 0.0, None);
    insert_role(&mut map, "walk_forward", &["walk", "walk_0", "walk_forward"], 1.15, 0.0, None);
    insert_role(&mut map, "walk_back", &["walk_back"], 1.15, 0.0, None);
    insert_role(&mut map, "crouch", &["crouch", "crouch_0"], 1.0, 0.0, None);
    insert_role(&mut map, "jump", &["jump", "jump_0", "jump_1", "jump_2", "jump_3"], 1.1, 0.0, None);
    // `land_0` uses the landing tail of `Regular_Jump` per manifest conventions.
    insert_role(&mut map, "jump", &["land_0"], 1.0, 0.72, Some(false));
    insert_role(&mut map, "block", &["block", "block_0", "block_1"], 1.0, 0.0, None);
    insert_role(&mut map, "hit", &["hit", "hit_0", "hit_1", "thrown_0"], 1.2, 0.0, None);
    insert_role(&mut map, "knockdown", &["down_0", "down_1", "knockdown"], 1.1, 0.0, None);
    // `ko_0` holds the last frame of `Knock_Down` per manifest conventions.
    insert_role(&mut map, "knockdown", &["ko_0"], 1.0, 0.99, Some(false));
    insert_role(&mut map, "getup", &["getup", "getup_0"], 1.5, 0.0, None);
    insert_role(&mut map, "win", &["win", "win_0"], 1.0, 0.0, None);
    insert_role(&mut map, "throw", &["throw", "throw_0", "throw_lp_lk"], 1.2, 0.0, None);
    insert_role(&mut map, "light_punch", &["light_punch", "attack_light_punch", "norm_lp"], 1.5, 0.0, None);
    insert_role(&mut map, "heavy_punch", &["heavy_punch", "attack_heavy_punch", "norm_hp"], 1.25, 0.0, None);
    insert_role(&mut map, "light_kick", &["light_kick", "attack_light_kick", "norm_lk"], 1.5, 0.0, None);
    insert_role(&mut map, "heavy_kick", &["heavy_kick", "attack_heavy_kick", "norm_hk"], 1.35, 0.0, None);
    insert_role(&mut map, "special", &["special", "attack_special"], 1.45, 0.0, None);
    insert_role(&mut map, "super", &["super", "attack_super"], 1.4, 0.0, None);

    map
}

impl From<RawMeshyManifest> for MeshyManifest {
    fn from(raw: RawMeshyManifest) -> Self {
        let mut fighters: Vec<FighterAssetEntry> = raw
            .fighters
            .into_iter()
            .map(|(id, rf)| {
                let (color, alt_tint) = default_fighter_colors(&id);
                let mut anim_glb_paths = Vec::new();
                if let Some(a1) = rf.files.animations_1 {
                    anim_glb_paths.push(a1.path);
                }
                if let Some(a2) = rf.files.animations_2 {
                    anim_glb_paths.push(a2.path);
                }
                let (p1_textures, p2_textures) = match rf.texture_images {
                    Some(ts) => (
                        ts.p1.map(|t| FighterPbrTextures {
                            basecolor: t.basecolor,
                            metallic_roughness: t.metallic_roughness,
                            normal: t.normal,
                        }),
                        ts.p2.map(|t| FighterPbrTextures {
                            basecolor: t.basecolor,
                            metallic_roughness: t.metallic_roughness,
                            normal: t.normal,
                        }),
                    ),
                    None => (None, None),
                };
                let half_h = (rf.height_m * 0.5).max(0.5);
                FighterAssetEntry {
                    fighter_id: id,
                    display_name: rf.display_name,
                    glb_path: rf.files.rigged_bind_pose.path,
                    anim_glb_paths,
                    p1_textures,
                    p2_textures,
                    alt_material_tint: Some(alt_tint),
                    scale: 1.0,
                    facing_yaw_rad: std::f32::consts::FRAC_PI_2,
                    model_height_m: rf.height_m,
                    feet_offset_y: 0.0,
                    root_motion: RootMotionConfig::default(),
                    clip_map: build_clip_map_from_raw(&rf.animation_clips),
                    placeholder: PlaceholderMeshDescriptor {
                        half_extents: [0.42, half_h, 0.32],
                        color_rgba: color,
                    },
                }
            })
            .collect();

        // Keep greybox placeholder entry available for non-selectable test fixtures.
        if !fighters.iter().any(|f| f.fighter_id == "greybox") {
            let (color, alt_tint) = default_fighter_colors("greybox");
            fighters.push(FighterAssetEntry {
                fighter_id: "greybox".to_string(),
                display_name: "Greybox".to_string(),
                glb_path: "greybox/greybox_rigged.glb".to_string(),
                anim_glb_paths: Vec::new(),
                p1_textures: None,
                p2_textures: None,
                alt_material_tint: Some(alt_tint),
                scale: 1.0,
                facing_yaw_rad: std::f32::consts::FRAC_PI_2,
                model_height_m: 1.75,
                feet_offset_y: 0.0,
                root_motion: RootMotionConfig::default(),
                clip_map: pilot_combat_clip_map(None),
                placeholder: PlaceholderMeshDescriptor {
                    half_extents: [0.42, 0.875, 0.32],
                    color_rgba: color,
                },
            });
        }

        let stages = raw
            .stages
            .into_iter()
            .map(|(id, rs)| {
                let prop_glbs = rs
                    .props
                    .into_iter()
                    .map(|(prop_id, info)| StagePropEntry {
                        id: prop_id,
                        glb_path: info.path,
                        bbox_m: info.bbox_m_xyz,
                        position: [0.0, 0.0, 0.0],
                        rotation_y_rad: 0.0,
                        scale: 1.0,
                    })
                    .collect();
                let color = default_stage_color(&id);
                StageAssetEntry {
                    stage_id: id,
                    display_name: rs.display_name,
                    glb_path: rs.backdrop.path,
                    backdrop_bbox_m: rs.backdrop.bbox_m_xyz,
                    prop_glbs,
                    scale: 1.0,
                    floor_y: 0.0,
                    placeholder: PlaceholderMeshDescriptor {
                        half_extents: [10.0, 0.25, 4.5],
                        color_rgba: color,
                    },
                }
            })
            .collect();

        Self {
            schema_version: raw.schema,
            fighters,
            stages,
        }
    }
}

/// Fallback 8-clip pilot mapping used only when `manifest.json` is absent on disk.
pub fn pilot_combat_clip_map(source_glb: Option<&str>) -> BTreeMap<String, AnimationClipMapping> {
    let mut map = BTreeMap::new();
    let entries: &[(&str, &str, bool, f32, f32)] = &[
        ("idle", "Combat_Stance", true, 1.0, 0.0),
        ("idle_0", "Combat_Stance", true, 1.0, 0.0),
        ("walk", "Walk_Fight_Forward", true, 1.15, 0.0),
        ("walk_0", "Walk_Fight_Forward", true, 1.15, 0.0),
        ("walk_back", "Walk_Fight_Back_inplace", true, 1.15, 0.0),
        ("crouch_0", "Squat_Stance", true, 1.0, 0.0),
        ("jump", "Regular_Jump", false, 1.1, 0.0),
        ("jump_0", "Regular_Jump", false, 1.1, 0.0),
        ("jump_1", "Regular_Jump", false, 1.1, 0.0),
        ("jump_2", "Regular_Jump", false, 1.1, 0.0),
        ("jump_3", "Regular_Jump", false, 1.1, 0.0),
        ("land_0", "Regular_Jump", false, 1.0, 0.72),
        ("block", "Block1", true, 1.0, 0.0),
        ("block_0", "Block1", true, 1.0, 0.0),
        ("block_1", "Block1", true, 1.0, 0.0),
        ("hit", "Hit_Reaction", false, 1.2, 0.0),
        ("hit_0", "Hit_Reaction", false, 1.2, 0.0),
        ("hit_1", "Hit_Reaction", false, 1.2, 0.0),
        ("thrown_0", "Hit_Reaction", false, 1.2, 0.0),
        ("down_0", "Knock_Down", false, 1.1, 0.0),
        ("down_1", "Knock_Down", false, 1.1, 0.0),
        ("ko_0", "Knock_Down", false, 1.0, 0.99),
        ("getup_0", "Stand_Up1", false, 1.5, 0.0),
        ("win", "Victory_Fist_Pump", true, 1.0, 0.0),
        ("win_0", "Victory_Fist_Pump", true, 1.0, 0.0),
        ("throw_0", "Over_Shoulder_Throw", false, 1.2, 0.0),
        ("attack_light_punch", "Left_Jab_from_Guard", false, 1.5, 0.0),
        ("attack_heavy_punch", "Right_Uppercut_from_Guard", false, 1.25, 0.0),
        ("attack_light_kick", "Simple_Kick", false, 1.5, 0.0),
        ("attack_heavy_kick", "Lunge_Roundhouse_Kick_inplace", false, 1.35, 0.0),
        ("attack_special", "Left_Jab_from_Guard", false, 1.45, 0.0),
        ("attack_super", "Simple_Kick", false, 1.4, 0.0),
    ];

    for &(pose, clip_name, looping, speed, start_frac) in entries {
        map.insert(
            pose.to_string(),
            clip(clip_name, source_glb, looping, speed, None, start_frac, true),
        );
    }
    map
}


// --- Raw schema matching Tripo3D apiv3 '/workspace/arcade-fighter-assets/tripo3d/models/manifest.json' ---

#[derive(Debug, Deserialize)]
struct RawTripoManifest {
    schema: u32,
    fighters: BTreeMap<String, RawTripoFighterEntry>,
    stages: BTreeMap<String, RawTripoStageEntry>,
}

#[derive(Debug, Deserialize)]
struct RawTripoFighterEntry {
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    rig_spec: String,
    clip_preset_map: BTreeMap<String, String>,
    files: BTreeMap<String, RawTripoFileEntry>,
}

#[derive(Debug, Deserialize)]
struct RawTripoStageEntry {
    #[serde(default)]
    display_name: String,
    files: BTreeMap<String, RawTripoFileEntry>,
}

#[derive(Debug, Deserialize)]
struct RawTripoFileEntry {
    path: String,
    #[serde(default)]
    animation_names: Vec<String>,
}

fn default_tripo_fighter_height_m(id: &str) -> f32 {
    match id {
        "kestrel" => 1.70,
        "bruno" => 1.90,
        "ilse" => 1.80,
        "rook" => 1.85,
        "solis" => 1.78,
        "vance" => 1.88,
        "vesper" => 1.68,
        "kuroi" => 1.74,
        _ => 1.75,
    }
}

fn default_tripo_stage_bbox_m(id: &str) -> [f32; 3] {
    match id {
        "stage1" => [1.0, 0.318, 0.678],
        "stage2" => [1.0, 0.476, 0.734],
        "stage3" => [1.0, 0.229, 0.911],
        "stage4" => [1.0, 0.274, 0.904],
        _ => [1.0, 0.40, 0.70],
    }
}

fn tripo_relative_path(raw_path: &str) -> String {
    let normalized = raw_path.replace('\\', "/");
    normalized
        .strip_prefix(DEFAULT_TRIPO3D_ASSETS_DIR)
        .unwrap_or(&normalized)
        .trim_start_matches('/')
        .to_string()
}

fn build_tripo_clip_map(
    clip_preset_map: &BTreeMap<String, String>,
    clip_sources: &BTreeMap<String, String>,
) -> BTreeMap<String, AnimationClipMapping> {
    let mut map = BTreeMap::new();

    let clip_for_slot = |slot: &str| -> Option<(String, Option<String>)> {
        let preset = clip_preset_map.get(slot)?;
        let clip_name = preset
            .rsplit(':')
            .next()
            .unwrap_or(preset.as_str())
            .to_string();
        let src = clip_sources.get(&clip_name).cloned();
        Some((clip_name, src))
    };

    let insert_slot = |map: &mut BTreeMap<String, AnimationClipMapping>,
                       slot: &str,
                       keys: &[&str],
                       looping: bool,
                       speed: f32,
                       start_fraction: f32| {
        if let Some((clip_name, src)) = clip_for_slot(slot) {
            for &key in keys {
                map.insert(
                    key.to_string(),
                    clip(
                        &clip_name,
                        src.as_deref(),
                        looping,
                        speed,
                        None,
                        start_fraction,
                        true,
                    ),
                );
            }
        }
    };

    insert_slot(&mut map, "idle", &["idle", "idle_0", "idle_1", "win", "win_0"], true, 1.0, 0.0);
    insert_slot(&mut map, "walk", &["walk", "walk_0", "walk_back"], true, 1.15, 0.0);
    insert_slot(&mut map, "idle", &["crouch", "crouch_0", "block", "block_0", "block_1"], true, 0.75, 0.0);
    // Tripo3D `preset:biped:jump` (2.23s) has a near-straight standing frame near t=0.30s;
    // its dynamic tucked jump arc spans t=1.00..1.45s (45%..65%), peaking with 56-82deg knee tuck at 55%.
    insert_slot(&mut map, "jump", &["jump", "jump_0", "jump_1", "jump_2", "jump_3"], false, 1.0, 0.45);
    insert_slot(&mut map, "jump", &["land_0"], false, 1.0, 0.72);
    insert_slot(&mut map, "hit", &["hit", "hit_0", "hit_1", "thrown_0"], false, 1.25, 0.0);
    insert_slot(&mut map, "ko", &["down_0", "down_1"], false, 1.15, 0.0);
    insert_slot(&mut map, "ko", &["ko_0"], false, 1.0, 0.99);
    insert_slot(&mut map, "idle", &["getup_0"], false, 1.2, 0.0);
    insert_slot(&mut map, "light", &["attack_light_punch", "attack_light_kick"], false, 1.6, 0.0);
    insert_slot(&mut map, "heavy", &["attack_heavy_punch", "attack_heavy_kick", "throw_0"], false, 1.35, 0.0);
    insert_slot(&mut map, "special", &["attack_special", "attack_super"], false, 1.45, 0.0);

    // The presets above cover seven actions; the rest borrow the clip that shows them best.
    let preset = |slot: &str| clip_preset_map.get(slot).map_or("", String::as_str);
    // Buttons should look like their limb: with one punch and one kick, punches punch and kicks kick.
    if preset("heavy").contains("kick") {
        insert_slot(&mut map, "light", &["attack_heavy_punch"], false, 1.35, 0.0);
        insert_slot(&mut map, "heavy", &["attack_light_kick"], false, 1.6, 0.0);
    }
    // `shoot` runs, kneels and aims without ever striking, so it cannot sell a hit.
    if preset("special").ends_with("shoot") {
        insert_slot(&mut map, "heavy", &["attack_special", "attack_super"], false, 1.45, 0.0);
        insert_slot(&mut map, "light", &["throw_0"], false, 1.35, 0.0);
    } else {
        insert_slot(&mut map, "special", &["throw_0"], false, 1.35, 0.0);
    }
    // `hit` opens in a high guard. `ko` passes through a squat, and getting up is it in reverse.
    insert_slot(&mut map, "hit", &["block", "block_0"], false, 1.0, 0.0);
    insert_slot(&mut map, "ko", &["crouch", "crouch_0", "block_1", "getup_0"], false, 1.0, 0.44);

    map
}

impl From<RawTripoManifest> for MeshyManifest {
    fn from(raw: RawTripoManifest) -> Self {
        let mut fighters: Vec<FighterAssetEntry> = raw
            .fighters
            .into_iter()
            .map(|(id, rf)| {
                let (color, alt_tint) = default_fighter_colors(&id);
                let height_m = default_tripo_fighter_height_m(&id);
                // Use anim_bundle1.glb as the primary scene GLB: it carries the identical
                // rigged mesh + PBR materials + Mixamo skeleton AND animations so Bevy's
                // glTF loader spawns an AnimationPlayer automatically without a redundant download.
                let glb_path = rf
                    .files
                    .get("anim_bundle1.glb")
                    .or_else(|| rf.files.get("rigged.glb"))
                    .map(|f| tripo_relative_path(&f.path))
                    .unwrap_or_else(|| format!("fighters/{id}/anim_bundle1.glb"));

                let mut anim_glb_paths = Vec::new();
                let mut clip_sources = BTreeMap::new();
                for (_fname, file_entry) in &rf.files {
                    if !file_entry.animation_names.is_empty() {
                        let rel = tripo_relative_path(&file_entry.path);
                        for anim_name in &file_entry.animation_names {
                            clip_sources.insert(anim_name.clone(), rel.clone());
                        }
                        anim_glb_paths.push(rel);
                    }
                }
                anim_glb_paths.sort();

                let root_bone = if rf.rig_spec.eq_ignore_ascii_case("mixamo") {
                    "mixamorig:Hips".to_string()
                } else {
                    "Hips".to_string()
                };

                FighterAssetEntry {
                    fighter_id: id,
                    display_name: rf.display_name,
                    glb_path,
                    anim_glb_paths,
                    p1_textures: None,
                    p2_textures: None,
                    alt_material_tint: Some(alt_tint),
                    // Tripo3D rigged.glb meshes are normalized to 1.0m height with feet at y = 0.0.
                    scale: height_m,
                    // Tripo3D rigged.glb characters already face +X in bind pose.
                    facing_yaw_rad: 0.0,
                    model_height_m: height_m,
                    feet_offset_y: 0.0,
                    root_motion: RootMotionConfig {
                        strip_hips_xz: true,
                        root_bone,
                    },
                    clip_map: build_tripo_clip_map(&rf.clip_preset_map, &clip_sources),
                    placeholder: PlaceholderMeshDescriptor {
                        half_extents: [0.42, (height_m * 0.5).max(0.5), 0.32],
                        color_rgba: color,
                    },
                }
            })
            .collect();

        if !fighters.iter().any(|f| f.fighter_id == "greybox") {
            let (color, alt_tint) = default_fighter_colors("greybox");
            fighters.push(FighterAssetEntry {
                fighter_id: "greybox".to_string(),
                display_name: "Greybox".to_string(),
                glb_path: "greybox/greybox_rigged.glb".to_string(),
                anim_glb_paths: Vec::new(),
                p1_textures: None,
                p2_textures: None,
                alt_material_tint: Some(alt_tint),
                scale: 1.0,
                facing_yaw_rad: std::f32::consts::FRAC_PI_2,
                model_height_m: 1.75,
                feet_offset_y: 0.0,
                root_motion: RootMotionConfig::default(),
                clip_map: pilot_combat_clip_map(None),
                placeholder: PlaceholderMeshDescriptor {
                    half_extents: [0.42, 0.875, 0.32],
                    color_rgba: color,
                },
            });
        }

        let stages: Vec<StageAssetEntry> = raw
            .stages
            .into_iter()
            .map(|(id, rs)| {
                let raw_rel = rs
                    .files
                    .get("model.glb")
                    .map(|f| tripo_relative_path(&f.path))
                    .unwrap_or_else(|| format!("stages/{id}/model.glb"));
                let glb_path = raw_rel.replace("/model.glb", "/model_bevy.glb");
                StageAssetEntry {
                    backdrop_bbox_m: default_tripo_stage_bbox_m(&id),
                    stage_id: id.clone(),
                    display_name: rs.display_name,
                    glb_path,
                    prop_glbs: Vec::new(),
                    scale: 1.0,
                    floor_y: 0.0,
                    placeholder: PlaceholderMeshDescriptor {
                        half_extents: [10.0, 0.25, 4.5],
                        color_rgba: default_stage_color(&id),
                    },
                }
            })
            .collect();

        Self {
            schema_version: raw.schema,
            fighters,
            stages,
        }
    }
}

impl MeshyManifest {
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    /// Loads either Game Dev Pro's production `manifest.json` schema (`"schema": 1`)
    /// or the normalized `MeshyManifest` JSON format.
    pub fn load_from_path(path: &Path) -> Result<Self, ManifestError> {
        let data = fs::read(path).map_err(|e| ManifestError::Io(e.to_string()))?;
        Self::from_json_bytes(&data)
    }

    pub fn from_json_str(data: &str) -> Result<Self, ManifestError> {
        Self::from_json_bytes(data.as_bytes())
    }

    pub fn from_json_bytes(data: &[u8]) -> Result<Self, ManifestError> {
        if let Ok(raw) = serde_json::from_slice::<RawTripoManifest>(data) {
            return Ok(Self::from(raw).with_procedural_fighters());
        }
        if let Ok(raw) = serde_json::from_slice::<RawMeshyManifest>(data) {
            return Ok(Self::from(raw).with_procedural_fighters());
        }
        serde_json::from_slice::<Self>(data)
            .map(Self::with_procedural_fighters)
            .map_err(|e| ManifestError::Decode(e.to_string()))
    }

    /// Adds a built-in entry for each shipped fighter the manifest does not list.
    fn with_procedural_fighters(mut self) -> Self {
        for (id, display_name, height_m) in PROCEDURAL_FIGHTERS {
            if self.fighter(id).is_none() {
                self.fighters
                    .push(procedural_fighter(id, display_name, height_m));
            }
        }
        self
    }

    /// Loads `manifest.json` from `assets_dir` (or `ARCADE_FIGHTER_ASSETS_DIR` / default path)
    /// when present; falls back cleanly to `placeholder_default()` when absent.
    pub fn load_from_dir_or_default(assets_dir: Option<&Path>) -> LoadedMeshyAssets {
        let resolved_dir = assets_dir
            .map(PathBuf::from)
            .or_else(|| std::env::var_os(ASSETS_DIR_ENV_VAR).map(PathBuf::from))
            .or_else(|| {
                let tripo_path = PathBuf::from(DEFAULT_TRIPO3D_ASSETS_DIR);
                if tripo_path.join("manifest.json").is_file() {
                    return Some(tripo_path);
                }
                let default_path = PathBuf::from(DEFAULT_MESHY_ASSETS_DIR);
                default_path.exists().then_some(default_path)
            });

        if let Some(ref dir) = resolved_dir {
            let manifest_path = dir.join("manifest.json");
            if manifest_path.is_file() {
                if let Ok(manifest) = Self::load_from_path(&manifest_path) {
                    if manifest.validate(None).is_ok() {
                        return LoadedMeshyAssets {
                            manifest,
                            asset_root: Some(dir.clone()),
                            source: ManifestSource::File(manifest_path),
                        };
                    }
                }
            }
        }

        LoadedMeshyAssets {
            manifest: Self::placeholder_default(),
            asset_root: resolved_dir,
            source: ManifestSource::BuiltinDefault,
        }
    }

    /// Built-in default manifest for offline/CI runs when the external Meshy assets directory is absent.
    pub fn placeholder_default() -> Self {
        let specs: [(&str, &str, f32); 5] = [
            ("kestrel", "Kestrel Vane", 1.70),
            ("bruno", "Bruno \"Anvil\" Okafor", 1.90),
            ("ilse", "Sister Ilse", 1.80),
            ("rook", "Rook", 1.85),
            ("greybox", "Greybox", 1.75),
        ];

        let fighters = specs
            .into_iter()
            .map(|(id, display_name, height_m)| {
                let (color, alt_tint) = default_fighter_colors(id);
                let anim1 = format!("{id}/{id}_anims_anim1.glb");
                let anim2 = format!("{id}/{id}_anims_anim2.glb");
                let anims = if id == "greybox" {
                    Vec::new()
                } else {
                    vec![anim1.clone(), anim2]
                };
                FighterAssetEntry {
                    fighter_id: id.to_string(),
                    display_name: display_name.to_string(),
                    glb_path: format!("{id}/{id}_rigged.glb"),
                    anim_glb_paths: anims,
                    p1_textures: None,
                    p2_textures: None,
                    alt_material_tint: Some(alt_tint),
                    scale: 1.0,
                    facing_yaw_rad: std::f32::consts::FRAC_PI_2,
                    model_height_m: height_m,
                    feet_offset_y: 0.0,
                    root_motion: RootMotionConfig::default(),
                    clip_map: pilot_combat_clip_map(if id == "greybox" { None } else { Some(&anim1) }),
                    placeholder: PlaceholderMeshDescriptor {
                        half_extents: [0.42, height_m * 0.5, 0.32],
                        color_rgba: color,
                    },
                }
            })
            .collect();

        let stages = vec![
            StageAssetEntry {
                stage_id: "stage1".to_string(),
                display_name: "Glacier Forge Quarry".to_string(),
                glb_path: "stages/stage1/backdrop.glb".to_string(),
                backdrop_bbox_m: [1.904, 0.854, 1.527],
                prop_glbs: Vec::new(),
                scale: 1.0,
                floor_y: 0.0,
                placeholder: PlaceholderMeshDescriptor {
                    half_extents: [10.0, 0.25, 4.5],
                    color_rgba: default_stage_color("stage1"),
                },
            },
            StageAssetEntry {
                stage_id: "stage2".to_string(),
                display_name: "Bell Tower Cloister".to_string(),
                glb_path: "stages/stage2/backdrop.glb".to_string(),
                backdrop_bbox_m: [1.902, 1.394, 1.044],
                prop_glbs: Vec::new(),
                scale: 1.0,
                floor_y: 0.0,
                placeholder: PlaceholderMeshDescriptor {
                    half_extents: [10.0, 0.25, 4.5],
                    color_rgba: default_stage_color("stage2"),
                },
            },
            StageAssetEntry {
                stage_id: "stage3".to_string(),
                display_name: "Neon Harbor Drydock".to_string(),
                glb_path: "stages/stage3/model_bevy.glb".to_string(),
                backdrop_bbox_m: default_tripo_stage_bbox_m("stage3"),
                prop_glbs: Vec::new(),
                scale: 1.0,
                floor_y: 0.0,
                placeholder: PlaceholderMeshDescriptor {
                    half_extents: [10.0, 0.25, 4.5],
                    color_rgba: default_stage_color("stage3"),
                },
            },
            StageAssetEntry {
                stage_id: "stage4".to_string(),
                display_name: "Sunspire Desert Ruins".to_string(),
                glb_path: "stages/stage4/model_bevy.glb".to_string(),
                backdrop_bbox_m: default_tripo_stage_bbox_m("stage4"),
                prop_glbs: Vec::new(),
                scale: 1.0,
                floor_y: 0.0,
                placeholder: PlaceholderMeshDescriptor {
                    half_extents: [10.0, 0.25, 4.5],
                    color_rgba: default_stage_color("stage4"),
                },
            },
        ];

        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            fighters,
            stages,
        }
        .with_procedural_fighters()
    }

    /// Validates schema integrity; when `asset_root` is `Some`, checks every referenced `.glb`
    /// and texture file (excluding optional `greybox` and procedural entries) exists on disk.
    pub fn validate(&self, asset_root: Option<&Path>) -> Result<(), ManifestError> {
        if self.schema_version != Self::CURRENT_SCHEMA_VERSION {
            return Err(ManifestError::UnsupportedSchemaVersion(self.schema_version));
        }

        let mut seen_fighters = HashSet::new();
        for f in &self.fighters {
            if !seen_fighters.insert(f.fighter_id.as_str()) {
                return Err(ManifestError::DuplicateFighterId(f.fighter_id.clone()));
            }
            if !f.scale.is_finite() || f.scale <= 0.0 {
                return Err(ManifestError::InvalidScale(f.fighter_id.clone()));
            }
            for &pose in &REQUIRED_BASE_POSES {
                if !f.clip_map.contains_key(pose) {
                    return Err(ManifestError::MissingRequiredPose(
                        f.fighter_id.clone(),
                        pose.to_string(),
                    ));
                }
            }
            if let Some(root) = asset_root {
                if f.fighter_id == "greybox" || f.is_procedural() {
                    continue;
                }
                if resolve_existing_asset(Some(root), &f.glb_path).is_none() {
                    return Err(ManifestError::MissingAssetFile(
                        f.fighter_id.clone(),
                        f.glb_path.clone(),
                    ));
                }
                for anim_path in &f.anim_glb_paths {
                    if resolve_existing_asset(Some(root), anim_path).is_none() {
                        return Err(ManifestError::MissingAssetFile(
                            f.fighter_id.clone(),
                            anim_path.clone(),
                        ));
                    }
                }
                for tex_set in [&f.p1_textures, &f.p2_textures].into_iter().flatten() {
                    for tex_path in [&tex_set.basecolor, &tex_set.metallic_roughness, &tex_set.normal] {
                        if resolve_existing_asset(Some(root), tex_path).is_none() {
                            return Err(ManifestError::MissingAssetFile(
                                f.fighter_id.clone(),
                                tex_path.clone(),
                            ));
                        }
                    }
                }
            }
        }

        let mut seen_stages = HashSet::new();
        for s in &self.stages {
            if !seen_stages.insert(s.stage_id.as_str()) {
                return Err(ManifestError::DuplicateStageId(s.stage_id.clone()));
            }
            if !s.scale.is_finite() || s.scale <= 0.0 {
                return Err(ManifestError::InvalidScale(s.stage_id.clone()));
            }
            if let Some(root) = asset_root {
                if resolve_existing_asset(Some(root), &s.glb_path).is_none() {
                    return Err(ManifestError::MissingAssetFile(
                        s.stage_id.clone(),
                        s.glb_path.clone(),
                    ));
                }
                for prop in &s.prop_glbs {
                    if resolve_existing_asset(Some(root), &prop.glb_path).is_none() {
                        return Err(ManifestError::MissingAssetFile(
                            s.stage_id.clone(),
                            prop.glb_path.clone(),
                        ));
                    }
                }
            }
        }

        Ok(())
    }

    pub fn fighter(&self, fighter_id: &str) -> Option<&FighterAssetEntry> {
        self.fighters.iter().find(|f| f.fighter_id == fighter_id)
    }

    pub fn stage(&self, stage_id: &str) -> Option<&StageAssetEntry> {
        self.stages.iter().find(|s| s.stage_id == stage_id)
    }

    /// Resolves the best matching animation clip across `pose_key`, stem/category aliases, and `fallbacks`.
    pub fn resolve_clip<'a>(
        &'a self,
        fighter_id: &str,
        pose_key: &str,
        fallbacks: &[String],
    ) -> Option<&'a AnimationClipMapping> {
        let entry = self.fighter(fighter_id)?;

        // 1. Direct exact or stem match on primary pose_key.
        if let Some(clip) = Self::lookup_key_or_stem(&entry.clip_map, pose_key) {
            return Some(clip);
        }

        // 2. Semantic attack / throw category mapping for `<moveID>_<phase>` keys.
        if let Some(category_key) = semantic_pose_category(pose_key) {
            if let Some(clip) = entry.clip_map.get(category_key) {
                return Some(clip);
            }
        }

        // 3. Explicit fallbacks from `SpriteSelection`, deferring `idle_0` until last.
        for fb in fallbacks {
            if fb == "idle_0" {
                continue;
            }
            if let Some(clip) = Self::lookup_key_or_stem(&entry.clip_map, fb) {
                return Some(clip);
            }
            if let Some(category_key) = semantic_pose_category(fb) {
                if let Some(clip) = entry.clip_map.get(category_key) {
                    return Some(clip);
                }
            }
        }

        // 4. Final fallback to `idle_0` or `idle`.
        entry
            .clip_map
            .get("idle_0")
            .or_else(|| entry.clip_map.get("idle"))
    }

    fn lookup_key_or_stem<'a>(
        map: &'a BTreeMap<String, AnimationClipMapping>,
        key: &str,
    ) -> Option<&'a AnimationClipMapping> {
        if let Some(clip) = map.get(key) {
            return Some(clip);
        }
        if let Some(stem) = strip_frame_suffix(key) {
            if let Some(clip) = map.get(stem) {
                return Some(clip);
            }
            let zero_key = format!("{stem}_0");
            if let Some(clip) = map.get(&zero_key) {
                return Some(clip);
            }
        }
        None
    }
}

/// Strips a trailing `_<digits>` frame index from a `SpriteSelection` key (e.g. `walk_4` -> `walk`).
pub fn strip_frame_suffix(pose_key: &str) -> Option<&str> {
    let (stem, suffix) = pose_key.rsplit_once('_')?;
    if !stem.is_empty() && !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()) {
        Some(stem)
    } else {
        None
    }
}

/// Maps move-specific pose keys (like `norm_lp_1`, `ilse_norm_hk_0`, `sp_forge_quake_1`,
/// `super_rosary_1`, `rook_throw_lp_lk_0`) to the 17-clip semantic roles in `manifest.json`.
pub fn semantic_pose_category(pose_key: &str) -> Option<&'static str> {
    let lower = pose_key.to_ascii_lowercase();
    if lower.contains("throw") && !lower.contains("thrown") {
        return Some("throw_0");
    }
    if lower.contains("thrown") {
        return Some("thrown_0");
    }
    if lower.contains("super_") {
        return Some("attack_super");
    }
    if lower.contains("sp_") {
        return Some("attack_special");
    }
    if lower.contains("_hk") {
        return Some("attack_heavy_kick");
    }
    if lower.contains("_lk") || lower.contains("kick") {
        return Some("attack_light_kick");
    }
    if lower.contains("_hp") {
        return Some("attack_heavy_punch");
    }
    if lower.contains("_lp") || lower.contains("punch") || lower.contains("jab") {
        return Some("attack_light_punch");
    }
    None
}

/// Computes deterministic glTF animation clip sample time (in seconds) strictly from `pose_tick`.
/// Because `pose_tick` comes from `fight-core` (which halts during hitstop), animation freezes
/// frame-accurately on hitstop and never drifts with wall-clock time.
pub fn sample_clip_time_secs(
    pose_tick: i32,
    mapping: &AnimationClipMapping,
    clip_duration_secs: f32,
) -> f32 {
    let dur = if clip_duration_secs.is_finite() && clip_duration_secs > 0.0 {
        clip_duration_secs
    } else {
        mapping.duration_secs.unwrap_or(0.0)
    };
    if !dur.is_finite() || dur <= 0.0 {
        return 0.0;
    }
    let speed = if mapping.playback_speed.is_finite() && mapping.playback_speed > 0.0 {
        mapping.playback_speed
    } else {
        1.0
    };
    let start_offset = mapping.start_fraction.clamp(0.0, 0.995) * dur;
    let raw_secs = start_offset + (pose_tick.max(0) as f32 / SIM_TICK_HZ) * speed;
    if mapping.looping {
        raw_secs.rem_euclid(dur)
    } else {
        raw_secs.min((dur - 1e-4).max(0.0))
    }
}

/// Returns the Y-axis yaw (radians) to orient a rig onto `+X` (right) or `-X` (left).
/// Supports both `+Z`-facing Meshy rigs (`facing_yaw_rad = +FRAC_PI_2`) and `+X`-facing Tripo3D rigs (`facing_yaw_rad = 0.0`).
pub fn facing_yaw_rad(entry: &FighterAssetEntry, facing_right: bool) -> f32 {
    if facing_right {
        entry.facing_yaw_rad
    } else if (entry.facing_yaw_rad - std::f32::consts::FRAC_PI_2).abs() < 1e-4 {
        -std::f32::consts::FRAC_PI_2
    } else {
        entry.facing_yaw_rad + std::f32::consts::PI
    }
}

/// Resolves an asset path (absolute or relative) against `asset_root`, returning `Some(path)` only if it exists on disk.
pub fn resolve_existing_asset(asset_root: Option<&Path>, raw_path: &str) -> Option<PathBuf> {
    let p = Path::new(raw_path);
    if p.is_file() {
        return Some(p.to_path_buf());
    }
    let root = asset_root?;
    if !p.is_absolute() {
        let candidate = root.join(p);
        return candidate.is_file().then_some(candidate);
    }
    // If manifest recorded an absolute path under the default Tripo3D or Meshy root, allow remapping to `asset_root`.
    if let Ok(rel) = p.strip_prefix(DEFAULT_TRIPO3D_ASSETS_DIR) {
        let candidate = root.join(rel);
        return candidate.is_file().then_some(candidate);
    }
    if let Ok(rel) = p.strip_prefix(DEFAULT_MESHY_ASSETS_DIR) {
        let candidate = root.join(rel);
        return candidate.is_file().then_some(candidate);
    }
    None
}

/// Quick binary header check confirming a file on disk is a valid glTF 2.0 `.glb` container.
pub fn is_valid_glb_file(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    bytes.len() >= 12 && &bytes[0..4] == b"glTF"
}


/// Converts an on-disk Meshy asset path into a Bevy `meshy://<rel>` asset URI when the file exists
/// under `asset_root` (or `DEFAULT_MESHY_ASSETS_DIR`). Returns `None` when absent so callers fall back
/// cleanly to procedural placeholder meshes.
/// Normalizes a Meshy manifest relative (or default-root absolute) path into a `meshy://<rel>` URI
/// without touching the local filesystem (used on `wasm32` where assets are fetched over HTTP).
pub fn normalize_meshy_uri(raw_path: &str) -> Option<String> {
    let normalized = raw_path.replace('\\', "/");
    let stripped = normalized
        .strip_prefix(DEFAULT_TRIPO3D_ASSETS_DIR)
        .or_else(|| normalized.strip_prefix(DEFAULT_MESHY_ASSETS_DIR))
        .unwrap_or(&normalized)
        .trim_start_matches('/');
    if stripped.is_empty() {
        None
    } else {
        Some(format!("meshy://{stripped}"))
    }
}

pub fn meshy_asset_uri(asset_root: Option<&Path>, raw_path: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        asset_root?;
        normalize_meshy_uri(raw_path)
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let resolved = resolve_existing_asset(asset_root, raw_path)?;
        let root = asset_root?;
        let rel = resolved.strip_prefix(root).ok()?;
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        Some(format!("meshy://{rel_str}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_manifest_validates_offline() {
        let manifest = MeshyManifest::placeholder_default();
        assert_eq!(manifest.validate(None), Ok(()));
        assert_eq!(
            manifest
                .resolve_clip("kestrel", "idle_0", &[])
                .map(|c| c.clip_name.as_str()),
            Some("Combat_Stance")
        );
        assert_eq!(
            manifest
                .resolve_clip("kestrel", "walk_4", &["idle_0".to_string()])
                .map(|c| c.clip_name.as_str()),
            Some("Walk_Fight_Forward")
        );
    }

    #[test]
    fn sample_clip_time_is_deterministic_and_freezes_on_hitstop() {
        let looping_clip = clip("Walk_Fight_Forward", None, true, 1.0, Some(1.0), 0.0, true);
        let oneshot_clip = clip("Left_Jab_from_Guard", None, false, 1.0, Some(0.8), 0.0, true);
        let land_clip = clip("Regular_Jump", None, false, 1.0, Some(1.0), 0.72, true);

        let t0 = sample_clip_time_secs(30, &looping_clip, 1.0);
        let t1 = sample_clip_time_secs(90, &looping_clip, 1.0);
        assert!((t0 - 0.5).abs() < 1e-5);
        assert!((t1 - 0.5).abs() < 1e-5);

        // Constant pose_tick across hitstop frames produces bit-identical sample time.
        let hitstop_a = sample_clip_time_secs(14, &oneshot_clip, 0.8);
        let hitstop_b = sample_clip_time_secs(14, &oneshot_clip, 0.8);
        assert_eq!(hitstop_a.to_bits(), hitstop_b.to_bits());

        // land_0 starts at 72% into Regular_Jump.
        let land_t = sample_clip_time_secs(0, &land_clip, 1.0);
        assert!((land_t - 0.72).abs() < 1e-5);

        // Non-looping clamps at end of clip.
        let clamped = sample_clip_time_secs(600, &oneshot_clip, 0.5);
        assert!(clamped < 0.5 && clamped > 0.499);
    }

    #[test]
    fn facing_yaw_and_root_motion_contract_match_meshy_conventions() {
        let manifest = MeshyManifest::placeholder_default();
        let kestrel = manifest.fighter("kestrel").expect("kestrel entry");
        assert!(kestrel.root_motion.strip_hips_xz);
        assert_eq!(kestrel.root_motion.root_bone, "Hips");
        assert!((kestrel.model_height_m - 1.70).abs() < 1e-5);
        assert!((facing_yaw_rad(kestrel, true) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((facing_yaw_rad(kestrel, false) + std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    }

    #[test]
    fn json_roundtrip_accepts_normalized_manifest() {
        let manifest = MeshyManifest::placeholder_default();
        let json = serde_json::to_string_pretty(&manifest).expect("serialize");
        let decoded = MeshyManifest::from_json_bytes(json.as_bytes()).expect("deserialize");
        assert_eq!(decoded, manifest);
        assert_eq!(decoded.validate(None), Ok(()));
    }

    #[test]
    fn production_meshy_manifest_validates_all_fighters_stages_clips_and_textures_when_present() {
        let root = Path::new(DEFAULT_MESHY_ASSETS_DIR);
        let manifest_path = root.join("manifest.json");
        if !manifest_path.is_file() {
            return;
        }

        let manifest = MeshyManifest::load_from_path(&manifest_path)
            .expect("production manifest.json must parse cleanly");
        assert_eq!(manifest.validate(Some(root)), Ok(()));

        let expected_heights = [
            ("kestrel", 1.70_f32, "Flying_Fist_Kick", "Triple_Combo_Attack"),
            ("bruno", 1.90_f32, "Charged_Ground_Slam", "Grip_and_Throw_Down"),
            ("ilse", 1.80_f32, "Charged_Spell_Cast", "mage_soell_cast"),
            ("rook", 1.85_f32, "Punch_Forward_with_Both_Fists", "Punch_Combo_3"),
        ];

        for (fid, height, special_clip, super_clip) in expected_heights {
            let f = manifest.fighter(fid).unwrap_or_else(|| panic!("missing fighter {fid}"));
            assert!((f.model_height_m - height).abs() < 1e-3, "height mismatch for {fid}");
            assert!(f.p1_textures.is_some(), "missing p1 textures for {fid}");
            assert!(f.p2_textures.is_some(), "missing p2 textures for {fid}");
            assert_eq!(f.anim_glb_paths.len(), 2, "expected 2 anim GLBs for {fid}");

            let rigged = resolve_existing_asset(Some(root), &f.glb_path).expect("rigged glb");
            assert!(is_valid_glb_file(&rigged), "invalid glb header: {:?}", rigged);
            assert!(
                meshy_asset_uri(Some(root), &f.glb_path)
                    .is_some_and(|u| u.starts_with("meshy://")),
                "meshy_asset_uri should resolve to meshy:// URI"
            );
            for anim in &f.anim_glb_paths {
                let ap = resolve_existing_asset(Some(root), anim).expect("anim glb");
                assert!(is_valid_glb_file(&ap), "invalid anim glb header: {:?}", ap);
            }

            assert_eq!(
                manifest.resolve_clip(fid, "sp_move_1", &[]).map(|c| c.clip_name.as_str()),
                Some(special_clip)
            );
            assert_eq!(
                manifest.resolve_clip(fid, "super_move_1", &[]).map(|c| c.clip_name.as_str()),
                Some(super_clip)
            );
            assert_eq!(
                manifest.resolve_clip(fid, "norm_lp_0", &[]).map(|c| c.clip_name.as_str()),
                Some("Left_Jab_from_Guard")
            );
            assert_eq!(
                manifest.resolve_clip(fid, "norm_hp_1", &[]).map(|c| c.clip_name.as_str()),
                Some("Right_Uppercut_from_Guard")
            );
            assert_eq!(
                manifest.resolve_clip(fid, "norm_lk_0", &[]).map(|c| c.clip_name.as_str()),
                Some("Simple_Kick")
            );
            assert_eq!(
                manifest.resolve_clip(fid, "norm_hk_1", &[]).map(|c| c.clip_name.as_str()),
                Some("Lunge_Roundhouse_Kick_inplace")
            );
            assert_eq!(
                manifest.resolve_clip(fid, "land_0", &[]).map(|c| c.start_fraction),
                Some(0.72)
            );
            assert_eq!(
                manifest.resolve_clip(fid, "ko_0", &[]).map(|c| c.start_fraction),
                Some(0.99)
            );
        }

        for sid in ["stage1", "stage2"] {
            let s = manifest.stage(sid).unwrap_or_else(|| panic!("missing stage {sid}"));
            let bd = resolve_existing_asset(Some(root), &s.glb_path).expect("backdrop glb");
            assert!(is_valid_glb_file(&bd), "invalid backdrop glb: {:?}", bd);
            assert_eq!(s.prop_glbs.len(), 3, "expected 3 props for {sid}");
            for prop in &s.prop_glbs {
                let pp = resolve_existing_asset(Some(root), &prop.glb_path).expect("prop glb");
                assert!(is_valid_glb_file(&pp), "invalid prop glb: {:?}", pp);
            }
        }
    }

    const NEW_FIGHTERS: [(&str, &str, f32); 4] = [
        ("solis", "Solis Drax", 1.78),
        ("vance", "Vance Reyes", 1.88),
        ("vesper", "Vesper Nyx", 1.68),
        ("kuroi", "Kuroi Ren", 1.74),
    ];

    fn fighter_json(id: &str) -> String {
        format!(
            r#""{id}": {{
                "display_name": "From Manifest",
                "height_m": 2.0,
                "files": {{ "rigged_bind_pose": {{ "path": "{id}/{id}_rigged.glb" }} }},
                "animation_clips": {{
                    "idle": {{ "clip_name": "Idle", "file": "a.glb", "loop": true }},
                    "walk_forward": {{ "clip_name": "Walk", "file": "a.glb", "loop": true }},
                    "crouch": {{ "clip_name": "Crouch", "file": "a.glb" }},
                    "jump": {{ "clip_name": "Jump", "file": "a.glb" }},
                    "hit": {{ "clip_name": "Hit", "file": "a.glb" }},
                    "block": {{ "clip_name": "Block", "file": "a.glb" }}
                }}
            }}"#
        )
    }

    /// Production-schema manifest listing only `id`, as on a box without the new rigs.
    fn raw_manifest(id: &str) -> MeshyManifest {
        let json = format!(
            r#"{{ "schema": 1, "fighters": {{ {} }}, "stages": {{}} }}"#,
            fighter_json(id)
        );
        MeshyManifest::from_json_str(&json).expect("raw manifest")
    }

    #[test]
    fn new_fighters_have_procedural_entries_with_and_without_a_manifest() {
        for manifest in [MeshyManifest::placeholder_default(), raw_manifest("kestrel")] {
            assert_eq!(manifest.validate(None), Ok(()));
            for (id, name, height) in NEW_FIGHTERS {
                let f = manifest.fighter(id).unwrap_or_else(|| panic!("missing {id}"));
                assert_eq!(f.display_name, name);
                assert_eq!(f.model_height_m, height, "{id}");
                assert_eq!(f.placeholder.half_extents[1], height * 0.5, "{id}");
                assert!(f.is_procedural(), "{id}");
            }
        }
    }

    #[test]
    fn normalized_manifest_without_new_fighters_is_backfilled() {
        let mut manifest = MeshyManifest::placeholder_default();
        manifest
            .fighters
            .retain(|f| NEW_FIGHTERS.iter().all(|(id, ..)| f.fighter_id != *id));
        let json = serde_json::to_string(&manifest).expect("serialize");
        let decoded = MeshyManifest::from_json_str(&json).expect("deserialize");
        assert_eq!(decoded, MeshyManifest::placeholder_default());
    }

    #[test]
    fn new_fighters_never_resolve_to_a_glb_uri() {
        let manifest = MeshyManifest::placeholder_default();
        let root = std::env::temp_dir();
        for (id, ..) in NEW_FIGHTERS {
            let f = manifest.fighter(id).unwrap();
            assert_eq!(meshy_asset_uri(Some(&root), &f.glb_path), None, "{id}");
            assert_eq!(meshy_asset_uri(None, &f.glb_path), None, "{id}");
            // The wasm32 branch of `meshy_asset_uri`.
            assert_eq!(normalize_meshy_uri(&f.glb_path), None, "{id}");
        }
    }

    #[test]
    fn manifest_entry_replaces_procedural_entry_and_is_checked_on_disk() {
        for (id, ..) in NEW_FIGHTERS {
            let manifest = raw_manifest(id);
            assert_eq!(manifest.validate(None), Ok(()));
            let f = manifest.fighter(id).unwrap();
            assert_eq!(f.display_name, "From Manifest");
            assert_eq!(f.model_height_m, 2.0);
            assert_eq!(f.alt_material_tint, Some(default_fighter_colors(id).1));
            assert!(!f.is_procedural());
            // Only fighters with no files at all skip the disk check.
            assert_eq!(
                manifest.validate(Some(Path::new("/nonexistent"))),
                Err(ManifestError::MissingAssetFile(
                    id.to_string(),
                    format!("{id}/{id}_rigged.glb")
                ))
            );
        }
    }

    #[test]
    fn fallback_tints_are_distinct_across_the_roster() {
        let ids = [
            "kestrel", "bruno", "ilse", "rook", "solis", "vance", "vesper", "kuroi", "greybox",
        ];
        let tints: Vec<_> = ids
            .iter()
            .flat_map(|id| {
                let (p1, p2) = default_fighter_colors(id);
                [(*id, "P1", p1), (*id, "P2", p2)]
            })
            .collect();
        for (i, a) in tints.iter().enumerate() {
            assert!(a.2.iter().all(|c| (0.0..=1.0).contains(c)) && a.2[3] == 1.0);
            for b in &tints[i + 1..] {
                let dist = (0..3).map(|c| (a.2[c] - b.2[c]).powi(2)).sum::<f32>().sqrt();
                assert!(dist > 0.15, "{a:?} too close to {b:?}: {dist}");
            }
        }
    }

    #[test]
    fn new_fighter_poses_and_moves_map_to_fallback_clips() {
        let manifest = MeshyManifest::placeholder_default();
        for (id, special, super_move) in [
            ("solis", "sp_corona_kick_hk", "super_zenith"),
            ("vance", "sp_vault_lk", "super_horizon"),
            ("vesper", "sp_hollow_hk", "super_masquerade"),
            ("kuroi", "sp_ghostwire_lk", "super_blackout"),
        ] {
            let clip = |pose: &str| {
                manifest
                    .resolve_clip(id, pose, &["idle_0".to_string()])
                    .map(|c| c.clip_name.as_str())
            };
            for (pose, expected) in [
                ("idle_0".to_string(), "Combat_Stance"),
                ("walk_3".to_string(), "Walk_Fight_Forward"),
                ("crouch_0".to_string(), "Squat_Stance"),
                ("ko_0".to_string(), "Knock_Down"),
                (format!("{id}_norm_lp_0"), "Left_Jab_from_Guard"),
                (format!("{id}_norm_hp_1"), "Right_Uppercut_from_Guard"),
                (format!("{id}_norm_lk_0"), "Simple_Kick"),
                (format!("{id}_norm_hk_2"), "Lunge_Roundhouse_Kick_inplace"),
                (format!("{id}_throw_lp_lk_0"), "Over_Shoulder_Throw"),
            ] {
                assert_eq!(clip(&pose), Some(expected), "{id} {pose}");
            }
            let entry = manifest.fighter(id).unwrap();
            for (pose, key) in [(special, "attack_special"), (super_move, "attack_super")] {
                assert_eq!(
                    manifest.resolve_clip(id, &format!("{pose}_1"), &[]),
                    entry.clip_map.get(key),
                    "{id} {pose}"
                );
            }
        }
    }

    #[test]
    fn production_tripo3d_manifest_validates_all_8_fighters_and_both_stages_when_present() {
        let root = Path::new(DEFAULT_TRIPO3D_ASSETS_DIR);
        let manifest_path = root.join("manifest.json");
        if !manifest_path.is_file() {
            return;
        }

        let manifest = MeshyManifest::load_from_path(&manifest_path)
            .expect("Tripo3D manifest.json must parse cleanly");
        assert_eq!(manifest.validate(Some(root)), Ok(()));

        let expected = [
            ("kestrel", 1.70_f32, "slash"),
            ("bruno", 1.90_f32, "chop"),
            ("ilse", 1.80_f32, "cast_a_spell"),
            ("rook", 1.85_f32, "slash"),
            ("solis", 1.78_f32, "cast_a_spell"),
            // The manifest offers `shoot`, which never strikes, so Vance's specials kick instead.
            ("vance", 1.88_f32, "front_kick_01"),
            ("vesper", 1.68_f32, "cast_a_spell"),
            ("kuroi", 1.74_f32, "slash"),
        ];

        for (id, height, expected_special) in expected {
            let entry = manifest.fighter(id).expect("fighter entry must exist");
            assert!(!entry.is_procedural(), "{id} must use Tripo3D rigged GLB");
            assert_eq!(entry.root_motion.root_bone, "mixamorig:Hips");
            assert!((entry.scale - height).abs() < 1e-5);
            assert!((facing_yaw_rad(entry, true) - 0.0).abs() < 1e-5);
            assert!((facing_yaw_rad(entry, false) - std::f32::consts::PI).abs() < 1e-5);
            assert_eq!(
                manifest
                    .resolve_clip(id, "idle_0", &[])
                    .map(|c| c.clip_name.as_str()),
                Some("idle")
            );
            assert_eq!(
                manifest
                    .resolve_clip(id, "jump_0", &[])
                    .map(|c| c.clip_name.as_str()),
                Some("jump")
            );
            assert_eq!(
                manifest
                    .resolve_clip(id, "sp_move_0", &[])
                    .map(|c| c.clip_name.as_str()),
                Some(expected_special)
            );
            // Punches punch, and with a kick clip on hand kicks kick and throws do neither.
            let clip = |pose: &str| manifest.resolve_clip(id, pose, &[]).map_or("", |c| &c.clip_name);
            assert!(!clip("norm_lp_0").contains("kick") && !clip("norm_hp_0").contains("kick"), "{id}");
            assert_eq!(clip("norm_lk_0").contains("kick"), clip("norm_hk_0").contains("kick"), "{id}");
            assert!(!clip("throw_lp_lk_0").contains("kick"), "{id}");
            // Reactions must not borrow the relaxed idle, where the hands hang down.
            for pose in ["block_0", "block_1", "crouch_0", "getup_0"] {
                assert_ne!(clip(pose), "idle", "{id} {pose}");
            }
        }

        assert!(manifest.stage("stage1").is_some());
        assert!(manifest.stage("stage2").is_some());
        assert!(manifest.stage("stage3").is_some());
        assert!(manifest.stage("stage4").is_some());
    }
}
