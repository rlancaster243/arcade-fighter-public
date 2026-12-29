use std::path::PathBuf;

use assets_meshy::MeshyManifest;
use bevy::prelude::*;
use render_api::RenderSnapshot;

/// Immutable latest snapshot handed to `render-bevy` from `game-app` / `app-logic`.
#[derive(Resource, Default)]
pub struct LatestRenderSnapshot(pub Option<RenderSnapshot>);

/// Loaded Meshy `.glb` asset manifest (or placeholder default).
#[derive(Resource)]
pub struct MeshyManifestResource(pub MeshyManifest);

impl Default for MeshyManifestResource {
    fn default() -> Self {
        Self(MeshyManifest::placeholder_default())
    }
}

/// Meshy asset root. On web, its presence enables the host’s `meshy://` HTTP source.
#[derive(Resource, Default, Clone)]
pub struct MeshyAssetRootResource(pub Option<PathBuf>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FighterReadinessPhase {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed,
}

#[derive(Resource, Debug, Clone, Default)]
pub struct FighterReadiness {
    pub(crate) phase: FighterReadinessPhase,
    pub(crate) loaded_assets: usize,
    pub(crate) total_assets: usize,
    pub(crate) progress_counter: u64,
    pub(crate) failure_reason: Option<String>,
}

impl FighterReadiness {
    pub fn phase(&self) -> FighterReadinessPhase {
        self.phase
    }

    pub fn all_ready(&self) -> bool {
        self.phase == FighterReadinessPhase::Ready
    }

    pub fn has_failed(&self) -> bool {
        self.phase == FighterReadinessPhase::Failed
    }

    pub fn failure_reason(&self) -> Option<&str> {
        self.failure_reason.as_deref()
    }

    pub fn loaded_assets(&self) -> usize {
        self.loaded_assets
    }

    pub fn total_assets(&self) -> usize {
        self.total_assets
    }

    pub fn progress_counter(&self) -> u64 {
        self.progress_counter
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct FighterPreloadRequest {
    pub targets: Vec<(String, render_api::FighterSkinId)>,
}

#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct FighterLoadRetry(pub u64);

mod arena;
mod effects;
mod fighter;
mod mannequin;
mod meshy;
mod motion;

use bevy::{app::AnimationSystems, transform::TransformSystems};

pub struct ArcadeRenderPlugin;

impl Plugin for ArcadeRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LatestRenderSnapshot>()
            .init_resource::<MeshyManifestResource>()
            .init_resource::<MeshyAssetRootResource>()
            .init_resource::<FighterReadiness>()
            .init_resource::<FighterPreloadRequest>()
            .init_resource::<FighterLoadRetry>()
            .init_resource::<fighter::PreloadedFighterAssets>()
            .init_resource::<fighter::LastRetryNonce>()
            .add_systems(Startup, arena::camera)
            // Read the complete snapshot after the host's Update systems.
            .add_systems(
                PostUpdate,
                (
                    arena::track,
                    fighter::preload.run_if(resource_exists::<AssetServer>),
                    (arena::stage, fighter::sync, effects::sync)
                        .run_if(resource_exists::<Assets<Mesh>>)
                        .run_if(resource_exists::<Assets<StandardMaterial>>),
                    fighter::rebind,
                    fighter::bind
                        .run_if(resource_exists::<Assets<Gltf>>)
                        .run_if(resource_exists::<Assets<AnimationGraph>>),
                    fighter::readiness,
                    motion::body,
                    motion::advance,
                    fighter::sample.run_if(resource_exists::<Assets<AnimationClip>>),
                    fighter::materials.run_if(resource_exists::<Assets<StandardMaterial>>),
                    mannequin::pose,
                )
                    .chain()
                    .before(AnimationSystems)
                    .before(TransformSystems::Propagate),
            )
            .add_systems(
                PostUpdate,
                (fighter::strip_motion, motion::blend, motion::anchor_support_foot)
                    .chain()
                    .after(AnimationSystems)
                    .before(TransformSystems::Propagate),
            );
    }
}

const PIXELS_PER_METER: f32 = 48.;

fn world(x: i32, y: i32) -> Vec3 {
    Vec3::new(x as f32 - 192., y as f32 - 32., 0.) / PIXELS_PER_METER
}

fn rgba([r, g, b, a]: [f32; 4]) -> Color {
    Color::srgba(r, g, b, a)
}

#[cfg(test)]
mod tests;
