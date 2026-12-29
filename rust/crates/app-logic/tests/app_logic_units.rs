use std::collections::{BTreeMap, HashSet};

use app_logic::{
    CharacterSelectContext, CombatPresentation, DirectionComposer, FXClock, FXEventInbox,
    FightCameraMath, FighterPick, FighterRoster, KeyCode, MatchMode, MatchSimulationFactory,
    MenuCommand, MenuReducer, MenuScreen, MenuShellState, PlayerKeyBindings,
    RenderSnapshotBuilder, SpriteSelection, StageRoster, StageSelectContext, ViewScaleMath,
    WorldToScene,
};
use fight_core::{
    Button, ComboScaling, ContentPaths, Direction, FighterState, FighterStateKind, Fixed,
    GameEvent, GameEventKind, InputFrame, MoveInputKind, PlayerSlot, SimulationBootstrap,
    StageBoundsLoader,
};

#[test]
fn menu_reducer_walks_title_to_arcade_match_and_pause() {
    let mut state = MenuShellState::default();
    assert_eq!(state.screen, MenuScreen::Title);
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    assert_eq!(state.screen, MenuScreen::MainMenu);
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    assert!(matches!(state.screen, MenuScreen::CharacterSelect(_)));
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    assert!(matches!(state.screen, MenuScreen::StageSelect(_)));
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    assert!(matches!(state.screen, MenuScreen::InMatch(_)));
    MenuReducer::reduce(&mut state, MenuCommand::Pause);
    assert!(matches!(state.screen, MenuScreen::MatchPaused(_)));
}

#[test]
fn portable_input_map_and_direction_composer() {
    assert_eq!(DirectionComposer::compose(false, true, false, true), Direction::DownRight);
    let bindings = PlayerKeyBindings::default_p1();
    let mut held = HashSet::new();
    held.insert(KeyCode::KeyD);
    held.insert(KeyCode::KeyU);
    let frame = bindings.sample(&held);
    assert_eq!(frame.direction, Direction::Right);
    assert!(frame.pressed(Button::LightPunch));
    assert!(!frame.pressed(Button::HeavyKick));
}

#[test]
fn presentation_and_render_snapshot_builder() {
    let mut snap = SimulationBootstrap::greybox_match(7);
    snap.fighter_ids = vec!["kestrel".to_string(), "kestrel".to_string()];
    snap.events.push(GameEvent {
        kind: GameEventKind::Hit,
        tick: 1,
        attacker: fight_core::PlayerSlot::P1,
        defender: fight_core::PlayerSlot::P2,
        move_id: "kestrel_norm_hp".to_string(),
        damage: 95,
    });
    let mut builder = RenderSnapshotBuilder::new();
    let render = builder.build(&snap, "stage1", 1.0 / 60.0);
    assert_eq!(render.fighters.len(), 2);
    assert_eq!(render.fighters[0].skin, render_api::FighterSkinId::Primary);
    assert_eq!(render.fighters[1].skin, render_api::FighterSkinId::Alternate);
    assert_eq!(render.sparks.len(), 1);
    assert!(render.sparks[0].heavy);

    let mut fx = FXClock::default();
    assert_eq!(fx.advance(0, 0.0), 0);
    assert_eq!(fx.advance(5, 0.0), 5);
    assert_eq!(fx.advance(5, 1.0 / 60.0), 6);

    let mut inbox = FXEventInbox::new();
    inbox.receive(&snap);
    assert_eq!(inbox.drain().len(), 1);
    inbox.receive(&snap);
    assert_eq!(inbox.drain().len(), 0);

    let vs = ViewScaleMath::largest_integer_scale(1920, 1080);
    assert_eq!(vs.scale, 5);

    let mut f = FighterState::default();
    f.kind = FighterStateKind::Idle;
    assert_eq!(SpriteSelection::candidates(&f, 0)[0], "idle_0");
}

#[test]
fn heavy_hit_feedback_follows_strength_not_scaled_damage() {
    let kestrel = MatchSimulationFactory::load_fighter("kestrel", &ContentPaths::repo_root());
    let definitions = BTreeMap::from([("kestrel".to_string(), kestrel.clone())]);
    let hit = |move_id: &str, damage: i32| {
        let mut snap = SimulationBootstrap::greybox_match(7);
        snap.fighter_ids = vec!["kestrel".to_string(), "kestrel".to_string()];
        snap.events.push(GameEvent {
            kind: GameEventKind::Hit,
            tick: 1,
            attacker: PlayerSlot::P1,
            defender: PlayerSlot::P2,
            move_id: move_id.to_string(),
            damage,
        });
        let mut builder = RenderSnapshotBuilder::new().with_definitions(definitions.clone());
        let render = builder.build(&snap, "stage1", 1.0 / 60.0);
        let heavy = render.sparks[0].heavy;
        assert_eq!(render.camera.shake_x != 0.0, heavy, "{move_id}");
        assert_eq!(render.fighters[1].hit_flash_blend > 0.0, heavy, "{move_id}");
        heavy
    };
    // A heavy punch as the seventh attack of a combo.
    let authored = kestrel.moves.iter().find(|m| m.id == "norm_hp").unwrap().damage;
    let scaled = ComboScaling::damage(authored, 7, false);
    assert!(scaled < CombatPresentation::HEAVY_DAMAGE_THRESHOLD);
    assert!(hit("norm_hp", scaled));
    // Light stays light however hard it lands.
    assert!(!hit("norm_lp", 200));
    // Projectiles are not in the move list, so their damage decides.
    assert!(hit("projectile_1", CombatPresentation::HEAVY_DAMAGE_THRESHOLD));
    assert!(!hit("projectile_1", CombatPresentation::HEAVY_DAMAGE_THRESHOLD - 1));
}

#[test]
fn roster_lists_eight_fighters_and_wraps_in_both_directions() {
    assert_eq!(
        FighterRoster::ENTRIES,
        ["kestrel", "bruno", "ilse", "rook", "solis", "vance", "vesper", "kuroi"]
    );
    assert_eq!(FighterRoster::count(), 8);
    for (i, id) in FighterRoster::ENTRIES.into_iter().enumerate() {
        let index = i as isize;
        assert_eq!(FighterRoster::index_of(id), i);
        for wrapped in [index - 16, index - 8, index, index + 8] {
            assert_eq!(FighterRoster::id(wrapped), id);
            let pick = FighterPick::from_index(wrapped);
            assert_eq!((pick.roster_index, pick.id.as_str()), (i, id));
        }
        assert!(!FighterRoster::NON_SELECTABLE_CONTENT_IDS.contains(&id));
    }
}

fn character_select() -> MenuShellState {
    let mut state = MenuShellState::default();
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    assert!(matches!(state.screen, MenuScreen::CharacterSelect(_)));
    state
}

#[test]
fn character_cursor_visits_all_eight_fighters_and_wraps() {
    let mut state = character_select();
    for expected in [1, 2, 3, 4, 5, 6, 7, 0] {
        MenuReducer::reduce(&mut state, MenuCommand::Right);
        assert_eq!(state.character_cursor, expected);
    }
    for expected in [7, 6, 5, 4, 3, 2, 1, 0] {
        MenuReducer::reduce(&mut state, MenuCommand::Left);
        assert_eq!(state.character_cursor, expected);
    }
}

#[test]
fn confirming_each_cursor_picks_that_fighter_and_the_next_opponent() {
    for (i, id) in FighterRoster::ENTRIES.into_iter().enumerate() {
        let mut state = character_select();
        for _ in 0..i {
            MenuReducer::reduce(&mut state, MenuCommand::Right);
        }
        MenuReducer::reduce(&mut state, MenuCommand::Confirm);
        let MenuScreen::StageSelect(StageSelectContext::Arcade { p1, cpu }) = &state.screen else {
            panic!("{id}: expected StageSelect(Arcade), got {:?}", state.screen);
        };
        assert_eq!(p1.id, id);
        assert_eq!(cpu.id, FighterRoster::ENTRIES[(i + 1) % 8]);

        MenuReducer::reduce(&mut state, MenuCommand::Confirm);
        let MenuScreen::InMatch(setup) = &state.screen else {
            panic!("{id}: expected a match, got {:?}", state.screen);
        };
        assert_eq!(setup.p1.id, id);
        assert_eq!(setup.p2.id, FighterRoster::ENTRIES[(i + 1) % 8]);
    }
}

#[test]
fn character_select_up_and_down_leave_stage_cursor_unchanged() {
    let mut state = character_select();
    state.stage_cursor = 1;
    MenuReducer::reduce(&mut state, MenuCommand::Up);
    assert_eq!(state.stage_cursor, 1);
    MenuReducer::reduce(&mut state, MenuCommand::Down);
    assert_eq!(state.stage_cursor, 1);
    assert!(matches!(state.screen, MenuScreen::CharacterSelect(_)));

    // Also verify during Versus CharacterSelect (both P1 and P2).
    let mut vs = MenuShellState {
        screen: MenuScreen::MainMenu,
        cursor: 1,
        stage_cursor: 2,
        ..Default::default()
    };
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm);
    MenuReducer::reduce(&mut vs, MenuCommand::Up);
    MenuReducer::reduce(&mut vs, MenuCommand::Down);
    assert_eq!(vs.stage_cursor, 2);
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm); // P1 -> P2
    MenuReducer::reduce(&mut vs, MenuCommand::Up);
    MenuReducer::reduce(&mut vs, MenuCommand::Down);
    assert_eq!(vs.stage_cursor, 2);
}

#[test]
fn stage_roster_and_live_stage_select_carry_stage_index_into_match() {
    assert_eq!(
        StageRoster::ENTRIES,
        ["stage1", "stage2", "stage3", "stage4"]
    );
    assert_eq!(StageRoster::count(), 4);
    assert_eq!(StageRoster::id(-1), "stage4");
    assert_eq!(StageRoster::id(4), "stage1");

    // Arcade CharacterSelect -> StageSelect -> Left/Right/Up/Down cycle stage -> Confirm enters InMatch.
    let mut state = character_select();
    MenuReducer::reduce(&mut state, MenuCommand::Right); // pick index 1 ("bruno")
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    assert!(matches!(
        state.screen,
        MenuScreen::StageSelect(StageSelectContext::Arcade { .. })
    ));

    // Left wraps 0 -> 3; Right wraps 3 -> 0; in the 2-column grid Down/Up move one row (+/-2).
    MenuReducer::reduce(&mut state, MenuCommand::Left);
    assert_eq!(state.stage_cursor, 3);
    MenuReducer::reduce(&mut state, MenuCommand::Right);
    assert_eq!(state.stage_cursor, 0);
    MenuReducer::reduce(&mut state, MenuCommand::Down);
    assert_eq!(state.stage_cursor, 2);
    MenuReducer::reduce(&mut state, MenuCommand::Right);
    assert_eq!(state.stage_cursor, 3);
    MenuReducer::reduce(&mut state, MenuCommand::Up);
    assert_eq!(state.stage_cursor, 1);
    MenuReducer::reduce(&mut state, MenuCommand::Down);
    assert_eq!(state.stage_cursor, 3);
    MenuReducer::reduce(&mut state, MenuCommand::Left);
    assert_eq!(state.stage_cursor, 2);

    // Back on Arcade StageSelect keeps chosen P1 fighter and cursor.
    MenuReducer::reduce(&mut state, MenuCommand::Back);
    assert_eq!(state.character_cursor, 1);
    let MenuScreen::CharacterSelect(CharacterSelectContext::Arcade { player_fighter }) =
        &state.screen
    else {
        panic!("expected CharacterSelect(Arcade), got {:?}", state.screen);
    };
    assert_eq!(player_fighter.id, "bruno");

    // Confirm again -> StageSelect -> Confirm enters InMatch on stage 2.
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    assert!(matches!(
        state.screen,
        MenuScreen::StageSelect(StageSelectContext::Arcade { .. })
    ));
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    let MenuScreen::InMatch(setup) = &state.screen else {
        panic!("expected InMatch, got {:?}", state.screen);
    };
    assert_eq!(setup.mode, MatchMode::Arcade);
    assert_eq!(setup.p1.id, "bruno");
    assert_eq!(setup.p2.id, "ilse");
    assert_eq!(setup.stage_index, 2);
}

#[test]
fn versus_stage_select_back_preserves_p1_and_p2_then_confirms_into_match() {
    let mut vs = MenuShellState {
        screen: MenuScreen::MainMenu,
        cursor: 1,
        ..Default::default()
    };
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm); // Versus CharacterSelect P1
    MenuReducer::reduce(&mut vs, MenuCommand::Right);
    MenuReducer::reduce(&mut vs, MenuCommand::Right); // P1 = index 2 ("ilse")
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm); // Lock P1, move to P2

    MenuReducer::reduce(&mut vs, MenuCommand::Right);
    MenuReducer::reduce(&mut vs, MenuCommand::Right);
    MenuReducer::reduce(&mut vs, MenuCommand::Right); // P2 = index 5 ("vance")
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm); // Open StageSelect

    let MenuScreen::StageSelect(StageSelectContext::Versus { p1, p2 }) = &vs.screen else {
        panic!("expected StageSelect(Versus), got {:?}", vs.screen);
    };
    assert_eq!(p1.id, "ilse");
    assert_eq!(p2.id, "vance");

    // Pick stage 3 via Left wrap, then go Back to CharacterSelect.
    MenuReducer::reduce(&mut vs, MenuCommand::Left);
    assert_eq!(vs.stage_cursor, 3);
    MenuReducer::reduce(&mut vs, MenuCommand::Back);

    assert_eq!(vs.character_cursor, 5);
    let MenuScreen::CharacterSelect(CharacterSelectContext::Versus {
        selecting: PlayerSlot::P2,
        p1: Some(locked_p1),
        ..
    }) = &vs.screen
    else {
        panic!(
            "expected CharacterSelect(Versus P2 with locked P1), got {:?}",
            vs.screen
        );
    };
    assert_eq!(locked_p1.id, "ilse");

    // Confirm without moving cursor returns to StageSelect preserving both P1 and P2.
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm);
    let MenuScreen::StageSelect(StageSelectContext::Versus { p1, p2 }) = &vs.screen else {
        panic!("expected StageSelect(Versus), got {:?}", vs.screen);
    };
    assert_eq!(p1.id, "ilse");
    assert_eq!(p2.id, "vance");

    // Confirm on StageSelect enters Versus InMatch on stage 3.
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm);
    let MenuScreen::InMatch(vs_setup) = &vs.screen else {
        panic!("expected Versus InMatch, got {:?}", vs.screen);
    };
    assert_eq!(vs_setup.mode, MatchMode::Versus);
    assert_eq!(vs_setup.p1.id, "ilse");
    assert_eq!(vs_setup.p2.id, "vance");
    assert_eq!(vs_setup.stage_index, 3);
}

#[test]
fn match_factory_builds_playable_matches_for_new_fighters() {
    let root = ContentPaths::repo_root();
    for (id, health, special, super_move) in [
        ("solis", 1000, "sp_sunflare_lp", "super_zenith"),
        ("vance", 1020, "sp_crescent_lp", "super_horizon"),
        ("vesper", 920, "sp_gloamfall_lp", "super_masquerade"),
        ("kuroi", 860, "sp_static_lp", "super_blackout"),
    ] {
        // `load_fighter` silently substitutes greybox on failure, so check the id.
        let def = MatchSimulationFactory::load_fighter(id, &root);
        assert_eq!((def.id.as_str(), def.health), (id, health));

        for opponent_id in FighterRoster::ENTRIES {
            let opponent = MatchSimulationFactory::load_fighter(opponent_id, &root);
            let (mut sim, meta) =
                MatchSimulationFactory::make(id, &def, opponent_id, &opponent, "stage1", &root)
                    .unwrap_or_else(|e| panic!("{id} vs {opponent_id}: {e}"));
            assert_eq!(meta.move_input_kind(id, special), Some(MoveInputKind::Special));
            assert_eq!(meta.move_input_kind(id, super_move), Some(MoveInputKind::SuperMove));
            assert!(meta.metadata(id, super_move).is_some_and(|m| m.is_super));

            let ids = vec![id.to_string(), opponent_id.to_string()];
            let mut snap = MatchSimulationFactory::match_snapshot(3, &def, &opponent, ids);
            assert_eq!(snap.fighters[0].health, health);
            assert_eq!(snap.fighters[1].health, opponent.health);

            // 236+LP is a special for all four new fighters.
            for (dir, lp) in [
                (Direction::Down, false),
                (Direction::DownRight, false),
                (Direction::Right, true),
            ] {
                let mut frame = InputFrame::new(dir, 0);
                frame.set(Button::LightPunch, lp);
                sim.step(&[frame, InputFrame::default()], &mut snap);
            }
            assert_eq!(snap.fighters[0].active_move_id, special, "{id} vs {opponent_id}");
        }
    }
}

#[test]
fn match_factory_loads_all_four_stages_with_exact_walls_and_unchanged_spawns() {
    let root = ContentPaths::repo_root();
    let kestrel = MatchSimulationFactory::load_fighter("kestrel", &root);
    let expected_walls = [
        ("stage1", (-188, 188)),
        ("stage2", (-208, 208)),
        ("stage3", (-200, 200)),
        ("stage4", (-212, 212)),
    ];

    for (stage_id, (left, right)) in expected_walls {
        assert_eq!(
            StageBoundsLoader::play_bounds(stage_id, &root).expect(stage_id),
            (left, right)
        );
        let (mut sim, _) =
            MatchSimulationFactory::make("kestrel", &kestrel, "kestrel", &kestrel, stage_id, &root)
                .unwrap_or_else(|e| panic!("{stage_id}: {e}"));
        let ids = vec!["kestrel".to_string(), "kestrel".to_string()];
        let mut snap = MatchSimulationFactory::match_snapshot(1, &kestrel, &kestrel, ids);
        assert_eq!(snap.fighters[0].position.x, Fixed::from_pixels(-80), "{stage_id}");
        assert_eq!(snap.fighters[1].position.x, Fixed::from_pixels(80), "{stage_id}");

        // Drive both fighters outward to their respective walls.
        for _ in 0..80 {
            sim.step(
                &[
                    InputFrame::new(Direction::Left, 0),
                    InputFrame::new(Direction::Right, 0),
                ],
                &mut snap,
            );
        }
        // 40 px pushbox (-20..+20) stops centers 20 px inside each wall.
        assert_eq!(
            snap.fighters[0].position.x,
            Fixed::from_pixels(left + 20),
            "{stage_id} left extreme"
        );
        assert_eq!(
            snap.fighters[1].position.x,
            Fixed::from_pixels(right - 20),
            "{stage_id} right extreme"
        );
    }

    assert!(
        MatchSimulationFactory::make("kestrel", &kestrel, "kestrel", &kestrel, "stage99", &root)
            .is_err()
    );
}

#[test]
fn render_snapshot_preserves_raw_and_scene_anchors_and_heavy_shake_on_wider_bounds() {
    let kestrel = MatchSimulationFactory::load_fighter("kestrel", &ContentPaths::repo_root());
    let definitions = BTreeMap::from([("kestrel".to_string(), kestrel)]);

    // Playable +-192 px centers (for +-212 walls with 40 px bodies) and synthetic +-196 px centers,
    // plus fractional raw jump apex (-24136 raw = 94.28125 px) and 105 px apex.
    for (p1_x_raw, p1_y_raw, p2_x_raw, p2_y_raw, exp_p1_scene, exp_p2_scene) in [
        (-192 * Fixed::SCALE, 0, 192 * Fixed::SCALE, 0, (0, 32), (384, 32)),
        (-196 * Fixed::SCALE, 0, 196 * Fixed::SCALE, 0, (-4, 32), (388, 32)),
        (
            -192 * Fixed::SCALE,
            -24_136,
            192 * Fixed::SCALE,
            -105 * Fixed::SCALE,
            (0, 126),
            (384, 137),
        ),
    ] {
        let mut snap = SimulationBootstrap::greybox_match(9);
        snap.fighter_ids = vec!["kestrel".to_string(), "kestrel".to_string()];
        snap.fighters[0].position.x = Fixed::new(p1_x_raw);
        snap.fighters[0].position.y = Fixed::new(p1_y_raw);
        snap.fighters[1].position.x = Fixed::new(p2_x_raw);
        snap.fighters[1].position.y = Fixed::new(p2_y_raw);
        snap.events.push(GameEvent {
            kind: GameEventKind::Hit,
            tick: 1,
            attacker: PlayerSlot::P1,
            defender: PlayerSlot::P2,
            move_id: "norm_hp".to_string(),
            damage: 95,
        });

        let mut builder = RenderSnapshotBuilder::new().with_definitions(definitions.clone());
        let render = builder.build(&snap, "stage4", 1.0 / 60.0);

        assert_eq!(WorldToScene::point(p1_x_raw, p1_y_raw), exp_p1_scene);
        assert_eq!(WorldToScene::point(p2_x_raw, p2_y_raw), exp_p2_scene);
        assert_eq!(
            (render.fighters[0].scene_x, render.fighters[0].scene_y),
            exp_p1_scene
        );
        assert_eq!(
            (render.fighters[1].scene_x, render.fighters[1].scene_y),
            exp_p2_scene
        );
        assert_eq!(
            (render.fighters[0].sim_x_raw, render.fighters[0].sim_y_raw),
            (p1_x_raw, p1_y_raw)
        );
        assert_eq!(
            (render.fighters[1].sim_x_raw, render.fighters[1].sim_y_raw),
            (p2_x_raw, p2_y_raw)
        );
        // Heavy-hit shake matches the exact (4, -2) px displacement reserved by render-bevy framing.
        assert_eq!(render.camera.shake_x, 4.0);
        assert_eq!(render.camera.shake_y, -2.0);
        let cam = FightCameraMath::compute(&snap);
        assert_eq!(render.camera.scroll_x, cam.scroll_x);
        assert_eq!(render.camera.scroll_y, cam.scroll_y);
    }
}
