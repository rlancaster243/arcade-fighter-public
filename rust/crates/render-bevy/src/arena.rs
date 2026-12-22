use super::*;
use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::math::Affine2;
use bevy::mesh::{Indices, PrimitiveTopology};
use render_api::CameraSnapshot;

const DISTANCE: f32 = 7.;
const HEIGHT: f32 = 216. / PIXELS_PER_METER;
const ASPECT_RATIO: f32 = 384. / 216.;
const ARENA_CENTER_X: f32 = 0.;

/// Top fraction of the viewport reserved for the HUD (health/super bars, timer, stage label).
pub(super) const HUD_TOP_FRACTION: f32 = 0.21;
/// Minimum world-meter margin below the floor (y = 0) so grounded feet and shadows stay visible.
const FLOOR_BOTTOM_MARGIN: f32 = 0.45;
/// Horizontal breathing room (meters) outside each fighter's center to prevent viewport edge clipping.
pub(super) const HORIZONTAL_EDGE_MARGIN: f32 = 0.90;
/// Extra vertical clearance (meters) above model height for hoods, helmets, and weapons.
const HEAD_CLEARANCE_M: f32 = 0.20;
/// Maximum camera pull-back distance when framing wide separation or high jumps.
const MAX_DISTANCE: f32 = 10.5;

// Curved HD panoramic backdrop geometry: exact 16:9 aspect ratio with gentle concave wrap.
// y = 0 sits at ~37% up from the image bottom so painted foreground floors are occluded
// by our real textured 3D fighting floor while architecture rises cleanly from the horizon.
const BACKDROP_Z: f32 = -12.0;
const BACKDROP_ARC_WIDTH: f32 = 28.8;
const BACKDROP_HEIGHT: f32 = BACKDROP_ARC_WIDTH * 9.0 / 16.0; // 16.2 m
const BACKDROP_RADIUS: f32 = 30.0;
const BACKDROP_Y_BOTTOM: f32 = -6.0;
const BACKDROP_PARALLAX: f32 = 0.55;

// Textured 3D fighting floor: spans z in [-12.0, +4.0] with 2m x 2m stone tiles.
const FLOOR_WIDTH: f32 = 40.0;
const FLOOR_DEPTH: f32 = 16.0;
const FLOOR_CENTER_Z: f32 = -4.0;
const FLOOR_TILE_METERS: f32 = 2.0;

#[derive(Component)]
pub(super) struct FightCamera;

#[derive(Component)]
pub(super) struct StageBackdrop {
    base_x: f32,
}

fn camera_position(c: CameraSnapshot) -> Vec3 {
    // Shake is a screen displacement, so move the lens in the opposite direction.
    world(c.scroll_x + 192, c.scroll_y + 108)
        - Vec3::new(c.shake_x, c.shake_y, 0.) / PIXELS_PER_METER
        + Vec3::Z * DISTANCE
}

/// Computes the framed 3D camera position from the snapshot so:
/// 1. High jumps for all fighters stay cleanly below the top HUD bar, while keeping the floor visible.
/// 2. Cornered or widely separated fighters on all 4 stages (including wider stage4) never clip off-screen.
#[cfg(test)]
pub(super) fn framed_camera_position(s: &RenderSnapshot, manifest: &MeshyManifest) -> Vec3 {
    framed_camera_position_for_aspect(s, manifest, ASPECT_RATIO)
}

pub(super) fn framed_camera_position_for_aspect(
    s: &RenderSnapshot,
    manifest: &MeshyManifest,
    aspect_ratio: f32,
) -> Vec3 {
    let aspect = aspect_ratio.clamp(1.2, 2.4);
    let base = camera_position(s.camera);
    if s.fighters.is_empty() {
        return base;
    }

    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_head_y = 0.0f32;

    for f in &s.fighters {
        let p = world(f.scene_x, f.scene_y);
        let entry = manifest.fighter(&f.fighter_id);
        let model_h = entry.map_or(1.85, |e| e.model_height_m);
        let feet_off = entry.map_or(0.0, |e| e.feet_offset_y);
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        max_head_y = max_head_y.max(p.y + feet_off + model_h + HEAD_CLEARANCE_M);
    }

    let req_left = min_x - HORIZONTAL_EDGE_MARGIN;
    let req_right = max_x + HORIZONTAL_EDGE_MARGIN;
    let req_half_w = (req_right - req_left) * 0.5;

    let base_half_h = HEIGHT * 0.5;
    let hud_scale = 1.0 - 2.0 * HUD_TOP_FRACTION; // top safe Y = cam_y + hud_scale * half_h

    let min_half_h_for_x = req_half_w / aspect;
    let min_half_h_for_y = (max_head_y + FLOOR_BOTTOM_MARGIN) / (1.0 + hud_scale);
    let desired_half_h = base_half_h.max(min_half_h_for_x).max(min_half_h_for_y);

    let cam_z = (DISTANCE * (desired_half_h / base_half_h)).clamp(DISTANCE, MAX_DISTANCE);
    let half_h = base_half_h * (cam_z / DISTANCE);
    let half_w = half_h * aspect;

    let shake_dx = -s.camera.shake_x / PIXELS_PER_METER;
    let shake_dy = -s.camera.shake_y / PIXELS_PER_METER;
    let unshaken_x = base.x - shake_dx;
    let unshaken_y = base.y - shake_dy;

    let min_cam_x = req_right - half_w;
    let max_cam_x = req_left + half_w;
    let cam_x = if min_cam_x <= max_cam_x {
        unshaken_x.clamp(min_cam_x, max_cam_x)
    } else {
        (req_left + req_right) * 0.5
    };

    let min_y_for_hud = max_head_y - hud_scale * half_h;
    let max_y_for_floor = half_h - FLOOR_BOTTOM_MARGIN;
    let cam_y = unshaken_y
        .max(min_y_for_hud)
        .min(max_y_for_floor.max(min_y_for_hud));

    Vec3::new(cam_x + shake_dx, cam_y + shake_dy, cam_z)
}

pub(super) fn camera(mut commands: Commands) {
    commands.spawn((
        FightCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: 2. * (HEIGHT / (2. * DISTANCE)).atan(),
            aspect_ratio: 384. / 216.,
            ..default()
        }),
        Transform::from_translation(camera_position(default())),
        Tonemapping::AcesFitted,
        #[cfg(not(target_arch = "wasm32"))]
        bevy::post_process::bloom::Bloom::NATURAL,
        // Bloom requires HDR. Use single-sample LDR with edge smoothing on WebGL2.
        #[cfg(target_arch = "wasm32")]
        (Msaa::Off, bevy::anti_alias::fxaa::Fxaa::default()),
        DistanceFog::default(),
    ));
}

pub(super) fn track(
    latest: Res<LatestRenderSnapshot>,
    manifest: Res<MeshyManifestResource>,
    mut cameras: Query<(&mut Transform, &mut Camera, &mut DistanceFog), With<FightCamera>>,
    mut backdrops: Query<(&mut Transform, &StageBackdrop), Without<FightCamera>>,
) {
    let Some(s) = &latest.0 else { return };
    // Horizon mist color matched to each stage's lower backdrop so the 3D floor's back edge
    // blends smoothly into the HD panorama (which itself disables fog).
    let horizon = match s.stage_id.as_str() {
        "stage2" => Color::srgb(0.06, 0.05, 0.09),
        "stage3" => Color::srgb(0.05, 0.09, 0.15),
        "stage4" => Color::srgb(0.32, 0.20, 0.11),
        _ => Color::srgb(0.14, 0.20, 0.28),
    };
    let mut tracked_cam_x = ARENA_CENTER_X;
    for (mut t, mut camera, mut fog) in &mut cameras {
        let aspect = camera
            .logical_viewport_size()
            .filter(|sz| sz.x > 0.0 && sz.y > 0.0)
            .map_or(ASPECT_RATIO, |sz| sz.x / sz.y);
        let cam_pos = framed_camera_position_for_aspect(s, &manifest.0, aspect);
        tracked_cam_x = cam_pos.x;
        t.translation = cam_pos;
        camera.clear_color = horizon.into();
        fog.color = horizon;
        fog.falloff = FogFalloff::Linear {
            start: 11.5,
            end: 21.0,
        };
    }
    let parallax_dx = (tracked_cam_x - ARENA_CENTER_X) * BACKDROP_PARALLAX;
    for (mut t, bd) in &mut backdrops {
        t.translation.x = bd.base_x + parallax_dx;
    }
}

#[derive(Component)]
pub(super) struct Arena(String);

struct StageVisuals {
    key_color: Color,
    key_lux: f32,
    fill_color: Color,
    fill_lux: f32,
    rim_color: Color,
    rim_lux: f32,
    floor_tint: Color,
    floor_roughness: f32,
    floor_metallic: f32,
    floor_reflectance: f32,
    curb_color: Color,
    backdrop_tint: Color,
}

fn stage_visuals(stage_id: &str) -> StageVisuals {
    let warm = Color::srgb(1.0, 0.70, 0.40);
    let ice = Color::srgb(0.50, 0.78, 1.0);
    match stage_id {
        "stage2" => StageVisuals {
            // Bell Tower Cloister: warm abbey lantern key + cool moonlight fill/rim.
            key_color: Color::srgb(1.0, 0.84, 0.64),
            key_lux: 11500.,
            fill_color: Color::srgb(0.46, 0.58, 0.90),
            fill_lux: 2600.,
            rim_color: warm,
            rim_lux: 7000.,
            floor_tint: Color::srgb(0.32, 0.30, 0.36),
            floor_roughness: 0.78,
            floor_metallic: 0.02,
            floor_reflectance: 0.22,
            curb_color: Color::srgb(0.10, 0.09, 0.13),
            backdrop_tint: Color::WHITE,
        },
        "stage3" => StageVisuals {
            // Neon Harbor Drydock: crisp cyan dock key + magenta neon fill + damp concrete sheen.
            key_color: Color::srgb(0.78, 0.92, 1.0),
            key_lux: 11000.,
            fill_color: Color::srgb(1.0, 0.42, 0.70),
            fill_lux: 2800.,
            rim_color: Color::srgb(0.36, 0.88, 1.0),
            rim_lux: 6200.,
            floor_tint: Color::srgb(0.34, 0.40, 0.50),
            floor_roughness: 0.52,
            floor_metallic: 0.06,
            floor_reflectance: 0.26,
            curb_color: Color::srgb(0.08, 0.11, 0.16),
            backdrop_tint: Color::WHITE,
        },
        "stage4" => StageVisuals {
            // Sunspire Desert Ruins: golden-hour sun key + terracotta bounce + warm rim.
            key_color: Color::srgb(1.0, 0.88, 0.64),
            key_lux: 12000.,
            fill_color: Color::srgb(0.92, 0.60, 0.38),
            fill_lux: 2600.,
            rim_color: Color::srgb(1.0, 0.90, 0.70),
            rim_lux: 6000.,
            floor_tint: Color::srgb(0.56, 0.43, 0.29),
            floor_roughness: 0.88,
            floor_metallic: 0.0,
            floor_reflectance: 0.18,
            curb_color: Color::srgb(0.28, 0.18, 0.10),
            backdrop_tint: Color::WHITE,
        },
        _ => StageVisuals {
            // Glacier Forge Quarry: forge-fire warm key + glacial blue fill & rim.
            key_color: Color::srgb(1.0, 0.78, 0.54),
            key_lux: 11500.,
            fill_color: ice,
            fill_lux: 2800.,
            rim_color: ice,
            rim_lux: 7000.,
            floor_tint: Color::srgb(0.46, 0.52, 0.62),
            floor_roughness: 0.76,
            floor_metallic: 0.03,
            floor_reflectance: 0.24,
            curb_color: Color::srgb(0.14, 0.19, 0.26),
            backdrop_tint: Color::WHITE,
        },
    }
}

/// Builds a gently curved concave cylindrical arc facing +Z with upright 16:9 UVs.
fn build_panorama_mesh(arc_width: f32, height: f32, radius: f32, y_bottom: f32, segments: u32) -> Mesh {
    let cols = segments as usize + 1;
    let mut positions = Vec::with_capacity(cols * 2);
    let mut normals = Vec::with_capacity(cols * 2);
    let mut uvs = Vec::with_capacity(cols * 2);
    let mut indices = Vec::with_capacity(segments as usize * 6);

    let total_angle = arc_width / radius;
    let y_top = y_bottom + height;

    for i in 0..cols {
        let frac = i as f32 / segments as f32;
        let angle = (frac - 0.5) * total_angle;
        let x = radius * angle.sin();
        let z = radius * (1.0 - angle.cos());
        let nx = -angle.sin();
        let nz = angle.cos();

        // Bottom vertex (v = 1.0 in image space)
        positions.push([x, y_bottom, z]);
        normals.push([nx, 0.0, nz]);
        uvs.push([frac, 1.0]);

        // Top vertex (v = 0.0 in image space)
        positions.push([x, y_top, z]);
        normals.push([nx, 0.0, nz]);
        uvs.push([frac, 0.0]);
    }

    for i in 0..segments {
        let bl = i * 2;
        let tl = bl + 1;
        let br = bl + 2;
        let tr = bl + 3;
        // Counter-clockwise when viewed from +Z.
        indices.extend_from_slice(&[bl, br, tr, bl, tr, tl]);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices));
    mesh
}

pub(super) fn stage(
    mut commands: Commands,
    latest: Res<LatestRenderSnapshot>,
    manifest: Res<MeshyManifestResource>,
    server: Option<Res<AssetServer>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    arenas: Query<(Entity, &Arena)>,
) {
    let Some(s) = &latest.0 else { return };
    for (id, arena) in &arenas {
        if arena.0 == s.stage_id {
            return;
        }
        commands.entity(id).despawn();
    }

    let stage_id = match s.stage_id.as_str() {
        "stage1" | "stage2" | "stage3" | "stage4" => s.stage_id.as_str(),
        _ => "stage1",
    };
    let visuals = stage_visuals(stage_id);
    let entry = manifest.0.stage(stage_id);

    let floor_texture: Option<Handle<Image>> = server.as_ref().map(|srv| {
        srv.load_builder()
            .with_settings(|settings: &mut ImageLoaderSettings| {
                settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::linear()
                });
            })
            .load(format!("content://Stages/{stage_id}/floor.jpg"))
    });
    let backdrop_texture: Option<Handle<Image>> = server
        .as_ref()
        .map(|srv| srv.load(format!("content://Stages/{stage_id}/backdrop.jpg")));

    let floor_material = materials.add(StandardMaterial {
        base_color: if floor_texture.is_some() {
            visuals.floor_tint
        } else {
            entry.map_or(Color::srgb(0.25, 0.27, 0.32), |e| {
                rgba(e.placeholder.color_rgba)
            })
        },
        base_color_texture: floor_texture,
        uv_transform: Affine2::from_scale(Vec2::new(
            FLOOR_WIDTH / FLOOR_TILE_METERS,
            FLOOR_DEPTH / FLOOR_TILE_METERS,
        )),
        perceptual_roughness: visuals.floor_roughness,
        metallic: visuals.floor_metallic,
        reflectance: visuals.floor_reflectance,
        ..default()
    });

    let curb_material = materials.add(StandardMaterial {
        base_color: visuals.curb_color,
        perceptual_roughness: 0.9,
        ..default()
    });

    let backdrop_material = materials.add(StandardMaterial {
        base_color: visuals.backdrop_tint,
        base_color_texture: backdrop_texture,
        unlit: true,
        fog_enabled: false,
        ..default()
    });

    let floor_mesh = meshes.add(Plane3d::default().mesh().size(FLOOR_WIDTH, FLOOR_DEPTH));
    let curb_mesh = meshes.add(Cuboid::new(FLOOR_WIDTH, 0.14, 0.45));
    let panorama_mesh = meshes.add(build_panorama_mesh(
        BACKDROP_ARC_WIDTH,
        BACKDROP_HEIGHT,
        BACKDROP_RADIUS,
        BACKDROP_Y_BOTTOM,
        32,
    ));

    commands
        .spawn((
            Arena(s.stage_id.clone()),
            Transform::default(),
            Visibility::default(),
        ))
        .with_children(|p| {
            for (position, color, lux, shadows) in [
                (
                    Vec3::new(-4., 6., 4.),
                    visuals.key_color,
                    visuals.key_lux,
                    true,
                ),
                (
                    Vec3::new(5., 3., 4.),
                    visuals.fill_color,
                    visuals.fill_lux,
                    false,
                ),
                (
                    Vec3::new(-1., 5., -4.),
                    visuals.rim_color,
                    visuals.rim_lux,
                    false,
                ),
            ] {
                // Bevy limits WebGL2 to one directional light. Approximate the fill and
                // rim with unshadowed point lights positioned high and wide to avoid floor glare.
                #[cfg(target_arch = "wasm32")]
                if !shadows {
                    let radius = 26.;
                    let offset = position.normalize() * radius;
                    p.spawn((
                        PointLight {
                            color,
                            intensity: lux * 4. * std::f32::consts::PI * radius * radius,
                            range: 3. * radius,
                            ..default()
                        },
                        Transform::from_translation(Vec3::X * ARENA_CENTER_X + offset),
                    ));
                    continue;
                }
                p.spawn((
                    #[cfg(target_arch = "wasm32")]
                    bevy::light::CascadeShadowConfigBuilder {
                        num_cascades: 1,
                        maximum_distance: 20.,
                        ..default()
                    }
                    .build(),
                    DirectionalLight {
                        color,
                        illuminance: lux,
                        shadow_maps_enabled: shadows,
                        ..default()
                    },
                    Transform::from_translation(position).looking_at(Vec3::ZERO, Vec3::Y),
                ));
            }

            // Textured 3D fighting floor receiving live fighter shadows.
            p.spawn((
                Mesh3d(floor_mesh),
                MeshMaterial3d(floor_material),
                Transform::from_xyz(ARENA_CENTER_X, 0., FLOOR_CENTER_Z),
            ));

            // Low horizon stone curb along the back edge of the fighting floor.
            p.spawn((
                Mesh3d(curb_mesh),
                MeshMaterial3d(curb_material),
                Transform::from_xyz(ARENA_CENTER_X, 0.04, BACKDROP_Z + 0.35),
            ));

            // Curved HD panoramic backdrop with horizontal parallax.
            p.spawn((
                StageBackdrop {
                    base_x: ARENA_CENTER_X,
                },
                Mesh3d(panorama_mesh),
                MeshMaterial3d(backdrop_material),
                Transform::from_xyz(ARENA_CENTER_X, 0., BACKDROP_Z),
            ));
        });
}

#[test]
fn camera_scroll_and_shake_preserve_logical_frame() {
    let pos = camera_position(CameraSnapshot {
        scroll_x: 96,
        scroll_y: 24,
        shake_x: 4.,
        shake_y: -2.,
    });
    assert!(pos.abs_diff_eq(Vec3::new(92. / 48., 102. / 48., 7.), 1e-5));
    assert!((camera_position(default()).y - HEIGHT / 2. + 32. / 48.).abs() < 1e-6);
}

#[test]
fn panorama_mesh_has_valid_upright_uvs_and_indices() {
    let mesh = build_panorama_mesh(
        BACKDROP_ARC_WIDTH,
        BACKDROP_HEIGHT,
        BACKDROP_RADIUS,
        BACKDROP_Y_BOTTOM,
        16,
    );
    assert_eq!(mesh.count_vertices(), 34);
    if let Some(Indices::U32(idx)) = mesh.indices() {
        assert_eq!(idx.len(), 16 * 6);
    } else {
        panic!("expected U32 indices on panorama mesh");
    }
}
