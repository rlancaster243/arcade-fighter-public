use super::*;
use app_logic::MatchSimulationFactory;
use bevy::{
    animation::{AnimationPlugin, AnimationTargetId, animated_field},
    curve::UnevenSampleAutoCurve,
};
use fight_core::{ContentPaths, SHIPPED_FIGHTER_IDS};
use render_api::FighterRenderState;

const TRIPO_STRIKES: [&str; 7] = [
    "box_01", "box_02", "box_03", "front_kick_01", "front_kick_02", "slash", "cast_a_spell",
];

fn strike(startup: i32, active: i32, recovery: i32) -> MotionRenderState {
    MotionRenderState {
        phase: MotionPhase::Strike,
        startup,
        active,
        recovery,
        ..default()
    }
}

/// A motion `tick` ticks in, with `remaining` left.
fn at(phase: MotionPhase, tick: i32, remaining: i32) -> MotionRenderState {
    MotionRenderState { phase, tick, remaining, ..default() }
}

fn fraction(clip: &str, m: &MotionRenderState) -> f32 {
    clip_fraction(clip, m, m.tick as f32).unwrap()
}

/// Frame data of every shipped move, so timing is checked against what the game really plays.
fn shipped_strikes() -> Vec<MotionRenderState> {
    let root = ContentPaths::repo_root();
    SHIPPED_FIGHTER_IDS
        .iter()
        .flat_map(|id| MatchSimulationFactory::load_fighter(id, &root).moves)
        .map(|m| strike(m.startup, m.active, m.recovery))
        .collect()
}

#[test]
fn every_shipped_strike_peaks_on_its_first_active_tick() {
    let strikes = shipped_strikes();
    assert!(strikes.len() > 70);
    for base in strikes {
        for (clip, heavy) in TRIPO_STRIKES.iter().flat_map(|c| [(c, false), (c, true)]) {
            let k = strike_keys(clip, heavy);
            let pose = |tick| fraction(clip, &MotionRenderState { tick, heavy, ..base });
            let active_end = base.startup + base.active;
            assert_eq!(pose(0), k.windup, "{clip} {base:?}");
            // Always on the move towards contact, never there early.
            for tick in 1..=base.startup {
                let step = (pose(tick) - pose(tick - 1)) * (k.contact - k.windup).signum();
                assert!(step > 0., "{clip} stalls in startup {base:?}");
            }
            assert_eq!(pose(base.startup), k.contact, "{clip} {base:?}");
            for tick in base.startup..active_end {
                let peak = k.contact.min(k.follow)..=k.contact.max(k.follow);
                assert!(peak.contains(&pose(tick)), "{clip} leaves its peak");
            }
            assert_eq!(pose(active_end), k.retract);
            // The whole recovery is used: the limb is almost home on the last tick, never early.
            let last = pose(active_end + base.recovery - 1);
            let left = (k.end - last).abs() / (k.end - k.retract).abs();
            assert!(left > 0. && left < 0.2, "{clip} {base:?} left {left}");
        }
    }
}

#[test]
fn extension_snaps_out_holds_through_active_and_eases_home() {
    let jab = strike(5, 3, 7);
    let curve: Vec<f32> = (0..15)
        .map(|tick| strike_extension(&MotionRenderState { tick, ..jab }).unwrap())
        .collect();
    assert_eq!(curve[0], 0.);
    assert_eq!(curve[5..=8], [1.; 4]);
    // Startup accelerates into the hit, recovery decelerates out of it.
    assert!(curve[5] - curve[4] > curve[1] - curve[0]);
    assert!(curve[8] - curve[9] > curve[13] - curve[14]);
    assert!(curve[14] < 0.1);
    assert_eq!(strike_extension(&at(MotionPhase::Neutral, 3, 0)), None);
    // Without frame data the renderer has nothing to sync to.
    assert_eq!(strike_extension(&strike(0, 0, 0)), None);
    assert_eq!(clip_fraction("box_01", &strike(0, 0, 0), 0.), None);
}

#[test]
fn a_landed_throw_grips_then_lets_go() {
    let grip = |tick| {
        let m = MotionRenderState { tick, remaining: 22 - tick, ..strike(5, 2, 24) };
        fraction("slash", &MotionRenderState { phase: MotionPhase::Throwing, ..m })
    };
    let k = strike_keys("slash", true);
    assert_eq!(grip(0), k.contact);
    assert!(grip(5) <= k.follow);
    assert!((grip(22) - k.end).abs() < 1e-5);
}

#[test]
fn fades_are_picked_by_where_the_motion_comes_from_and_goes_to() {
    use MotionPhase as P;
    let to = |phase| at(phase, 0, 10);
    let fade = |from, m: MotionRenderState| fade_ticks(from, &m, false);

    // Out of locomotion a strike takes over at once; a cancel gets a touch longer.
    for from in [P::Neutral, P::WalkForward, P::WalkBack, P::Crouch, P::DashForward] {
        assert_eq!(fade(from, strike(4, 3, 6)), 1, "{from:?}");
        assert_eq!(fade(from, strike(9, 4, 15)), 3, "{from:?}");
    }
    assert_eq!(fade(P::Strike, strike(5, 3, 9)), 2);
    assert_eq!(fade(P::Strike, strike(9, 4, 15)), 4);

    // Following through is the longest blend, and stun gives way faster than that.
    for next in [P::Neutral, P::WalkForward, P::WalkBack, P::Crouch] {
        assert_eq!(fade(P::Strike, to(next)), 7, "{next:?}");
        assert_eq!(fade(P::Hitstun, to(next)), 5, "{next:?}");
        assert_eq!(fade(P::BlockStand, to(next)), 5, "{next:?}");
    }
    assert_eq!(fade(P::Knockdown, to(P::Getup)), 3);
    assert_eq!(fade(P::Neutral, to(P::DashForward)), 2);
    assert_eq!(fade(P::Neutral, to(P::DashBack)), 2);

    // Impacts cut, with or without hitstop, and so does the start of the next round.
    for hit in [P::Hitstun, P::BlockStand, P::BlockCrouch, P::Thrown] {
        assert_eq!(fade(P::Strike, to(hit)), 0, "{hit:?}");
    }
    assert_eq!(fade_ticks(P::Neutral, &to(P::Knockdown), true), 0);
    assert_eq!(fade_ticks(P::Strike, &to(P::Ko), true), 0);
    assert_eq!(fade(P::Ko, to(P::Neutral)), 0);
}

#[test]
fn no_fade_is_still_running_when_a_shipped_strike_can_hit() {
    for m in shipped_strikes() {
        for from in [MotionPhase::Neutral, MotionPhase::Strike] {
            let motion = |ticks: i32| Motion {
                ticks: ticks as f32,
                fade: fade_ticks(from, &m, false),
                ..default()
            };
            assert_eq!(motion(m.startup).weight(), 1., "{from:?} into {m:?}");
            assert!(motion(0).weight() > 0.15, "{from:?} into {m:?} starts late");
        }
    }
}

#[test]
fn walking_back_reverses_the_walk_and_faster_fighters_step_faster() {
    let walk = |phase, tick, walk_speed| {
        fraction("walk", &MotionRenderState { walk_speed, ..at(phase, tick, 0) })
    };
    let forward = |tick| walk(MotionPhase::WalkForward, tick, 512);
    let back = |tick| walk(MotionPhase::WalkBack, tick, 512);
    assert!(forward(10) > forward(5));
    assert!(back(10) < back(5));
    assert!((forward(10) + back(10) - 1.).abs() < 1e-5);
    assert!(walk(MotionPhase::WalkForward, 10, 640) > forward(10));
}

#[test]
fn dashes_are_one_long_leaning_stride_unlike_a_walk() {
    let dash = |tick| at(MotionPhase::DashForward, tick, 14 - tick);
    let back = |tick| at(MotionPhase::DashBack, tick, 16 - tick);
    let walk = MotionRenderState { walk_speed: 640, ..at(MotionPhase::WalkForward, 6, 0) };

    // Bursts out of the start, and covers more of the stride than walking for as long would.
    let stride = |tick| fraction("walk", &dash(tick)) - fraction("walk", &dash(0));
    assert!(stride(6) > fraction("walk", &walk));
    assert!(stride(7) > stride(14) * 0.6);
    // The backdash runs the other way and has landed while its last ticks stand still.
    assert!(fraction("walk", &back(4)) < fraction("walk", &back(0)));
    assert_eq!(fraction("walk", &back(12)), fraction("walk", &back(15)));

    assert!(lean(&dash(5)) > 0.2 && lean(&back(5)) < -0.15);
    assert_eq!(lean(&walk), 0.);
    assert!(lean(&dash(13)) < 0.1, "straightens up before the dash ends");
    assert!(hop(&back(6)) > 0.05);
    assert!(hop(&back(12)) < 1e-5 && hop(&dash(5)) == 0.);
}

#[test]
fn reactions_fold_on_impact_and_finish_with_the_stun() {
    let hit = |tick| fraction("hit_to_body_01", &at(MotionPhase::Hitstun, tick, 16 - tick));
    assert!(hit(0) >= 0.25, "already folding while hitstop holds the first frame");
    assert!((hit(16) - 0.97).abs() < 1e-5);
    let down = |tick| fraction("fall", &at(MotionPhase::Knockdown, tick, 21 - tick));
    assert!(down(10) >= 0.6, "on the floor well before the knockdown ends");
    let up = |tick| fraction("fall", &at(MotionPhase::Getup, tick, 11 - tick));
    assert!(up(0) > up(6) && up(6) > up(11), "getting up runs the fall backwards");

    // Longer stun rocks further back, and everyone is upright when it ends.
    let rock = |stun| lean(&at(MotionPhase::Hitstun, 0, stun));
    assert!(rock(26) < rock(13) && rock(13) < 0.);
    assert_eq!(lean(&at(MotionPhase::Hitstun, 16, 0)), 0.);
}

#[test]
fn only_the_defender_shakes_and_only_during_hitstop() {
    assert_eq!(shake(MotionPhase::Strike, 9, 1), 0.);
    assert_eq!(shake(MotionPhase::Hitstun, 0, 1), 0.);
    let hard = shake(MotionPhase::Hitstun, 12, 2);
    assert_eq!(shake(MotionPhase::Hitstun, 12, 3), -hard);
    assert!(hard > shake(MotionPhase::BlockStand, 2, 2));
    assert!(hard < 0.05, "a micro-shake, not a teleport");
}

/// A rig with one bone that slides from 0 to 1 over the length of every clip, so its position
/// reads back which fraction of the clip is on screen after the real player and blending have run.
struct Rig {
    app: App,
    bone: Entity,
    root: Entity,
}

const MANIFEST: &str = r#"{ "schema": 1, "stages": {}, "fighters": { "kestrel": {
    "rig_spec": "mixamo",
    "clip_preset_map": {
        "idle": "p:idle", "walk": "p:walk", "jump": "p:jump", "light": "p:box_01",
        "heavy": "p:front_kick_01", "special": "p:slash", "hit": "p:hit_to_body_01", "ko": "p:fall"
    },
    "files": {}
} } }"#;

impl Rig {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin, TransformPlugin))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f32(1. / 60.),
            ))
            .insert_resource(MeshyManifestResource(
                MeshyManifest::from_json_str(MANIFEST).unwrap(),
            ))
            .insert_resource(LatestRenderSnapshot(Some(RenderSnapshot {
                tick: 0,
                fx_tick: 0,
                stage_id: "stage1".into(),
                hitstop_remaining: 0,
                camera: default(),
                fighters: vec![FighterRenderState {
                    slot: 0,
                    fighter_id: "kestrel".into(),
                    skin: default(),
                    scene_x: 192,
                    scene_y: 32,
                    sim_x_raw: 0,
                    sim_y_raw: 0,
                    facing_right: true,
                    pose_key: "idle_0".into(),
                    pose_fallbacks: vec![],
                    pose_tick: 0,
                    hit_flash_blend: 0.,
                    health: 1,
                    health_cap: 1,
                    meter: 0,
                    meter_cap: 1,
                    active_move_id: String::new(),
                    motion: default(),
                }],
                projectiles: vec![],
                sparks: vec![],
                hud: default(),
                round: default(),
            })))
            .add_plugins(ArcadeRenderPlugin);

        let target = AnimationTargetId::from_name(&Name::new("bone"));
        let mut graph = AnimationGraph::new();
        let names = [
            "idle", "walk", "jump", "box_01", "front_kick_01", "slash", "hit_to_body_01", "fall",
        ];
        let clips = names.map(|name| {
            let mut clip = AnimationClip::default();
            clip.add_curve_to_target(
                target,
                AnimatableCurve::new(
                    animated_field!(Transform::translation),
                    UnevenSampleAutoCurve::new([(0., Vec3::ZERO), (2., Vec3::X)]).unwrap(),
                ),
            );
            let handle = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
            let node = graph.add_clip(handle.clone(), 1., graph.root);
            (name, handle, node)
        });
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
        let world = app.world_mut();
        let rig = world
            .spawn((
                AnimationPlayer::default(),
                AnimationGraphHandle(graph),
                fighter::Playback::for_test(0, clips),
            ))
            .id();
        let bone = world.spawn((target, AnimatedBy(rig), Transform::default())).id();
        let root = world.spawn((fighter::Fighter::for_test(0), Transform::default())).id();
        let mut rig = Self { app, bone, root };
        rig.app.update();
        rig.app.update();
        rig
    }

    /// Renders one frame of `m` and returns the bone's position.
    fn show(&mut self, pose: &str, hitstop: i32, m: MotionRenderState) -> f32 {
        *self.app.world_mut().get_mut::<Transform>(self.root).unwrap() = default();
        let mut latest = self.app.world_mut().resource_mut::<LatestRenderSnapshot>();
        let s = latest.0.as_mut().unwrap();
        s.tick += 1;
        s.hitstop_remaining = hitstop;
        let f = &mut s.fighters[0];
        f.pose_key = pose.into();
        f.pose_tick = m.tick;
        f.motion = m;
        self.app.update();
        self.app.world().get::<Transform>(self.bone).unwrap().translation.x
    }

    fn root(&self) -> Transform {
        *self.app.world().get(self.root).unwrap()
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn hitstop_freezes_the_contact_pose_and_playback_resumes_after_it() {
    let mut rig = Rig::new();
    let jab = |tick| MotionRenderState { tick, serial: 1, ..strike(4, 3, 6) };
    let contact = strike_keys("box_01", false).contact;
    for tick in 0..4 {
        assert!(rig.show("norm_lp_0", 0, jab(tick)) < contact);
    }
    for hitstop in (0..=7).rev() {
        assert_eq!(rig.show("norm_lp_1", hitstop, jab(4)), contact, "hitstop {hitstop}");
        assert_eq!(rig.root(), Transform::default(), "the attacker does not budge");
    }
    assert!(rig.show("norm_lp_1", 0, jab(5)) > contact);
}

#[test]
fn a_hit_shows_its_impact_pose_and_shakes_from_the_first_frozen_frame() {
    let mut rig = Rig::new();
    let hit = MotionRenderState { serial: 1, ..at(MotionPhase::Hitstun, 0, 16) };
    for hitstop in (1..=6).rev() {
        assert!(close(rig.show("hit_0", hitstop, hit), 0.25), "no half-blended freeze");
        assert_ne!(rig.root().translation.x, 0.);
        assert_ne!(rig.root().rotation, Quat::IDENTITY);
    }
    let next = MotionRenderState { tick: 1, remaining: 15, ..hit };
    assert!(rig.show("hit_0", 0, next) > 0.25);
    assert_eq!(rig.root().translation.x, 0.);
    // The same reaction again, as in a combo, snaps back to the impact.
    let again = MotionRenderState { serial: 2, ..hit };
    assert!(close(rig.show("hit_0", 5, again), 0.25));
}

#[test]
fn cancelling_into_the_same_clip_restarts_and_blends_it() {
    let mut rig = Rig::new();
    let k = strike_keys("front_kick_01", false);
    let first = |tick| MotionRenderState { tick, serial: 1, ..strike(5, 3, 9) };
    let second = |tick| MotionRenderState { tick, serial: 2, ..strike(6, 3, 10) };
    for tick in 0..10 {
        rig.show("norm_lk_0", 0, first(tick));
    }
    let left_at = rig.show("norm_lk_2", 0, first(10));
    assert!(left_at > k.retract);

    // Same clip and same graph node, yet it leaves the old pose gradually and starts from windup.
    let blended = rig.show("norm_lk_0", 0, second(0));
    assert!(blended < left_at && blended > k.windup, "{blended} between {left_at} and windup");
    assert!(rig.show("norm_lk_0", 0, second(1)) < blended);
    for tick in 2..6 {
        rig.show("norm_lk_0", 0, second(tick));
    }
    assert!(close(rig.show("norm_lk_1", 0, second(6)), k.contact));
}

#[test]
fn recovery_flows_into_idle_without_a_pop() {
    let mut rig = Rig::new();
    let kick = |tick| MotionRenderState { tick, serial: 1, heavy: true, ..strike(9, 4, 15) };
    let mut last = 0.;
    for tick in 0..28 {
        last = rig.show("norm_hk_0", 0, kick(tick));
    }
    let gap = last;
    for tick in 0..8 {
        let idle = MotionRenderState { serial: 2, ..at(MotionPhase::Neutral, tick, 0) };
        let shown = rig.show("idle_0", 0, idle);
        assert!(shown <= last + 0.01 && last - shown < gap * 0.25, "tick {tick}: {last} -> {shown}");
        last = shown;
    }
    assert!(last < 0.1, "fully idle after the fade");
}

#[test]
fn an_attack_out_of_a_dash_straightens_up_gradually() {
    let mut rig = Rig::new();
    for tick in 0..6 {
        let dash = MotionRenderState { serial: 1, ..at(MotionPhase::DashForward, tick, 14 - tick) };
        rig.show("walk_0", 0, dash);
    }
    let tilt = |rig: &Rig| rig.root().rotation.to_axis_angle().1;
    let dashing = tilt(&rig);
    assert!(dashing > 0.15);
    // Facing right, leaning in means tipping clockwise.
    assert!(rig.root().rotation.z < 0.);
    let jab = |tick| MotionRenderState { tick, serial: 2, ..strike(4, 3, 6) };
    rig.show("norm_lp_0", 0, jab(0));
    assert!(tilt(&rig) < dashing && tilt(&rig) > dashing * 0.3);
    for tick in 1..6 {
        rig.show("norm_lp_0", 0, jab(tick));
    }
    assert!(tilt(&rig) < 0.02);
}

#[test]
fn a_knockout_waits_for_hitstop_then_falls_on_wall_clock_time() {
    let mut rig = Rig::new();
    // The simulation stops on the final blow, so the motion's own tick never moves again.
    let ko = MotionRenderState { serial: 1, ..at(MotionPhase::Ko, 7, 0) };
    for hitstop in (1..=8).rev() {
        assert!(close(rig.show("ko_0", hitstop, ko), 0.42));
    }
    let early = rig.show("ko_0", 0, ko);
    for _ in 0..30 {
        rig.show("ko_0", 0, ko);
    }
    assert!(rig.show("ko_0", 0, ko) > early + 0.15);
    for _ in 0..90 {
        rig.show("ko_0", 0, ko);
    }
    assert!(close(rig.show("ko_0", 0, ko), 0.99), "stays down");
}

#[test]
fn a_respawned_scene_gets_its_clips_back() {
    let mut app = App::new();
    app.add_systems(Update, fighter::rebind);
    let world = app.world_mut();
    let fighter = world.spawn(fighter::ClipBundles::for_test()).id();
    let bound = world
        .spawn((
            AnimationPlayer::default(),
            fighter::Playback::for_test(0, []),
            ChildOf(fighter),
        ))
        .id();
    app.update();
    let queued = |app: &App| app.world().get::<fighter::Bundles>(fighter).is_some();
    assert!(!queued(&app), "a bound rig is left alone");

    app.world_mut().despawn(bound);
    app.update();
    assert!(!queued(&app), "nothing to bind to until the new scene is in");
    app.world_mut().spawn((AnimationPlayer::default(), ChildOf(fighter)));
    app.update();
    assert!(queued(&app));
}

/// Real rigs and clips behind the full render schedule, without a GPU.
struct Stage {
    app: App,
    builder: app_logic::RenderSnapshotBuilder,
}

impl Stage {
    /// `None` when the assets are not on this machine.
    fn new(p1: &fight_core::FighterDef, p2: &fight_core::FighterDef) -> Option<Self> {
        use bevy::{
            asset::io::AssetSourceBuilder, gltf::GltfPlugin, image::ImagePlugin, mesh::MeshPlugin,
            world_serialization::WorldSerializationPlugin,
        };
        let root = PathBuf::from(assets_meshy::DEFAULT_TRIPO3D_ASSETS_DIR);
        let manifest = MeshyManifest::load_from_path(&root.join("manifest.json")).ok()?;
        let source = root.to_string_lossy().into_owned();
        let mut app = App::new();
        app.register_asset_source("meshy", AssetSourceBuilder::platform_default(&source, None))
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
            .add_plugins(ArcadeRenderPlugin);
        app.finish();
        app.cleanup();
        let builder = app_logic::RenderSnapshotBuilder::new().with_definitions(
            app_logic::FighterDefinitionMap::keyed_by_roster_pick(&p1.id, p1, &p2.id, p2),
        );
        Some(Self { app, builder })
    }

    fn show(&mut self, snap: &fight_core::GameSnapshot) -> &RenderSnapshot {
        let render = self.builder.build(snap, "stage1", 1. / 60.);
        self.app.world_mut().resource_mut::<LatestRenderSnapshot>().0 = Some(render);
        self.app.update();
        self.app.world().resource::<LatestRenderSnapshot>().0.as_ref().unwrap()
    }

    /// Runs until both rigs have all their clips and keep them. A body's GLB is loaded a second time for its
    /// clips, and its scene respawns when that finishes.
    fn load(&mut self, snap: &fight_core::GameSnapshot) {
        let start = std::time::Instant::now();
        let mut settled = 0;
        while settled < 200 {
            self.show(snap);
            let world = self.app.world_mut();
            let bound = world.query::<&Motion>().iter(world).count() == 2
                && world.query::<&fighter::Bundles>().iter(world).count() == 0;
            settled = if bound { settled + 1 } else { 0 };
            assert!(start.elapsed().as_secs() < 120, "rigs did not load");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// World positions of P1's joints by name.
    fn joints(&mut self) -> std::collections::BTreeMap<String, Vec3> {
        let world = self.app.world_mut();
        let rig = world
            .query::<(Entity, &fighter::Playback)>()
            .iter(world)
            .find(|(_, p)| p.slot == 0)
            .unwrap()
            .0;
        world
            .query::<(&Name, &AnimatedBy, &GlobalTransform)>()
            .iter(world)
            .filter(|(_, by, _)| by.0 == rig)
            .map(|(name, _, t)| (name.as_str().replace("mixamorig:", ""), t.translation()))
            .collect()
    }
}

/// Follows hands and feet of the shipped rigs through every normal, special, super and throw.
#[test]
#[ignore = "loads every fighter's GLBs, which takes minutes in a debug build"]
fn shipped_rigs_reach_full_extension_as_their_hitboxes_go_live() {
    let root = ContentPaths::repo_root();
    for id in SHIPPED_FIGHTER_IDS {
        let def = MatchSimulationFactory::load_fighter(id, &root);
        let ids = vec![id.to_string(), id.to_string()];
        let mut snap = MatchSimulationFactory::match_snapshot(1, &def, &def, ids);
        let Some(mut stage) = Stage::new(&def, &def) else { return };
        stage.load(&snap);
        for m in &def.moves {
            let attack = |tick: i32, state: &mut fight_core::FighterState| {
                state.kind = fight_core::MovePhaseMath::attack_phase(tick, m)
                    .map(fight_core::MovePhaseMath::attack_kind)
                    .unwrap_or_default();
                state.active_move_id = if tick < fight_core::MovePhaseMath::total_frames(m) {
                    m.id.clone()
                } else {
                    String::new()
                };
                state.state_tick = tick;
            };
            let mut poses = Vec::new();
            for tick in 0..fight_core::MovePhaseMath::total_frames(m) {
                attack(tick, &mut snap.fighters[0]);
                snap.tick += 1;
                stage.show(&snap);
                poses.push(stage.joints());
            }
            snap.fighters[0] = fight_core::FighterState {
                position: snap.fighters[0].position,
                ..default()
            };
            snap.tick += 1;
            stage.show(&snap);

            let manifest = &stage.app.world().resource::<MeshyManifestResource>().0;
            let clip = &manifest.resolve_clip(id, &format!("{}_1", m.id), &[]).unwrap().clip_name;
            let height = manifest.fighter(id).unwrap().model_height_m;
            let contact = m.startup as usize;
            if clip.contains("kick") {
                let foot = |p: &std::collections::BTreeMap<String, Vec3>| p["RightFoot"];
                let (cocked, out) = (foot(&poses[0]), foot(&poses[contact]));
                assert!(out.y > height * 0.3, "{id} {} foot at {}", m.id, out.y);
                assert!(out.x > poses[contact]["Hips"].x, "{id} {} kicks forward", m.id);
                assert!(out.y > cocked.y + height * 0.2, "{id} {} lifts in startup", m.id);
            } else {
                let reach = |p: &std::collections::BTreeMap<String, Vec3>| {
                    p["LeftHand"].x.max(p["RightHand"].x) - p["Hips"].x
                };
                let peak = poses.iter().map(reach).fold(0., f32::max);
                let out = reach(&poses[contact]);
                assert!(out > peak * 0.95, "{id} {} reaches {out} of {peak}", m.id);
                assert!(out > height * 0.25, "{id} {} reaches only {out}", m.id);
                assert!(reach(&poses[contact - 1]) < out, "{id} {} peaks early", m.id);
            }
        }
    }
}
