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

    // Check the node actually playing, including the GLB handle. A manifest
    // mapping alone can still leave the player sampling its idle fallback.
    fn playing_clip(&mut self, slot: usize, id: &str, move_id: &str) -> String {
        use bevy::animation::graph::AnimationNodeType;
        let world = self.app.world_mut();
        let mut players =
            world.query::<(&fighter::Playback, &AnimationPlayer, &AnimationGraphHandle, &Motion)>();
        let (_, player, graph, motion) = players
            .iter(world)
            .find(|(p, ..)| usize::from(p.slot) == slot)
            .unwrap_or_else(|| panic!("{id} slot {slot}: rig unbound"));
        let graph = world.resource::<Assets<AnimationGraph>>().get(&graph.0).unwrap();
        let (node, _) = player
            .playing_animations()
            .next()
            .unwrap_or_else(|| panic!("{id} {move_id}: no playing animation"));
        let AnimationNodeType::Clip(handle) = &graph.get(*node).unwrap().node_type else {
            panic!("{id} {move_id}: expected a clip node");
        };
        let render = world.resource::<LatestRenderSnapshot>().0.as_ref().unwrap();
        let f = &render.fighters[slot];
        assert_eq!(motion.serial, f.motion.serial);
        assert_eq!(motion.phase, f.motion.phase);
        assert_eq!(motion.ticks, f.motion.tick as f32);
        assert_eq!(f.fighter_id, id);
        assert_eq!(f.active_move_id, move_id);
        let manifest = &world.resource::<MeshyManifestResource>().0;
        let mapping = manifest
            .resolve_clip(id, &f.pose_key, &f.pose_fallbacks)
            .unwrap_or_else(|| panic!("{id} {move_id}: unresolved pose {}", f.pose_key));
        let name = &mapping.clip_name;
        let idle = manifest.resolve_clip(id, "idle_0", &[]).unwrap();
        if !move_id.is_empty() || f.motion.phase == MotionPhase::Hitstun {
            assert_ne!(name, &idle.clip_name, "{id} {move_id}: fell back to idle");
        }
        assert!(world.resource::<Assets<AnimationClip>>().get(handle).is_some());
        assert!(
            world
                .resource::<Assets<Gltf>>()
                .iter()
                .any(|(_, gltf)| { gltf.named_animations.get(name.as_str()) == Some(handle) }),
            "{id} {move_id}: player did not resolve {name}"
        );
        name.clone()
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
    let mut unverified = 0;
    let (mut fighters, mut moves, mut clips) = (0, 0, 0);
    for id in SHIPPED_FIGHTER_IDS {
        let def = MatchSimulationFactory::load_fighter(id, &root);
        assert_eq!(def.id, id, "loaded the wrong fighter");
        assert!(!def.moves.is_empty(), "{id} has no moves");
        let ids = vec![id.to_string(), id.to_string()];
        let mut snap = MatchSimulationFactory::match_snapshot(1, &def, &def, ids);
        let mut stage = Stage::new(&def, &def).unwrap_or_else(|| {
            panic!(
                "missing or unreadable rig manifest: {}/manifest.json",
                assets_meshy::DEFAULT_TRIPO3D_ASSETS_DIR
            )
        });
        let manifest = &stage.app.world().resource::<MeshyManifestResource>().0;
        let entry = manifest.fighter(id).unwrap_or_else(|| panic!("missing rig for {id}"));
        assert_eq!(entry.fighter_id, id);
        let height = entry.model_height_m;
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
            let mut resolved = None;
            let mut poses = Vec::new();
            for tick in 0..fight_core::MovePhaseMath::total_frames(m) {
                attack(tick, &mut snap.fighters[0]);
                snap.tick += 1;
                stage.show(&snap);
                if tick == m.startup {
                    resolved = Some(stage.playing_clip(0, id, &m.id));
                }
                poses.push(stage.joints());
            }
            snap.fighters[0] =
                fight_core::FighterState { position: snap.fighters[0].position, ..default() };
            snap.tick += 1;
            stage.show(&snap);

            let clip = resolved.expect("move never reached contact");
            clips += 1;
            let contact = m.startup as usize;
            let joint = |tick: usize, name: &str| {
                *poses[tick].get(name).unwrap_or_else(|| {
                    panic!("{id} {} tick {tick}: missing joint {name}", m.id)
                })
            };
            let left = joint(contact, "LeftFoot");
            let right = joint(contact, "RightFoot");
            let (support, other) = if left.y <= right.y {
                ("LeftFoot", "RightFoot")
            } else {
                ("RightFoot", "LeftFoot")
            };
            // Look two ticks either side of contact, including startup and recovery
            // for one-frame attacks. Keep only contiguous samples of the lower foot.
            // Allow for ankle height above the floor and small vertical motion.
            // These bands classify support only, never pass/fail the rig.
            let contact_y = joint(contact, support).y;
            let grounded = |tick| {
                let y = joint(tick, support).y;
                y <= joint(tick, other).y
                    && y.abs() <= height * 0.2
                    && (y - contact_y).abs() <= height * 0.025
            };
            let mut start = contact;
            let mut end = contact + 1;
            if grounded(contact) {
                while start > contact.saturating_sub(2) && grounded(start - 1) {
                    start -= 1;
                }
                while end < poses.len().min(contact + 3) && grounded(end) {
                    end += 1;
                }
            }
            let mut wp8_drift: Option<f32> = None;
            if end - start >= 2 {
                let xs = (start..end).map(|tick| joint(tick, support).x);
                let excursion = xs.clone().fold(f32::NEG_INFINITY, f32::max)
                    - xs.fold(f32::INFINITY, f32::min);
                wp8_drift = Some(excursion * WP6_PX_PER_METER);
                println!(
                    "{id} {} {clip}: {support} planted ticks {start}..{end} (end exclusive), world-X peak-to-peak {excursion:.5} m",
                    m.id
                );
            } else {
                unverified += 1;
                println!("{id} {} {clip}: stance-foot unverified at tick {contact}", m.id);
            }
            println!(
                "{id} {} contact feet L/R {left:?} {right:?}, hands L/R {:?} {:?}",
                m.id,
                joint(contact, "LeftHand"),
                joint(contact, "RightHand")
            );
            wp6_verify_shipped_rig_boxes(&def, m, &poses, snap.fighters[0].position, moves == 0);
            let checked = wp8_verify_actual_move_boxes(&def, m, &poses, snap.fighters[0].position);
            assert!(checked > 0, "{id} {}: all 83 moves must have verified shipped hurtboxes", m.id);
            let drift_px = wp8_drift.unwrap_or_else(|| panic!("{id} {}: support foot unverified", m.id));
            assert!(drift_px <= 2.0, "{id} {}: support-foot drift {drift_px:.4} px exceeds 2.0 px", m.id);
            if std::env::var_os("WP8_RIG_EVIDENCE").is_some() {
                println!(
                    "WP8RIG {{\"fighter\":{id:?},\"move\":{:?},\"clip\":{clip:?},\"clipContactTick\":{contact},\"supportFoot\":{support:?},\"supportFootDriftPx\":{},\"shippedBoxTicksChecked\":{checked}}}",
                    m.id,
                    wp8_drift.map_or_else(|| "null".to_string(), |v| format!("{v:.4}"))
                );
            }
            if std::env::var_os("WP8_RIG_DUMP").is_some() {
                let anchor = snap.fighters[0].position;
                for (tick, pose) in poses.iter().enumerate() {
                    let local = wp8_collect_local_joints(pose, anchor, true);
                    println!(
                        "WP8MOVE {{\"fighter\":{id:?}, \"move\":{:?}, \"clip\":{clip:?}, \"tick\":{tick}, \"joints\":{}}}",
                        m.id,
                        wp8_joints_json(&local)
                    );
                }
            }
            if clip.contains("kick") {
                let (cocked, out) = (joint(0, "RightFoot"), right);
                assert!(out.y > height * 0.3, "{id} {} foot at {}", m.id, out.y);
                assert!(out.x > joint(contact, "Hips").x, "{id} {} kicks forward", m.id);
                assert!(out.y > cocked.y + height * 0.2, "{id} {} lifts in startup", m.id);
            } else {
                let reach = |tick| {
                    joint(tick, "LeftHand").x.max(joint(tick, "RightHand").x)
                        - joint(tick, "Hips").x
                };
                let peak = (0..poses.len()).map(reach).fold(0., f32::max);
                let out = reach(contact);
                assert!(out > peak * 0.95, "{id} {} reaches {out} of {peak}", m.id);
                assert!(out > height * 0.25, "{id} {} reaches only {out}", m.id);
                assert!(reach(contact - 1) < out, "{id} {} peaks early", m.id);
            }
            moves += 1;
        }
        // Exercise the same mounted players with a real jab-to-kick cancel.
        use fight_core::{Button, Fixed, InputFrame};
        for facing_right in [true, false] {
            let (mut sim, _) =
                MatchSimulationFactory::make(id, &def, id, &def, "stage1", &root).unwrap();
            let mut live =
                MatchSimulationFactory::match_snapshot(1, &def, &def, vec![id.into(), id.into()]);
            let x = if facing_right { -22 } else { 22 };
            for (f, pos) in live.fighters.iter_mut().zip([x, -x]) {
                f.position.x = Fixed::from_pixels(pos);
                f.facing_right = pos < 0;
            }
            let mut frozen = None;
            let mut cancelled = false;
            for tick in 0..40 {
                let mut inputs = [InputFrame::default(); 2];
                inputs[0].set(Button::LightPunch, tick == 0);
                inputs[0].set(Button::LightKick, tick % 2 == 1);
                sim.step(&inputs, &mut live);
                let mut present = || {
                    let render = stage.show(&live);
                    assert_eq!(render.fighters[0].facing_right, facing_right);
                    let motions = [render.fighters[0].motion, render.fighters[1].motion];
                    let playing = [0, 1].map(|slot| {
                        stage.playing_clip(slot, id, &live.fighters[slot].active_move_id)
                    });
                    (motions, playing)
                };
                let first = present();
                assert_eq!(first, present(), "{id} duplicate tick {tick}");
                let (motions, _) = first;
                if live.rules.hitstop_remaining > 0 {
                    assert_eq!(motions[1].phase, MotionPhase::Hitstun);
                    if let Some(previous) = frozen.replace(motions) {
                        assert_eq!(previous, motions, "{id} hitstop tick {tick}");
                    }
                }
                let attacker = &live.fighters[0];
                if attacker.active_move_id.ends_with("norm_lk") {
                    assert_eq!((motions[0].phase, motions[0].tick), (MotionPhase::Strike, 0));
                    assert_ne!(motions[0].serial, frozen.expect("jab hitstop")[0].serial);
                    cancelled = true;
                    break;
                }
                assert!(
                    attacker.active_move_id.ends_with("norm_lp"),
                    "{id} lost jab before cancel"
                );
            }
            assert!(cancelled, "{id} facing right={facing_right}: no cancel");
        }
        wp8_measure_states(&mut stage, id, &def);
        wp5_measure_shipped_rig_travel(&mut stage, id, &def, height);
        fighters += 1;
    }
    println!("fighters checked: {fighters}, moves checked: {moves}, clips resolved: {clips}, stance-foot unverified: {unverified}");
    assert_eq!(moves, 83, "expected all 83 shipped moves");
    assert_eq!(unverified, 0, "all 83 moves must have verified support-foot intervals");
    assert_eq!(fighters, 8);
    assert_eq!(moves, 83);
    assert_eq!(clips, moves);
}

#[test]
fn backdash_stride_and_hop_end_at_the_last_moving_sample_from_real_builder_output() {
    wp5_check_backdash_valid_fallback_and_pinned(None);
    use fight_core::{Direction, Fixed, GameSnapshot, InputFrame, Simulation};

    let setup = || {
        let root = ContentPaths::repo_root();
        let def = MatchSimulationFactory::load_fighter("kestrel", &root);
        let id = def.id.as_str();
        let (sim, _) = MatchSimulationFactory::make(id, &def, id, &def, "stage1", &root).unwrap();
        let mut snap = MatchSimulationFactory::match_snapshot(
            1,
            &def,
            &def,
            vec![id.to_string(), id.to_string()],
        );
        snap.fighters[0].position.x = Fixed::from_pixels(40);
        snap.fighters[1].position.x = Fixed::from_pixels(140);
        let builder = app_logic::RenderSnapshotBuilder::new().with_definitions(
            app_logic::FighterDefinitionMap::keyed_by_roster_pick(id, &def, id, &def),
        );
        (sim, snap, builder)
    };

    let step_p1 = |sim: &mut Simulation,
                   snap: &mut GameSnapshot,
                   builder: &mut app_logic::RenderSnapshotBuilder,
                   stick: Direction| {
        let inputs = [InputFrame::new(stick, 0), InputFrame::new(Direction::Neutral, 0)];
        sim.step(&inputs, snap);
        builder.build(snap, "stage1", 1. / 60.)
    };

    // Run 1: full backdash in open space from real MatchSimulationFactory + RenderSnapshotBuilder output.
    let (mut sim, mut snap, mut builder) = setup();
    step_p1(&mut sim, &mut snap, &mut builder, Direction::Left);
    step_p1(&mut sim, &mut snap, &mut builder, Direction::Neutral);
    let mut render = step_p1(&mut sim, &mut snap, &mut builder, Direction::Left);
    assert_eq!(render.fighters[0].motion.phase, MotionPhase::DashBack);

    let mut samples = Vec::new();
    let mut after_dash = None;
    for _ in 0..64 {
        let p1 = &render.fighters[0];
        if p1.motion.phase != MotionPhase::DashBack {
            after_dash = Some(p1.motion);
            break;
        }
        samples.push((p1.motion, p1.sim_x_raw, fraction("walk", &p1.motion), hop(&p1.motion)));
        render = step_p1(&mut sim, &mut snap, &mut builder, Direction::Neutral);
    }

    let n = samples[0].0.tick + samples[0].0.remaining;
    let l = n - 5;
    let kestrel = MatchSimulationFactory::load_fighter("kestrel", &ContentPaths::repo_root());
    assert_eq!(n, kestrel.movement.dash_back_pct.len() as i32);
    assert_eq!(n, 14, "Kestrel ships the Quick backdash");
    assert_eq!(l, 9);
    assert_eq!(samples.len(), n as usize);
    for (i, (m, ..)) in samples.iter().enumerate() {
        assert_eq!(m.tick, i as i32);
        assert_eq!(m.tick + m.remaining, n);
    }

    let (_, prev_x, frac_before, hop_before) = samples[(l - 1) as usize];
    assert!(frac_before > 0.11, "tick {} fraction: {frac_before}", l - 1);
    assert!(hop_before > 0., "tick {} hop: {hop_before}", l - 1);

    let (_, x_at_l, frac_at_l, hop_at_l) = samples[l as usize];
    assert_ne!(x_at_l, prev_x, "tick {l} must still move");
    assert_eq!(frac_at_l, 0.11, "tick {l} fraction");
    assert_eq!(hop_at_l, 0.0, "tick {l} hop");

    for t in (l + 1)..=(l + 4) {
        let (_, x_prev, ..) = samples[(t - 1) as usize];
        let (_, x, frac, h) = samples[t as usize];
        assert_eq!(x, x_prev, "tick {t} should stay still");
        assert_eq!(frac, 0.11, "tick {t} fraction");
        assert_eq!(h, 0.0, "tick {t} hop");
    }

    let after_dash = after_dash.expect("backdash must end after tick N-1");
    assert_ne!(after_dash.phase, MotionPhase::DashBack);

    // Run 2: freeze with hitstop at tick L - 1, then verify resume still ends at tick L.
    let (mut sim, mut snap, mut builder) = setup();
    step_p1(&mut sim, &mut snap, &mut builder, Direction::Left);
    step_p1(&mut sim, &mut snap, &mut builder, Direction::Neutral);
    let mut cur = step_p1(&mut sim, &mut snap, &mut builder, Direction::Left);
    assert_eq!(cur.fighters[0].motion.phase, MotionPhase::DashBack);
    while cur.fighters[0].motion.tick < l - 1 {
        cur = step_p1(&mut sim, &mut snap, &mut builder, Direction::Neutral);
        assert_eq!(cur.fighters[0].motion.phase, MotionPhase::DashBack);
    }

    let frozen_motion = cur.fighters[0].motion;
    assert_eq!(frozen_motion.tick, l - 1);
    let frozen_x = cur.fighters[0].sim_x_raw;
    let frozen_frac = fraction("walk", &frozen_motion);
    let frozen_hop = hop(&frozen_motion);
    assert!(frozen_frac > 0.11);
    assert!(frozen_hop > 0.);

    snap.rules.hitstop_remaining = 3;
    for freeze_step in 0..3 {
        let frozen = step_p1(&mut sim, &mut snap, &mut builder, Direction::Neutral);
        let m = frozen.fighters[0].motion;
        assert_eq!(m.phase, MotionPhase::DashBack, "freeze step {freeze_step}");
        assert_eq!(m.tick, frozen_motion.tick, "freeze step {freeze_step}");
        assert_eq!(m.remaining, frozen_motion.remaining, "freeze step {freeze_step}");
        assert_eq!(frozen.fighters[0].sim_x_raw, frozen_x, "freeze step {freeze_step}");
        assert_eq!(fraction("walk", &m), frozen_frac, "freeze step {freeze_step}");
        assert_eq!(hop(&m), frozen_hop, "freeze step {freeze_step}");
    }
    assert_eq!(snap.rules.hitstop_remaining, 0);

    let at_l = step_p1(&mut sim, &mut snap, &mut builder, Direction::Neutral);
    let m_at_l = at_l.fighters[0].motion;
    assert_eq!(m_at_l.phase, MotionPhase::DashBack);
    assert_eq!(m_at_l.tick, l);
    assert_eq!(m_at_l.tick + m_at_l.remaining, n);
    assert_ne!(at_l.fighters[0].sim_x_raw, frozen_x);
    assert_eq!(fraction("walk", &m_at_l), 0.11);
    assert_eq!(hop(&m_at_l), 0.0);

    let mut last_x = at_l.fighters[0].sim_x_raw;
    for t in (l + 1)..=(l + 4) {
        let post = step_p1(&mut sim, &mut snap, &mut builder, Direction::Neutral);
        let m = post.fighters[0].motion;
        assert_eq!(m.phase, MotionPhase::DashBack);
        assert_eq!(m.tick, t);
        assert_eq!(m.tick + m.remaining, n);
        assert_eq!(post.fighters[0].sim_x_raw, last_x);
        assert_eq!(fraction("walk", &m), 0.11);
        assert_eq!(hop(&m), 0.0);
        last_x = post.fighters[0].sim_x_raw;
    }

    let after = step_p1(&mut sim, &mut snap, &mut builder, Direction::Neutral);
    assert_ne!(after.fighters[0].motion.phase, MotionPhase::DashBack);
}

/// Jump apex pose: the airborne jump clip reads the launch speed from launch_speed_raw.
/// Zero means the legacy 3584. The apex (rise_speed == 0) shows 0.55 either way.
#[test]
fn jump_apex_pose_uses_launch_speed_and_keeps_the_legacy_default() {
    let apex = |launch_speed_raw, rise_speed| {
        let m = MotionRenderState {
            rise_speed,
            launch_speed_raw,
            ..at(MotionPhase::Airborne, 10, 0)
        };
        fraction("jump", &m)
    };
    assert_eq!(apex(0, 0), 0.55);
    assert_eq!(apex(3584, 0), 0.55);
    assert_eq!(apex(4608, 0), 0.55);
    for rise in [-3584, -1792, -512, 512, 1792, 3584] {
        assert_eq!(apex(0, rise), apex(3584, rise), "rise {rise}");
    }
    assert!((apex(0, 3584) - 0.48).abs() < 1e-6);
    assert!((apex(0, -3584) - 0.62).abs() < 1e-6);
    assert!((apex(4608, 2304) - apex(0, 1792)).abs() < 1e-6);
    assert!(apex(4608, 3584) > apex(0, 3584), "a faster launch keeps the rising pose longer");
    assert!(apex(4608, 1024) < 0.55 && apex(4608, -1024) > 0.55);
}

/// Backdash endpoint for non-legacy lengths, from real builder output in open space.
#[test]
fn custom_length_backdash_stride_and_hop_end_at_the_last_moving_sample() {
    for len in [14usize, 18, 32] {
        wp5_check_backdash_valid_fallback_and_pinned(Some(len));
    }
    use fight_core::{Direction, Fixed, GameSnapshot, InputFrame, Simulation};

    for len in [14usize, 18, 32] {
        let root = ContentPaths::repo_root();
        let mut def = MatchSimulationFactory::load_fighter("kestrel", &root);
        let mut curve = vec![50; len];
        curve[1] = 100;
        curve[len - 5] = 10;
        for sample in &mut curve[len - 4..] {
            *sample = 0;
        }
        def.movement.dash_back_pct = curve;
        let id = def.id.clone();
        let (mut sim, _) =
            MatchSimulationFactory::make(&id, &def, &id, &def, "stage1", &root).unwrap();
        let mut snap = MatchSimulationFactory::match_snapshot(
            1,
            &def,
            &def,
            vec![id.clone(), id.clone()],
        );
        snap.fighters[0].position.x = Fixed::from_pixels(40);
        snap.fighters[1].position.x = Fixed::from_pixels(140);
        let mut builder = app_logic::RenderSnapshotBuilder::new().with_definitions(
            app_logic::FighterDefinitionMap::keyed_by_roster_pick(&id, &def, &id, &def),
        );
        let step = |sim: &mut Simulation,
                    snap: &mut GameSnapshot,
                    builder: &mut app_logic::RenderSnapshotBuilder,
                    stick: Direction| {
            let inputs = [InputFrame::new(stick, 0), InputFrame::new(Direction::Neutral, 0)];
            sim.step(&inputs, snap);
            builder.build(snap, "stage1", 1. / 60.)
        };
        step(&mut sim, &mut snap, &mut builder, Direction::Left);
        step(&mut sim, &mut snap, &mut builder, Direction::Neutral);
        let mut render = step(&mut sim, &mut snap, &mut builder, Direction::Left);
        assert_eq!(render.fighters[0].motion.phase, MotionPhase::DashBack, "len {len}");

        let mut samples = Vec::new();
        for _ in 0..64 {
            let p1 = &render.fighters[0];
            if p1.motion.phase != MotionPhase::DashBack {
                break;
            }
            samples.push((p1.motion, p1.sim_x_raw, fraction("walk", &p1.motion), hop(&p1.motion)));
            render = step(&mut sim, &mut snap, &mut builder, Direction::Neutral);
        }
        let n = samples[0].0.tick + samples[0].0.remaining;
        let l = n - 5;
        assert_eq!(n as usize, len);
        assert_eq!(samples.len(), len, "len {len}");
        for (i, (m, ..)) in samples.iter().enumerate() {
            assert_eq!(m.tick, i as i32, "len {len}");
            assert_eq!(m.tick + m.remaining, n, "len {len}");
        }
        let (_, prev_x, frac_before, hop_before) = samples[(l - 1) as usize];
        assert!(frac_before > 0.11, "len {len} tick {} fraction {frac_before}", l - 1);
        assert!(hop_before > 0., "len {len} tick {} hop {hop_before}", l - 1);
        let (_, x_at_l, frac_at_l, hop_at_l) = samples[l as usize];
        assert_ne!(x_at_l, prev_x, "len {len} tick {l} must still move");
        assert_eq!(frac_at_l, 0.11, "len {len} tick {l} fraction");
        assert_eq!(hop_at_l, 0.0, "len {len} tick {l} hop");
        for t in (l + 1)..=(l + 4) {
            let (_, x_prev, ..) = samples[(t - 1) as usize];
            let (_, x, frac, h) = samples[t as usize];
            assert_eq!(x, x_prev, "len {len} tick {t} should stay still");
            assert_eq!(frac, 0.11, "len {len} tick {t} fraction");
            assert_eq!(h, 0.0, "len {len} tick {t} hop");
        }
        assert_ne!(render.fighters[0].motion.phase, MotionPhase::DashBack, "len {len} exit at N");
    }
}
#[test]
fn wp4_launch_wall_hold_impact_and_falling_speed_preserve_legacy() {
    // 1. Wall hold keeps a fixed impact clip across ticks and countdown values.
    for (hold, tick, rise) in [(4, 0, 0), (3, 3, -512), (2, 7, 1024), (1, 12, 0)] {
        let m = MotionRenderState {
            phase: MotionPhase::Hitstun,
            tick,
            remaining: 10,
            rise_speed: rise,
            wall_hold_left: hold,
            launch_active: true,
            ..default()
        };
        assert_eq!(clip_fraction("hit_to_body_01", &m, tick as f32), Some(0.32));
        assert_eq!(clip_fraction("fall", &m, tick as f32), Some(0.42));
        assert_eq!(clip_fraction("jump", &m, tick as f32), Some(0.55));
        assert_eq!(clip_fraction("idle", &m, tick as f32), None);
    }

    // 2. Subsequent falling pose uses actual vertical speed rather than elapsed tick.
    let launched = |tick: i32, rise_speed: i32| MotionRenderState {
        phase: MotionPhase::Hitstun,
        tick,
        remaining: 10,
        rise_speed,
        wall_hold_left: 0,
        launch_active: true,
        ..default()
    };
    let rising = launched(2, 1536);
    assert_eq!(fraction("hit_to_body_01", &rising), 0.32);
    assert_eq!(fraction("fall", &rising), 0.42);
    assert!(fraction("jump", &rising) < 0.55);

    let slow_fall = launched(3, -512);
    let mid_fall = launched(3, -2048);
    let mid_fall_later = launched(14, -2048);
    let max_fall = launched(3, -4096);

    for clip in ["hit_to_body_01", "fall", "jump"] {
        let s = fraction(clip, &slow_fall);
        let m = fraction(clip, &mid_fall);
        let m2 = fraction(clip, &mid_fall_later);
        let x = fraction(clip, &max_fall);
        assert_eq!(m, m2, "{clip} depends on vertical speed, not tick");
        assert!(s < m && m < x, "{clip}: expected {s} < {m} < {x}");
    }
    assert!((fraction("hit_to_body_01", &max_fall) - 0.60).abs() < 1e-6);
    assert!((fraction("fall", &max_fall) - 0.60).abs() < 1e-6);

    // 3. Legacy non-launch behavior is unchanged.
    let leg0 = at(MotionPhase::Hitstun, 0, 14);
    let leg4 = at(MotionPhase::Hitstun, 4, 10);
    let leg10 = at(MotionPhase::Hitstun, 10, 4);
    let leg10_vy = MotionRenderState { rise_speed: -2048, ..leg10 };
    assert!((fraction("hit_to_body_01", &leg0) - 0.25).abs() < 1e-6);
    assert!((fraction("hit_to_body_01", &leg4) - 0.32).abs() < 1e-6);
    assert_eq!(fraction("hit_to_body_01", &leg10), fraction("hit_to_body_01", &leg10_vy));
    assert!(fraction("hit_to_body_01", &leg10) > 0.60);

    let air = MotionRenderState {
        phase: MotionPhase::Airborne,
        rise_speed: 1792,
        ..default()
    };
    let expected_air = 0.55 - 0.07 * (1792.0 / LAUNCH_SPEED);
    assert!((fraction("jump", &air) - expected_air).abs() < 1e-6);
}

fn wp5_check_backdash_valid_fallback_and_pinned(custom: Option<usize>) {
    use fight_core::{Direction, FighterConstants, Fixed, InputFrame};
    for dir in [1_i32, -1] {
        // 0 = valid open space, 1 = fallback after a skipped tick, 2 = pinned by a wall.
        for mode in 0..3 {
            let root = ContentPaths::repo_root();
            let mut def = MatchSimulationFactory::load_fighter("kestrel", &root);
            if let Some(len) = custom {
                let mut curve = vec![50; len];
                curve[1] = 100;
                curve[len - 5] = 10;
                for sample in &mut curve[len - 4..] {
                    *sample = 0;
                }
                def.movement.dash_back_pct = curve;
            }
            let id = def.id.clone();
            let (mut sim, _) =
                MatchSimulationFactory::make(&id, &def, &id, &def, "stage1", &root).unwrap();
            let mut snap = MatchSimulationFactory::match_snapshot(
                1, &def, &def, vec![id.clone(), id.clone()],
            );
            let (left, right) = fight_core::StageBoundsLoader::play_bounds("stage1", &root).unwrap();
            let x = if mode == 2 {
                if dir > 0 { left + 28 } else { right - 28 }
            } else {
                0
            };
            snap.fighters[0].position.x = Fixed::from_pixels(x);
            snap.fighters[1].position.x = Fixed::from_pixels(x + dir * 100);
            snap.fighters[0].facing_right = dir > 0;
            snap.fighters[1].facing_right = dir < 0;
            let mut builder = app_logic::RenderSnapshotBuilder::new().with_definitions(
                app_logic::FighterDefinitionMap::keyed_by_roster_pick(&id, &def, &id, &def),
            );
            builder.build(&snap, "stage1", 1. / 60.);
            snap.fighters[0].buffered_move_id = FighterConstants::BUILTIN_DASH_BACK_COMMAND.into();
            snap.fighters[0].buffer_ticks = 2;
            let n = fight_core::GroundMotion::dash_ticks(fight_core::FighterStateKind::DashBack, &def);
            let l = n - 5;
            let mut previous: Option<(MotionRenderState, i32, f32)> = None;
            for tick in 0..n {
                sim.step(
                    &[InputFrame::new(Direction::Neutral, 0), InputFrame::new(Direction::Neutral, 0)],
                    &mut snap,
                );
                if mode == 1 && tick == 0 {
                    continue;
                }
                let r = builder.build(&snap, "stage1", 1. / 60.);
                let f = &r.fighters[0];
                let m = f.motion;
                let case = format!("dir {dir}, mode {mode}, n {n}, tick {tick}");
                assert_eq!(m.phase, MotionPhase::DashBack, "{case}");
                assert_eq!(m.tick, tick, "{case}");
                assert_eq!(m.travel_valid, mode != 1, "{case}");
                let fr = fraction("walk", &m);
                if mode == 1 {
                    let legacy = MotionRenderState { travel_valid: false, ..m };
                    let p = if tick >= l { 1. } else { tick as f32 / l as f32 };
                    let expected = if p >= 1. { 0.11 } else { lerp(0.37, 0.11, ease_out(p)) };
                    assert!(close(fraction("walk", &legacy), expected), "{case}");
                }
                if tick < l {
                    assert!(hop(&m) > 0. || tick == 0, "{case}");
                } else {
                    assert_eq!(hop(&m), 0., "{case}");
                }
                if mode != 2 && tick >= l {
                    assert_eq!(fr, 0.11, "{case}");
                }
                if let Some((pm, px, pf)) = previous {
                    if px == f.sim_x_raw && mode != 1 {
                        assert_eq!(m.travel_raw, pm.travel_raw, "{case}");
                        assert_eq!(fr, pf, "{case}: stationary stride must hold");
                    }
                }
                previous = Some((m, f.sim_x_raw, fr));
            }
            if mode == 2 {
                let (m, _, fr) = previous.unwrap();
                assert!(m.travel_raw > 0 && m.travel_raw < m.travel_target_raw);
                assert!(fr > 0.11 && fr < 0.37, "pinned stride holds partial progress: {fr}");
            }
        }
    }
}

#[test]
fn wp5_travel_late_bundle_binding_uses_accumulated_travel() {
    let mut app = App::new();
    let manifest = MeshyManifest::from_json_str(MANIFEST).unwrap();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin, TransformPlugin))
        .init_asset::<Gltf>()
        .init_asset::<AnimationGraph>()
        .insert_resource(MeshyManifestResource(manifest))
        .insert_resource(LatestRenderSnapshot(None))
        .add_systems(
            PostUpdate,
            (fighter::bind, motion::advance, fighter::sample).chain(),
        );

    let clip = |app: &mut App| {
        let mut clip = AnimationClip::default();
        clip.add_curve_to_target(
            AnimationTargetId::from_name(&Name::new("bone")),
            AnimatableCurve::new(
                animated_field!(Transform::translation),
                UnevenSampleAutoCurve::new([(0., Vec3::ZERO), (2., Vec3::X)]).unwrap(),
            ),
        );
        app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip)
    };
    let idle = clip(&mut app);
    let walk = clip(&mut app);
    let gltf = |name: &str, h: Handle<AnimationClip>| Gltf {
        scenes: vec![],
        named_scenes: default(),
        meshes: vec![],
        named_meshes: default(),
        materials: vec![],
        named_materials: default(),
        nodes: vec![],
        named_nodes: default(),
        skins: vec![],
        named_skins: default(),
        default_scene: None,
        animations: vec![h.clone()],
        named_animations: [(name.into(), h)].into_iter().collect(),
        source: None,
    };
    let first = app.world_mut().resource_mut::<Assets<Gltf>>().add(gltf("idle", idle));
    let late = app.world_mut().resource_mut::<Assets<Gltf>>().reserve_handle();

    let root = ContentPaths::repo_root();
    let def = MatchSimulationFactory::load_fighter("kestrel", &root);
    let (mut sim, _) =
        MatchSimulationFactory::make("kestrel", &def, "kestrel", &def, "stage1", &root).unwrap();
    let mut snap = MatchSimulationFactory::match_snapshot(
        1, &def, &def, vec!["kestrel".into(), "kestrel".into()],
    );
    let mut builder = app_logic::RenderSnapshotBuilder::new().with_definitions(
        app_logic::FighterDefinitionMap::keyed_by_roster_pick("kestrel", &def, "kestrel", &def),
    );
    builder.build(&snap, "stage1", 1. / 60.);

    let mut rig = fighter::Fighter::for_test(0);
    rig.id = "kestrel".into();
    let entity = app
        .world_mut()
        .spawn((
            rig,
            Transform::default(),
            fighter::Bundles(vec![("first.glb".into(), first), ("late.glb".into(), late.clone())]),
        ))
        .id();
    let player = app
        .world_mut()
        .spawn((AnimationPlayer::default(), ChildOf(entity)))
        .id();

    let mut last = None;
    for _ in 0..5 {
        sim.step(
            &[
                fight_core::InputFrame::new(fight_core::Direction::Right, 0),
                fight_core::InputFrame::new(fight_core::Direction::Neutral, 0),
            ],
            &mut snap,
        );
        let r = builder.build(&snap, "stage1", 1. / 60.);
        app.world_mut().resource_mut::<LatestRenderSnapshot>().0 = Some(r.clone());
        app.update();
        last = Some(r);
    }
    let r = last.unwrap();
    assert!(r.fighters[0].motion.travel_valid);
    assert!(r.fighters[0].motion.travel_raw > 0);
    assert_eq!(
        app.world().get::<fighter::Playback>(player).unwrap().clips.len(),
        1,
        "only the first bundle is bound initially"
    );

    app.world_mut()
        .resource_mut::<Assets<Gltf>>()
        .insert(late.id(), gltf("walk", walk.clone()))
        .unwrap();
    app.update();
    let world = app.world();
    let playback = world.get::<fighter::Playback>(player).unwrap();
    assert_eq!(playback.clips.len(), 2);
    assert!(world.get::<fighter::Bundles>(entity).is_none());
    let p = world.get::<AnimationPlayer>(player).unwrap();
    let (node, active) = p.playing_animations().next().unwrap();
    let bound = playback.clips.iter().find(|c| c.node == *node).unwrap();
    assert_eq!(bound.name, "walk");
    let expected = calibrated_clip_fraction(
        "kestrel",
        "walk",
        &r.fighters[0].motion,
        r.fighters[0].motion.tick as f32,
    )
    .unwrap();
    assert!(close(active.seek_time() / 2., expected));
    assert!(active.is_paused());
}

#[test]
fn wp5_travel_lunge_blends_startup_and_contacts_on_first_active_tick() {
    let target = 1000;
    for tick in 0..6 {
        let m = MotionRenderState {
            tick,
            travel_raw: 1000,
            travel_target_raw: target,
            travel_valid: true,
            ..strike(6, 3, 6)
        };
        let expected = (0.5 * (tick as f32 / 6.).powi(2) + 0.5).min(0.95);
        let k = strike_keys("box_01", false);
        assert!(close(fraction("box_01", &m), lerp(k.windup, k.contact, expected)));
        assert!(fraction("box_01", &m) < k.contact);
        assert!(close(strike_extension(&m).unwrap(), expected));

        // Unsupported clips, zero targets and invalid travel keep legacy timing.
        let legacy = MotionRenderState { travel_valid: false, ..m };
        let zero = MotionRenderState { travel_target_raw: 0, ..m };
        assert_eq!(fraction("box_01", &zero), fraction("box_01", &legacy));
        let u = strike_keys("unknown_clip", false);
        assert!(close(fraction("unknown_clip", &m), lerp(u.windup, u.contact, snap(&m))));
        let t = strike_keys("Over_Shoulder_Throw", false);
        assert!(close(
            fraction("Over_Shoulder_Throw", &m),
            lerp(t.windup, t.contact, snap(&m))
        ));
    }
    for clip in TRIPO_STRIKES {
        for tick in 6..15 {
            let m = MotionRenderState {
                tick,
                travel_raw: 100,
                travel_target_raw: target,
                travel_valid: true,
                ..strike(6, 3, 6)
            };
            let legacy = MotionRenderState { travel_valid: false, ..m };
            assert_eq!(fraction(clip, &m), fraction(clip, &legacy));
            if tick == 6 {
                assert_eq!(fraction(clip, &m), strike_keys(clip, false).contact);
            }
        }
    }
}

#[test]
fn wp5_travel_walking_uses_accumulated_distance_and_reverses() {
    for phase in [MotionPhase::WalkForward, MotionPhase::WalkBack] {
        let m = MotionRenderState {
            walk_speed: 4000,
            travel_raw: 36864 + 9216,
            travel_target_raw: 36864,
            travel_valid: true,
            ..at(phase, 3, 0)
        };
        let expected = if phase == MotionPhase::WalkBack { 0.75 } else { 0.25 };
        assert!(close(fraction("walk", &m), expected));
        let later = MotionRenderState { tick: 30, ..m };
        assert_eq!(fraction("walk", &later), fraction("walk", &m));
        for id in SHIPPED_FIGHTER_IDS {
            let stride = walk_stride_raw(id);
            let m = MotionRenderState { travel_raw: (stride / 2) as i32, ..m };
            let f = calibrated_clip_fraction(id, "walk", &m, 3.).unwrap();
            assert!((f - 0.5).abs() < 1e-3, "{id}: {f}");
        }
    }
}

#[test]
fn wp5_travel_contact_never_occurs_during_a_fade() {
    for facing_right in [true, false] {
        let mut rig = Rig::new();
        {
            let mut latest = rig.app.world_mut().resource_mut::<LatestRenderSnapshot>();
            latest.0.as_mut().unwrap().fighters[0].facing_right = facing_right;
        }
        rig.show("idle_0", 0, MotionRenderState { serial: 1, ..at(MotionPhase::Neutral, 0, 0) });
        let jab = |tick: i32| MotionRenderState {
            tick,
            serial: 2,
            travel_raw: tick * 200,
            travel_target_raw: 1200,
            travel_valid: true,
            ..strike(6, 3, 6)
        };
        rig.show("attack_light_punch", 0, jab(0));
        let fade = |rig: &mut Rig| {
            let world = rig.app.world_mut();
            world.query::<&Motion>().iter(world).next().unwrap().weight()
        };
        assert!(fade(&mut rig) < 1., "startup begins with a fade");
        assert!(strike_extension(&jab(0)).unwrap() < 1.);

        // A seek straight to contact must cut any remaining fade.
        let shown = rig.show("attack_light_punch", 0, jab(6));
        assert_eq!(fade(&mut rig), 1.);
        assert!(close(shown, strike_keys("box_01", false).contact), "shown {shown}");
        let held = rig.show("attack_light_punch", 3, jab(6));
        assert!(close(held, shown));

        // A cancel that starts directly on an active frame also cuts.
        let cancel = MotionRenderState { serial: 3, ..jab(6) };
        let shown = rig.show("attack_light_punch", 0, cancel);
        assert_eq!(fade(&mut rig), 1.);
        assert!(close(shown, strike_keys("box_01", false).contact));
    }
}

struct Wp5Sample {
    left: Vec3,
    right: Vec3,
    eligible: bool,
        motion_tick: i32,
        teleport: bool,
        airborne: bool,
        intentional_slide: bool,
        sim_x_raw: i32,
}

/// Measures supporting-foot world X on an already loaded shipped rig, driven by the real simulation.
fn wp5_measure_shipped_rig_travel(
    stage: &mut Stage,
    id: &str,
    def: &fight_core::FighterDef,
    height: f32,
) {
    use fight_core::{Direction, FighterStateMachine, Fixed, GroundMotion, InputFrame, StateHash};
    let root = ContentPaths::repo_root();
    let mut scenarios: Vec<String> =
        ["walk_forward", "walk_back", "dash_forward", "dash_back"].map(String::from).to_vec();
    scenarios.extend(def.moves.iter().map(|m| m.id.clone()));
    let mut measured = 0;
    let mut clock = 100_000;
    for facing_right in [true, false] {
        let dir = if facing_right { 1 } else { -1 };
        let forward = if facing_right { Direction::Right } else { Direction::Left };
        let back = if facing_right { Direction::Left } else { Direction::Right };
        for scenario in &scenarios {
            let walking = scenario.starts_with("walk_");
            // Measure walking and moves in both directions; dashes are sampled facing right.
            if !facing_right && !walking && scenario.starts_with("dash_") {
                continue;
            }
            let make = || MatchSimulationFactory::make(id, def, id, def, "stage1", &root).unwrap().0;
            let mut sim = make();
            let mut headless_sim = make();
            let mut live = MatchSimulationFactory::match_snapshot(
                1,
                def,
                def,
                vec![id.into(), id.into()],
            );
            let (p1, p2) = match scenario.as_str() {
                "walk_back" | "dash_back" => (60, 140),
                "walk_forward" | "dash_forward" => (-150, 165),
                _ => (-100, 165),
            };
            live.fighters[0].position.x = Fixed::from_pixels(dir * p1);
            live.fighters[1].position.x = Fixed::from_pixels(dir * p2);
            live.fighters[0].facing_right = facing_right;
            live.fighters[1].facing_right = !facing_right;
            clock += 1000;
            live.tick = clock;
            stage.builder = app_logic::RenderSnapshotBuilder::new().with_definitions(
                app_logic::FighterDefinitionMap::keyed_by_roster_pick(id, def, id, def),
            );
            for settle in 0..8 {
                if settle > 0 {
                    live.tick += 1;
                }
                stage.show(&live);
            }
            let move_def = def.moves.iter().find(|m| &m.id == scenario);
            if let Some(m) = move_def {
                FighterStateMachine::begin_attack(&mut live.fighters[0], m);
            }
            let mut headless = live.clone();

            let limit = if walking {
                160
            } else if let Some(m) = move_def {
                fight_core::MovePhaseMath::total_frames(m)
            } else {
                40
            };
            let mut samples: Vec<Wp5Sample> = Vec::new();
            let mut seen = false;
            let mut valid = false;
            let mut clip = String::new();
            for i in 0..limit {
                let stick = match scenario.as_str() {
                    "walk_forward" => forward,
                    "walk_back" => back,
                    "dash_forward" if i == 0 || i == 2 => forward,
                    "dash_back" if i == 0 || i == 2 => back,
                    _ => Direction::Neutral,
                };
                // The opponent follows a retreating fighter so the camera does not stop the walk.
                let opponent = if scenario == "walk_back" { back } else { Direction::Neutral };
                let inputs = [InputFrame::new(stick, 0), InputFrame::new(opponent, 0)];
                sim.step(&inputs, &mut live);
                headless_sim.step(&inputs, &mut headless);
                let r = stage.show(&live).clone();
                let f = &r.fighters[0];
                let m = f.motion;
                assert_eq!(
                    StateHash::canonical_bytes(&live),
                    StateHash::canonical_bytes(&headless),
                    "{id} {scenario}: rendering changed core state"
                );
                assert_eq!((f.scene_x, f.scene_y), app_logic::WorldToScene::point(live.fighters[0].position.x.raw, live.fighters[0].position.y.raw));
                {
                    let world = stage.app.world_mut();
                    let t = world
                        .query::<(&fighter::Fighter, &Transform)>()
                        .iter(world)
                        .find(|(rig, _)| rig.slot == 0)
                        .unwrap()
                        .1
                        .translation;
                    assert!((t.x - live.fighters[0].position.x.raw as f32 / (256. * 48.)).abs() < 1e-5);
                }
                let expected = match scenario.as_str() {
                    "walk_forward" => MotionPhase::WalkForward,
                    "walk_back" => MotionPhase::WalkBack,
                    "dash_forward" => MotionPhase::DashForward,
                    "dash_back" => MotionPhase::DashBack,
                    _ => m.phase,
                };
                let active = if let Some(mv) = move_def {
                    live.fighters[0].active_move_id == mv.id
                } else {
                    m.phase == expected
                };
                if !active {
                    if seen {
                        break;
                    }
                    continue;
                }
                seen = true;
                valid |= m.travel_valid;
                let manifest = &stage.app.world().resource::<MeshyManifestResource>().0;
                if let Some(mapping) = manifest.resolve_clip(id, &f.pose_key, &f.pose_fallbacks) {
                    clip = mapping.clip_name.clone();
                }
                let world = stage.app.world_mut();
                let weight = world
                    .query::<(&fighter::Playback, &Motion)>()
                    .iter(world)
                    .find(|(p, _)| p.slot == 0)
                    .map(|(_, motion)| motion.weight())
                    .unwrap();
                if m.phase == MotionPhase::Strike && m.tick >= m.startup {
                    assert_eq!(weight, 1., "{id} {scenario}: contact during fade");
                }
                let joints = stage.joints();
                let teleport = move_def.is_some_and(|mv| GroundMotion::is_teleport_sample(mv, m.tick));
                let intentional_slide = matches!(m.phase, MotionPhase::DashForward | MotionPhase::DashBack);
                let airborne = live.fighters[0].position.y.raw != 0 || live.fighters[0].launch_active;
                // Measure every planted interval of the move, from startup through recovery.
                let eligible = !teleport
                    && !intentional_slide
                    && weight >= 1.
                    && !airborne
                    && !m.phase.is_struck();
                samples.push(Wp5Sample {
                    left: joints["LeftFoot"],
                    right: joints["RightFoot"],
                    eligible,
                    motion_tick: m.tick as i32,
                    teleport,
                    airborne,
                    intentional_slide,
                    sim_x_raw: live.fighters[0].position.x.raw,
                });
                let x = live.fighters[0].position.x.raw.abs();
                let gap = (live.fighters[1].position.x.raw - live.fighters[0].position.x.raw).abs();
                if walking && (x > 150 * 256 || gap < 60 * 256) {
                    break;
                }
            }
            assert!(seen, "{id} {scenario}: motion never started");

            let side = if facing_right { "right" } else { "left" };
            let support = |s: &Wp5Sample| -> Option<usize> {
                if !s.eligible {
                    return None;
                }
                let (idx, foot) = if s.left.y <= s.right.y { (0, s.left) } else { (1, s.right) };
                (foot.y.abs() <= height * 0.2).then_some(idx)
            };
            let foot = |s: &Wp5Sample, idx: usize| if idx == 0 { s.left } else { s.right };
            let mut intervals = 0;
            let mut worst = 0f32;
            let mut over = 0;
            let mut start = 0;
            while start < samples.len() {
                let Some(idx) = support(&samples[start]) else {
                    start += 1;
                    continue;
                };
                let base_y = foot(&samples[start], idx).y;
                let mut end = start + 1;
                while end < samples.len()
                    && support(&samples[end]) == Some(idx)
                    && (foot(&samples[end], idx).y - base_y).abs() <= height * 0.025
                {
                    end += 1;
                }
                if end - start >= 2 {
                    let xs: Vec<f32> = samples[start..end].iter().map(|s| foot(s, idx).x).collect();
                    let px = (xs.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                        - xs.iter().copied().fold(f32::INFINITY, f32::min))
                        * 48.;
                    assert!(px.is_finite());
                    intervals += 1;
                    worst = worst.max(px);
                    if px > 2. {
                        over += 1;
                    }
                }
                start = end;
            }
            let status = if intervals == 0 {
                "unverified"
            } else if over > 0 {
                "exception"
            } else {
                "ok"
            };
            if facing_right || walking {
                println!(
                    "WP5-FEET {id} {scenario} {clip} facing={side} travel_valid={valid} intervals={intervals} over_2px={over} max_px={worst:.3} status={status}"
                );
            }
            if let Some(mv) = move_def {
                let win_lo = (mv.startup as i32 - 2).max(0);
                let win_hi = mv.startup as i32 + 2;
                let win_samples: Vec<&Wp5Sample> = samples
                    .iter()
                    .filter(|s| s.motion_tick >= win_lo && s.motion_tick <= win_hi)
                    .collect();
                let tp = win_samples.iter().filter(|s| s.teleport).count();
                let air = win_samples.iter().filter(|s| s.airborne).count();
                let root_travel_px = if win_samples.len() >= 2 {
                    let min_x = win_samples.iter().map(|s| s.sim_x_raw).min().unwrap();
                    let max_x = win_samples.iter().map(|s| s.sim_x_raw).max().unwrap();
                    (max_x - min_x) as f32 / 256.0
                } else {
                    0.0
                };
                let sl = win_samples
                    .windows(2)
                    .filter(|w| {
                        w[0].intentional_slide
                            || w[1].intentional_slide
                            || (w[1].sim_x_raw - w[0].sim_x_raw).abs() > 3 * 256
                    })
                    .count();
                let mut w_worst: Option<f32> = None;
                let mut wstart = 0;
                while wstart < win_samples.len() {
                    let Some(idx) = support(win_samples[wstart]) else {
                        wstart += 1;
                        continue;
                    };
                    let base_y = foot(win_samples[wstart], idx).y;
                    let mut wend = wstart + 1;
                    while wend < win_samples.len()
                        && support(win_samples[wend]) == Some(idx)
                        && (foot(win_samples[wend], idx).y - base_y).abs() <= height * 0.025
                    {
                        wend += 1;
                    }
                    if wend - wstart >= 2 {
                        let xs: Vec<f32> =
                            win_samples[wstart..wend].iter().map(|s| foot(s, idx).x).collect();
                        let px = (xs.iter().copied().fold(f32::NEG_INFINITY, f32::max)
                            - xs.iter().copied().fold(f32::INFINITY, f32::min))
                            * 48.;
                        assert!(px.is_finite());
                        w_worst = Some(w_worst.map_or(px, |cur| cur.max(px)));
                    }
                    wstart = wend;
                }
                let w_drift = w_worst.map_or_else(|| "null".to_string(), |w_px| format!("{w_px:.4}"));
                println!(
                    "POLISH-LIVE-FEET {id} {scenario} {clip} facing={side} window_drift_px={w_drift} root_travel_px={root_travel_px:.4} teleports={tp} airborne={air} slides={sl}"
                );
            }
            if facing_right || walking {
                if walking {
                    assert!(valid, "{id} {scenario}: walking travel invalid");
                    assert!(intervals > 0, "{id} {scenario}: no planted walking interval");
                }
                measured += intervals;
            }
        }
    }
    assert!(measured > 0, "{id}: no real-rig foot measurements");
}

const WP6_PX_PER_METER: f32 = 48.0;

/// Converts a 3D sampled joint (after strip/blend) into fighter-local simulation pixels
/// relative to raw anchor `(anchor_x_raw, anchor_y_raw)`, reversing facing and Y.
fn wp6_joint_to_local_px(
    joint: Vec3,
    anchor_x_raw: i32,
    anchor_y_raw: i32,
    facing_right: bool,
) -> (f32, f32) {
    let anchor_x_m = anchor_x_raw as f32 / (256.0 * WP6_PX_PER_METER);
    let anchor_y_m = -(anchor_y_raw as f32) / (256.0 * WP6_PX_PER_METER);
    let rel_x_m = joint.x - anchor_x_m;
    let rel_y_m = joint.y - anchor_y_m;
    let sign = if facing_right { 1.0 } else { -1.0 };
    (rel_x_m * WP6_PX_PER_METER * sign, -rel_y_m * WP6_PX_PER_METER)
}

/// Offline authoring quantizer: rounds measured lower edges down and upper edges up into one
/// integer pixel `Hitbox` in local facing-right coordinates.
fn wp6_quantize_region_box(points_local_px: &[(f32, f32)], pad_px: f32) -> fight_core::Hitbox {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &(x, y) in points_local_px {
        min_x = min_x.min(x - pad_px);
        max_x = max_x.max(x + pad_px);
        min_y = min_y.min(y - pad_px);
        max_y = max_y.max(y + pad_px);
    }
    let x = min_x.floor() as i32;
    let y = min_y.floor() as i32;
    let w = (max_x.ceil() as i32 - x).max(1);
    let h = (max_y.ceil() as i32 - y).max(1);
    fight_core::Hitbox::new(x, y, w, h)
}

/// Checks whether a 3D joint lies inside the union of `WorldBox`es within `tol_px`.
fn wp6_joint_within_world_union(
    joint: Vec3,
    boxes: &[fight_core::WorldBox],
    tol_px: f32,
) -> bool {
    let jx_px = joint.x * WP6_PX_PER_METER;
    let jy_px = -joint.y * WP6_PX_PER_METER;
    boxes.iter().any(|wb| {
        let left = wb.left as f32 / 256.0;
        let right = wb.right as f32 / 256.0;
        let bottom = wb.bottom as f32 / 256.0;
        let top = wb.top as f32 / 256.0;
        jx_px >= left - tol_px
            && jx_px <= right + tol_px
            && jy_px >= bottom - tol_px
            && jy_px <= top + tol_px
    })
}

/// Renders a side-view ASCII diagnostic grid overlaying resolved push, hurt, whiff, throw, and hit
/// boxes plus sampled 3D joints, reusing the live `HurtboxSelector` and `BoxMath`.
fn wp6_render_side_view_grid(
    slot: usize,
    fighter: &fight_core::FighterState,
    def: &fight_core::FighterDef,
    joints: &std::collections::BTreeMap<String, Vec3>,
) -> String {
    use fight_core::{BoxMath, CollisionResolver, FighterStateKind, HurtboxQueryKind, HurtboxSelector};
    use std::fmt::Write as _;

    let ax = fighter.position.x.raw;
    let ay = fighter.position.y.raw;
    let facing = fighter.facing_right;
    let to_world = |b: fight_core::Hitbox| BoxMath::world_box(ax, ay, b, facing);

    let sel = HurtboxSelector::select(
        fighter,
        def,
        fighter.state_tick,
        fighter.attack_contact,
        HurtboxQueryKind::Strike,
    );
    let push_box = to_world(CollisionResolver::resolved_pushbox(fighter, def));
    let hurt_boxes: Vec<_> = sel.base.iter().copied().map(to_world).collect();
    let whiff_boxes: Vec<_> = sel.whiff_extras.iter().copied().map(to_world).collect();
    let (local_hits, local_throws) = CollisionResolver::resolved_attack_boxes(fighter, def);
    let hit_boxes: Vec<_> = local_hits.iter().copied().map(to_world).collect();
    let throw_boxes: Vec<_> = local_throws.iter().copied().map(to_world).collect();

    let anchor_px_x = ax as f32 / 256.0;
    let max_extent = |boxes: &[fight_core::WorldBox]| -> i32 {
        boxes
            .iter()
            .map(|wb| {
                if facing {
                    (wb.right as f32 / 256.0 - anchor_px_x).round() as i32
                } else {
                    (anchor_px_x - wb.left as f32 / 256.0).round() as i32
                }
            })
            .max()
            .unwrap_or(0)
    };
    let attack_reach_px = max_extent(&hit_boxes).max(max_extent(&throw_boxes));
    let hurt_reach_px = max_extent(&hurt_boxes).max(max_extent(&whiff_boxes));

    let stun_left = if matches!(
        fighter.kind,
        FighterStateKind::Hitstun
            | FighterStateKind::BlockstunStand
            | FighterStateKind::BlockstunCrouch
            | FighterStateKind::Knockdown
            | FighterStateKind::BeingThrown
            | FighterStateKind::Getup
    ) {
        fighter.timer
    } else {
        0
    };

    let move_label = if fighter.active_move_id.is_empty() {
        "-"
    } else {
        fighter.active_move_id.as_str()
    };

    const COLS: usize = 72;
    const ROWS: usize = 24;
    const X_STEP: f32 = 3.0;
    const Y_STEP: f32 = 5.0;
    let x_min = anchor_px_x - 90.0;
    let y_min = -115.0_f32;

    let mut grid = vec![vec!['.'; COLS]; ROWS];
    let mut paint = |wb: &fight_core::WorldBox, ch: char| {
        let l = wb.left as f32 / 256.0;
        let r = wb.right as f32 / 256.0;
        let b = wb.bottom as f32 / 256.0;
        let t = wb.top as f32 / 256.0;
        for (row, line) in grid.iter_mut().enumerate() {
            let py = y_min + (row as f32 + 0.5) * Y_STEP;
            if py < b || py > t {
                continue;
            }
            for (col, cell) in line.iter_mut().enumerate() {
                let px = x_min + (col as f32 + 0.5) * X_STEP;
                if px >= l && px <= r {
                    *cell = ch;
                }
            }
        }
    };

    paint(&push_box, 'P');
    for wb in &hurt_boxes {
        paint(wb, 'H');
    }
    for wb in &whiff_boxes {
        paint(wb, 'W');
    }
    for wb in &throw_boxes {
        paint(wb, 'T');
    }
    for wb in &hit_boxes {
        paint(wb, 'A');
    }

    for (name, &pos) in joints {
        let jx = pos.x * WP6_PX_PER_METER;
        let jy = -pos.y * WP6_PX_PER_METER;
        let col = ((jx - x_min) / X_STEP).floor() as isize;
        let row = ((jy - y_min) / Y_STEP).floor() as isize;
        if (0..COLS as isize).contains(&col) && (0..ROWS as isize).contains(&row) {
            let marker = if name.contains("Head") {
                'h'
            } else if name.contains("Spine") || name.contains("Hips") {
                't'
            } else if name.starts_with("Left") {
                'L'
            } else if name.starts_with("Right") {
                'R'
            } else {
                '*'
            };
            grid[row as usize][col as usize] = marker;
        }
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "WP6-GRID slot={slot} tick={} phase={:?} move={move_label} raw_anchor=({ax},{ay}) reach={attack_reach_px}px hurt_reach={hurt_reach_px}px stun_left={stun_left}",
        fighter.state_tick, fighter.kind
    );
    let _ = writeln!(
        out,
        "legend: P=push H=hurt W=whiff T=throw A=hit h=head t=torso L/R=limbs"
    );
    for row in &grid {
        let line: String = row.iter().collect();
        let _ = writeln!(out, "|{line}|");
    }
    out
}

/// Offline authoring & 3 px union containment check on real sampled joints of a shipped rig
/// across every measured active tick and every recovery tick.
fn wp6_verify_shipped_rig_boxes(
    def: &fight_core::FighterDef,
    m: &fight_core::MoveDef,
    poses: &[std::collections::BTreeMap<String, Vec3>],
    anchor: fight_core::Vec2,
    print_grid: bool,
) {
    use fight_core::{
        BoxMath, FighterState, FighterStateKind, HurtboxQueryKind, HurtboxSelector, MovePhaseMath,
    };

    let ax = anchor.x.raw;
    let ay = anchor.y.raw;
    let total = MovePhaseMath::total_frames(m) as usize;
    let active_start = m.startup.max(0) as usize;
    let active_end = (m.startup + m.active).max(0) as usize;
    let rec_len = m.recovery.max(0) as usize;

    let build_regions = |joints: &std::collections::BTreeMap<String, Vec3>,
                         ax: i32,
                         ay: i32,
                         facing: bool|
     -> (fight_core::Hitbox, fight_core::Hitbox, fight_core::Hitbox) {
        let pt = |name: &str| wp6_joint_to_local_px(joints[name], ax, ay, facing);
        let head = wp6_quantize_region_box(&[pt("Head")], 6.0);
        let torso = wp6_quantize_region_box(&[pt("Hips"), pt("Head")], 8.0);
        let limb_pts = [pt("LeftHand"), pt("RightHand"), pt("LeftFoot"), pt("RightFoot")];
        let farthest = limb_pts
            .into_iter()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        let limb = wp6_quantize_region_box(&[farthest], 6.0);
        (head, torso, limb)
    };

    let mut authored = def.clone();
    let mv_idx = authored.moves.iter().position(|x| x.id == m.id).unwrap();
    let mut hurt_by_tick = vec![None; total];
    let mut whiff_by_rec = vec![Vec::new(); rec_len];

    // Author per-tick multi-box vulnerability across every measured active and recovery tick.
    for t in active_start..active_end.min(poses.len()).min(total) {
        let (head, torso, limb) = build_regions(&poses[t], ax, ay, true);
        hurt_by_tick[t] = Some(vec![head, torso, limb]);
    }
    for rec_idx in 0..rec_len {
        let t = active_end + rec_idx;
        if t >= poses.len() || t >= total {
            break;
        }
        let (head, torso, limb) = build_regions(&poses[t], ax, ay, true);
        hurt_by_tick[t] = Some(vec![head, torso]);
        whiff_by_rec[rec_idx] = vec![limb];
    }
    authored.moves[mv_idx].frames.hurt_by_tick = Some(hurt_by_tick);
    authored.moves[mv_idx].frames.whiff_by_recovery = Some(whiff_by_rec);

    // Verify every active tick and every recovery tick.
    for t in active_start..total.min(poses.len()) {
        let (kind, label) = if t < active_end {
            (FighterStateKind::AttackActive, "active")
        } else {
            (FighterStateKind::AttackRecovery, "recovery")
        };
        let fighter = FighterState {
            kind,
            position: anchor,
            active_move_id: m.id.clone(),
            state_tick: t as i32,
            facing_right: true,
            attack_contact: false,
            ..Default::default()
        };
        let sel = HurtboxSelector::select(
            &fighter,
            &authored,
            fighter.state_tick,
            fighter.attack_contact,
            HurtboxQueryKind::Strike,
        );
        let joints = &poses[t];
        let grid = wp6_render_side_view_grid(0, &fighter, &authored, joints);
        if print_grid && (t == active_start || t == active_end) {
            println!("{grid}");
        }
        if m.invulnerable_frames.contains(&(t as i32)) {
            assert!(
                sel.explicitly_invulnerable && sel.base.is_empty() && sel.whiff_extras.is_empty(),
                "{} {} {label} tick {t}: explicit invulnerable frame must expose no boxes\n{grid}",
                def.id,
                m.id
            );
            continue;
        }
        let union: Vec<_> = sel
            .all()
            .into_iter()
            .map(|b| BoxMath::world_box(ax, ay, b, true))
            .collect();
        let exposed = ["LeftHand", "RightHand", "LeftFoot", "RightFoot"]
            .into_iter()
            .max_by(|a, b| joints[*a].x.total_cmp(&joints[*b].x))
            .unwrap();
        for key in ["Head", "Hips", exposed] {
            assert!(
                wp6_joint_within_world_union(joints[key], &union, 3.0),
                "{} {} {label} tick {t}: joint {key} outside authored union (>3 px)\n{grid}",
                def.id,
                m.id
            );
        }
    }
}

/// Checks the hurtboxes actually shipped for a migrated move against the sampled real rig.
fn wp8_verify_actual_move_boxes(
    def: &fight_core::FighterDef,
    m: &fight_core::MoveDef,
    poses: &[std::collections::BTreeMap<String, Vec3>],
    anchor: fight_core::Vec2,
) -> usize {
    use fight_core::{BoxMath, FighterState, FighterStateKind, HurtboxQueryKind, HurtboxSelector};
    let Some(by_tick) = m.frames.hurt_by_tick.as_ref() else {
        return 0;
    };
    let mut checked = 0;
    for (t, pose) in poses.iter().enumerate().take(by_tick.len()) {
        let kind = fight_core::MovePhaseMath::attack_phase(t as i32, m)
            .map(fight_core::MovePhaseMath::attack_kind)
            .unwrap_or(FighterStateKind::Idle);
        let fighter = FighterState {
            kind,
            position: anchor,
            active_move_id: m.id.clone(),
            state_tick: t as i32,
            facing_right: true,
            ..Default::default()
        };
        let sel = HurtboxSelector::select(
            &fighter,
            def,
            t as i32,
            false,
            HurtboxQueryKind::Strike,
        );
        if m.invulnerable_frames.contains(&(t as i32)) {
            assert!(
                sel.explicitly_invulnerable && sel.all().is_empty(),
                "{} {} tick {t}: shipped invulnerability lost",
                def.id,
                m.id
            );
            continue;
        }
        if by_tick[t].is_none() {
            continue;
        }
        let union: Vec<_> = sel
            .all()
            .into_iter()
            .map(|b| BoxMath::world_box(anchor.x.raw, anchor.y.raw, b, true))
            .collect();
        let limb = ["LeftHand", "RightHand", "LeftFoot", "RightFoot"]
            .into_iter()
            .max_by(|a, b| pose[*a].x.total_cmp(&pose[*b].x))
            .unwrap();
        for key in ["Head", "Hips", limb] {
            assert!(
                wp6_joint_within_world_union(pose[key], &union, 3.0),
                "{} {} tick {t}: {key} outside shipped hurtboxes (>3 px)",
                def.id,
                m.id
            );
        }
        checked += 1;
    }
    checked
}

struct Wp8StateSample {
    tick: usize,
    joints: Vec<(&'static str, (f32, f32))>,
}

fn wp8_collect_local_joints(
    joints: &std::collections::BTreeMap<String, Vec3>,
    anchor: fight_core::Vec2,
    facing_right: bool,
) -> Vec<(&'static str, (f32, f32))> {
    const NAMES: [&str; 6] = [
        "Head",
        "Hips",
        "LeftHand",
        "RightHand",
        "LeftFoot",
        "RightFoot",
    ];
    let mut out = Vec::with_capacity(NAMES.len());
    for name in NAMES {
        if let Some(&v) = joints.get(name) {
            let (x, y) = wp6_joint_to_local_px(v, anchor.x.raw, anchor.y.raw, facing_right);
            if x.is_finite() && y.is_finite() {
                out.push((name, (x, y)));
            }
        }
    }
    out
}

fn wp8_joints_json(joints: &[(&'static str, (f32, f32))]) -> String {
    use std::fmt::Write as _;
    let mut s = String::from("{");
    for (i, (name, (x, y))) in joints.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "\"{name}\":[{x:?},{y:?}]");
    }
    s.push('}');
    s
}

fn wp8_measure_states(stage: &mut Stage, id: &str, def: &fight_core::FighterDef) {
    use fight_core::{Direction, FighterStateKind, Fixed, InputFrame};
    let root = ContentPaths::repo_root();
    let dump = std::env::var_os("WP8_RIG_DUMP").is_some();
    let states = [
        ("idle", FighterStateKind::Idle, Direction::Neutral, 6usize),
        (
            "walkForward",
            FighterStateKind::WalkForward,
            Direction::Right,
            6,
        ),
        ("walkBack", FighterStateKind::WalkBack, Direction::Left, 6),
        ("crouch", FighterStateKind::Crouch, Direction::Down, 6),
        ("airborne", FighterStateKind::Airborne, Direction::Up, 0),
    ];
    let mut clock = 2_000_000;
    for (name, target, dir, skip) in states {
        let mut sim = MatchSimulationFactory::make(id, def, id, def, "stage1", &root)
            .unwrap()
            .0;
        let mut live =
            MatchSimulationFactory::match_snapshot(1, def, def, vec![id.into(), id.into()]);
        live.fighters[0].position.x = Fixed::from_pixels(-40);
        live.fighters[1].position.x = Fixed::from_pixels(140);
        live.fighters[0].facing_right = true;
        live.fighters[1].facing_right = false;
        live.tick = clock;
        clock += 1000;
        stage.builder = app_logic::RenderSnapshotBuilder::new().with_definitions(
            app_logic::FighterDefinitionMap::keyed_by_roster_pick(id, def, id, def),
        );
        let mut matched = 0usize;
        let mut samples: Vec<Wp8StateSample> = Vec::new();
        for tick in 0..70 {
            let stick = if target == FighterStateKind::Airborne && tick > 0 {
                Direction::Neutral
            } else {
                dir
            };
            let inputs = [
                InputFrame::new(stick, 0),
                InputFrame::new(Direction::Neutral, 0),
            ];
            sim.step(&inputs, &mut live);
            stage.show(&live);
            if live.fighters[0].kind == target {
                matched += 1;
                if matched > skip {
                    let joints =
                        wp8_collect_local_joints(&stage.joints(), live.fighters[0].position, true);
                    samples.push(Wp8StateSample { tick, joints });
                }
            }
        }
        assert!(
            !samples.is_empty(),
            "{id} {name}: collected no samples (matched {matched}, skip {skip})"
        );
        let boxes = &def
            .hurtboxes
            .iter()
            .find(|h| h.state == target)
            .unwrap_or_else(|| panic!("{id} {name}: missing hurt set"))
            .boxes;
        for s in &samples {
            assert_eq!(s.joints.len(), 6, "{id} {name} tick {}: missing joints", s.tick);
            for &(joint, (x, y)) in &s.joints {
                assert!(
                    boxes.iter().any(|b| {
                        x >= (b.x - 3) as f32
                            && x <= (b.x + b.w + 3) as f32
                            && y >= (b.y - 3) as f32
                            && y <= (b.y + b.h + 3) as f32
                    }),
                    "{id} {name} tick {}: {joint} ({x}, {y}) outside shipped hurt set",
                    s.tick
                );
            }
        }
        if std::env::var_os("WP8_RIG_EVIDENCE").is_some() {
            println!(
                "WP8RIGSTATE {{\"fighter\":{id:?},\"state\":{name:?},\"samples\":{}}}",
                samples.len()
            );
        }
        if dump {
            for s in &samples {
                println!(
                    "WP8STATE {{\"fighter\":{id:?}, \"state\":{name:?}, \"tick\":{}, \"joints\":{}}}",
                    s.tick,
                    wp8_joints_json(&s.joints)
                );
            }
        }
    }
}

#[test]
fn wp6_headless_diagnostic_grid_quantization_mirror_and_union_check() {
    use fight_core::{
        BoxMath, FighterState, FighterStateKind, Fixed, HurtboxQueryKind, HurtboxSelector,
        MovePhaseMath, Vec2,
    };

    let root = ContentPaths::repo_root();
    let mut def = MatchSimulationFactory::load_fighter("kestrel", &root);
    let hp_idx = def.moves.iter().position(|m| m.id == "norm_hp").unwrap();
    let mv = &def.moves[hp_idx];
    let total = MovePhaseMath::total_frames(mv) as usize;
    let active_tick = mv.startup;
    let rec_tick = mv.startup + mv.active;
    let rec_len = mv.recovery as usize;

    // Sample synthetic 3D joints in meters (48 px/m) around raw anchor (x = 12.5 px = 3200 raw, y = 0).
    for facing_right in [true, false] {
        let sign = if facing_right { 1.0 } else { -1.0 };
        let anchor_x_raw = 3200; // 12.5 px
        let anchor_y_raw = 0;
        let anchor_x_m = anchor_x_raw as f32 / (256.0 * WP6_PX_PER_METER);

        let make_joint = |local_x_px: f32, local_y_px: f32| {
            Vec3::new(
                anchor_x_m + (local_x_px * sign) / WP6_PX_PER_METER,
                -local_y_px / WP6_PX_PER_METER,
                0.0,
            )
        };
        let mut joints = std::collections::BTreeMap::new();
        joints.insert("Head".to_string(), make_joint(2.2, -88.4));
        joints.insert("Hips".to_string(), make_joint(-1.3, -46.7));
        joints.insert("RightHand".to_string(), make_joint(56.8, -60.2));
        joints.insert("LeftHand".to_string(), make_joint(-8.0, -58.0));

        // Convert back from 3D joints -> local px -> quantized pixel boxes (floor lower, ceil upper).
        let head_pt = wp6_joint_to_local_px(joints["Head"], anchor_x_raw, anchor_y_raw, facing_right);
        let hips_pt = wp6_joint_to_local_px(joints["Hips"], anchor_x_raw, anchor_y_raw, facing_right);
        let hand_pt =
            wp6_joint_to_local_px(joints["RightHand"], anchor_x_raw, anchor_y_raw, facing_right);
        assert!((head_pt.0 - 2.2).abs() < 1e-3 && (head_pt.1 - -88.4).abs() < 1e-3);
        assert!((hand_pt.0 - 56.8).abs() < 1e-3 && (hand_pt.1 - -60.2).abs() < 1e-3);

        let head_box = wp6_quantize_region_box(&[head_pt], 8.0);
        let torso_box = wp6_quantize_region_box(&[hips_pt, head_pt], 10.0);
        let limb_box = wp6_quantize_region_box(&[hand_pt], 6.0);

        // Verify -x-w mirroring occurs before widened x256.
        let mirrored = BoxMath::mirror_x(limb_box, false);
        assert_eq!(mirrored.x, -limb_box.x - limb_box.w);
        let wb = BoxMath::world_box(anchor_x_raw, anchor_y_raw, limb_box, false);
        assert_eq!(wb.left, anchor_x_raw + mirrored.x * 256);
        assert_eq!(wb.right, wb.left + mirrored.w * 256);

        let mut hurt_by_tick = vec![None; total];
        hurt_by_tick[active_tick as usize] = Some(vec![head_box, torso_box, limb_box]);
        hurt_by_tick[rec_tick as usize] = Some(vec![head_box, torso_box]);
        let mut whiff_by_rec = vec![Vec::new(); rec_len];
        whiff_by_rec[0] = vec![limb_box];
        def.moves[hp_idx].frames.hurt_by_tick = Some(hurt_by_tick);
        def.moves[hp_idx].frames.whiff_by_recovery = Some(whiff_by_rec);

        // Check active tick and whiff recovery tick union containment within 3 px, and verify grid labels.
        for (kind, tick) in [
            (FighterStateKind::AttackActive, active_tick),
            (FighterStateKind::AttackRecovery, rec_tick),
        ] {
            let fighter = FighterState {
                kind,
                position: Vec2::new(Fixed::new(anchor_x_raw), Fixed::new(anchor_y_raw)),
                facing_right,
                active_move_id: "norm_hp".into(),
                state_tick: tick,
                attack_contact: false,
                ..Default::default()
            };
            let sel = HurtboxSelector::select(
                &fighter,
                &def,
                tick,
                fighter.attack_contact,
                HurtboxQueryKind::Strike,
            );
            let union: Vec<_> = sel
                .all()
                .into_iter()
                .map(|b| BoxMath::world_box(anchor_x_raw, anchor_y_raw, b, facing_right))
                .collect();
            let grid = wp6_render_side_view_grid(0, &fighter, &def, &joints);
            println!("{grid}");
            for label in [
                "slot=0",
                "tick=",
                "phase=",
                "move=norm_hp",
                "raw_anchor=(3200,0)",
                "reach=",
                "hurt_reach=",
                "stun_left=0",
            ] {
                assert!(grid.contains(label), "missing label {label} in:\n{grid}");
            }
            if kind == FighterStateKind::AttackActive {
                assert!(grid.contains('A') && grid.contains('H'), "active grid missing hit/hurt:\n{grid}");
            } else {
                assert!(
                    grid.contains("reach=0px"),
                    "recovery has no active weapon hitbox, so attack reach must be 0px:\n{grid}"
                );
                assert!(grid.contains('W') && grid.contains('H'), "recovery grid missing whiff/hurt:\n{grid}");
            }
            for key in ["Head", "Hips", "RightHand"] {
                assert!(
                    wp6_joint_within_world_union(joints[key], &union, 3.0),
                    "facing_right={facing_right} {kind:?} joint {key} outside union\n{grid}"
                );
            }
        }
    }
}

/// WP-7 camera gate applied to every shipped release profile on every shipped stage.
#[test]
fn wp8_camera_gate_frames_every_release_profile_on_every_stage() {
    use crate::arena;
    use fight_core::{Fixed, StageBoundsLoader};

    fn apex(velocity_y: i32, gravity: i32) -> i32 {
        let mut sum = 0;
        let mut i = 1;
        loop {
            let step = -velocity_y - i * gravity;
            if step <= 0 {
                return -sum;
            }
            sum += step;
            i += 1;
        }
    }

    let root = ContentPaths::repo_root();
    let px = Fixed::SCALE;
    let placeholder = MeshyManifest::placeholder_default();
    let loaded = MeshyManifest::load_from_dir_or_default(None).manifest;
    let mut checked = 0usize;
    let mut max_distance = 0.0f32;
    let mut launch_cache: std::collections::BTreeMap<(String, String), i32> =
        std::collections::BTreeMap::new();

    for stage in StageBoundsLoader::SHIPPED_STAGE_IDS {
        let (left, right) = StageBoundsLoader::play_bounds(stage, &root).unwrap();
        for id in SHIPPED_FIGHTER_IDS {
            let def = MatchSimulationFactory::load_fighter(id, &root);
            let other = MatchSimulationFactory::load_fighter("bruno", &root);
            let jump = apex(def.jump_velocity_y, def.gravity);
            assert!(jump >= apex(-3584, 248), "{id}: jump exceeds the WP-8 envelope");
            let mut heights = vec![
                ("jump", jump),
                ("air-pop", jump + apex(-1280, def.gravity)),
            ];
            for m in &def.moves {
                if let Some(l) = m.launch {
                    // Centered launch height does not depend on the stage walls.
                    let highest = *launch_cache
                        .entry((id.to_string(), m.id.clone()))
                        .or_insert_with(|| {
                        // Measure ground and air launches against every defender in the real simulation.
                        let mut highest = 0;
                        let mut air_launches = 0;
                        for defender_id in SHIPPED_FIGHTER_IDS {
                            let defender = MatchSimulationFactory::load_fighter(defender_id, &root);
                            for start_px in (0..=120).step_by(4) {
                                let (mut sim, _) = MatchSimulationFactory::make(
                                    id, &def, defender_id, &defender, stage, &root,
                                ).unwrap();
                                let mut snap = MatchSimulationFactory::match_snapshot(
                                    1, &def, &defender, vec![def.id.clone(), defender.id.clone()],
                                );
                                snap.fighters[0].position.x = Fixed::from_pixels(-20);
                                snap.fighters[1].position.x = Fixed::from_pixels(20);
                                snap.fighters[0].facing_right = true;
                                snap.fighters[1].facing_right = false;
                                if start_px > 0 {
                                    snap.fighters[1].kind = fight_core::FighterStateKind::Airborne;
                                    snap.fighters[1].position.y = Fixed::from_pixels(-start_px);
                                }
                                fight_core::FighterStateMachine::begin_attack(&mut snap.fighters[0], m);
                                let mut launched = false;
                                for _ in 0..100 {
                                    let was_airborne = snap.fighters[1].position.y.raw < 0;
                                    sim.step(&[fight_core::InputFrame::default(); 2], &mut snap);
                                    let d = &snap.fighters[1];
                                    if d.launch_active {
                                        if !launched && was_airborne {
                                            air_launches += 1;
                                        }
                                        launched = true;
                                        highest = highest.min(d.position.y.raw);
                                    } else if launched {
                                        break;
                                    }
                                }
                            }
                        }
                        assert!(highest < 0, "{id} {}: launcher never launched", m.id);
                        if l.air.is_some() {
                            assert!(air_launches > 0, "{id} {}: no air launch measured", m.id);
                        }
                        highest
                        });
                    heights.push(("launch", highest));
                }
            }
            let l = left - def.pushbox.x;
            let r = right - (def.pushbox.x + def.pushbox.w);
            let placements = [
                ("left-corner", l, l + 44),
                ("right-corner", r - 44, r),
                ("wide", l, r),
                ("center", -52, 48),
            ];
            let snap = MatchSimulationFactory::match_snapshot(
                1, &def, &other, vec![def.id.clone(), other.id.clone()],
            );
            let mut builder = app_logic::RenderSnapshotBuilder::new().with_definitions(
                app_logic::FighterDefinitionMap::keyed_by_roster_pick(id, &def, "bruno", &other),
            );
            let base = builder.build(&snap, stage, 1. / 60.);

            for (placement, x0, x1) in placements {
                for &(height_name, height) in &heights {
                    for slot in 0..2 {
                        let mut s = base.clone();
                        s.stage_id = stage.into();
                        for (i, x) in [x0, x1].into_iter().enumerate() {
                            let y = if i == slot { height } else { 0 };
                            let f = &mut s.fighters[i];
                            let (sx, sy) = app_logic::WorldToScene::point(x * px, y);
                            f.sim_x_raw = x * px;
                            f.sim_y_raw = y;
                            f.scene_x = sx;
                            f.scene_y = sy;
                        }
                        for (manifest_name, manifest) in [("placeholder", &placeholder), ("loaded", &loaded)] {
                            for aspect in [1.2f32, 384.0 / 216.0, 2.4] {
                                let label = format!(
                                    "{stage}/{id}/{placement}/{height_name}/slot{slot}/{manifest_name}/aspect{aspect}"
                                );
                                s.camera.shake_x = 0.0;
                                s.camera.shake_y = 0.0;
                                let unshaken = arena::evaluate_camera_framing(&s, manifest, aspect);
                                assert!(
                                    !unshaken.clamped && unshaken.uncapped_distance <= arena::MAX_DISTANCE,
                                    "{label}: required distance {} exceeded cap",
                                    unshaken.uncapped_distance
                                );
                                max_distance = max_distance.max(unshaken.uncapped_distance);
                                for (shake_x, shake_y) in [
                                    (0.0, 0.0), (4.0, -2.0), (-4.0, 2.0), (4.0, 2.0), (-4.0, -2.0),
                                ] {
                                    s.camera.shake_x = shake_x;
                                    s.camera.shake_y = shake_y;
                                    let framing = arena::evaluate_camera_framing(&s, manifest, aspect);
                                    assert!(!framing.clamped, "{label}: cap clipped shaken fit");
                                    let cam = framing.position;
                                    assert!(
                                        (cam.z - unshaken.position.z).abs() < 1e-6,
                                        "{label}: zoom pulse"
                                    );
                                    let half_h = (216. / crate::PIXELS_PER_METER * 0.5)
                                        * (cam.z / arena::DISTANCE);
                                    let half_w = half_h * aspect.clamp(1.2, 2.4);
                                    for f in &s.fighters {
                                        let p = arena::world_raw(f.sim_x_raw, f.sim_y_raw);
                                        let entry = manifest.fighter(&f.fighter_id);
                                        let model_h = entry.map_or(1.85, |e| e.model_height_m);
                                        let feet = entry.map_or(0.0, |e| e.feet_offset_y);
                                        assert!(
                                            p.x - arena::HORIZONTAL_EDGE_MARGIN >= cam.x - half_w - 1e-4,
                                            "{label}: left edge clipped"
                                        );
                                        assert!(
                                            p.x + arena::HORIZONTAL_EDGE_MARGIN <= cam.x + half_w + 1e-4,
                                            "{label}: right edge clipped"
                                        );
                                        assert!(
                                            p.y + feet + model_h + arena::HEAD_CLEARANCE_M
                                                <= cam.y + (1.0 - 2.0 * arena::HUD_TOP_FRACTION) * half_h + 1e-4,
                                            "{label}: head clipped HUD"
                                        );
                                    }
                                    assert!(
                                        cam.y - half_h <= -arena::FLOOR_BOTTOM_MARGIN + 1e-4,
                                        "{label}: floor clipped"
                                    );
                                    checked += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    println!("WP8-CAMERA checked_shaken_frames={checked} max_required_distance_m={max_distance:.4}");
    assert!(checked > 0);
}

#[test]
fn polish_two_bone_ik_preserves_bone_lengths_and_hips_for_both_facings_and_axes() {
    use super::{solve_two_bone_ik, support_foot_weight};
    let (a, u_t, l_t) = (Vec3::new(0.0, 0.9, 0.0), Vec3::new(0.0, -0.45, 0.0), Vec3::new(0.0, -0.45, 0.0));
    for facing_right in [true, false] {
        for parent_rot in [Quat::IDENTITY, Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)] {
            let u_rot = parent_rot * Quat::from_rotation_z(0.35);
            let l_rot = u_rot * Quat::from_rotation_z(-0.70);
            let b = a + u_rot * u_t;
            let c = b + l_rot * l_t;
            for dx in [0.15_f32, -0.15_f32] {
                let target = Vec3::new(c.x + dx, c.y, c.z);
                let (nu, nl) = solve_two_bone_ik(parent_rot, a, u_rot, b, l_rot, c, target, facing_right).unwrap();
                let u_w = parent_rot * nu;
                let l_w = u_w * nl;
                let b2 = a + u_w * u_t;
                let c2 = b2 + l_w * l_t;
                assert!(((b2 - a).length() - 0.45).abs() < 1e-4);
                assert!(((c2 - b2).length() - 0.45).abs() < 1e-4);
                assert!((c2 - target).length() < 1e-3);
            }
        }
    }
    assert!(support_foot_weight(2, 6) == 0.0 && (support_foot_weight(3, 6) - 0.5).abs() < 1e-6 && support_foot_weight(4, 6) == 1.0 && support_foot_weight(8, 6) == 1.0 && (support_foot_weight(9, 6) - 0.5).abs() < 1e-6 && support_foot_weight(10, 6) == 0.0);
}

struct AnchorRig {
    app: App,
    builder: app_logic::RenderSnapshotBuilder,
    def: fight_core::FighterDef,
    hips: Entity,
    left_up: Entity,
    left_leg: Entity,
    left_foot: Entity,
    player: Entity,
}

impl AnchorRig {
    fn new() -> Self {
        let def = app_logic::MatchSimulationFactory::load_fighter("kestrel", &ContentPaths::repo_root());
        let bruno = app_logic::MatchSimulationFactory::load_fighter("bruno", &ContentPaths::repo_root());
        let builder = app_logic::RenderSnapshotBuilder::new().with_definitions(
            app_logic::FighterDefinitionMap::keyed_by_roster_pick("kestrel", &def, "bruno", &bruno),
        );
        let mut app = App::new();
        app.add_plugins(bevy::transform::TransformPlugin::default())
            .insert_resource(LatestRenderSnapshot::default())
            .insert_resource(MeshyManifestResource::default())
            .add_systems(PostUpdate, super::anchor_support_foot.before(bevy::transform::TransformSystems::Propagate));
        let spawn_leg = |w: &mut World, p: Entity| {
            let up_leg = w.spawn((Transform::from_rotation(Quat::from_rotation_z(0.35)), ChildOf(p))).id();
            let leg = w.spawn((Transform::from_xyz(0.0, -0.45, 0.0).with_rotation(Quat::from_rotation_z(-0.70)), ChildOf(up_leg))).id();
            let foot = w.spawn((Transform::from_xyz(0.0, -0.45, 0.0), ChildOf(leg))).id();
            fighter::LegChain { up_leg, leg, foot }
        };
        let w = app.world_mut();
        let root = w.spawn(Transform::IDENTITY).id();
        let hips = w.spawn((Transform::from_xyz(0.0, 0.9, 0.0), ChildOf(root))).id();
        let (left, right) = (spawn_leg(w, hips), spawn_leg(w, hips));
        let mut pb = fighter::Playback::for_test(0, []);
        pb.legs = Some(fighter::RigLegs { left, right });
        let player = w.spawn((AnimationPlayer::default(), pb, super::Motion::default())).id();
        Self { app, builder, def, hips, left_up: left.up_leg, left_leg: left.leg, left_foot: left.foot, player }
    }

    fn step_render(&mut self, render: render_api::RenderSnapshot, slide_x: f32) -> (f32, Vec3, Quat) {
        let w = self.app.world_mut();
        *w.get_mut::<Transform>(self.left_up).unwrap() =
            Transform::from_xyz(slide_x, 0.0, 0.0).with_rotation(Quat::from_rotation_z(0.35));
        *w.get_mut::<Transform>(self.left_leg).unwrap() =
            Transform::from_xyz(0.0, -0.45, 0.0).with_rotation(Quat::from_rotation_z(-0.70));
        w.insert_resource(LatestRenderSnapshot(Some(render)));
        self.app.update();
        let w = self.app.world();
        (
            w.get::<GlobalTransform>(self.left_foot).unwrap().translation().x,
            w.get::<Transform>(self.hips).unwrap().translation,
            w.get::<Transform>(self.left_up).unwrap().rotation,
        )
    }

    fn step(&mut self, snap: &fight_core::GameSnapshot, slide_x: f32) -> (f32, Vec3, Quat) {
        let render = self.builder.build(snap, "stage1", 1. / 60.);
        self.step_render(render, slide_x)
    }
}

#[test]
fn polish_anchor_both_facings_duplicate_and_hitstop() {
    for facing_right in [true, false] {
        let (mut rig, mut anchor) = (AnchorRig::new(), None);
        let mut snap = app_logic::MatchSimulationFactory::match_snapshot(1, &rig.def, &rig.def, vec!["kestrel".into(), "kestrel".into()]);
        (snap.fighters[0].facing_right, snap.fighters[0].active_move_id) = (facing_right, "norm_lp".into());
        for t in 2..=6 {
            (snap.fighters[0].kind, snap.fighters[0].state_tick) = (if t < 4 { fight_core::FighterStateKind::AttackStartup } else { fight_core::FighterStateKind::AttackActive }, t);
            snap.tick += 1;
            let (fx, hips, _) = rig.step(&snap, 0.03 * (t - 2) as f32);
            assert_eq!(hips, Vec3::new(0.0, 0.9, 0.0));
            if t >= 4 { assert!((fx - *anchor.get_or_insert(fx)).abs() < 0.01); }
            if t == 4 {
                let (dup, _, _) = rig.step(&snap, 0.06);
                snap.rules.hitstop_remaining = 4;
                let (hs, _, _) = rig.step(&snap, 0.06);
                snap.rules.hitstop_remaining = 0;
                assert!((dup - fx).abs() < 1e-5 && (hs - fx).abs() < 1e-5);
            }
        }
    }
}

#[test]
fn polish_anchor_excludes_airborne_dash_reaction_fallback_and_greybox() {
    let base_rot = Quat::from_rotation_z(0.35);
    let setup = || {
        let mut rig = AnchorRig::new();
        let mut snap = app_logic::MatchSimulationFactory::match_snapshot(1, &rig.def, &rig.def, vec!["kestrel".into(), "kestrel".into()]);
        snap.fighters[0].active_move_id = "norm_lp".into();
        for t in 2..=4 {
            (snap.fighters[0].kind, snap.fighters[0].state_tick) = (if t < 4 { fight_core::FighterStateKind::AttackStartup } else { fight_core::FighterStateKind::AttackActive }, t);
            snap.tick += 1;
            rig.step(&snap, 0.03 * (t - 2) as f32);
        }
        (snap.tick, snap.fighters[0].state_tick) = (snap.tick + 1, 5);
        (rig, snap)
    };
    let cases: [fn(&mut AnchorRig, &mut fight_core::GameSnapshot) -> Option<render_api::RenderSnapshot>; 5] = [
        |_, s| { s.fighters[0].position.y = fight_core::Fixed::from_pixels(-20); None },
        |_, s| { s.fighters[0].kind = fight_core::FighterStateKind::DashForward; None },
        |_, s| { s.fighters[0].kind = fight_core::FighterStateKind::Hitstun; None },
        |r, _| { r.app.world_mut().get_mut::<fighter::Playback>(r.player).unwrap().using_fallback = true; None },
        |r, s| { let mut rnd = r.builder.build(s, "stage1", 1. / 60.); rnd.fighters[0].fighter_id = "greybox".into(); Some(rnd) },
    ];
    for case in cases {
        let (mut rig, mut snap) = setup();
        let (_, _, rot) = match case(&mut rig, &mut snap) {
            Some(rnd) => rig.step_render(rnd, 0.09),
            None => rig.step(&snap, 0.09),
        };
        assert!(rot.angle_between(base_rot) < 1e-5);
    }
}

#[test]
fn polish_anchor_resets_on_cancel_seek_round_roster_facing_and_teleport() {
    fn setup_at_4() -> (AnchorRig, fight_core::GameSnapshot, f32) {
        let mut rig = AnchorRig::new();
        let mut snap = app_logic::MatchSimulationFactory::match_snapshot(1, &rig.def, &rig.def, vec!["kestrel".into(), "kestrel".into()]);
        snap.fighters[0].active_move_id = "norm_lp".into();
        let mut anchor_x = 0.0;
        for t in 2..=4 {
            (snap.fighters[0].kind, snap.fighters[0].state_tick) = (if t < 4 { fight_core::FighterStateKind::AttackStartup } else { fight_core::FighterStateKind::AttackActive }, t);
            snap.tick += 1;
            anchor_x = rig.step(&snap, 0.03 * (t - 2) as f32).0;
        }
        (rig, snap, anchor_x)
    }
    let cases: [(&str, fn(&mut fight_core::GameSnapshot)); 6] = [
        ("cancel", |s| { s.fighters[0].active_move_id = "norm_hp".into(); s.fighters[0].state_tick = 4; }),
        ("seek", |s| { s.fighters[0].state_tick = 2; s.fighters[0].kind = fight_core::FighterStateKind::AttackStartup; }),
        ("round", |s| { s.rules.round_number = 2; s.fighters[0].state_tick = 5; }),
        ("roster", |s| { s.fighter_ids[0] = "bruno".into(); s.fighters[0].state_tick = 5; }),
        ("facing", |s| { s.fighters[0].facing_right = !s.fighters[0].facing_right; s.fighters[0].state_tick = 5; }),
        ("teleport", |s| { s.fighters[0].position.x = fight_core::Fixed::new(s.fighters[0].position.x.raw + 40 * 256); s.fighters[0].state_tick = 5; }),
    ];
    for (name, mutate) in cases {
        let (mut rig, mut snap, anchor) = setup_at_4();
        mutate(&mut snap);
        snap.tick += 1;
        let render = rig.builder.build(&snap, "stage1", 1. / 60.);
        if name == "roster" {
            assert_eq!(render.fighters[0].fighter_id, "bruno");
            assert!(
                super::knows_frames(&render.fighters[0].motion),
                "roster case should keep known move frames after switching to bruno"
            );
        }
        let (fx, _, _) = rig.step_render(render, 0.09);
        assert!((fx - anchor).abs() > 0.02, "{name}: expected anchor reset (fx={fx}, anchor={anchor})");
    }
}

#[test]
fn polish_anchor_starts_at_win_start_without_pre_window_capture() {
    let mut rig = AnchorRig::new();
    let mut snap = app_logic::MatchSimulationFactory::match_snapshot(
        1,
        &rig.def,
        &rig.def,
        vec!["kestrel".into(), "kestrel".into()],
    );
    snap.fighters[0].active_move_id = "norm_lp".into();

    let mut foot_0 = 0.0;
    let mut foot_2 = 0.0;
    for t in 0..=6 {
        snap.fighters[0].kind = if t < 4 {
            fight_core::FighterStateKind::AttackStartup
        } else {
            fight_core::FighterStateKind::AttackActive
        };
        snap.fighters[0].state_tick = t;
        snap.tick += 1;
        let (fx, hips, _) = rig.step(&snap, 0.03 * (t - 2) as f32);
        assert_eq!(hips, Vec3::new(0.0, 0.9, 0.0));
        if t == 0 {
            foot_0 = fx;
        } else if t == 2 {
            foot_2 = fx;
            assert!(
                (foot_2 - foot_0).abs() > 0.04,
                "tick 2 should not be pulled back to tick 0 foot X (foot_0={foot_0}, foot_2={foot_2})"
            );
        } else if t > 2 {
            assert!(
                (fx - foot_2).abs() < 0.01,
                "tick {t} should remain anchored to tick 2 foot X (fx={fx}, foot_2={foot_2})"
            );
        }
    }
}
