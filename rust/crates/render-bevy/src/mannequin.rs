use super::*;

#[derive(Clone, Copy)]
enum Part {
    Chest,
    Head,
    Visor,
    Arm(f32),
    Guard(f32),
    Thigh(f32),
    Boot(f32),
}

#[derive(Component)]
pub(super) struct Segment(u8, Part);

pub(super) fn spawn(
    root: &mut EntityCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    slot: u8,
    height: f32,
    color: Color,
) {
    let armor = materials.add(StandardMaterial {
        base_color: color,
        metallic: 0.28,
        ..default()
    });
    let dark = materials.add(Color::srgb(0.07, 0.085, 0.14));
    let visor = materials.add(StandardMaterial {
        emissive: LinearRgba::rgb(0.55, 2., 2.6),
        ..default()
    });
    let ball = meshes.add(Sphere::new(1.).mesh().uv(16, 10));
    let parent = root.id();
    root.commands()
        .spawn((
            Transform::from_scale(Vec3::splat(height)),
            Visibility::default(),
            ChildOf(parent),
        ))
        .with_children(|p| {
            let mut part = |kind, mat: &Handle<StandardMaterial>| {
                p.spawn((
                    Segment(slot, kind),
                    Mesh3d(ball.clone()),
                    MeshMaterial3d(mat.clone()),
                ));
            };
            part(Part::Chest, &armor);
            part(Part::Head, &dark);
            part(Part::Visor, &visor);
            for side in [-1., 1.] {
                part(Part::Arm(side), &dark);
                part(Part::Guard(side), &armor);
                part(Part::Thigh(side), &dark);
                part(Part::Boot(side), &armor);
            }
        });
}

fn limb(a: Vec3, b: Vec3, r: f32) -> Transform {
    Transform::from_translation((a + b) * 0.5)
        .with_rotation(Quat::from_rotation_arc(
            Vec3::Y,
            (b - a).normalize_or(Vec3::Y),
        ))
        .with_scale(Vec3::new(r, a.distance(b) * 0.5 + r * 0.45, r))
}

pub(super) fn pose(
    latest: Res<LatestRenderSnapshot>,
    mut parts: Query<(&Segment, &mut Transform)>,
) {
    let Some(s) = &latest.0 else { return };
    for (Segment(slot, part), mut t) in &mut parts {
        let Some(f) = s.fighters.iter().find(|f| f.slot == *slot) else {
            continue;
        };
        let key = &f.pose_key;
        let phase = f.pose_tick as f32 * 0.19;
        let stride = if key.starts_with("walk") {
            phase.sin() * 0.13
        } else {
            0.
        };
        let crouch = if key.starts_with("crouch") || key.starts_with("land") {
            0.18
        } else {
            0.
        };
        let strike = if let Some(extension) = motion::strike_extension(&f.motion) {
            extension
        } else if !f.active_move_id.is_empty() {
            (phase * 1.2).min(std::f32::consts::PI).sin()
        } else {
            0.
        };
        let kick = key.contains("kick")
            || key.contains("_lk")
            || key.contains("_hk")
            || key.contains("_mk");
        let hip = Vec3::Y * (0.49 - crouch + phase.sin() * 0.009);
        let chest = hip
            + Vec3::new(
                0.,
                0.27,
                if key.starts_with("hit") {
                    -0.13
                } else {
                    0.045 + strike * 0.06
                },
            );
        let head = chest + Vec3::new(0., 0.14, 0.025);
        *t = match *part {
            Part::Chest => limb(hip, chest, 0.125),
            Part::Head => {
                Transform::from_translation(head).with_scale(Vec3::new(0.085, 0.096, 0.09))
            }
            Part::Visor => Transform::from_translation(head + Vec3::Z * 0.072)
                .with_scale(Vec3::new(0.077, 0.023, 0.035)),
            Part::Arm(side) | Part::Guard(side) => {
                let reach = if side > 0. && !kick { strike } else { 0. };
                let shoulder = chest + Vec3::X * side * 0.123;
                let elbow = shoulder + Vec3::new(0., -0.16 + reach * 0.17, 0.04 + reach * 0.15);
                let hand = shoulder
                    + Vec3::new(
                        0.,
                        if key.starts_with("block") {
                            0.14
                        } else {
                            side * 0.05
                        },
                        0.19 + side * 0.04 + reach * 0.18,
                    );
                if matches!(part, Part::Arm(_)) {
                    limb(shoulder, elbow, 0.055)
                } else {
                    limb(elbow, hand, 0.069)
                }
            }
            Part::Thigh(side) | Part::Boot(side) => {
                let lift = if side > 0. && kick { strike } else { 0. };
                let joint = hip + Vec3::X * side * 0.064;
                let foot = Vec3::new(
                    side * 0.092,
                    0.035 + lift * 0.55 + if f.scene_y > 32 { 0.12 } else { 0. },
                    side * (0.17 + stride) + lift * 0.36,
                );
                let knee = (joint + foot) * 0.5 + Vec3::Z * (0.07 + crouch * 0.5);
                if matches!(part, Part::Thigh(_)) {
                    limb(joint, knee, 0.072)
                } else {
                    limb(knee, foot, 0.061)
                }
            }
        };
        if key.starts_with("ko") {
            let rot = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
            t.translation = rot * t.translation + Vec3::new(0., 0.21, 0.45);
            t.rotation = rot * t.rotation;
        }
    }
}
