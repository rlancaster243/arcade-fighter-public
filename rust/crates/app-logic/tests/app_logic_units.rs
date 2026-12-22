use std::collections::HashSet;

use app_logic::{
    DirectionComposer, FXClock, FXEventInbox, KeyCode, MenuCommand, MenuReducer, MenuScreen,
    MenuShellState, PlayerKeyBindings, RenderSnapshotBuilder, SpriteSelection, ViewScaleMath,
};
use fight_core::{Button, Direction, FighterState, FighterStateKind, GameEvent, GameEventKind, SimulationBootstrap};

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
