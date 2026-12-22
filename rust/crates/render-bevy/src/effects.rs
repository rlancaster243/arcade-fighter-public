use super::*;
use render_api::{ProjectileRenderState, SparkKind, SparkRenderEvent};

#[derive(Component)]
pub(super) struct Bolt(u32);

#[derive(Component)]
pub(super) struct Burst {
    scale: f32,
    rim_flash: bool,
    born: i32,
}

fn bolt(p: &ProjectileRenderState) -> Transform {
    Transform::from_translation(world(p.scene_x, p.scene_y)).with_rotation(Quat::from_rotation_y(
        if p.moving_right {
            0.
        } else {
            std::f32::consts::PI
        },
    ))
}

#[derive(Default)]
pub(super) struct Effects {
    sphere: Handle<Mesh>,
    colors: Vec<Handle<StandardMaterial>>,
    last: Vec<SparkRenderEvent>,
    stage: String,
    tick: i32,
}

pub(super) fn sync(
    mut commands: Commands,
    latest: Res<LatestRenderSnapshot>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut cache: Local<Effects>,
    mut bolts: Query<(Entity, &Bolt, &mut Transform), Without<Burst>>,
    mut bursts: Query<(Entity, &Burst, &mut Transform, &mut PointLight)>,
) {
    let Some(s) = &latest.0 else { return };
    if cache.colors.is_empty() {
        cache.sphere = meshes.add(Sphere::new(1.).mesh().uv(12, 8));
        for emissive in [
            LinearRgba::rgb(0.3, 4., 9.),
            LinearRgba::rgb(10., 2.4, 0.3),
            LinearRgba::rgb(9., 9., 7.),
        ] {
            cache.colors.push(materials.add(StandardMaterial {
                emissive,
                ..default()
            }));
        }
    }
    let reset = cache.stage != s.stage_id || s.fx_tick < cache.tick;
    if reset {
        cache.last.clear();
        cache.stage.clone_from(&s.stage_id);
    }
    cache.tick = s.fx_tick;
    let glow = |index: usize| MeshMaterial3d(cache.colors[index].clone());
    let orb = || Mesh3d(cache.sphere.clone());
    for (id, b, mut t) in &mut bolts {
        if let Some(p) = s.projectiles.iter().find(|p| p.id == b.0) {
            *t = bolt(p);
        } else {
            commands.entity(id).despawn();
        }
    }
    for p in &s.projectiles {
        if bolts.iter().any(|(_, b, _)| b.0 == p.id) {
            continue;
        }
        let c = (p.owner_slot % 2) as usize;
        commands
            .spawn((
                Bolt(p.id),
                bolt(p),
                PointLight {
                    color: if c == 0 {
                        Color::srgb(0.15, 0.72, 1.)
                    } else {
                        Color::srgb(1., 0.38, 0.09)
                    },
                    intensity: 12000.,
                    range: 2.4,
                    ..default()
                },
            ))
            .with_children(|parent| {
                parent.spawn((
                    orb(),
                    glow(c),
                    Transform::from_scale(Vec3::new(0.22, 0.14, 0.14)),
                ));
                parent.spawn((
                    orb(),
                    glow(2),
                    Transform::from_xyz(0.075, 0., 0.).with_scale(Vec3::splat(0.132)),
                ));
                for i in -1..=1 {
                    parent.spawn((
                        orb(),
                        glow(c),
                        Transform::from_xyz(-0.32, i as f32 * 0.065, 0.).with_scale(Vec3::new(
                            if i == 0 { 0.42 } else { 0.28 },
                            0.026,
                            0.026,
                        )),
                    ));
                }
            });
    }
    for (id, b, mut t, mut light) in &mut bursts {
        let age = (s.fx_tick - b.born) as f32 / 12.;
        if reset || age >= 1. {
            commands.entity(id).despawn();
            continue;
        }
        let hold = b.rim_flash && s.hitstop_remaining > 0;
        light.intensity = if hold {
            65000.
        } else {
            18000. * (1. - age).powi(2)
        };
        let radius = b.scale * (1. + age * 0.8) * (1. - age.powi(5));
        t.scale = Vec3::new(radius, radius, b.scale);
    }
    for e in &s.sparks {
        if cache.last.contains(e) {
            continue;
        }
        let block = e.kind == SparkKind::Block;
        let rim_flash = e.heavy
            || (!block
                && s.fighters.iter().any(|f| {
                    f.slot != e.defender_slot
                        && (f.active_move_id.contains("super") || f.pose_key.contains("super"))
                }));
        let count = e.streak_count.max(4);
        let origin = world(e.scene_x, e.scene_y);
        // The light sits behind the defender, with the streaks in front.
        commands
            .spawn((
                Burst {
                    scale: e.scale,
                    rim_flash,
                    born: s.fx_tick,
                },
                Transform::from_translation(origin - Vec3::Z * 0.42)
                    .with_scale(Vec3::splat(e.scale)),
                PointLight {
                    color: if block {
                        Color::srgb(0.24, 0.72, 1.)
                    } else {
                        Color::srgb(1., 0.66, 0.22)
                    },
                    intensity: if rim_flash { 65000. } else { 18000. },
                    range: 3.,
                    ..default()
                },
            ))
            .with_children(|parent| {
                for i in 0..count {
                    let angle = std::f32::consts::TAU * i as f32 / count as f32 + 0.21;
                    let rot = Quat::from_rotation_z(angle)
                        * Quat::from_rotation_y(0.32 * (angle * 3.).sin());
                    let length = if i % 2 == 0 { 0.22 } else { 0.13 };
                    let pos = rot * Vec3::X * length + Vec3::Z * (0.42 + 0.32) / e.scale.max(0.1);
                    parent.spawn((
                        orb(),
                        glow(if i % 3 == 0 { 2 } else { usize::from(!block) }),
                        Transform::from_translation(pos)
                            .with_rotation(rot)
                            .with_scale(Vec3::new(length, 0.024, 0.024)),
                    ));
                }
            });
    }
    cache.last.clone_from(&s.sparks);
}
