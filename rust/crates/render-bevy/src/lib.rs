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
            .add_systems(Startup, arena::camera)
            // Read the complete snapshot after the host's Update systems.
            .add_systems(
                PostUpdate,
                (
                    arena::track,
                    (arena::stage, fighter::sync, effects::sync)
                        .run_if(resource_exists::<Assets<Mesh>>)
                        .run_if(resource_exists::<Assets<StandardMaterial>>),
                    fighter::rebind,
                    fighter::bind
                        .run_if(resource_exists::<Assets<Gltf>>)
                        .run_if(resource_exists::<Assets<AnimationGraph>>),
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
                (fighter::strip_motion, motion::blend)
                    .chain()
                    .after(AnimationSystems)
                    .before(TransformSystems::Propagate),
            );
    }
}

const PIXELS_PER_METER: f32 = 48.;
const VIEW_WIDTH: f32 = 384. / PIXELS_PER_METER;

fn world(x: i32, y: i32) -> Vec3 {
    Vec3::new(x as f32 - 192., y as f32 - 32., 0.) / PIXELS_PER_METER
}

fn rgba([r, g, b, a]: [f32; 4]) -> Color {
    Color::srgba(r, g, b, a)
}

#[cfg(test)]
mod tests;
