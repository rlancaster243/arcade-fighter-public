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
            .map(|slot| {
                let scene_x = 100 + 180 * slot as i32;
                let scene_y = 32;
                FighterRenderState {
                    slot,
                    fighter_id: "kestrel".into(),
                    skin: default(),
                    scene_x,
                    scene_y,
                    sim_x_raw: (scene_x - 192) * fight_core::Fixed::SCALE,
                    sim_y_raw: (32 - scene_y) * fight_core::Fixed::SCALE,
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
                }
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
        f.sim_y_raw = (32 - scene_y) * fight_core::Fixed::SCALE;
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
        f.sim_y_raw = (32 - 80) * fight_core::Fixed::SCALE;
    }
    app.update();
    let t = app.world().get::<Transform>(hips).unwrap().translation;
    assert_eq!(t.x, 0.0);
    assert_eq!(t.y, 0.0);
    assert!((t.z - 0.55).abs() < 1e-5);
}

fn set_fighter_raw(f: &mut FighterRenderState, sim_x_raw: i32, sim_y_raw: i32) {
    let (scene_x, scene_y) = app_logic::WorldToScene::point(sim_x_raw, sim_y_raw);
    f.sim_x_raw = sim_x_raw;
    f.sim_y_raw = sim_y_raw;
    f.scene_x = scene_x;
    f.scene_y = scene_y;
}

/// Gravity-before-displacement jump apex in negative Q8 raw units.
fn jump_apex_raw(velocity_y: i32, gravity: i32) -> i32 {
    let mut sum = 0i64;
    let mut step_index = 1i64;
    loop {
        let step = -(velocity_y as i64) - step_index * (gravity as i64);
        if step <= 0 {
            break;
        }
        sum += step;
        step_index += 1;
    }
    -i32::try_from(sum).expect("jump apex fits i32")
}

const TEST_ASPECTS: [f32; 3] = [1.2, 384.0 / 216.0, 2.4];
const TEST_SHAKES: [(f32, f32); 5] = [
    (0.0, 0.0),
    (4.0, -2.0),
    (-4.0, 2.0),
    (4.0, 2.0),
    (-4.0, -2.0),
];

fn assert_shaken_camera_fits(
    base_snapshot: &RenderSnapshot,
    manifest: &MeshyManifest,
    aspect: f32,
    label: &str,
) -> arena::CameraFraming {
    let mut unshaken = base_snapshot.clone();
    unshaken.camera.shake_x = 0.0;
    unshaken.camera.shake_y = 0.0;
    let base_framing = arena::evaluate_camera_framing(&unshaken, manifest, aspect);
    assert!(
        !base_framing.clamped && base_framing.uncapped_distance <= arena::MAX_DISTANCE,
        "{label} (aspect={aspect}): required distance {} exceeded cap {}",
        base_framing.uncapped_distance,
        arena::MAX_DISTANCE
    );

    let hud_scale = 1.0 - 2.0 * arena::HUD_TOP_FRACTION;
    let clamped_aspect = aspect.clamp(1.2, 2.4);

    for (shake_x, shake_y) in TEST_SHAKES {
        let mut s = base_snapshot.clone();
        s.camera.shake_x = shake_x;
        s.camera.shake_y = shake_y;

        let framing = arena::evaluate_camera_framing(&s, manifest, aspect);
        assert!(
            !framing.clamped,
            "{label} (aspect={aspect}, shake=({shake_x},{shake_y})): cap clipped fit ({})",
            framing.uncapped_distance
        );
        // Reserve stays constant across zero and nonzero shakes so there is no zoom pulse.
        assert!(
            (framing.position.z - base_framing.position.z).abs() < 1e-6,
            "{label}: zoom pulse detected ({} vs {})",
            framing.position.z,
            base_framing.position.z
        );

        let cam = framing.position;
        let half_h = (216. / PIXELS_PER_METER * 0.5) * (cam.z / arena::DISTANCE);
        let half_w = half_h * clamped_aspect;
        let hud_bottom_y = cam.y + hud_scale * half_h;
        let floor_bottom_y = cam.y - half_h;

        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_head_y = 0.0f32;
        for f in &s.fighters {
            let p = arena::world_raw(f.sim_x_raw, f.sim_y_raw);
            let entry = manifest.fighter(&f.fighter_id);
            let model_h = entry.map_or(1.85, |e| e.model_height_m);
            let feet_off = entry.map_or(0.0, |e| e.feet_offset_y);
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            max_head_y = max_head_y.max(p.y + feet_off + model_h + arena::HEAD_CLEARANCE_M);
        }

        // Apply both 0.90 m horizontal assertions to the final shaken camera with 1e-4 tolerance.
        assert!(
            min_x - arena::HORIZONTAL_EDGE_MARGIN >= cam.x - half_w - 1e-4,
            "{label} (aspect={aspect}, shake=({shake_x},{shake_y})): left edge clipped: min_x={min_x}, left_edge={}, cam={cam:?}",
            cam.x - half_w
        );
        assert!(
            max_x + arena::HORIZONTAL_EDGE_MARGIN <= cam.x + half_w + 1e-4,
            "{label} (aspect={aspect}, shake=({shake_x},{shake_y})): right edge clipped: max_x={max_x}, right_edge={}, cam={cam:?}",
            cam.x + half_w
        );
        // Check HUD and floor clearance on that same shaken frame.
        assert!(
            max_head_y <= hud_bottom_y + 1e-4,
            "{label} (aspect={aspect}, shake=({shake_x},{shake_y})): head {max_head_y} clipped HUD bottom {hud_bottom_y} (cam={cam:?})"
        );
        assert!(
            floor_bottom_y <= -arena::FLOOR_BOTTOM_MARGIN + 1e-4,
            "{label} (aspect={aspect}, shake=({shake_x},{shake_y})): floor bottom {floor_bottom_y} exceeded -{} (cam={cam:?})",
            arena::FLOOR_BOTTOM_MARGIN
        );
    }

    base_framing
}

#[test]
fn framed_camera_keeps_apex_jumps_below_hud_for_all_fighters() {
    let placeholder = MeshyManifest::placeholder_default();
    let loaded_assets = MeshyManifest::load_from_dir_or_default(None);
    match &loaded_assets.source {
        assets_meshy::ManifestSource::File(path) => {
            println!("camera test uses rig manifest {}", path.display());
            for fighter_id in fight_core::SHIPPED_FIGHTER_IDS {
                let entry = loaded_assets
                    .manifest
                    .fighter(fighter_id)
                    .unwrap_or_else(|| panic!("rig manifest lacks {fighter_id}"));
                assert!(entry.model_height_m > 0.0 && entry.model_height_m.is_finite());
                assert!(entry.feet_offset_y.is_finite());
            }
        }
        assets_meshy::ManifestSource::BuiltinDefault => {
            let external = std::path::Path::new(assets_meshy::DEFAULT_TRIPO3D_ASSETS_DIR)
                .join("manifest.json");
            assert!(
                !external.is_file() || std::env::var_os(assets_meshy::ASSETS_DIR_ENV_VAR).is_some(),
                "external rig manifest exists but did not load"
            );
            println!(
                "camera test: external rig manifest unavailable; actual rig dimensions unverified"
            );
        }
    }
    let loaded = loaded_assets.manifest;

    // Cover shipped jump (-3584/256 -> 91 px), WP-8 highest ordinary jump (-3584/248 -> 94.28125 px),
    // air-pop from WP-8 apex (~104.75 px), and the existing 105 px fixture.
    let shipped_apex_raw = jump_apex_raw(-3584, 256);
    assert_eq!(shipped_apex_raw, -23_296);
    let wp8_apex_raw = jump_apex_raw(-3584, 248);
    assert_eq!(wp8_apex_raw, -24_136);
    let air_pop_from_wp8_raw = wp8_apex_raw + jump_apex_raw(-1280, 248);
    let legacy_105px_raw = -105 * fight_core::Fixed::SCALE;

    let heights = [
        ("shipped_jump_91px", shipped_apex_raw),
        ("wp8_ordinary_jump_94.28125px", wp8_apex_raw),
        ("wp8_air_pop_104.75px", air_pop_from_wp8_raw),
        ("legacy_105px", legacy_105px_raw),
    ];

    for (manifest_name, manifest) in [("placeholder", &placeholder), ("loaded", &loaded)] {
        for fighter_id in fight_core::SHIPPED_FIGHTER_IDS {
            let def = fight_core::FighterLoader::load_embedded_fighter(fighter_id)
                .expect("embedded fighter");
            let fighter_apex = jump_apex_raw(def.jump_velocity_y, def.gravity);
            match fighter_id {
                "ilse" | "vesper" => assert_eq!(
                    fighter_apex, wp8_apex_raw,
                    "{fighter_id} jump does not match the tested WP-8 apex"
                ),
                _ => assert!(
                    fighter_apex >= shipped_apex_raw,
                    "{fighter_id} jump exceeds the tested shipped apex"
                ),
            }
            for (height_name, apex_raw) in heights
                .into_iter()
                .chain([("fighter_shipped_jump", fighter_apex)])
            {
                let mut s = snapshot();
                s.fighters[0].fighter_id = fighter_id.into();
                set_fighter_raw(&mut s.fighters[0], -52 * fight_core::Fixed::SCALE, apex_raw);
                s.fighters[1].fighter_id = "vance".into();
                set_fighter_raw(&mut s.fighters[1], 48 * fight_core::Fixed::SCALE, 0);

                for aspect in TEST_ASPECTS {
                    assert_shaken_camera_fits(
                        &s,
                        manifest,
                        aspect,
                        &format!("{manifest_name}/{fighter_id}/{height_name}"),
                    );
                }
            }
        }
    }
}

#[test]
fn framed_camera_keeps_cornered_and_wide_stage4_fighters_in_viewport() {
    let manifest = MeshyManifest::placeholder_default();
    let px = fight_core::Fixed::SCALE;

    // Off-center corners (left and right) and both extreme pairs:
    // - Playable +-192 px centers (for +-212 stage4 trial walls with 40 px pushboxes)
    // - Existing synthetic stage4 pair +-196 px centers (scene X -4 and 388)
    let cases = [
        ("left_corner_synth", -196, -122),
        ("right_corner_synth", 122, 196),
        ("left_corner_playable", -192, -148),
        ("right_corner_playable", 148, 192),
        ("wide_playable_192", -192, 192),
        ("wide_synth_196", -196, 196),
    ];

    for (name, left_px, right_px) in cases {
        let mut s = snapshot();
        s.stage_id = "stage4".into();
        s.fighters[0].fighter_id = "ilse".into();
        set_fighter_raw(&mut s.fighters[0], left_px * px, 0);
        s.fighters[1].fighter_id = "rook".into();
        set_fighter_raw(&mut s.fighters[1], right_px * px, 0);

        let default_aspect_cam = arena::framed_camera_position(&s, &manifest);
        assert_eq!(
            default_aspect_cam,
            arena::framed_camera_position_for_aspect(&s, &manifest, 384.0 / 216.0)
        );

        for aspect in TEST_ASPECTS {
            let framing = assert_shaken_camera_fits(&s, &manifest, aspect, name);
            if (aspect - 1.2).abs() < 1e-6 && name == "wide_playable_192" {
                let expected = 7.0 * (192.0 / 48.0 + 0.90 + 4.0 / 48.0) / (1.2 * 2.25);
                assert!(
                    (framing.uncapped_distance - expected).abs() < 1e-4,
                    "playable +-192 distance: {} vs {expected}",
                    framing.uncapped_distance
                );
            }
            if (aspect - 1.2).abs() < 1e-6 && name == "wide_synth_196" {
                let expected = 7.0 * (196.0 / 48.0 + 0.90 + 4.0 / 48.0) / (1.2 * 2.25);
                assert!(
                    (framing.uncapped_distance - expected).abs() < 1e-4,
                    "synthetic +-196 distance: {} vs {expected}",
                    framing.uncapped_distance
                );
            }
        }

        // Repeat every corner and wide case with each roster fighter at its maximum reachable height.
        let loaded = MeshyManifest::load_from_dir_or_default(None).manifest;
        for manifest in [&manifest, &loaded] {
            for fighter_id in fight_core::SHIPPED_FIGHTER_IDS {
                let def = fight_core::FighterLoader::load_embedded_fighter(fighter_id)
                    .expect("embedded fighter");
                let shipped = jump_apex_raw(def.jump_velocity_y, def.gravity);
                let candidate = jump_apex_raw(-3584, 248);
                let candidate_pop = candidate + jump_apex_raw(-1280, 248);
                for apex in [shipped, candidate, candidate_pop] {
                    for slot in 0..2 {
                        let mut high = s.clone();
                        high.fighters[slot].fighter_id = fighter_id.into();
                        let x = if slot == 0 { left_px } else { right_px };
                        set_fighter_raw(&mut high.fighters[slot], x * px, apex);
                        assert_eq!(
                            (high.fighters[slot].scene_x, high.fighters[slot].scene_y),
                            app_logic::WorldToScene::point(x * px, apex)
                        );
                        for aspect in TEST_ASPECTS {
                            assert_shaken_camera_fits(
                                &high,
                                manifest,
                                aspect,
                                &format!("{name}/{fighter_id}/slot{slot}/apex{apex}"),
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn framed_camera_keeps_panorama_and_floor_covered_on_wider_stages() {
    let manifest = MeshyManifest::placeholder_default();
    let px = fight_core::Fixed::SCALE;
    let cases = [
        (-196, -122),
        (122, 196),
        (-192, -148),
        (148, 192),
        (-192, 192),
        (-196, 196),
    ];
    let tan_half_v = 216.0 / PIXELS_PER_METER * 0.5 / arena::DISTANCE;
    let radius = arena::BACKDROP_RADIUS;
    let half_angle = arena::BACKDROP_ARC_WIDTH / radius * 0.5;

    for (left_px, right_px) in cases {
        for apex in [0, -105 * px] {
            let mut base = snapshot();
            base.stage_id = "stage4".into();
            base.fighters[0].fighter_id = "bruno".into();
            set_fighter_raw(&mut base.fighters[0], left_px * px, apex);
            set_fighter_raw(&mut base.fighters[1], right_px * px, 0);
            for aspect in TEST_ASPECTS {
                for (shake_x, shake_y) in TEST_SHAKES {
                    let mut s = base.clone();
                    s.camera.shake_x = shake_x;
                    s.camera.shake_y = shake_y;
                    let cam = arena::framed_camera_position_for_aspect(&s, &manifest, aspect);
                    let backdrop_x = cam.x * arena::BACKDROP_PARALLAX;
                    let center_z = arena::BACKDROP_Z + radius;

                    for iu in -4..=4 {
                        for iv in -4..=4 {
                            let u = iu as f32 / 4.0;
                            let v = iv as f32 / 4.0;
                            let dir = Vec3::new(u * tan_half_v * aspect, v * tan_half_v, -1.0);
                            let ox = cam.x - backdrop_x;
                            let oz = cam.z - center_z;
                            let qa = dir.x * dir.x + dir.z * dir.z;
                            let qb = 2.0 * (ox * dir.x + oz * dir.z);
                            let qc = ox * ox + oz * oz - radius * radius;
                            let disc = qb * qb - 4.0 * qa * qc;
                            assert!(disc >= 0.0, "view ray misses panorama cylinder");
                            let hit_t = (-qb + disc.sqrt()) / (2.0 * qa);
                            assert!(hit_t > 0.0, "panorama is behind the camera");
                            let hit = cam + dir * hit_t;
                            let angle = (hit.x - backdrop_x).atan2(center_z - hit.z);
                            let label = format!(
                                "case=({left_px},{right_px}) apex={apex} aspect={aspect} shake=({shake_x},{shake_y}) uv=({u},{v}) cam={cam:?} hit={hit:?}"
                            );

                            let floor_covered = if dir.y < 0.0 {
                                let ft = -cam.y / dir.y;
                                let f = cam + dir * ft;
                                ft > 0.0
                                    && ft < hit_t
                                    && f.x.abs() <= arena::FLOOR_WIDTH * 0.5
                                    && (f.z - arena::FLOOR_CENTER_Z).abs()
                                        <= arena::FLOOR_DEPTH * 0.5
                            } else {
                                false
                            };
                            if !floor_covered {
                                assert!(
                                    angle.abs() <= half_angle + 1e-4,
                                    "panorama side edge exposed: {label}"
                                );
                                assert!(
                                    hit.y
                                        <= arena::BACKDROP_Y_BOTTOM + arena::BACKDROP_HEIGHT + 1e-4
                                        && hit.y >= arena::BACKDROP_Y_BOTTOM - 1e-4,
                                    "panorama vertical edge exposed: {label}"
                                );
                            }
                        }
                    }

                    // Both trial walls and both fighters stand on the textured floor.
                    for wall in [-212.0f32, 212.0] {
                        assert!((wall / PIXELS_PER_METER).abs() <= arena::FLOOR_WIDTH * 0.5);
                    }
                }
            }
        }
    }
}

#[test]
fn vertical_acceptance_checks_wp8_jump_wp2_over_cap_diagnostic_and_fog_pullback() {
    let manifest = MeshyManifest::placeholder_default();
    let px = fight_core::Fixed::SCALE;

    // 1. WP-8 highest ordinary jump (-3584 / 248 -> 24136 raw = 94.28125 px) with 1.90 m Bruno
    // placeholder and 0 feet offset requires 9.053 m vertically.
    let wp8_raw = jump_apex_raw(-3584, 248);
    assert_eq!(wp8_raw, -24_136);
    let mut s_wp8 = snapshot();
    s_wp8.fighters[0].fighter_id = "bruno".into();
    set_fighter_raw(&mut s_wp8.fighters[0], -40 * px, wp8_raw);
    s_wp8.fighters[1].fighter_id = "kestrel".into();
    set_fighter_raw(&mut s_wp8.fighters[1], 40 * px, 0);
    let f_wp8 = arena::evaluate_camera_framing(&s_wp8, &manifest, 384.0 / 216.0);
    let expected_wp8_dist =
        7.0 * (94.28125 / 48.0 + 1.90 + 0.20 + 0.45 + 4.0 / 48.0) / (2.25 * (2.0 - 2.0 * 0.21));
    assert!(
        (f_wp8.vertical_distance - expected_wp8_dist).abs() < 1e-4
            && (f_wp8.vertical_distance - 9.053).abs() < 1e-3,
        "WP-8 ordinary jump vertical distance: {} vs {expected_wp8_dist}",
        f_wp8.vertical_distance
    );
    assert!(
        !f_wp8.clamped,
        "WP-8 ordinary jump must fit inside 13.2 m cap"
    );

    // 2. WP-2 authoring envelope (-4608 / 160 -> 64064 raw = 250.25 px) with 1.90 m Bruno
    // placeholder requires ~15.451 m vertically -> expected over-cap diagnostic!
    let wp2_raw = jump_apex_raw(-4608, 160);
    assert_eq!(wp2_raw, -64_064);
    let wp2_apex_px = (-wp2_raw) as f32 / px as f32;
    assert!((wp2_apex_px - 250.25).abs() < 1e-6);
    let mut s_wp2 = snapshot();
    s_wp2.fighters[0].fighter_id = "bruno".into();
    set_fighter_raw(&mut s_wp2.fighters[0], -40 * px, wp2_raw);
    s_wp2.fighters[1].fighter_id = "kestrel".into();
    set_fighter_raw(&mut s_wp2.fighters[1], 40 * px, 0);
    let f_wp2 = arena::evaluate_camera_framing(&s_wp2, &manifest, 384.0 / 216.0);
    let expected_wp2_dist =
        7.0 * (250.25 / 48.0 + 1.90 + 0.20 + 0.45 + 4.0 / 48.0) / (2.25 * (2.0 - 2.0 * 0.21));
    assert!(
        (f_wp2.vertical_distance - expected_wp2_dist).abs() < 1e-4
            && (f_wp2.vertical_distance - 15.451).abs() < 1e-3,
        "WP-2 envelope vertical distance: {} vs {expected_wp2_dist}",
        f_wp2.vertical_distance
    );
    assert!(
        f_wp2.clamped && (f_wp2.position.z - arena::MAX_DISTANCE).abs() < 1e-6,
        "WP-2 envelope must trigger over-cap diagnostic: profile=bruno(-4608/160), apex={wp2_apex_px}px, required={:.3}m > cap={}m",
        f_wp2.uncapped_distance,
        arena::MAX_DISTANCE
    );
    assert!(arena::camera_over_cap_diagnostic(&f_wp8, "bruno(-3584/248)", 94.28125).is_none());
    let diagnostic = arena::camera_over_cap_diagnostic(&f_wp2, "bruno(-4608/160)", wp2_apex_px)
        .expect("WP-2 envelope must produce an over-cap diagnostic");
    assert!(diagnostic.contains("bruno(-4608/160)"));
    assert!(diagnostic.contains("250.25px"));
    assert!(diagnostic.contains("15.451m"));

    // 3. Fog start/end shift by extra pullback above 10.5 m to keep fighters clear.
    for z in [7.0f32, 9.5, 10.5] {
        let FogFalloff::Linear { start, end } = arena::fog_falloff_for_distance(z) else {
            panic!("expected linear fog");
        };
        assert!((start - 11.5).abs() < 1e-6);
        assert!((end - 21.0).abs() < 1e-6);
    }
    for z in [11.5f32, 12.91975, 13.13580, 13.2] {
        let extra = z - 10.5;
        let FogFalloff::Linear { start, end } = arena::fog_falloff_for_distance(z) else {
            panic!("expected linear fog");
        };
        assert!((start - (11.5 + extra)).abs() < 1e-5, "z={z} start={start}");
        assert!((end - (21.0 + extra)).abs() < 1e-5, "z={z} end={end}");
        // Fighters at z=0 remain 1.0 m clear in front of fog start.
        assert!(
            start - z >= 1.0 - 1e-5,
            "fighters obscured at z={z}, start={start}"
        );
    }

    // Exercise arena::track in a Bevy App at cam_z > 10.5 m (here ~12.51 m at default 16:9 aspect)
    // to verify DistanceFog is updated live with the shifted pullback range.
    let mut wide_snap = snapshot();
    wide_snap.stage_id = "stage4".into();
    set_fighter_raw(&mut wide_snap.fighters[0], -296 * px, 0);
    set_fighter_raw(&mut wide_snap.fighters[1], 296 * px, 0);
    let mut app = App::new();
    app.insert_resource(LatestRenderSnapshot(Some(wide_snap)))
        .add_plugins(ArcadeRenderPlugin);
    app.update();
    let world = app.world_mut();
    let (tf, fog) = world
        .query_filtered::<(&Transform, &DistanceFog), With<arena::FightCamera>>()
        .single(world)
        .expect("camera and fog");
    assert!(
        tf.translation.z > 12.5 && tf.translation.z <= arena::MAX_DISTANCE,
        "expected pullback above 10.5 m, got z={}",
        tf.translation.z
    );
    let FogFalloff::Linear { start, end } = fog.falloff else {
        panic!("expected linear fog");
    };
    let expected_extra = tf.translation.z - arena::BASE_FOG_MAX_DISTANCE;
    assert!((start - (arena::FOG_BASE_START + expected_extra)).abs() < 1e-4);
    assert!((end - (arena::FOG_BASE_END + expected_extra)).abs() < 1e-4);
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
    assert_eq!(
        (mat.emissive.red, mat.emissive.green),
        (mat.emissive.green, mat.emissive.blue)
    );
    assert!(
        mat.base_color_texture.is_some(),
        "base-color texture must stay intact"
    );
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

#[test]
fn wp5_travel_subpixel_placement_on_both_sides_of_zero() {
    let manifest = MeshyManifest::placeholder_default();
    let entry = manifest.fighter("kestrel").unwrap();
    for facing_right in [true, false] {
        for raw in [-257, -128, -1, 0, 1, 128, 257] {
            let mut f = snapshot().fighters[0].clone();
            f.facing_right = facing_right;
            set_fighter_raw(&mut f, raw, -raw);
            let (scene_x, scene_y) = app_logic::WorldToScene::point(raw, -raw);
            assert_eq!((f.scene_x, f.scene_y), (scene_x, scene_y));
            let t = fighter::placement(&f, None);
            let expected = Vec3::new(raw as f32 / (256. * 48.), raw as f32 / (256. * 48.), 0.);
            assert!((t.translation - expected).length() < 1e-7, "raw {raw}: {:?}", t.translation);
            assert!((t.translation - arena::world_raw(raw, -raw)).length() < 1e-7);
            let with_entry = fighter::placement(&f, Some(entry));
            assert!(
                (with_entry.translation - (expected + Vec3::Y * entry.feet_offset_y)).length()
                    < 1e-7
            );
            assert_eq!(with_entry.scale, Vec3::splat(entry.scale));
            assert_eq!(
                with_entry.rotation,
                Quat::from_rotation_y(assets_meshy::facing_yaw_rad(entry, facing_right))
            );
        }
    }
}

#[test]
fn empty_snapshot_spawns_no_fighters_and_readiness_is_idle() {
    let mut app = App::new();
    app.add_plugins((
        bevy::MinimalPlugins,
        bevy::asset::AssetPlugin::default(),
        ArcadeRenderPlugin,
    ));
    app.init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_asset::<bevy::gltf::Gltf>()
        .init_asset::<AnimationClip>()
        .init_asset::<AnimationGraph>();

    let mut snap = snapshot();
    snap.stage_id = "rooftop".into();
    snap.fighters = Vec::new();
    app.insert_resource(LatestRenderSnapshot(Some(snap)));

    app.update();

    assert_eq!(
        app.world().resource::<FighterReadiness>().phase(),
        FighterReadinessPhase::Idle
    );
    let fighter_count = app
        .world_mut()
        .query::<&fighter::Fighter>()
        .iter(app.world())
        .count();
    assert_eq!(fighter_count, 0);
}

#[test]
fn no_meshy_root_marks_fighters_ready_immediately() {
    let mut app = App::new();
    app.add_plugins((
        bevy::MinimalPlugins,
        bevy::asset::AssetPlugin::default(),
        ArcadeRenderPlugin,
    ));
    app.init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_asset::<bevy::gltf::Gltf>()
        .init_asset::<AnimationClip>()
        .init_asset::<AnimationGraph>();

    let snap = snapshot();
    assert_eq!(snap.fighters.len(), 2);
    app.insert_resource(MeshyAssetRootResource(None));
    app.insert_resource(LatestRenderSnapshot(Some(snap)));

    app.update();

    assert!(app.world().resource::<FighterReadiness>().all_ready());
}

