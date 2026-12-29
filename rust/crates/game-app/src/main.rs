mod audio;
mod cli;
mod input;
mod ui;

include!(concat!(env!("OUT_DIR"), "/embedded_meshy_manifest.rs"));

use app_logic::{
    ArcadeRunState, CharacterSelectContext, FXEventInbox, FighterDefinitionMap, FighterPick,
    FighterRoster, MatchMode, MatchSetup, MatchSimulationFactory, MenuCommand, MenuReducer,
    MenuScreen, MenuShellState, MoveMetadataTable, RenderSnapshotBuilder, StageSelectContext,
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
    ArcadeRenderPlugin, FighterLoadRetry, FighterPreloadRequest, FighterReadiness,
    LatestRenderSnapshot, MeshyAssetRootResource, MeshyManifestResource,
};

use crate::audio::{
    AmbientStageAudio, AudioUnlockState, SfxBank, clip_id_for_event, sync_stage_ambient,
    unlock_audio_on_gesture,
};
use crate::cli::AppConfig;
use crate::input::{MatchInputState, collect_menu_commands, sample_combat_inputs};
use crate::ui::prematch::{PreMatchPhase, PreMatchState};
use crate::ui::{
    HudContainer, MenuBodyText, MenuPanel, MenuTitleText, P1HealthFill, P1LabelText, P1MeterFill,
    P1TrailFill, P2HealthFill, P2LabelText, P2MeterFill, P2TrailFill, RoundBannerText, TimerText,
    setup_ui_overlay, update_ui_overlay,
};

const STAGE_IDS: [&str; 4] = fight_core::StageBoundsLoader::SHIPPED_STAGE_IDS;

#[derive(Resource)]
struct MenuStateResource(MenuShellState);

#[derive(Resource, Default)]
struct PreloadDebouncer {
    pending: Vec<(String, render_api::FighterSkinId)>,
    elapsed: f32,
}

struct ActiveMatch {
    #[allow(dead_code)]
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
    mut prematch: ResMut<PreMatchState>,
) {
    let mut bank = SfxBank::load_from_content(&config.content_dir);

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
        let mut snap = m.builder.build(&m.snapshot, &m.stage_id, 1.0 / 60.0);
        if config.quick_match {
            bank.preload_combat_clips(&asset_server);
            active_match.active = Some(m);
            prematch.phase = PreMatchPhase::WaitingForFighters { total_secs: 0.0 };
        } else {
            snap.stage_id = STAGE_IDS[menu.0.stage_cursor % STAGE_IDS.len()].to_string();
            snap.fighters.clear();
        }
        latest.0 = Some(snap);
    }

    commands.insert_resource(bank);
}

fn preload_pair(p1_id: &str, p2_id: &str) -> Vec<(String, render_api::FighterSkinId)> {
    let p2_skin = if p2_id == p1_id {
        render_api::FighterSkinId::Alternate
    } else {
        render_api::FighterSkinId::Primary
    };
    vec![
        (p1_id.to_string(), render_api::FighterSkinId::Primary),
        (p2_id.to_string(), p2_skin),
    ]
}

fn update_fighter_preload(
    time: Res<Time>,
    menu: Res<MenuStateResource>,
    mut debouncer: ResMut<PreloadDebouncer>,
    mut preload: ResMut<FighterPreloadRequest>,
) {
    match &menu.0.screen {
        MenuScreen::Title
        | MenuScreen::MainMenu
        | MenuScreen::Settings(_)
        | MenuScreen::ArcadeLadder
        | MenuScreen::VersusSetup => {
            preload.targets.clear();
            debouncer.pending.clear();
            debouncer.elapsed = 0.0;
        }
        MenuScreen::CharacterSelect(ctx) => {
            let desired = match ctx {
                CharacterSelectContext::Arcade { .. } => vec![
                    (
                        FighterPick::from_index(menu.0.character_cursor as isize).id,
                        render_api::FighterSkinId::Primary,
                    ),
                    (
                        FighterPick::from_index(menu.0.character_cursor as isize + 1).id,
                        render_api::FighterSkinId::Primary,
                    ),
                ],
                CharacterSelectContext::Versus { selecting, p1, .. } => {
                    let cursor_id = FighterPick::from_index(menu.0.character_cursor as isize).id;
                    if *selecting == PlayerSlot::P1 {
                        vec![(cursor_id, render_api::FighterSkinId::Primary)]
                    } else if let Some(p1_pick) = p1 {
                        preload_pair(&p1_pick.id, &cursor_id)
                    } else {
                        vec![(cursor_id, render_api::FighterSkinId::Primary)]
                    }
                }
            };
            if desired != debouncer.pending {
                debouncer.pending = desired;
                debouncer.elapsed = 0.0;
            } else {
                debouncer.elapsed += time.delta_secs();
                if debouncer.elapsed >= 0.20 {
                    preload.targets = debouncer.pending.clone();
                }
            }
        }
        MenuScreen::StageSelect(StageSelectContext::Arcade { p1, cpu }) => {
            preload.targets = preload_pair(&p1.id, &cpu.id);
        }
        MenuScreen::StageSelect(StageSelectContext::Versus { p1, p2 }) => {
            preload.targets = preload_pair(&p1.id, &p2.id);
        }
        MenuScreen::InMatch(setup) | MenuScreen::MatchPaused(setup) => {
            preload.targets = preload_pair(&setup.p1.id, &setup.p2.id);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_menu_and_transitions(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    config: Res<AppConfig>,
    asset_server: Res<AssetServer>,
    audio_unlock: Res<AudioUnlockState>,
    mut menu: ResMut<MenuStateResource>,
    mut active_match: ResMut<ActiveMatchResource>,
    mut latest: ResMut<LatestRenderSnapshot>,
    mut prematch: ResMut<PreMatchState>,
    mut sfx_bank: ResMut<SfxBank>,
    ambient_query: Query<Entity, With<AmbientStageAudio>>,
    mut exit_events: MessageWriter<AppExit>,
) {
    let prev_screen = menu.0.screen.clone();
    let prev_stage_cursor = menu.0.stage_cursor;
    if !(matches!(menu.0.screen, MenuScreen::InMatch(_))
        && matches!(prematch.phase, PreMatchPhase::Failed { .. }))
    {
        let commands_in = collect_menu_commands(&keys, &gamepads);
        for cmd in commands_in {
            MenuReducer::reduce(&mut menu.0, cmd);
        }
    }
    if menu.0.stage_cursor != prev_stage_cursor
        && matches!(
            menu.0.screen,
            MenuScreen::CharacterSelect(_) | MenuScreen::StageSelect(_) | MenuScreen::VersusSetup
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

    if matches!(
        menu.0.screen,
        MenuScreen::Title
            | MenuScreen::MainMenu
            | MenuScreen::Settings(_)
            | MenuScreen::ArcadeLadder
            | MenuScreen::VersusSetup
            | MenuScreen::CharacterSelect(_)
            | MenuScreen::StageSelect(_)
    ) {
        if let Some(snap) = latest.0.as_mut() {
            snap.stage_id = STAGE_IDS[menu.0.stage_cursor % STAGE_IDS.len()].to_string();
            snap.fighters.clear();
        }
    }

    // Start a fresh match on every entry into `InMatch` from a menu; keep the current match
    // and pre-match phase when already in `InMatch` or resuming from `MatchPaused`.
    if let MenuScreen::InMatch(setup) = menu.0.screen.clone() {
        let came_from_pause = matches!(prev_screen, MenuScreen::MatchPaused(_));
        let came_from_in_match = matches!(prev_screen, MenuScreen::InMatch(_));
        let needs_new_match =
            active_match.active.is_none() || (!came_from_pause && !came_from_in_match);
        if needs_new_match {
            active_match.match_counter += 1;
            let seed = 0xA11CE_u64.wrapping_add(active_match.match_counter.wrapping_mul(31));
            match start_match_for_setup(&setup, &config, seed) {
                Ok(mut started) => {
                    sfx_bank.preload_combat_clips(&asset_server);
                    latest.0 = Some(
                        started
                            .builder
                            .build(&started.snapshot, &started.stage_id, 1.0 / 60.0),
                    );
                    active_match.active = Some(started);
                    prematch.phase = PreMatchPhase::WaitingForFighters { total_secs: 0.0 };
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
        &asset_server,
        &ambient_query,
        active_stage,
        master_vol,
        audio_unlock.unlocked,
    );
}

#[allow(clippy::too_many_arguments)]
fn update_prematch_hold(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut menu: ResMut<MenuStateResource>,
    readiness: Res<FighterReadiness>,
    mut prematch: ResMut<PreMatchState>,
    mut retry: ResMut<FighterLoadRetry>,
) {
    prematch.loaded_assets = readiness.loaded_assets();
    prematch.total_assets = readiness.total_assets();

    if !matches!(menu.0.screen, MenuScreen::InMatch(_)) {
        if !matches!(menu.0.screen, MenuScreen::MatchPaused(_)) {
            prematch.phase = PreMatchPhase::Inactive;
        }
        return;
    }

    let mut next_phase: Option<PreMatchPhase> = None;

    match &mut prematch.phase {
        PreMatchPhase::WaitingForFighters { total_secs } => {
            if readiness.has_failed() {
                next_phase = Some(PreMatchPhase::Failed {
                    reason: readiness
                        .failure_reason()
                        .unwrap_or("Failed to load fighter model.")
                        .to_string(),
                });
            } else if readiness.all_ready() {
                next_phase = Some(PreMatchPhase::OpeningIntro {
                    remaining_secs: 1.5,
                });
            } else {
                *total_secs += time.delta_secs();
                if *total_secs >= 120.0 {
                    next_phase = Some(PreMatchPhase::Failed {
                        reason: "Loading timed out (120s).".into(),
                    });
                }
            }
        }
        PreMatchPhase::OpeningIntro { remaining_secs } => {
            *remaining_secs -= time.delta_secs();
            if *remaining_secs <= 0.0 {
                next_phase = Some(PreMatchPhase::Live);
            }
        }
        PreMatchPhase::Failed { .. } => {
            let cmds = collect_menu_commands(&keys, &gamepads);
            if cmds.contains(&MenuCommand::Confirm) {
                retry.0 = retry.0.wrapping_add(1);
                next_phase = Some(PreMatchPhase::WaitingForFighters { total_secs: 0.0 });
            } else if cmds.contains(&MenuCommand::Back) {
                MenuReducer::back_to_stage_select(&mut menu.0);
                next_phase = Some(PreMatchPhase::Inactive);
            }
        }
        PreMatchPhase::Live | PreMatchPhase::Inactive => {}
    }

    if let Some(phase) = next_phase {
        prematch.phase = phase;
    }
}

#[allow(clippy::too_many_arguments)]
fn step_fixed_sim(
    mut commands: Commands,
    mut menu: ResMut<MenuStateResource>,
    mut active_match: ResMut<ActiveMatchResource>,
    prematch: Res<PreMatchState>,
    input_state: Res<MatchInputState>,
    audio_unlock: Res<AudioUnlockState>,
    asset_server: Res<AssetServer>,
    mut sfx_bank: ResMut<SfxBank>,
    mut latest: ResMut<LatestRenderSnapshot>,
) {
    if !matches!(menu.0.screen, MenuScreen::InMatch(_)) || !prematch.sim_allowed() {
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
            sfx_bank.play_clip(
                &mut commands,
                &asset_server,
                clip_id,
                master_vol,
                audio_unlock.unlocked,
            );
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
    .init_resource::<PreloadDebouncer>()
    .init_resource::<PreMatchState>()
    .insert_resource(Time::<Fixed>::from_hz(60.0))
    .add_systems(Startup, (setup_ui_overlay, init_app_state))
    .add_systems(
        Update,
        (
            unlock_audio_on_gesture,
            sample_combat_inputs,
            handle_menu_and_transitions,
            update_prematch_hold,
            update_fighter_preload,
            sync_ui_system,
        )
            .chain(),
    )
    .add_systems(FixedUpdate, step_fixed_sim)
    .run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prematch_hold_preserves_exact_simulation_trace() {
        let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let p1_pick = FighterPick::from_index(0);
        let p2_pick = FighterPick::from_index(1);
        let stage_id = STAGE_IDS[0];
        let seed = 0xDEAD_BEEF_u64;

        let p1_def = MatchSimulationFactory::load_fighter(&p1_pick.id, &repo_root);
        let p2_def = MatchSimulationFactory::load_fighter(&p2_pick.id, &repo_root);

        let (mut sim_immediate, _) = MatchSimulationFactory::make(
            &p1_pick.id,
            &p1_def,
            &p2_pick.id,
            &p2_def,
            stage_id,
            &repo_root,
        )
        .expect("immediate match sim");
        let mut snap_immediate = MatchSimulationFactory::match_snapshot(
            seed,
            &p1_def,
            &p2_def,
            vec![p1_pick.id.clone(), p2_pick.id.clone()],
        );

        let (sim_held, _) = MatchSimulationFactory::make(
            &p1_pick.id,
            &p1_def,
            &p2_pick.id,
            &p2_def,
            stage_id,
            &repo_root,
        )
        .expect("held match sim");
        let snap_held = MatchSimulationFactory::match_snapshot(
            seed,
            &p1_def,
            &p2_def,
            vec![p1_pick.id.clone(), p2_pick.id.clone()],
        );

        // Generate 120 ticks of deterministic inputs and step immediate sim right away.
        let ai_p1 = CPUAIController::from_difficulty(Difficulty::Normal, seed ^ 0x1111);
        let ai_p2 = CPUAIController::from_difficulty(Difficulty::Normal, seed ^ 0x2222);
        let mut rng_p1 = SeededRNG::new(seed ^ 0x3333);
        let mut rng_p2 = SeededRNG::new(seed ^ 0x4444);

        let mut recorded_inputs = Vec::with_capacity(120);
        for _ in 0..120 {
            let f1 = ai_p1.inputs(PlayerSlot::P1, &snap_immediate, &mut rng_p1);
            let f2 = ai_p2.inputs(PlayerSlot::P2, &snap_immediate, &mut rng_p2);
            let pair = [f1, f2];
            recorded_inputs.push(pair);
            sim_immediate.step(&pair, &mut snap_immediate);
        }

        // Run the real `update_prematch_hold` and `step_fixed_sim` systems in a headless App.
        let setup = MatchSetup {
            mode: MatchMode::Versus,
            p1: p1_pick.clone(),
            p2: p2_pick.clone(),
            stage_index: 0,
            arcade_run: None,
            difficulty: Difficulty::Normal,
        };
        let defs = FighterDefinitionMap::roster_ordered(&p1_pick.id, &p1_def, &p2_pick.id, &p2_def);
        let move_meta = MoveMetadataTable::from_fighter_defs(&defs);
        let mut builder = RenderSnapshotBuilder::new().with_definitions(
            FighterDefinitionMap::keyed_by_roster_pick(&p1_pick.id, &p1_def, &p2_pick.id, &p2_def),
        );
        let initial_render_snap = builder.build(&snap_held, stage_id, 1.0 / 60.0);
        let mut empty_render_snap = initial_render_snap.clone();
        empty_render_snap.fighters.clear();

        let held_active = ActiveMatch {
            setup: setup.clone(),
            sim: sim_held,
            snapshot: snap_held,
            stage_id: stage_id.to_string(),
            builder,
            sfx_inbox: FXEventInbox::new(),
            move_meta,
            ai_p2: None,
            ai_rng: SeededRNG::new(seed),
        };

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            ArcadeRenderPlugin,
        ))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_asset::<bevy::gltf::Gltf>()
        .init_asset::<AnimationClip>()
        .init_asset::<AnimationGraph>()
        .init_asset::<AudioSource>()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(100),
        ))
        .init_resource::<ButtonInput<KeyCode>>()
        .insert_resource(MeshyAssetRootResource(None))
        .insert_resource(LatestRenderSnapshot(Some(empty_render_snap)))
        .insert_resource(MenuStateResource(MenuShellState {
            screen: MenuScreen::InMatch(setup),
            ..Default::default()
        }))
        .insert_resource(ActiveMatchResource {
            active: Some(held_active),
            match_counter: 1,
        })
        .insert_resource(PreMatchState {
            phase: PreMatchPhase::WaitingForFighters { total_secs: 0.0 },
            loaded_assets: 0,
            total_assets: 2,
        })
        .init_resource::<MatchInputState>()
        .init_resource::<AudioUnlockState>()
        .insert_resource(SfxBank::load_from_content(&repo_root.join("Content")))
        .add_systems(Update, update_prematch_hold)
        .add_systems(FixedUpdate, step_fixed_sim);

        // Hold in WaitingForFighters while no fighter snapshot is published (readiness Idle).
        for _ in 0..5 {
            app.update();
            app.world_mut().run_schedule(FixedUpdate);
            assert!(matches!(
                app.world().resource::<PreMatchState>().phase,
                PreMatchPhase::WaitingForFighters { .. }
            ));
            assert_eq!(
                app.world()
                    .resource::<ActiveMatchResource>()
                    .active
                    .as_ref()
                    .unwrap()
                    .snapshot
                    .tick,
                0
            );
        }

        // Publish fighter snapshot so ArcadeRenderPlugin marks fighters Ready -> OpeningIntro.
        app.world_mut().resource_mut::<LatestRenderSnapshot>().0 = Some(initial_render_snap);
        app.update();
        app.update();
        assert!(matches!(
            app.world().resource::<PreMatchState>().phase,
            PreMatchPhase::OpeningIntro { .. }
        ));
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(
            app.world()
                .resource::<ActiveMatchResource>()
                .active
                .as_ref()
                .unwrap()
                .snapshot
                .tick,
            0
        );

        // Advance past the 1.5 s opening intro so update_prematch_hold transitions to Live.
        for _ in 0..20 {
            app.update();
            if app.world().resource::<PreMatchState>().sim_allowed() {
                break;
            }
        }
        assert!(app.world().resource::<PreMatchState>().sim_allowed());

        // Step the real step_fixed_sim system with the exact same 120 input frames.
        for pair in &recorded_inputs {
            {
                let mut input = app.world_mut().resource_mut::<MatchInputState>();
                input.p1_frame = pair[0];
                input.p2_frame = pair[1];
            }
            app.world_mut().run_schedule(FixedUpdate);
        }

        let snap_held = &app
            .world()
            .resource::<ActiveMatchResource>()
            .active
            .as_ref()
            .unwrap()
            .snapshot;
        assert_eq!(snap_immediate.tick, snap_held.tick);
        assert_eq!(snap_immediate.rules.match_over, snap_held.rules.match_over);
        assert_eq!(
            format!("{:?}", snap_immediate.rules),
            format!("{:?}", snap_held.rules)
        );
        assert_eq!(
            format!("{:?}", snap_immediate.fighters),
            format!("{:?}", snap_held.fighters)
        );
    }

    #[test]
    fn reentering_same_unfinished_match_starts_fresh_wait_while_pause_resume_keeps_state() {
        let repo_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let setup = MatchSetup {
            mode: MatchMode::Arcade,
            p1: FighterPick::from_index(0),
            p2: FighterPick::from_index(1),
            stage_index: 0,
            arcade_run: Some(ArcadeRunState::new()),
            difficulty: Difficulty::Normal,
        };
        let config = AppConfig {
            assets_dir: None,
            content_dir: repo_root.join("Content"),
            repo_root: repo_root.clone(),
            quick_match: false,
            initial_p1: None,
            initial_p2: None,
            initial_stage: None,
        };

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<AudioSource>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(config)
            .init_resource::<AudioUnlockState>()
            .init_resource::<FighterReadiness>()
            .init_resource::<FighterLoadRetry>()
            .insert_resource(MenuStateResource(MenuShellState {
                screen: MenuScreen::StageSelect(StageSelectContext::Arcade {
                    p1: setup.p1.clone(),
                    cpu: setup.p2.clone(),
                }),
                stage_cursor: 0,
                ..Default::default()
            }))
            .init_resource::<ActiveMatchResource>()
            .init_resource::<LatestRenderSnapshot>()
            .init_resource::<PreMatchState>()
            .insert_resource(SfxBank::load_from_content(&repo_root.join("Content")))
            .add_systems(
                Update,
                (handle_menu_and_transitions, update_prematch_hold).chain(),
            );

        let press = |app: &mut App, key: KeyCode| {
            let mut k = ButtonInput::<KeyCode>::default();
            k.press(key);
            *app.world_mut().resource_mut::<ButtonInput<KeyCode>>() = k;
            app.update();
            *app.world_mut().resource_mut::<ButtonInput<KeyCode>>() = ButtonInput::default();
        };

        // Confirm from StageSelect -> starts fresh match and WaitingForFighters.
        press(&mut app, KeyCode::Enter);
        assert!(matches!(
            app.world().resource::<MenuStateResource>().0.screen,
            MenuScreen::InMatch(_)
        ));
        assert!(matches!(
            app.world().resource::<PreMatchState>().phase,
            PreMatchPhase::WaitingForFighters { .. }
        ));

        // Simulate live match at tick 42.
        app.world_mut().resource_mut::<PreMatchState>().phase = PreMatchPhase::Live;
        app.world_mut()
            .resource_mut::<ActiveMatchResource>()
            .active
            .as_mut()
            .unwrap()
            .snapshot
            .tick = 42;

        // Pause -> Resume must keep tick 42 and PreMatchPhase::Live.
        press(&mut app, KeyCode::Escape);
        assert!(matches!(
            app.world().resource::<MenuStateResource>().0.screen,
            MenuScreen::MatchPaused(_)
        ));
        press(&mut app, KeyCode::Escape);
        assert!(matches!(
            app.world().resource::<MenuStateResource>().0.screen,
            MenuScreen::InMatch(_)
        ));
        assert_eq!(app.world().resource::<PreMatchState>().phase, PreMatchPhase::Live);
        assert_eq!(
            app.world()
                .resource::<ActiveMatchResource>()
                .active
                .as_ref()
                .unwrap()
                .snapshot
                .tick,
            42
        );

        // Quit from pause to MainMenu -> Inactive, then re-enter the same match -> fresh match & wait.
        press(&mut app, KeyCode::Escape);
        press(&mut app, KeyCode::ArrowDown);
        press(&mut app, KeyCode::Enter);
        assert!(matches!(
            app.world().resource::<MenuStateResource>().0.screen,
            MenuScreen::MainMenu
        ));
        assert_eq!(
            app.world().resource::<PreMatchState>().phase,
            PreMatchPhase::Inactive
        );

        // Re-enter the exact same setup via StageSelect -> Confirm.
        app.world_mut().resource_mut::<MenuStateResource>().0.screen =
            MenuScreen::StageSelect(StageSelectContext::Arcade {
                p1: setup.p1.clone(),
                cpu: setup.p2.clone(),
            });
        press(&mut app, KeyCode::Enter);
        assert!(matches!(
            app.world().resource::<MenuStateResource>().0.screen,
            MenuScreen::InMatch(_)
        ));
        assert!(matches!(
            app.world().resource::<PreMatchState>().phase,
            PreMatchPhase::WaitingForFighters { .. }
        ));
        assert_eq!(
            app.world()
                .resource::<ActiveMatchResource>()
                .active
                .as_ref()
                .unwrap()
                .snapshot
                .tick,
            0
        );

        // Back from Failed -> StageSelect via MenuReducer, then re-enter -> fresh WaitingForFighters.
        app.world_mut().resource_mut::<PreMatchState>().phase = PreMatchPhase::Failed {
            reason: "load error".into(),
        };
        press(&mut app, KeyCode::Escape);
        assert!(matches!(
            app.world().resource::<MenuStateResource>().0.screen,
            MenuScreen::StageSelect(_)
        ));
        assert_eq!(
            app.world().resource::<PreMatchState>().phase,
            PreMatchPhase::Inactive
        );
        press(&mut app, KeyCode::Enter);
        assert!(matches!(
            app.world().resource::<PreMatchState>().phase,
            PreMatchPhase::WaitingForFighters { .. }
        ));
    }

    #[test]
    fn preload_debouncer_does_not_publish_intermediate_targets() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(50),
            ))
            .init_resource::<PreloadDebouncer>()
            .init_resource::<FighterPreloadRequest>()
            .insert_resource(MenuStateResource(MenuShellState {
                screen: MenuScreen::CharacterSelect(CharacterSelectContext::Arcade {
                    player_fighter: FighterPick::from_index(0),
                }),
                character_cursor: 0,
                ..Default::default()
            }))
            .add_systems(Update, update_fighter_preload);

        let pair = |cursor: usize| {
            vec![
                (
                    FighterPick::from_index(cursor as isize).id,
                    render_api::FighterSkinId::Primary,
                ),
                (
                    FighterPick::from_index(cursor as isize + 1).id,
                    render_api::FighterSkinId::Primary,
                ),
            ]
        };

        app.update();
        for cursor in 1..=3 {
            app.world_mut()
                .resource_mut::<MenuStateResource>()
                .0
                .character_cursor = cursor;
            app.update();
            app.update();
            let targets = app
                .world()
                .resource::<FighterPreloadRequest>()
                .targets
                .clone();
            assert_ne!(targets, pair(1));
            assert_ne!(targets, pair(2));
        }
        for _ in 0..8 {
            app.update();
        }
        let targets = app
            .world()
            .resource::<FighterPreloadRequest>()
            .targets
            .clone();
        assert_eq!(targets, pair(3));
    }
}
