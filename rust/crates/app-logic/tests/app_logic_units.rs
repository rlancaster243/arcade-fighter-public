use std::collections::{BTreeMap, HashSet};

use app_logic::{
    CombatPresentation, DirectionComposer, FXClock, FXEventInbox, FighterPick, FighterRoster, KeyCode, StageRoster,
    MatchSimulationFactory, MenuCommand, MenuReducer, MenuScreen, MenuShellState,
    PlayerKeyBindings, RenderSnapshotBuilder, SpriteSelection, ViewScaleMath,
};
use fight_core::{
    Button, ComboScaling, ContentPaths, Direction, FighterState, FighterStateKind, GameEvent,
    GameEventKind, InputFrame, MoveInputKind, PlayerSlot, SimulationBootstrap,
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
        let MenuScreen::InMatch(setup) = &state.screen else {
            panic!("{id}: expected a match, got {:?}", state.screen);
        };
        assert_eq!(setup.p1.id, id);
        assert_eq!(setup.p2.id, FighterRoster::ENTRIES[(i + 1) % 8]);
    }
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

    // Arcade CharacterSelect: Down cycles stage_cursor through all 4 stages and Confirm uses it.
    let mut state = character_select();
    MenuReducer::reduce(&mut state, MenuCommand::Down);
    MenuReducer::reduce(&mut state, MenuCommand::Down);
    assert_eq!(state.stage_cursor, 2);
    MenuReducer::reduce(&mut state, MenuCommand::Confirm);
    let MenuScreen::InMatch(setup) = &state.screen else {
        panic!("expected InMatch, got {:?}", state.screen);
    };
    assert_eq!(setup.stage_index, 2);

    // VersusSetup: Right cycles stage_cursor and Confirm carries it into Versus P1/P2 -> InMatch.
    let mut vs = MenuShellState {
        screen: MenuScreen::VersusSetup,
        ..Default::default()
    };
    MenuReducer::reduce(&mut vs, MenuCommand::Left);
    assert_eq!(vs.stage_cursor, 3);
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm);
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm); // P1
    MenuReducer::reduce(&mut vs, MenuCommand::Confirm); // P2
    let MenuScreen::InMatch(vs_setup) = &vs.screen else {
        panic!("expected Versus InMatch, got {:?}", vs.screen);
    };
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
