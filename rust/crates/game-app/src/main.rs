mod audio;
mod cli;
mod input;
mod ui;

include!(concat!(env!("OUT_DIR"), "/embedded_meshy_manifest.rs"));

use app_logic::{
    ArcadeRunState, FXEventInbox, FighterDefinitionMap, FighterPick, FighterRoster, MatchMode,
    MatchSetup, MatchSimulationFactory, MenuReducer, MenuScreen, MenuShellState, MoveMetadataTable,
    RenderSnapshotBuilder,
};
use assets_meshy::MeshyManifest;
use bevy::app::AppExit;
use bevy::asset::AssetMetaCheck;
use bevy::asset::io::AssetSourceBuilder;
use bevy::prelude::*;
use fight_core::{
    AIController, CPUAIController, Difficulty, GameSnapshot, PlayerSlot, SeededRNG, Simulation,
};
use render_bevy::{
    ArcadeRenderPlugin, LatestRenderSnapshot, MeshyAssetRootResource, MeshyManifestResource,
};

use crate::audio::{
    AmbientStageAudio, AudioUnlockState, SfxBank, clip_id_for_event, sync_stage_ambient,
    unlock_audio_on_gesture,
};
use crate::cli::AppConfig;
use crate::input::{MatchInputState, collect_menu_commands, sample_combat_inputs};
use crate::ui::{
    HudContainer, MenuBodyText, MenuPanel, MenuTitleText, P1HealthFill, P1LabelText, P1MeterFill,
    P1TrailFill, P2HealthFill, P2LabelText, P2MeterFill, P2TrailFill, RoundBannerText, TimerText,
    setup_ui_overlay, update_ui_overlay,
};

const STAGE_IDS: [&str; 4] = fight_core::StageBoundsLoader::SHIPPED_STAGE_IDS;

#[derive(Resource)]
struct MenuStateResource(MenuShellState);

struct ActiveMatch {
    setup: MatchSetup,
    sim: Simulation,
    snapshot: GameSnapshot,
    stage_id: String,
    builder: RenderSnapshotBuilder,
    sfx_inbox: FXEventInbox,
    move_meta: MoveMetadataTable,
    ai_p2: Option<CPUAIController>,
    ai_rng: SeededRNG,
}

#[derive(Resource, Default)]
struct ActiveMatchResource {
    active: Option<ActiveMatch>,
    match_counter: u64,
}

fn start_match_for_setup(
    setup: &MatchSetup,
    config: &AppConfig,
    match_seed: u64,
) -> Result<ActiveMatch, String> {
    let p1 = MatchSimulationFactory::load_fighter(&setup.p1.id, &config.repo_root);
    let p2 = MatchSimulationFactory::load_fighter(&setup.p2.id, &config.repo_root);
    let stage_id = STAGE_IDS[setup.stage_index % STAGE_IDS.len()].to_string();
    let (sim, _) = MatchSimulationFactory::make(
        &setup.p1.id,
        &p1,
        &setup.p2.id,
        &p2,
        &stage_id,
        &config.repo_root,
    )?;
    let snapshot = MatchSimulationFactory::match_snapshot(
        match_seed,
        &p1,
        &p2,
        vec![setup.p1.id.clone(), setup.p2.id.clone()],
    );
    let defs = FighterDefinitionMap::roster_ordered(&setup.p1.id, &p1, &setup.p2.id, &p2);
    let move_meta = MoveMetadataTable::from_fighter_defs(&defs);
    let ai_p2 = match setup.mode {
        MatchMode::Arcade => Some(CPUAIController::from_difficulty(setup.difficulty, match_seed)),
        MatchMode::Versus => None,
    };

    Ok(ActiveMatch {
        setup: setup.clone(),
        sim,
        snapshot,
        stage_id,
        builder: RenderSnapshotBuilder::new().with_definitions(
            FighterDefinitionMap::keyed_by_roster_pick(&setup.p1.id, &p1, &setup.p2.id, &p2),
        ),
        sfx_inbox: FXEventInbox::new(),
        move_meta,
        ai_p2,
        ai_rng: SeededRNG::new(match_seed ^ 0x5A5A_1234),
    })
}

fn init_app_state(
    mut commands: Commands,
    config: Res<AppConfig>,
    asset_server: Res<AssetServer>,
    mut menu: ResMut<MenuStateResource>,
    mut active_match: ResMut<ActiveMatchResource>,
    mut latest: ResMut<LatestRenderSnapshot>,
) {
    let bank = SfxBank::load_from_content(&config.content_dir, &asset_server);
    commands.insert_resource(bank);

    // Build an initial attract/background match so the 3D arena is immediately visible.
    let p1_idx = config
        .initial_p1
        .as_deref()
        .map(FighterRoster::index_of)
        .unwrap_or(0);
    let p2_idx = config
        .initial_p2
        .as_deref()
        .map(FighterRoster::index_of)
        .unwrap_or(1);
    let stage_index = config.initial_stage.unwrap_or(0) % STAGE_IDS.len();
    let initial_setup = MatchSetup {
        mode: MatchMode::Arcade,
        p1: FighterPick::from_index(p1_idx as isize),
        p2: FighterPick::from_index(p2_idx as isize),
        stage_index,
        arcade_run: Some(ArcadeRunState::new()),
        difficulty: Difficulty::Normal,
    };

    menu.0.stage_cursor = stage_index;
    if config.quick_match {
        menu.0.screen = MenuScreen::InMatch(initial_setup.clone());
    }

    active_match.match_counter += 1;
    let seed = 0xC0FFEE_u64.wrapping_add(active_match.match_counter);
    if let Ok(mut m) = start_match_for_setup(&initial_setup, &config, seed) {
        latest.0 = Some(m.builder.build(&m.snapshot, &m.stage_id, 1.0 / 60.0));
        if config.quick_match {
            active_match.active = Some(m);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_menu_and_transitions(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    config: Res<AppConfig>,
    audio_unlock: Res<AudioUnlockState>,
    mut menu: ResMut<MenuStateResource>,
    mut active_match: ResMut<ActiveMatchResource>,
    mut latest: ResMut<LatestRenderSnapshot>,
    mut sfx_bank: ResMut<SfxBank>,
    ambient_query: Query<Entity, With<AmbientStageAudio>>,
    mut exit_events: MessageWriter<AppExit>,
) {
    let commands_in = collect_menu_commands(&keys, &gamepads);
    let prev_screen = menu.0.screen.clone();
    let prev_stage_cursor = menu.0.stage_cursor;
    for cmd in commands_in {
        MenuReducer::reduce(&mut menu.0, cmd);
    }
    if menu.0.stage_cursor != prev_stage_cursor
        && matches!(
            menu.0.screen,
            MenuScreen::CharacterSelect(_) | MenuScreen::VersusSetup
        )
    {
        if let Some(snap) = latest.0.as_mut() {
            snap.stage_id = STAGE_IDS[menu.0.stage_cursor % STAGE_IDS.len()].to_string();
        }
    }

    if menu.0.requested_quit {
        exit_events.write(AppExit::Success);
        return;
    }

    // Start a fresh match whenever transitioning into `InMatch` from a non-paused screen.
    if let MenuScreen::InMatch(setup) = menu.0.screen.clone() {
        let came_from_pause = matches!(prev_screen, MenuScreen::MatchPaused(_));
        let needs_new_match = active_match.active.is_none()
            || (!came_from_pause
                && active_match
                    .active
                    .as_ref()
                    .is_none_or(|a| a.setup != setup || a.snapshot.rules.match_over));
        if needs_new_match {
            active_match.match_counter += 1;
            let seed = 0xA11CE_u64.wrapping_add(active_match.match_counter.wrapping_mul(31));
            match start_match_for_setup(&setup, &config, seed) {
                Ok(mut started) => {
                    latest.0 = Some(
                        started
                            .builder
                            .build(&started.snapshot, &started.stage_id, 1.0 / 60.0),
                    );
                    active_match.active = Some(started);
                }
                Err(err) => {
                    MenuReducer::abort_failed_match_start(&mut menu.0, err);
                }
            }
        }
    }

    let master_vol = (menu.0.preferences.sfx_volume_percent as f32 / 100.0).clamp(0.0, 1.0);
    let active_stage = match &menu.0.screen {
        MenuScreen::InMatch(_) | MenuScreen::MatchPaused(_) => {
            active_match.active.as_ref().map(|a| a.stage_id.as_str())
        }
        _ => None,
    };
    sync_stage_ambient(
        &mut commands,
        &mut sfx_bank,
        &ambient_query,
        active_stage,
        master_vol,
        audio_unlock.unlocked,
    );
}

#[allow(clippy::too_many_arguments)]
fn step_fixed_sim(
    mut commands: Commands,
    mut menu: ResMut<MenuStateResource>,
    mut active_match: ResMut<ActiveMatchResource>,
    input_state: Res<MatchInputState>,
    audio_unlock: Res<AudioUnlockState>,
    sfx_bank: Res<SfxBank>,
    mut latest: ResMut<LatestRenderSnapshot>,
) {
    if !matches!(menu.0.screen, MenuScreen::InMatch(_)) {
        return;
    }
    let Some(active) = active_match.active.as_mut() else {
        return;
    };

    if !active.snapshot.rules.match_over {
        let p2_frame = match active.ai_p2 {
            Some(ai) => ai.inputs(PlayerSlot::P2, &active.snapshot, &mut active.ai_rng),
            None => input_state.p2_frame,
        };
        let inputs = [input_state.p1_frame, p2_frame];
        active.sim.step(&inputs, &mut active.snapshot);
    }

    // Play deduplicated combat SFX events from this tick.
    active.sfx_inbox.receive(&active.snapshot);
    let events = active.sfx_inbox.drain();
    let master_vol = (menu.0.preferences.sfx_volume_percent as f32 / 100.0).clamp(0.0, 1.0);
    for event in &events {
        if let Some(clip_id) = clip_id_for_event(
            event,
            &active.snapshot,
            Some(&active.move_meta),
            active.builder.definitions(),
        ) {
            sfx_bank.play_clip(&mut commands, clip_id, master_vol, audio_unlock.unlocked);
        }
    }

    latest.0 = Some(
        active
            .builder
            .build(&active.snapshot, &active.stage_id, 1.0 / 60.0),
    );

    if active.snapshot.rules.match_over {
        menu.0 = MenuReducer::finish_match(&menu.0, &active.snapshot);
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn sync_ui_system(
    menu: Res<MenuStateResource>,
    latest: Res<LatestRenderSnapshot>,
    hud_vis: Query<&mut Visibility, (With<HudContainer>, Without<MenuPanel>)>,
    panel_vis: Query<&mut Visibility, (With<MenuPanel>, Without<HudContainer>)>,
    bar_nodes: ParamSet<(
        Query<&mut Node, With<P1HealthFill>>,
        Query<&mut Node, With<P1TrailFill>>,
        Query<&mut Node, With<P2HealthFill>>,
        Query<&mut Node, With<P2TrailFill>>,
        Query<&mut Node, With<P1MeterFill>>,
        Query<&mut Node, With<P2MeterFill>>,
    )>,
    texts: ParamSet<(
        Query<&mut Text, With<TimerText>>,
        Query<&mut Text, With<P1LabelText>>,
        Query<&mut Text, With<P2LabelText>>,
        Query<&mut Text, With<RoundBannerText>>,
        Query<&mut Text, With<MenuTitleText>>,
        Query<&mut Text, With<MenuBodyText>>,
    )>,
) {
    update_ui_overlay(
        &menu.0,
        latest.0.as_ref(),
        hud_vis,
        panel_vis,
        bar_nodes,
        texts,
    );
}

fn load_meshy_assets(config: &AppConfig) -> (MeshyManifest, Option<std::path::PathBuf>) {
    #[cfg(target_arch = "wasm32")]
    {
        let manifest = EMBEDDED_MESHY_MANIFEST
            .and_then(|json| MeshyManifest::from_json_str(json).ok())
            .unwrap_or_else(MeshyManifest::placeholder_default);
        (manifest, config.assets_dir.clone())
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = EMBEDDED_MESHY_MANIFEST;
        let loaded = MeshyManifest::load_from_dir_or_default(config.assets_dir.as_deref());
        (loaded.manifest, loaded.asset_root)
    }
}

fn primary_window() -> Window {
    #[cfg(target_arch = "wasm32")]
    {
        let scale_factor_override = web_sys::window().and_then(|win| {
            let dpr = win.device_pixel_ratio() as f32;
            if !dpr.is_finite() || dpr <= 0.0 {
                return None;
            }
            let coarse = win
                .match_media("(pointer: coarse)")
                .ok()
                .flatten()
                .is_some_and(|m| m.matches());
            let narrow = win
                .inner_width()
                .ok()
                .and_then(|v| v.as_f64())
                .is_some_and(|w| w <= 1024.0);
            let cap = if coarse || narrow { 1.5 } else { 2.0 };
            (dpr > cap).then_some(cap)
        });
        let mut window = Window {
            title: "Arcade Fighter 2.5D".into(),
            canvas: Some("#arcade-fighter-canvas".into()),
            fit_canvas_to_parent: true,
            prevent_default_event_handling: true,
            ..default()
        };
        if let Some(scale) = scale_factor_override {
            window.resolution.set_scale_factor_override(Some(scale));
        }
        window
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        Window {
            title: "Arcade Fighter 2.5D".into(),
            resolution: (1280, 720).into(),
            ..default()
        }
    }
}

fn main() {
    #[cfg(target_arch = "wasm32")]
    console_error_panic_hook::set_once();

    let config = AppConfig::parse_from_env_and_args();
    let (meshy_manifest, meshy_asset_root) = load_meshy_assets(&config);

    let mut app = App::new();

    if let Some(ref meshy_dir) = meshy_asset_root {
        let dir_str = meshy_dir.to_string_lossy().into_owned();
        app.register_asset_source("meshy", AssetSourceBuilder::platform_default(&dir_str, None));
    }
    let content_dir_str = config.content_dir.to_string_lossy().into_owned();
    app.register_asset_source(
        "content",
        AssetSourceBuilder::platform_default(&content_dir_str, None),
    );

    #[cfg(target_arch = "wasm32")]
    app.insert_resource(bevy::light::DirectionalLightShadowMap { size: 1024 });

    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                meta_check: AssetMetaCheck::Never,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(primary_window()),
                ..default()
            }),
    )
    .add_plugins(ArcadeRenderPlugin)
    .insert_resource(config)
    .insert_resource(MeshyManifestResource(meshy_manifest))
    .insert_resource(MeshyAssetRootResource(meshy_asset_root))
    .insert_resource(MenuStateResource(MenuShellState::default()))
    .insert_resource(ActiveMatchResource::default())
    .insert_resource(MatchInputState::default())
    .insert_resource(AudioUnlockState::default())
    .insert_resource(Time::<Fixed>::from_hz(60.0))
    .add_systems(Startup, (setup_ui_overlay, init_app_state))
    .add_systems(
        Update,
        (
            unlock_audio_on_gesture,
            sample_combat_inputs,
            handle_menu_and_transitions,
            sync_ui_system,
        )
            .chain(),
    )
    .add_systems(FixedUpdate, step_fixed_sim)
    .run();
}
