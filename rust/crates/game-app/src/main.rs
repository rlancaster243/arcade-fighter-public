use app_logic::{MatchSimulationFactory, RenderSnapshotBuilder};
use bevy::prelude::*;
use fight_core::{ContentPaths, GameSnapshot, InputFrame, Simulation};
use render_bevy::{ArcadeRenderPlugin, LatestRenderSnapshot};

#[derive(Resource)]
struct MatchRuntime {
    sim: Simulation,
    snapshot: GameSnapshot,
    stage_id: String,
    builder: RenderSnapshotBuilder,
}

fn setup_match(mut commands: Commands) {
    let root = ContentPaths::repo_root();
    let p1 = MatchSimulationFactory::load_fighter("kestrel", &root);
    let p2 = MatchSimulationFactory::load_fighter("bruno", &root);
    let stage_id = "stage1".to_string();
    let (sim, _) = MatchSimulationFactory::make("kestrel", &p1, "bruno", &p2, &stage_id, &root)
        .expect("failed to initialize match simulation");
    let snapshot = MatchSimulationFactory::match_snapshot(
        0xC0FFEE,
        &p1,
        &p2,
        vec!["kestrel".to_string(), "bruno".to_string()],
    );
    commands.insert_resource(MatchRuntime {
        sim,
        snapshot,
        stage_id,
        builder: RenderSnapshotBuilder::new(),
    });
}

fn step_fixed_sim(
    mut runtime: ResMut<MatchRuntime>,
    mut latest: ResMut<LatestRenderSnapshot>,
) {
    let inputs = [InputFrame::default(), InputFrame::default()];
    let MatchRuntime {
        sim,
        snapshot,
        stage_id,
        builder,
    } = &mut *runtime;
    if !snapshot.rules.match_over {
        sim.step(&inputs, snapshot);
    }
    latest.0 = Some(builder.build(snapshot, stage_id, 1.0 / 60.0));
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Arcade Fighter 2.5D".into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(ArcadeRenderPlugin)
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .add_systems(Startup, setup_match)
        .add_systems(FixedUpdate, step_fixed_sim)
        .run();
}
