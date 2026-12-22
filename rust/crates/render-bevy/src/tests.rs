use super::*;
use render_api::{FighterRenderState, FighterSkinId, SparkKind, SparkRenderEvent};

#[test]
fn floor_origin_and_meter_scale() {
    assert_eq!(world(192, 32), Vec3::ZERO);
    assert_eq!(world(0, 32), Vec3::X * -4.);
    assert_eq!(world(384, 80), Vec3::new(4., 1., 0.));
}

fn count<T: Component>(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query::<&T>().iter(world).count()
}

#[test]
fn bevy_supports_meshy_texture_formats() {
    for ext in ["jpg", "jpeg", "png"] {
        assert!(
            bevy::image::ImageLoader::SUPPORTED_FILE_EXTENSIONS.contains(&ext),
            "{ext}"
        );
    }
}

#[test]
fn registers_without_window_or_asset_server() {
    let mut app = App::new();
    app.add_plugins(ArcadeRenderPlugin);
    app.update();
    assert!(app.world().resource::<LatestRenderSnapshot>().0.is_none());
    assert!(app.world().resource::<MeshyAssetRootResource>().0.is_none());
    assert!(
        app.world()
            .resource::<MeshyManifestResource>()
            .0
            .fighter("rook")
            .is_some()
    );
    assert_eq!(count::<Camera3d>(&mut app), 1);
}

fn snapshot() -> RenderSnapshot {
    RenderSnapshot {
        tick: 1,
        fx_tick: 1,
        stage_id: "stage1".into(),
        camera: default(),
        hitstop_remaining: 3,
        fighters: (0..2)
            .map(|slot| FighterRenderState {
                slot,
                fighter_id: "kestrel".into(),
                skin: default(),
                scene_x: 100 + 180 * slot as i32,
                scene_y: 32,
                sim_x_raw: 0,
                sim_y_raw: 0,
                facing_right: slot == 0,
                pose_key: "idle_0".into(),
                pose_fallbacks: vec![],
                pose_tick: 4,
                hit_flash_blend: slot as f32,
                health: 100,
                health_cap: 100,
                meter: 0,
                meter_cap: 100,
                active_move_id: String::new(),
                motion: default(),
            })
            .collect(),
        projectiles: vec![],
        sparks: vec![SparkRenderEvent {
            tick: 1,
            kind: SparkKind::Hit,
            scene_x: 280,
            scene_y: 88,
            heavy: true,
            defender_slot: 1,
            scale: 1.6,
            streak_count: 10,
        }],
        hud: default(),
        round: default(),
    }
}

#[test]
fn offline_scene_switch_and_fx_lifetime() {
    let mut app = App::new();
    app.init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .insert_resource(LatestRenderSnapshot(Some(snapshot())))
        .add_plugins(ArcadeRenderPlugin);
    app.update();
    app.update();
    assert_eq!(count::<fighter::Fighter>(&mut app), 2);
    assert_eq!(count::<mannequin::Segment>(&mut app), 22);
    assert_eq!(count::<effects::Burst>(&mut app), 1);
    let mut latest = app.world_mut().resource_mut::<LatestRenderSnapshot>();
    let s = latest.0.as_mut().unwrap();
    s.stage_id = "stage2".into();
    s.fighters.remove(0);
    s.fighters[0].skin = FighterSkinId::Alternate;
    s.sparks.clear();
    s.fx_tick += 15;
    app.update();
    assert_eq!(count::<arena::Arena>(&mut app), 1);
    assert_eq!(
        count::<DirectionalLight>(&mut app),
        if cfg!(target_arch = "wasm32") { 1 } else { 3 }
    );
    assert_eq!(count::<mannequin::Segment>(&mut app), 11);
    assert_eq!(count::<effects::Burst>(&mut app), 0);

    for sid in ["stage3", "stage4"] {
        let mut latest = app.world_mut().resource_mut::<LatestRenderSnapshot>();
        latest.0.as_mut().unwrap().stage_id = sid.into();
        app.update();
        assert_eq!(count::<arena::Arena>(&mut app), 1, "arena count for {sid}");
        assert_eq!(
            count::<DirectionalLight>(&mut app),
            if cfg!(target_arch = "wasm32") { 1 } else { 3 }
        );
    }
}

#[test]
fn airborne_hips_use_rest_height_until_landing() {
    let mut app = App::new();
    app.insert_resource(LatestRenderSnapshot(Some(snapshot())))
        .add_systems(PostUpdate, fighter::strip_motion);
    let hips = app
        .world_mut()
        .spawn((
            Transform::default(),
            fighter::StripMotion {
                slot: 1,
                rest_y: 0.9,
                strip_xz: false,
                jump_clip: true,
                z_up: false,
            },
        ))
        .id();

    for (pose, scene_y, jump_clip, sampled_y, expected_y) in [
        ("jump_0", 32, true, 1.2, 0.9),
        ("jump_1", 80, true, 2.4, 0.9),
        ("air_hk", 76, false, 1.6, 0.9),
        ("hit_0", 48, false, 0.7, 0.9),
        ("hit_0", 32, false, 0.7, 0.7),
        ("land_0", 32, true, 0.6, 0.6),
        ("crouch_0", 32, false, 0.5, 0.5),
    ] {
        let world = app.world_mut();
        let mut latest = world.resource_mut::<LatestRenderSnapshot>();
        let f = &mut latest.0.as_mut().unwrap().fighters[1];
        f.pose_key = pose.into();
        f.scene_y = scene_y;
        world
            .get_mut::<fighter::StripMotion>(hips)
            .unwrap()
            .jump_clip = jump_clip;
        world.get_mut::<Transform>(hips).unwrap().translation.y = sampled_y;
        app.update();
        assert_eq!(
            app.world().get::<Transform>(hips).unwrap().translation.y,
            expected_y,
            "{pose}"
        );
    }
}

fn scenes_loaded(app: &mut App) -> bool {
    let world = app.world_mut();
    let mut roots = world.query::<&WorldAssetRoot>();
    let server = world.resource::<AssetServer>();
    roots
        .iter(world)
        .all(|root| server.is_loaded_with_dependencies(root.0.id()))
}

// Set ARCADE_FIGHTER_ASSETS_DIR to exercise the real asset pipeline without a GPU.
#[test]
fn mounted_meshy_assets() {
    use bevy::{
        animation::AnimationPlugin, asset::io::AssetSourceBuilder, gltf::GltfPlugin,
        image::ImagePlugin, mesh::MeshPlugin, world_serialization::WorldSerializationPlugin,
    };
    let Ok(path) = std::env::var(assets_meshy::ASSETS_DIR_ENV_VAR) else {
        return;
    };
    let root = PathBuf::from(&path);
    let manifest = MeshyManifest::load_from_path(&root.join("manifest.json")).unwrap();
    let mut s = snapshot();
    s.fighters[1].skin = FighterSkinId::Alternate;
    s.fighters[1].fighter_id = "ilse".into();
    s.fighters[1].pose_key = "super".into();
    let mut app = App::new();
    app.register_asset_source("meshy", AssetSourceBuilder::platform_default(&path, None))
        .add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            WorldSerializationPlugin,
            TransformPlugin,
            ImagePlugin::default(),
            MeshPlugin,
            AnimationPlugin,
            GltfPlugin::default(),
        ))
        .register_asset_loader(bevy::image::ImageLoader::new(
            bevy::image::CompressedImageFormats::NONE,
        ))
        .insert_resource(bevy::image::CompressedImageFormatSupport(
            bevy::image::CompressedImageFormats::NONE,
        ))
        .init_asset::<StandardMaterial>()
        .insert_resource(MeshyAssetRootResource(Some(root)))
        .insert_resource(MeshyManifestResource(manifest))
        .insert_resource(LatestRenderSnapshot(Some(s)))
        .add_plugins(ArcadeRenderPlugin);
    app.finish();
    app.cleanup();
    let start = std::time::Instant::now();
    while count::<fighter::StripMotion>(&mut app) < 2 || !scenes_loaded(&mut app) {
        assert!(start.elapsed().as_secs() < 60, "rigs did not start");
        app.update();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for _ in 0..3 {
        app.update();
    }
    let world = app.world_mut();
    for t in world
        .query_filtered::<&Transform, With<fighter::StripMotion>>()
        .iter(world)
    {
        assert_eq!(t.translation.xz(), Vec2::ZERO);
        assert!(t.translation.y > 0.);
    }
    for player in world.query::<&AnimationPlayer>().iter(world) {
        let (_, a) = player.playing_animations().next().unwrap();
        assert!(a.is_paused() && a.seek_time() > 0.);
    }

    // The headless app omits PbrPlugin. Attach a material to the actual
    // skinned primitive to exercise the same instance customization system.
    let root = world
        .query::<(Entity, &fighter::Fighter)>()
        .iter(world)
        .find(|(_, f)| f.slot == 1)
        .unwrap()
        .0;
    let mesh = world
        .query::<&Children>()
        .query(world)
        .iter_descendants(root)
        .find(|id| world.get::<Mesh3d>(*id).is_some())
        .unwrap();
    let material = world
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial::default());
    world
        .entity_mut(mesh)
        .insert(MeshMaterial3d(material.clone()));
    let hips = world
        .query::<&Children>()
        .query(world)
        .iter_descendants(root)
        .find(|id| world.get::<fighter::StripMotion>(*id).is_some())
        .unwrap();
    let frozen = *world.get::<Transform>(hips).unwrap();
    loop {
        app.update();
        let world = app.world();
        assert_eq!(world.get::<Transform>(hips), Some(&frozen));
        let handle = &world
            .get::<MeshMaterial3d<StandardMaterial>>(mesh)
            .unwrap()
            .0;
        assert_ne!(handle, &material);
        let mat = world
            .resource::<Assets<StandardMaterial>>()
            .get(handle)
            .unwrap();
        // Hit flash brightens the fighter without blowing out its textures.
        assert!(mat.emissive.red > 0. && mat.emissive.red <= fighter::HIT_FLASH_EMISSIVE);
        if let Some(base) = &mat.base_color_texture {
            // The flash is modulated by the fighter's own texture.
            assert_eq!(mat.emissive_texture.as_ref(), Some(base));
            assert!(
                base.path()
                    .unwrap()
                    .to_string()
                    .contains("ilse_p2_basecolor")
            );
            let images = world.resource::<Assets<Image>>();
            let is_srgb =
                |h: &Handle<Image>| images.get(h).unwrap().texture_descriptor.format.is_srgb();
            assert!(is_srgb(base));
            assert!(!is_srgb(mat.metallic_roughness_texture.as_ref().unwrap()));
            assert!(!is_srgb(mat.normal_map_texture.as_ref().unwrap()));
            break;
        }
        assert!(
            start.elapsed().as_secs() < 60,
            "alternate textures did not load"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut latest = app.world_mut().resource_mut::<LatestRenderSnapshot>();
    let next = latest.0.as_mut().unwrap();
    next.hitstop_remaining = 0;
    next.fighters[1].pose_tick += 10;
    app.update();
    assert_ne!(app.world().get::<Transform>(hips), Some(&frozen));

    let mut latest = app.world_mut().resource_mut::<LatestRenderSnapshot>();
    let next = latest.0.as_mut().unwrap();
    next.stage_id = "stage2".into();
    next.fighters[0].fighter_id = "rook".into();
    next.fighters[0].pose_key = "ko_0".into();
    next.fighters[1].fighter_id = "bruno".into();
    next.fighters[1].pose_key = "land_0".into();
    next.fighters[1].pose_tick = 0;
    app.update();
    while count::<fighter::StripMotion>(&mut app) < 2 || !scenes_loaded(&mut app) {
        assert!(start.elapsed().as_secs() < 90, "second stage did not load");
        app.update();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(count::<WorldAssetRoot>(&mut app), 6);
    let world = app.world_mut();
    let mut fractions = Vec::new();
    for (player, graph) in world
        .query::<(&AnimationPlayer, &AnimationGraphHandle)>()
        .iter(world)
    {
        let (node, active) = player.playing_animations().next().unwrap();
        let graph = world
            .resource::<Assets<AnimationGraph>>()
            .get(&graph.0)
            .unwrap();
        let bevy::animation::graph::AnimationNodeType::Clip(handle) = &graph[*node].node_type
        else {
            panic!()
        };
        let clip = world
            .resource::<Assets<AnimationClip>>()
            .get(handle)
            .unwrap();
        fractions.push(active.seek_time() / clip.duration());
    }
    fractions.sort_by(f32::total_cmp);
    assert_eq!(fractions.len(), 2);
    assert!((fractions[0] - 0.72).abs() < 1e-5);
    assert!((fractions[1] - 0.99).abs() < 1e-5);
}

#[test]
fn tripo_z_up_hips_strip_horizontal_xy_and_preserve_rest_z() {
    let mut app = App::new();
    app.insert_resource(LatestRenderSnapshot(Some(snapshot())))
        .add_systems(PostUpdate, fighter::strip_motion);
    let hips = app
        .world_mut()
        .spawn((
            Transform::from_xyz(0.08, -0.05, 0.76),
            fighter::StripMotion {
                slot: 1,
                rest_y: 0.55,
                strip_xz: true,
                jump_clip: true,
                z_up: true,
            },
        ))
        .id();
    {
        let mut latest = app.world_mut().resource_mut::<LatestRenderSnapshot>();
        let f = &mut latest.0.as_mut().unwrap().fighters[1];
        f.pose_key = "jump_1".to_string();
        f.scene_y = 80;
    }
    app.update();
    let t = app.world().get::<Transform>(hips).unwrap().translation;
    assert_eq!(t.x, 0.0);
    assert_eq!(t.y, 0.0);
    assert!((t.z - 0.55).abs() < 1e-5);
}

#[test]
fn framed_camera_keeps_apex_jumps_below_hud_for_all_fighters() {
    let manifest = MeshyManifest::placeholder_default();
    let mut s = snapshot();
    // Maximum jump apex in fight-core (v0=-14, g=1 -> 105 px above floor y=32).
    s.fighters[0].fighter_id = "bruno".into();
    s.fighters[0].scene_x = 140;
    s.fighters[0].scene_y = 137;
    s.fighters[1].fighter_id = "vance".into();
    s.fighters[1].scene_x = 240;
    s.fighters[1].scene_y = 32;

    let cam = arena::framed_camera_position(&s, &manifest);
    let half_h = (216. / PIXELS_PER_METER * 0.5) * (cam.z / 7.0);
    let hud_bottom_y = cam.y + (1.0 - 2.0 * arena::HUD_TOP_FRACTION) * half_h;
    let bruno_head_y = world(140, 137).y + 1.90;
    assert!(
        bruno_head_y <= hud_bottom_y,
        "apex head {bruno_head_y} clipped above HUD bottom {hud_bottom_y} (cam={cam:?})"
    );
    // Grounded opponent feet (y=0) must remain inside the bottom of the viewport.
    let floor_bottom_y = cam.y - half_h;
    assert!(
        floor_bottom_y <= -0.35,
        "grounded feet lost at bottom edge (floor_bottom_y={floor_bottom_y}, cam={cam:?})"
    );
}

#[test]
fn framed_camera_keeps_cornered_and_wide_stage4_fighters_in_viewport() {
    let manifest = MeshyManifest::placeholder_default();
    let mut s = snapshot();
    s.stage_id = "stage4".into();

    // Case 1: Sister Ilse cornered at stage4 far-left wall (scene_x = -4).
    s.fighters[0].fighter_id = "ilse".into();
    s.fighters[0].scene_x = -4;
    s.fighters[0].scene_y = 32;
    s.fighters[1].fighter_id = "rook".into();
    s.fighters[1].scene_x = 70;
    s.fighters[1].scene_y = 32;

    let cam = arena::framed_camera_position(&s, &manifest);
    let half_h = (216. / PIXELS_PER_METER * 0.5) * (cam.z / 7.0);
    let half_w = half_h * (384. / 216.);
    let ilse_x = world(-4, 32).x;
    assert!(
        ilse_x - arena::HORIZONTAL_EDGE_MARGIN >= cam.x - half_w - 1e-4,
        "ilse clipped left edge: ilse_x={ilse_x}, left_edge={}, cam={cam:?}",
        cam.x - half_w
    );

    // Case 2: Both fighters at extreme opposite corners of stage4 (-4 and 388).
    s.fighters[1].scene_x = 388;
    let cam_wide = arena::framed_camera_position(&s, &manifest);
    let half_h_w = (216. / PIXELS_PER_METER * 0.5) * (cam_wide.z / 7.0);
    let half_w_w = half_h_w * (384. / 216.);
    let rook_x = world(388, 32).x;
    assert!(ilse_x - arena::HORIZONTAL_EDGE_MARGIN >= cam_wide.x - half_w_w - 1e-4);
    assert!(rook_x + arena::HORIZONTAL_EDGE_MARGIN <= cam_wide.x + half_w_w + 1e-4);
}

#[test]
fn hit_flash_keeps_fighter_textures_readable() {
    let texture: Handle<Image> = Handle::default();
    let base = LinearRgba::BLACK;
    let textured = || StandardMaterial {
        base_color_texture: Some(texture.clone()),
        ..default()
    };

    // Textured fighter: the flash is emitted through the base-color texture,
    // so it follows the fighter's own colors instead of a flat white.
    let mut mat = textured();
    fighter::apply_hit_flash(&mut mat, base, None, 1.);
    assert_eq!(mat.emissive_texture.as_ref(), Some(&texture));
    assert!(mat.emissive.red > 0., "hit flash should be visible");
    assert!(
        mat.emissive.red <= 1.0,
        "textured flash emissive {} is a white blowout (old value was 5.0)",
        mat.emissive.red
    );
    assert_eq!((mat.emissive.red, mat.emissive.green), (mat.emissive.green, mat.emissive.blue));
    assert!(mat.base_color_texture.is_some(), "base-color texture must stay intact");
    assert!(!mat.unlit, "PBR shading must stay on during the flash");

    // Flash ramps up monotonically with the blend and clamps out-of-range input.
    let mut prev = -1.;
    for step in 1..=10 {
        let mut m = textured();
        fighter::apply_hit_flash(&mut m, base, None, step as f32 / 10.);
        assert!(m.emissive.red >= prev);
        prev = m.emissive.red;
    }
    let mut clamped = textured();
    fighter::apply_hit_flash(&mut clamped, base, None, 7.);
    assert_eq!(clamped.emissive, mat.emissive);

    // Flash over: authored emissive and emissive map are restored.
    fighter::apply_hit_flash(&mut mat, base, None, 0.);
    assert_eq!(mat.emissive, base);
    assert!(mat.emissive_texture.is_none());

    // Untextured part: only a small flat tint, never a blowout.
    let mut plain = StandardMaterial::default();
    fighter::apply_hit_flash(&mut plain, base, None, 1.);
    assert!(plain.emissive_texture.is_none());
    assert!(plain.emissive.red > 0. && plain.emissive.red <= 0.45);

    // Authored emissive is preserved underneath the flash.
    let authored = LinearRgba::rgb(0.1, 0.2, 0.3);
    let mut m = textured();
    fighter::apply_hit_flash(&mut m, authored, None, 0.);
    assert_eq!(m.emissive, authored);
}
