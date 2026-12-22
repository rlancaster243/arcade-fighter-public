use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Offline manifest schema for Meshy-generated 3D fighter and stage `.glb` assets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshyManifest {
    pub schema_version: u32,
    pub fighters: Vec<FighterAssetEntry>,
    pub stages: Vec<StageAssetEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FighterAssetEntry {
    pub fighter_id: String,
    pub glb_path: String,
    #[serde(default)]
    pub alt_material_tint: Option<[f32; 4]>,
    pub scale: f32,
    pub facing_yaw_rad: f32,
    /// Maps `SpriteSelection` pose keys (e.g. `idle_0`, `walk_0`, `hit_0`) to glTF animation clips.
    pub clip_map: BTreeMap<String, AnimationClipMapping>,
    pub placeholder: PlaceholderMeshDescriptor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageAssetEntry {
    pub stage_id: String,
    pub glb_path: String,
    pub scale: f32,
    pub floor_y: f32,
    pub placeholder: PlaceholderMeshDescriptor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationClipMapping {
    pub clip_name: String,
    pub looping: bool,
    pub playback_speed: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceholderMeshDescriptor {
    pub half_extents: [f32; 3],
    pub color_rgba: [f32; 4],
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

impl MeshyManifest {
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    pub fn load_from_path(path: &Path) -> Result<Self, ManifestError> {
        let data = fs::read(path).map_err(|e| ManifestError::Io(e.to_string()))?;
        serde_json::from_slice(&data).map_err(|e| ManifestError::Decode(e.to_string()))
    }

    /// Default placeholder manifest so Phase 3 can boot before `.glb` exports land.
    pub fn placeholder_default() -> Self {
        let base_clips = || {
            let mut map = BTreeMap::new();
            for pose in REQUIRED_BASE_POSES {
                map.insert(
                    pose.to_string(),
                    AnimationClipMapping {
                        clip_name: pose.to_string(),
                        looping: matches!(pose, "idle_0" | "walk_0" | "crouch_0"),
                        playback_speed: 1.0,
                    },
                );
            }
            map
        };

        let fighter_specs = [
            ("kestrel", [0.85, 0.25, 0.25, 1.0]),
            ("bruno", [0.25, 0.55, 0.85, 1.0]),
            ("ilse", [0.85, 0.70, 0.20, 1.0]),
            ("rook", [0.30, 0.75, 0.45, 1.0]),
            ("greybox", [0.65, 0.65, 0.65, 1.0]),
        ];

        let fighters = fighter_specs
            .into_iter()
            .map(|(id, color)| FighterAssetEntry {
                fighter_id: id.to_string(),
                glb_path: format!("fighters/{id}/{id}.glb"),
                alt_material_tint: Some([0.9, 0.9, 1.0, 1.0]),
                scale: 1.0,
                facing_yaw_rad: std::f32::consts::FRAC_PI_2,
                clip_map: base_clips(),
                placeholder: PlaceholderMeshDescriptor {
                    half_extents: [0.45, 0.95, 0.35],
                    color_rgba: color,
                },
            })
            .collect();

        let stages = ["stage1", "stage2"]
            .into_iter()
            .map(|id| StageAssetEntry {
                stage_id: id.to_string(),
                glb_path: format!("stages/{id}/{id}.glb"),
                scale: 1.0,
                floor_y: 0.0,
                placeholder: PlaceholderMeshDescriptor {
                    half_extents: [8.0, 0.25, 4.0],
                    color_rgba: [0.20, 0.22, 0.26, 1.0],
                },
            })
            .collect();

        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            fighters,
            stages,
        }
    }

    /// Validates schema integrity; when `asset_root` is `Some`, also checks `.glb` files exist on disk.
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
                let p = root.join(&f.glb_path);
                if !p.exists() {
                    return Err(ManifestError::MissingAssetFile(
                        f.fighter_id.clone(),
                        f.glb_path.clone(),
                    ));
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
                let p = root.join(&s.glb_path);
                if !p.exists() {
                    return Err(ManifestError::MissingAssetFile(
                        s.stage_id.clone(),
                        s.glb_path.clone(),
                    ));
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

    /// Resolves the first matching animation clip across `pose_key` and `pose_fallbacks`.
    pub fn resolve_clip<'a>(
        &'a self,
        fighter_id: &str,
        pose_key: &str,
        fallbacks: &[String],
    ) -> Option<&'a AnimationClipMapping> {
        let entry = self.fighter(fighter_id)?;
        if let Some(clip) = entry.clip_map.get(pose_key) {
            return Some(clip);
        }
        for fb in fallbacks {
            if let Some(clip) = entry.clip_map.get(fb) {
                return Some(clip);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_manifest_validates_offline() {
        let manifest = MeshyManifest::placeholder_default();
        assert_eq!(manifest.validate(None), Ok(()));
        assert!(manifest.resolve_clip("kestrel", "idle_0", &[]).is_some());
        assert!(manifest
            .resolve_clip("kestrel", "kestrel_norm_lp_1", &["idle_0".to_string()])
            .is_some());
    }
}
