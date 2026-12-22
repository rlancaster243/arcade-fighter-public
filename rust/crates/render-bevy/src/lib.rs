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

/// Phase 3 Bevy 2.5D rendering plugin boundary (GPT 6.3 Astra owns implementation inside this crate).
/// Consumes ONLY `render_api::RenderSnapshot` and `assets_meshy::MeshyManifest`.
pub struct ArcadeRenderPlugin;

impl Plugin for ArcadeRenderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LatestRenderSnapshot>()
            .init_resource::<MeshyManifestResource>()
            .add_systems(Startup, setup_placeholder_scene)
            .add_systems(Update, sync_render_snapshot);
    }
}

fn setup_placeholder_scene(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 2.5, 9.5).looking_at(Vec3::new(0.0, 1.0, 0.0), Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 10_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(4.0, 8.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn sync_render_snapshot(
    snapshot: Res<LatestRenderSnapshot>,
    manifest: Res<MeshyManifestResource>,
) {
    let Some(snap) = snapshot.0.as_ref() else {
        return;
    };
    for fighter in &snap.fighters {
        let _clip = manifest.0.resolve_clip(
            &fighter.fighter_id,
            &fighter.pose_key,
            &fighter.pose_fallbacks,
        );
    }
}
