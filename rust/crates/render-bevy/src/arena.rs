use super::*;
use assets_meshy::meshy_asset_uri;
use bevy::core_pipeline::tonemapping::Tonemapping;
use render_api::CameraSnapshot;

const DISTANCE: f32 = 7.;
const HEIGHT: f32 = 216. / PIXELS_PER_METER;

#[derive(Component)]
pub(super) struct FightCamera;

fn camera_position(c: CameraSnapshot) -> Vec3 {
    // Shake is a screen displacement, so move the lens in the opposite direction.
    world(c.scroll_x + 192, c.scroll_y + 108)
        - Vec3::new(c.shake_x, c.shake_y, 0.) / PIXELS_PER_METER
        + Vec3::Z * DISTANCE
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
    mut cameras: Query<(&mut Transform, &mut Camera, &mut DistanceFog), With<FightCamera>>,
) {
    let Some(s) = &latest.0 else { return };
    let sky = match s.stage_id.as_str() {
        "stage2" => Color::srgb(0.52, 0.36, 0.45),
        "stage3" => Color::srgb(0.11, 0.17, 0.29),
        "stage4" => Color::srgb(0.84, 0.56, 0.32),
        _ => Color::srgb(0.36, 0.65, 0.88),
    };
    for (mut t, mut camera, mut fog) in &mut cameras {
        t.translation = camera_position(s.camera);
        camera.clear_color = sky.into();
        fog.color = sky;
        fog.falloff = FogFalloff::Linear {
            start: 18.,
            end: 56.,
        };
    }
}

#[derive(Component)]
pub(super) struct Arena(String);

pub(super) fn stage(
    mut commands: Commands,
    latest: Res<LatestRenderSnapshot>,
    manifest: Res<MeshyManifestResource>,
    root: Res<MeshyAssetRootResource>,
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
    let entry = manifest.0.stage(&s.stage_id);
    let cloister = s.stage_id == "stage2";
    let warm = Color::srgb(1., 0.57, 0.24);
    let ice = Color::srgb(0.42, 0.72, 1.);
    let (key_color, key_lux, fill_color, fill_lux, rim_color, rim_lux, floor_roughness, accent_emissive) =
        match s.stage_id.as_str() {
            "stage2" => (
                Color::srgb(1., 0.82, 0.61),
                14500.,
                ice,
                4800.,
                warm,
                19000.,
                0.62,
                LinearRgba::rgb(4., 1.2, 0.18),
            ),
            "stage3" => (
                Color::srgb(0.68, 0.90, 1.0),
                13000.,
                Color::srgb(1.0, 0.36, 0.64),
                4200.,
                Color::srgb(0.28, 0.88, 1.0),
                12500.,
                0.64,
                LinearRgba::rgb(0.4, 3.6, 4.2),
            ),
            "stage4" => (
                Color::srgb(1.0, 0.85, 0.58),
                13500.,
                Color::srgb(0.90, 0.56, 0.34),
                4400.,
                Color::srgb(1.0, 0.90, 0.70),
                13500.,
                0.86,
                LinearRgba::rgb(4.2, 2.2, 0.45),
            ),
            _ => (
                warm,
                14500.,
                ice,
                4800.,
                ice,
                19000.,
                0.62,
                LinearRgba::rgb(4., 1.2, 0.18),
            ),
        };
    let stone = materials.add(StandardMaterial {
        base_color: entry.map_or(Color::srgb(0.25, 0.27, 0.32), |e| {
            rgba(e.placeholder.color_rgba)
        }),
        perceptual_roughness: floor_roughness,
        ..default()
    });
    let accent = materials.add(StandardMaterial {
        emissive: accent_emissive,
        ..default()
    });
    let cube = meshes.add(Cuboid::default());
    let center = VIEW_WIDTH / 2.; // midpoint of the two-screen arena
    let scene = |path: &str| {
        let uri = meshy_asset_uri(root.0.as_deref(), path)?;
        Some(meshy::scene(server.as_ref()?, uri))
    };
    commands
        .spawn((
            Arena(s.stage_id.clone()),
            Transform::default(),
            Visibility::default(),
        ))
        .with_children(|p| {
            for (position, color, lux, shadows) in [
                (Vec3::new(-4., 6., 4.), key_color, key_lux, true),
                (Vec3::new(5., 2., 3.), fill_color, fill_lux, false),
                (Vec3::new(2., 3., -5.), rim_color, rim_lux, false),
            ] {
                // Bevy limits WebGL2 to one directional light. Approximate the fill and
                // rim with unshadowed point lights at the same angles.
                #[cfg(target_arch = "wasm32")]
                if !shadows {
                    // Place the lights well outside the play area for even coverage.
                    // A uniform point source produces intensity / (4πr²) lux.
                    let radius = 24.;
                    let offset = position.normalize() * radius;
                    p.spawn((
                        PointLight {
                            color,
                            intensity: lux * 4. * std::f32::consts::PI * radius * radius,
                            range: 3. * radius,
                            ..default()
                        },
                        Transform::from_translation(Vec3::X * center + offset),
                    ));
                    continue;
                }
                p.spawn((
                    #[cfg(target_arch = "wasm32")]
                    bevy::light::CascadeShadowConfigBuilder {
                        num_cascades: 1,
                        // Focus the single shadow map on the fighters and nearby props.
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
            p.spawn((
                Mesh3d(meshes.add(Plane3d::default().mesh().size(40., 32.))),
                MeshMaterial3d(stone.clone()),
                Transform::from_xyz(center, 0., -8.),
            ));
            // Keep the front edge of the deep diorama behind the 2D fighting plane.
            let mut has_hd_backdrop = false;
            if let Some((e, model)) = entry.and_then(|e| Some((e, scene(&e.glb_path)?))) {
                has_hd_backdrop = true;
                let [w, h, d] = e.backdrop_bbox_m;
                let scale = if w > 0. { 26. / w } else { 1. } * e.scale;
                let front_z = if e.prop_glbs.is_empty() { -2.5 } else { -6. };
                let y_sink = if s.stage_id == "stage3" { -0.45 } else { 0.0 };
                p.spawn((
                    model,
                    Transform::from_xyz(
                        center,
                        h * scale * 0.5 + y_sink,
                        front_z - d * scale * 0.5,
                    )
                    .with_scale(Vec3::splat(scale)),
                ));
            } else {
                for i in -9i32..=9 {
                    let x = center + i as f32 * 1.8;
                    let h = if cloister {
                        5.5
                    } else {
                        3. + (i * 7).rem_euclid(5) as f32 * 0.85
                    };
                    let shape = if cloister {
                        Vec3::new(0.56, h, 1.)
                    } else {
                        Vec3::new(2., h, 2.)
                    };
                    p.spawn((
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(stone.clone()),
                        Transform::from_xyz(x, h * 0.46, -9.)
                            .with_scale(shape)
                            .with_rotation(Quat::from_rotation_z(if cloister {
                                0.
                            } else {
                                0.34 * (i as f32).sin()
                            })),
                    ));
                    if cloister {
                        for sign in [-1., 1.] {
                            p.spawn((
                                Mesh3d(cube.clone()),
                                MeshMaterial3d(stone.clone()),
                                Transform::from_xyz(x + sign * 0.45, 3.6, -9.)
                                    .with_scale(Vec3::new(0.36, 1.65, 0.85))
                                    .with_rotation(Quat::from_rotation_z(-sign * 0.65)),
                            ));
                        }
                    }
                }
            }
            for (i, (x, z, height)) in [(-4.8, -4., 3.4), (0., -2.2, 2.25), (4.8, -3., 2.85)]
                .into_iter()
                .enumerate()
            {
                let prop = entry.and_then(|e| e.prop_glbs.get(i));
                if let Some((prop, model)) = prop.and_then(|v| Some((v, scene(&v.glb_path)?))) {
                    let [w, h, d] = prop.bbox_m;
                    let scale = prop.scale
                        * if h > 0. {
                            (height / h).min(4. / w.max(d).max(0.01))
                        } else {
                            1.
                        };
                    let position = Vec3::new(center + x, h * scale * 0.5, z - d * scale * 0.5)
                        + Vec3::from(prop.position);
                    p.spawn((
                        model,
                        Transform::from_translation(position)
                            .with_scale(Vec3::splat(scale))
                            .with_rotation(Quat::from_rotation_y(prop.rotation_y_rad)),
                    ));
                } else if !has_hd_backdrop {
                    for (y, size, mat) in [
                        (0.16, Vec3::new(0.85, 0.32, 0.85), &stone),
                        (height / 2., Vec3::new(0.35, height, 0.35), &stone),
                        (height, Vec3::new(0.5, 0.42, 0.5), &accent),
                        (height + 0.26, Vec3::new(0.7, 0.12, 0.7), &stone),
                    ] {
                        p.spawn((
                            Mesh3d(cube.clone()),
                            MeshMaterial3d(mat.clone()),
                            Transform::from_xyz(center + x, y, z).with_scale(size),
                        ));
                    }
                }
            }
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
