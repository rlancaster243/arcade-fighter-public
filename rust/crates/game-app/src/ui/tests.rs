//! App-level tests: the real Startup -> Update -> PostUpdate wiring on a headless `App`.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use app_logic::{
    AppPreferences, CharacterSelectContext, FighterPick, FighterRoster, MatchMode,
    MatchResultSummary, MatchSetup, SettingsPane, StageSelectContext,
};
use bevy::camera::{ComputedCameraValues, RenderTargetInfo};
use bevy::time::TimeUpdateStrategy;
use fight_core::{Difficulty, PlayerSlot};
use render_api::{
    CameraSnapshot, FighterRenderState, FighterSkinId, HudRenderState, RoundRenderState, SparkKind,
    SparkRenderEvent,
};

use super::hud::{BannerRoot, BannerSubtitle, ComboCallout, ComboText, HudPart, NameClip};
use super::menus::{FighterPanel, HintBar, MenuModal, RosterCard, StageCard};
use super::theme::{GOLD, SIDE, SOCKET};
use super::*;

pub fn arcade_setup() -> MatchSetup {
    MatchSetup {
        mode: MatchMode::Arcade,
        p1: FighterPick::from_index(0),
        p2: FighterPick::from_index(1),
        stage_index: 0,
        arcade_run: None,
        difficulty: Difficulty::Normal,
    }
}

#[derive(Resource)]
struct TestMenu(MenuShellState);

#[derive(Resource)]
struct TestSnapshot(Option<RenderSnapshot>);

/// Same shape as `sync_ui_system` in `main.rs`.
#[allow(clippy::type_complexity)]
fn drive_overlay(
    menu: Res<TestMenu>,
    snap: Res<TestSnapshot>,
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
        snap.0.as_ref(),
        hud_vis,
        panel_vis,
        bar_nodes,
        texts,
    );
}

fn fighter(slot: u8, id: &str) -> FighterRenderState {
    FighterRenderState {
        slot,
        fighter_id: id.into(),
        skin: FighterSkinId::Primary,
        scene_x: 0,
        scene_y: 0,
        sim_x_raw: 0,
        sim_y_raw: 0,
        facing_right: slot == 0,
        pose_key: "idle_0".into(),
        pose_fallbacks: Vec::new(),
        pose_tick: 0,
        hit_flash_blend: 0.0,
        health: 1000,
        health_cap: 1000,
        meter: 0,
        meter_cap: 1000,
        active_move_id: String::new(),
        motion: Default::default(),
    }
}

fn snapshot() -> RenderSnapshot {
    RenderSnapshot {
        tick: 0,
        fx_tick: 0,
        stage_id: "stage1".into(),
        hitstop_remaining: 0,
        camera: CameraSnapshot::default(),
        fighters: vec![fighter(0, "kestrel"), fighter(1, "bruno")],
        projectiles: Vec::new(),
        sparks: Vec::new(),
        hud: HudRenderState {
            p1_health: 1000,
            p2_health: 1000,
            p1_health_cap: 1000,
            p2_health_cap: 1000,
            p1_damage_trail: 1000,
            p2_damage_trail: 1000,
            p1_meter: 0,
            p2_meter: 0,
            meter_cap: 1000,
            timer_seconds: 99,
        },
        round: RoundRenderState {
            round_number: 1,
            ..Default::default()
        },
    }
}

struct Harness {
    app: App,
    // The bridge is process-global, so App tests must not interleave.
    _serial: MutexGuard<'static, ()>,
}

impl Harness {
    fn new(screen: MenuScreen, snap: Option<RenderSnapshot>) -> Self {
        static SERIAL: Mutex<()> = Mutex::new(());
        let serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                16,
            )))
            .insert_resource(TestMenu(MenuShellState {
                screen,
                ..Default::default()
            }))
            .insert_resource(TestSnapshot(snap))
            .add_systems(Startup, setup_ui_overlay)
            .add_systems(Update, drive_overlay);
        Self {
            app,
            _serial: serial,
        }
    }

    fn frames(&mut self, n: usize) -> &mut Self {
        for _ in 0..n {
            self.app.update();
        }
        self
    }

    /// P1 wins the match by K.O.
    fn finish_match(&mut self) {
        let s = self.snap();
        s.tick += 1;
        s.hud.p2_health = 0;
        s.round.p1_rounds_won = 2;
        s.round.match_over = true;
        s.round.winner_slot = Some(0);
        self.menu().screen = MenuScreen::Result(MatchResultSummary {
            setup: arcade_setup(),
            winner: Some(PlayerSlot::P1),
            p1_rounds_won: 2,
            p2_rounds_won: 0,
        });
    }

    fn menu(&mut self) -> &mut MenuShellState {
        &mut self
            .app
            .world_mut()
            .resource_mut::<TestMenu>()
            .into_inner()
            .0
    }

    fn snap(&mut self) -> &mut RenderSnapshot {
        self.app
            .world_mut()
            .resource_mut::<TestSnapshot>()
            .into_inner()
            .0
            .as_mut()
            .unwrap()
    }

    fn texts<C: Component>(&mut self) -> Vec<String> {
        let world = self.app.world_mut();
        world
            .query_filtered::<&Text, With<C>>()
            .iter(world)
            .map(|t| t.0.clone())
            .collect()
    }

    fn all_text(&mut self) -> Vec<String> {
        self.texts::<Node>()
    }

    fn visibility<C: Component>(&mut self) -> Visibility {
        let world = self.app.world_mut();
        *world
            .query_filtered::<&Visibility, With<C>>()
            .single(world)
            .unwrap()
    }

    fn width<C: Component>(&mut self) -> f32 {
        let world = self.app.world_mut();
        match world
            .query_filtered::<&Node, With<C>>()
            .single(world)
            .unwrap()
            .width
        {
            Val::Percent(p) => p,
            other => panic!("unexpected width {other:?}"),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Real layout (fonts, flexbox, UiScale) without a renderer
// ---------------------------------------------------------------------------------------------

impl Harness {
    fn with_layout(mut self, width: u32, height: u32) -> Self {
        self.app.add_plugins((
            WindowPlugin {
                primary_window: Some(Window {
                    resolution: (width, height).into(),
                    ..default()
                }),
                ..default()
            },
            bevy::asset::AssetPlugin::default(),
            bevy::input::InputPlugin,
            bevy::image::ImagePlugin::default(),
            bevy::image::TextureAtlasPlugin,
            bevy::input_focus::InputFocusPlugin,
            bevy::picking::DefaultPickingPlugins,
            bevy::text::TextPlugin,
            bevy::ui::UiPlugin,
        ));
        let world = self.app.world_mut();
        world.spawn((
            Camera2d,
            Camera {
                computed: ComputedCameraValues {
                    target_info: Some(RenderTargetInfo {
                        physical_size: UVec2::new(width, height),
                        scale_factor: 1.0,
                    }),
                    ..default()
                },
                ..default()
            },
        ));
        self
    }

    /// Laid-out rectangles in window pixels.
    fn rects<C: Component>(&mut self) -> Vec<Rect> {
        let world = self.app.world_mut();
        world
            .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<C>>()
            .iter(world)
            .map(|(node, transform)| Rect::from_center_size(transform.translation, node.size()))
            .collect()
    }

    fn rect<C: Component>(&mut self) -> Rect {
        let rects = self.rects::<C>();
        assert_eq!(rects.len(), 1);
        assert!(
            rects[0].width() > 0.0 && rects[0].height() > 0.0,
            "{rects:?}"
        );
        rects[0]
    }
}

const VIEWPORTS: [(u32, u32); 7] = [
    (1280, 720),
    (1920, 1080),
    (1000, 720),
    (1280, 400),
    (640, 360),
    (480, 270),
    (390, 844),
];

#[test]
fn verdict_banner_clears_timer_and_result_modal() {
    for (w, h) in VIEWPORTS {
        let mut ui =
            Harness::new(MenuScreen::InMatch(arcade_setup()), Some(snapshot())).with_layout(w, h);
        ui.frames(2);
        ui.finish_match();
        ui.frames(80);
        let scale = theme::ui_scale_for(w as f32, h as f32);
        assert_eq!(ui.texts::<BannerSubtitle>(), ["KESTREL VANE"]);
        let banner = ui.rect::<BannerRoot>();
        let subtitle = ui.rect::<BannerSubtitle>();
        let modal = ui.rect::<MenuModal>();
        assert!(
            subtitle.max.y <= banner.max.y,
            "{w}x{h}: {subtitle:?} {banner:?}"
        );
        let gap = (modal.min.y - banner.max.y) / scale;
        assert!(gap >= 30.0, "{w}x{h}: gap {gap}");
        assert!(modal.max.y <= h as f32, "{w}x{h}: {modal:?}");

        let world = ui.app.world_mut();
        let timer_bottom = world
            .query::<(&HudPart, &ComputedNode, &UiGlobalTransform)>()
            .iter(world)
            .filter(|(p, ..)| matches!(p, HudPart::StageLabel))
            .map(|(_, n, t)| t.translation.y + n.size().y / 2.0)
            .next()
            .unwrap();
        assert!(
            timer_bottom <= banner.min.y + 1.0,
            "{w}x{h}: {timer_bottom} {banner:?}"
        );
    }
}

#[test]
fn long_names_and_title_stay_inside_their_boxes() {
    for (w, h) in VIEWPORTS.into_iter().chain([(320, 568)]) {
        let mut snap = snapshot();
        snap.fighters = vec![fighter(0, "bruno"), fighter(1, "bruno")];
        let mut ui =
            Harness::new(MenuScreen::InMatch(arcade_setup()), Some(snap)).with_layout(w, h);
        ui.frames(3);
        let world = ui.app.world_mut();
        let timer = world
            .query::<(&HudPart, &ComputedNode, &UiGlobalTransform)>()
            .iter(world)
            .find(|(p, ..)| matches!(p, HudPart::TimerFrame))
            .map(|(_, n, t)| Rect::from_center_size(t.translation, n.size()))
            .unwrap();
        let clips: Vec<(usize, Rect)> = world
            .query::<(&NameClip, &ComputedNode, &UiGlobalTransform)>()
            .iter(world)
            .map(|(c, n, t)| (c.0, Rect::from_center_size(t.translation, n.size())))
            .collect();
        assert_eq!(clips.len(), 2);
        for (side, clip) in clips {
            if side == 0 {
                assert!(clip.max.x < timer.min.x, "{w}x{h}: {clip:?} {timer:?}");
            } else {
                assert!(clip.min.x > timer.max.x, "{w}x{h}: {clip:?} {timer:?}");
            }
        }
        if w >= 384 {
            let full = ui.rect::<P1LabelText>().width();
            assert!(
                ui.rects::<NameClip>()
                    .iter()
                    .all(|c| c.width() >= full - 1.0)
            );
        }

        ui.menu().screen = MenuScreen::Title;
        ui.frames(3);
        for title in ui.rects::<MenuTitleText>() {
            assert!(
                title.width() > 0.0 && title.width() < 0.88 * w as f32,
                "{w}x{h}: {title:?}"
            );
        }
    }
}

#[test]
fn roster_cards_never_touch_fighter_panels() {
    for (w, h) in VIEWPORTS.into_iter().chain([(320, 180), (700, 150)]) {
        let screen = MenuScreen::CharacterSelect(CharacterSelectContext::Arcade {
            player_fighter: FighterPick::from_index(0),
        });
        let mut ui = Harness::new(screen, None).with_layout(w, h);
        ui.menu().character_cursor = 1;
        ui.frames(30);
        let panels = ui.rects::<FighterPanel>();
        let cards = ui.rects::<RosterCard>();
        assert_eq!((panels.len(), cards.len()), (2, FighterRoster::count()));
        for panel in &panels {
            for card in &cards {
                assert!(panel.max.y <= card.min.y, "{w}x{h}: {panel:?} {card:?}");
            }
        }
    }
}

#[test]
fn key_hints_stay_on_one_line_inside_their_bar() {
    for (w, h) in VIEWPORTS.into_iter().chain([(1279, 719)]) {
        let mut ui = Harness::new(MenuScreen::MainMenu, None).with_layout(w, h);
        ui.frames(30);
        let bar = ui.rect::<HintBar>();
        assert!(
            bar.min.x >= 0.0 && bar.max.x <= w as f32,
            "{w}x{h}: {bar:?}"
        );
        let world = ui.app.world_mut();
        let hints = world
            .query_filtered::<&Children, With<HintBar>>()
            .single(world)
            .unwrap()
            .to_vec();
        assert_eq!(hints.len(), 3);
        for hint in hints {
            let node = world.get::<ComputedNode>(hint).unwrap().size();
            let center = world.get::<UiGlobalTransform>(hint).unwrap().translation;
            let hint = Rect::from_center_size(center, node);
            assert!(
                hint.min.y >= bar.min.y && hint.max.y <= bar.max.y,
                "{w}x{h}: {hint:?} {bar:?}"
            );
        }
    }
}

#[test]
fn locked_in_card_has_a_p1_border() {
    let border = |h: &mut Harness, index: usize| {
        let world = h.app.world_mut();
        world
            .query::<(&RosterCard, &BorderColor)>()
            .iter(world)
            .find(|(c, _)| c.0 == index)
            .map(|(_, b)| *b)
            .unwrap()
    };
    let mut h = Harness::new(
        MenuScreen::CharacterSelect(CharacterSelectContext::Versus {
            selecting: PlayerSlot::P2,
            p1: Some(FighterPick::from_index(0)),
            p2: None,
        }),
        None,
    );
    h.menu().character_cursor = 2;
    h.frames(1);
    assert_eq!(border(&mut h, 0), BorderColor::all(SIDE[0]));
    assert_eq!(border(&mut h, 2), BorderColor::all(SIDE[1]));

    h.menu().character_cursor = 0;
    h.frames(1);
    let both = border(&mut h, 0);
    assert_eq!((both.left, both.right), (SIDE[0], SIDE[1]));
}

#[test]
fn settings_list_pause_and_flag_the_p_key() {
    let mut h = Harness::new(MenuScreen::Settings(SettingsPane::Controls), None);
    h.frames(1);
    let texts = h.all_text();
    let has = |s: &str| texts.iter().any(|t| t == s);
    assert!(has("PAUSE") && has("ESC / TAB / P / PAD START / PAD B"), "{texts:?}");
    assert!(has("NUM5 / P*") && !has("NUM5 / P"));
    assert!(texts.iter().any(|t| t.contains("P also pauses")));
}

#[test]
fn bar_nodes_are_only_marked_changed_while_moving() {
    #[derive(Resource, Default)]
    struct Moved(usize);
    let mut h = Harness::new(MenuScreen::InMatch(arcade_setup()), Some(snapshot()));
    h.app.init_resource::<Moved>().add_systems(
        Last,
        |parts: Query<&HudPart, Changed<Node>>, mut count: ResMut<Moved>| {
            count.0 = parts
                .iter()
                .filter(|p| matches!(p, HudPart::Health(_) | HudPart::Trail(_) | HudPart::Meter(_)))
                .count();
        },
    );
    h.frames(120);
    assert_eq!(h.app.world().resource::<Moved>().0, 0, "at rest");

    h.snap().hud.p2_damage_trail = 1000;
    h.finish_match();
    h.frames(1);
    assert_eq!(h.app.world().resource::<Moved>().0, 2, "health and trail move");
    h.frames(240);
    assert_eq!(h.width::<P2TrailFill>(), 0.0);
    assert_eq!(h.app.world().resource::<Moved>().0, 0, "result at rest");
}

#[derive(Resource, Default)]
struct Order(Vec<&'static str>);

/// The assumption the whole overlay rests on, isolated from UI code.
#[test]
fn startup_can_register_post_update_systems() {
    fn register(mut schedules: ResMut<Schedules>) {
        schedules.add_systems(PostUpdate, |mut o: ResMut<Order>| o.0.push("post"));
    }
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .init_resource::<Order>()
        .add_systems(Startup, register)
        .add_systems(Update, |mut o: ResMut<Order>| o.0.push("update"));
    app.update();
    app.update();
    assert_eq!(
        app.world().resource::<Order>().0,
        ["update", "post", "update", "post"],
        "runs once per frame, after Update, starting with the first frame"
    );
}

#[test]
fn hud_follows_the_match_snapshot() {
    let mut h = Harness::new(MenuScreen::InMatch(arcade_setup()), Some(snapshot()));
    h.frames(20);
    assert_eq!(h.visibility::<HudContainer>(), Visibility::Visible);
    assert_eq!(h.visibility::<MenuPanel>(), Visibility::Hidden);
    assert_eq!(h.texts::<P1LabelText>(), ["KESTREL VANE"]);
    assert!(h.texts::<RoundBannerText>().iter().all(|t| t == "ROUND 1"));
    assert!(h.texts::<TimerText>().iter().all(|t| t == "99"));

    {
        let s = h.snap();
        s.tick = 1;
        s.hud.p2_health = 500;
        s.hud.p2_damage_trail = 994;
        s.hud.p1_meter = 1000;
        s.hud.timer_seconds = 9;
        s.round.p1_rounds_won = 1;
    }
    h.frames(1);
    let (fill, trail) = (h.width::<P2HealthFill>(), h.width::<P2TrailFill>());
    assert!((50.0..100.0).contains(&fill), "health eases: {fill}");
    assert!(trail > fill, "trail lags behind health: {trail} vs {fill}");

    h.snap().hud.p2_damage_trail = 500;
    h.frames(120);
    assert_eq!(h.width::<P2HealthFill>(), 50.0);
    assert_eq!(h.width::<P2TrailFill>(), 50.0);
    assert_eq!(h.width::<P1MeterFill>(), 100.0);
    assert!(h.texts::<TimerText>().iter().all(|t| t == "09"));

    let world = h.app.world_mut();
    let mut lit = Vec::new();
    let mut parts = world.query::<(&HudPart, &BackgroundColor)>();
    for (part, color) in parts.iter(world) {
        if let HudPart::Pip(side, n) = part {
            assert!(color.0 == GOLD || color.0 == SOCKET);
            if color.0 == GOLD {
                lit.push((*side, *n));
            }
        }
    }
    assert_eq!(lit, [(0, 0)], "exactly one round won by P1");
    assert!(h.all_text().iter().any(|t| t == "MAX SUPER!"));
    assert!(h.all_text().iter().any(|t| t == "CPU"));
}

#[test]
fn combo_callout_appears_and_expires() {
    let mut h = Harness::new(MenuScreen::InMatch(arcade_setup()), Some(snapshot()));
    h.frames(2);
    for tick in 1..=3 {
        let s = h.snap();
        s.tick = tick;
        s.hud.p2_health -= 60;
        s.fighters[1].pose_key = "hit_0".into();
        s.sparks = vec![SparkRenderEvent {
            tick,
            kind: SparkKind::Hit,
            scene_x: 0,
            scene_y: 0,
            heavy: true,
            defender_slot: 1,
            scale: 1.0,
            streak_count: 10,
        }];
        h.frames(2);
    }
    let shown = |h: &mut Harness| {
        let world = h.app.world_mut();
        world
            .query::<(&ComboCallout, &Visibility)>()
            .iter(world)
            .filter(|(_, v)| **v != Visibility::Hidden)
            .map(|(c, _)| c.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&mut h), [0]);
    let texts = h.texts::<ComboText>();
    assert!(texts.iter().any(|t| t == "3 HIT!"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "180 DAMAGE"), "{texts:?}");

    h.frames(120);
    assert_eq!(shown(&mut h), Vec::<usize>::new());
}

#[test]
fn result_modal_shows_immediately_and_stays() {
    let mut h = Harness::new(MenuScreen::InMatch(arcade_setup()), Some(snapshot()));
    h.frames(2);
    h.finish_match();
    // The reducer takes input from the first Result frame, so the modal is up with the K.O. beat.
    h.frames(1);
    assert!(h.texts::<RoundBannerText>().iter().all(|t| t == "K.O."));
    assert_eq!(h.visibility::<MenuPanel>(), Visibility::Visible);
    assert!(h.all_text().iter().any(|t| t == "2 - 0"));

    // Moving the cursor away and back to the first item never hides it.
    for cursor in [1, 0, 2, 0] {
        h.menu().cursor = cursor;
        h.frames(1);
        assert_eq!(h.visibility::<MenuPanel>(), Visibility::Visible);
        assert!(h.all_text().iter().any(|t| t == "REMATCH"));
    }

    h.frames(60);
    assert!(h.texts::<RoundBannerText>().iter().all(|t| t == "P1 WINS!"));
    assert_eq!(h.visibility::<MenuPanel>(), Visibility::Visible);

    // Rematch: clean slate with a fresh intro.
    *h.snap() = snapshot();
    h.menu().screen = MenuScreen::InMatch(arcade_setup());
    h.frames(2);
    assert!(h.texts::<RoundBannerText>().iter().all(|t| t == "ROUND 1"));
    assert_eq!(h.width::<P2HealthFill>(), 100.0);
}

#[test]
fn pause_hides_banner_and_shows_modal() {
    let mut h = Harness::new(MenuScreen::InMatch(arcade_setup()), Some(snapshot()));
    h.frames(5);
    assert_ne!(h.visibility::<BannerRoot>(), Visibility::Hidden);
    h.menu().screen = MenuScreen::MatchPaused(arcade_setup());
    h.frames(1);
    assert_eq!(h.visibility::<BannerRoot>(), Visibility::Hidden);
    assert!(h.texts::<MenuTitleText>().iter().all(|t| t == "PAUSED"));
    // The interrupted intro resumes instead of having run out behind the modal.
    h.frames(200);
    h.menu().screen = MenuScreen::InMatch(arcade_setup());
    h.frames(1);
    assert!(h.texts::<RoundBannerText>().iter().all(|t| t == "ROUND 1"));
}

#[test]
fn character_select_follows_roster_and_cursor() {
    let mut h = Harness::new(
        MenuScreen::CharacterSelect(CharacterSelectContext::Versus {
            selecting: PlayerSlot::P2,
            p1: Some(FighterPick::from_index(0)),
            p2: None,
        }),
        None,
    );
    h.menu().character_cursor = 2;
    h.frames(1);
    let world = h.app.world_mut();
    let mut cards: Vec<usize> = world
        .query::<&RosterCard>()
        .iter(world)
        .map(|c| c.0)
        .collect();
    cards.sort_unstable();
    assert_eq!(cards, (0..FighterRoster::count()).collect::<Vec<_>>());

    let expected = fighter_profile(FighterRoster::id(2)).name;
    let texts = h.all_text();
    assert!(
        texts.iter().any(|t| *t == expected),
        "hovered fighter panel"
    );
    assert!(texts.iter().any(|t| t == "LOCKED IN"), "P1 panel");

    h.menu().character_cursor = 3;
    h.frames(1);
    let expected = fighter_profile(FighterRoster::id(3)).name;
    assert!(h.all_text().iter().any(|t| *t == expected));
}

/// Every screen builds, shows its heading, leaks no nodes on rebuild, and stays within the
/// built-in font's coverage (printable ASCII).
#[test]
fn every_screen_renders_with_supported_glyphs() {
    let screens = [
        MenuScreen::Title,
        MenuScreen::MainMenu,
        MenuScreen::ArcadeLadder,
        MenuScreen::VersusSetup,
        MenuScreen::CharacterSelect(CharacterSelectContext::Arcade {
            player_fighter: FighterPick::from_index(0),
        }),
        MenuScreen::CharacterSelect(CharacterSelectContext::Versus {
            selecting: PlayerSlot::P1,
            p1: None,
            p2: None,
        }),
        MenuScreen::StageSelect(StageSelectContext::Arcade {
            p1: FighterPick::from_index(0),
            cpu: FighterPick::from_index(1),
        }),
        MenuScreen::MatchPaused(arcade_setup()),
        MenuScreen::Result(MatchResultSummary {
            setup: arcade_setup(),
            winner: None,
            p1_rounds_won: 1,
            p2_rounds_won: 1,
        }),
        MenuScreen::Settings(SettingsPane::Display),
        MenuScreen::Settings(SettingsPane::Audio),
        MenuScreen::Settings(SettingsPane::Controls),
        MenuScreen::RematchPrompt(arcade_setup()),
        MenuScreen::InMatch(arcade_setup()),
    ];
    let mut h = Harness::new(MenuScreen::Title, Some(snapshot()));
    let mut counts = Vec::new();
    for _pass in 0..2 {
        let mut pass = Vec::new();
        for screen in &screens {
            h.menu().screen = screen.clone();
            h.menu().preferences = AppPreferences::default();
            h.menu().alert_message = Some("Could not load fighter".into());
            h.frames(2);
            let menu = h.menu().clone();
            let titles = h.texts::<MenuTitleText>();
            if !matches!(screen, MenuScreen::InMatch(_)) {
                assert!(!titles.is_empty(), "{screen:?} has no heading");
                assert_eq!(h.texts::<MenuBodyText>(), [menus::description(&menu)]);
            }
            assert!(titles.iter().all(|t| t == menus::headline(&menu)));
            for text in h.all_text() {
                assert!(
                    text.chars().all(|c| (' '..='~').contains(&c)),
                    "unsupported glyph in {text:?}"
                );
            }
            let world = h.app.world_mut();
            pass.push(world.query::<&Node>().iter(world).count());
        }
        counts.push(pass);
    }
    assert_eq!(counts[0], counts[1], "rebuilds must not leak nodes");
}

#[test]
fn character_select_fits_mobile_landscape_viewports() {
    for (w, h) in [(852, 393), (667, 375), (1280, 720)] {
        let screen = MenuScreen::CharacterSelect(CharacterSelectContext::Arcade {
            player_fighter: FighterPick::from_index(0),
        });
        let mut ui = Harness::new(screen, None).with_layout(w, h);
        ui.menu().character_cursor = 0;
        ui.frames(30);
        let cards = ui.rects::<RosterCard>();
        assert_eq!(cards.len(), FighterRoster::count());
        for (idx, card) in cards.iter().enumerate() {
            assert!(
                card.min.x >= -1.0 && card.max.x <= w as f32 + 1.0,
                "{w}x{h} card {idx} horizontal overflow: {card:?}"
            );
            assert!(
                card.min.y >= -1.0 && card.max.y <= h as f32 + 1.0,
                "{w}x{h} card {idx} vertical overflow: {card:?}"
            );
        }
    }
}

#[test]
fn stage_select_fits_mobile_landscape_viewports() {
    for (w, h) in [(852, 393), (667, 375)] {
        let screen = MenuScreen::StageSelect(StageSelectContext::Arcade {
            p1: FighterPick::from_index(0),
            cpu: FighterPick::from_index(1),
        });
        let mut ui = Harness::new(screen, None).with_layout(w, h);
        ui.frames(30);
        let titles = ui.rects::<MenuTitleText>();
        assert!(!titles.is_empty(), "{w}x{h} stage select missing title");
        let bodies = ui.rects::<MenuBodyText>();
        assert!(!bodies.is_empty(), "{w}x{h} stage select missing body");
        let cards = ui.rects::<StageCard>();
        assert_eq!(
            cards.len(),
            app_logic::StageRoster::count(),
            "{w}x{h} stage select card count mismatch"
        );
        for (label, rects) in [("title", titles), ("body", bodies), ("card", cards)] {
            for (idx, rect) in rects.iter().enumerate() {
                assert!(
                    rect.min.x >= -1.0 && rect.max.x <= w as f32 + 1.0,
                    "{w}x{h} stage select {label} {idx} horizontal overflow: {rect:?}"
                );
                assert!(
                    rect.min.y >= -1.0 && rect.max.y <= h as f32 + 1.0,
                    "{w}x{h} stage select {label} {idx} vertical overflow: {rect:?}"
                );
            }
        }
    }
}

/// The corner HUD portraits must follow the HUD container: hidden on every non-match screen
/// (the attract snapshot is present there) and shown, with the locked-in fighters, in a match.
#[test]
fn crest_portraits_stay_hidden_outside_matches() {
    // `with_layout` adds the asset plugins, so the portrait images exist as in the real game.
    let mut h = Harness::new(MenuScreen::Title, Some(snapshot())).with_layout(1280, 720);
    let portraits = |h: &mut Harness| {
        let world = h.app.world_mut();
        let mut found: Vec<(usize, Visibility, String)> = world
            .query::<(&HudPart, &Visibility, &ImageNode)>()
            .iter(world)
            .filter_map(|(part, vis, img)| match part {
                HudPart::CrestPortrait(s) => Some((
                    *s,
                    *vis,
                    img.image
                        .path()
                        .map(|p| p.path().to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )),
                _ => None,
            })
            .collect();
        found.sort_by_key(|p| p.0);
        found
    };
    let menus = [
        MenuScreen::Title,
        MenuScreen::MainMenu,
        MenuScreen::ArcadeLadder,
        MenuScreen::VersusSetup,
        MenuScreen::CharacterSelect(CharacterSelectContext::Versus {
            selecting: PlayerSlot::P1,
            p1: None,
            p2: None,
        }),
        MenuScreen::Settings(SettingsPane::Display),
    ];
    for screen in menus {
        h.menu().screen = screen.clone();
        h.frames(3);
        assert_eq!(h.visibility::<HudContainer>(), Visibility::Hidden, "{screen:?}");
        for (side, vis, _) in portraits(&mut h) {
            assert_ne!(
                vis,
                Visibility::Visible,
                "P{} portrait ignores the hidden HUD on {screen:?}",
                side + 1
            );
        }
        assert_eq!(portraits(&mut h).len(), 2);
    }

    // Match: both portraits shown through the visible HUD, loaded for the match fighters.
    h.menu().screen = MenuScreen::InMatch(arcade_setup());
    h.frames(3);
    assert_eq!(h.visibility::<HudContainer>(), Visibility::Visible);
    let shown = portraits(&mut h);
    assert!(shown.iter().all(|(_, v, _)| *v == Visibility::Inherited), "{shown:?}");
    assert!(shown[0].2.ends_with("portraits/kestrel.png"), "{shown:?}");
    assert!(shown[1].2.ends_with("portraits/bruno.png"), "{shown:?}");

    // Pause keeps the HUD and its portraits.
    h.menu().screen = MenuScreen::MatchPaused(arcade_setup());
    h.frames(2);
    assert!(portraits(&mut h).iter().all(|(_, v, _)| *v != Visibility::Visible));
    assert_eq!(h.visibility::<HudContainer>(), Visibility::Visible);

    // Leaving the match for character select and starting a new one with other fighters.
    h.menu().screen = MenuScreen::MainMenu;
    h.frames(2);
    assert!(portraits(&mut h).iter().all(|(_, v, _)| *v != Visibility::Visible));
    {
        let s = h.snap();
        s.fighters[0].fighter_id = "bruno".into();
        s.fighters[1].fighter_id = "kestrel".into();
    }
    h.menu().screen = MenuScreen::InMatch(arcade_setup());
    h.frames(3);
    let swapped = portraits(&mut h);
    assert!(swapped.iter().all(|(_, v, _)| *v == Visibility::Inherited), "{swapped:?}");
    assert!(swapped[0].2.ends_with("portraits/bruno.png"), "{swapped:?}");
    assert!(swapped[1].2.ends_with("portraits/kestrel.png"), "{swapped:?}");
}

/// On touch devices the on-screen BACK / PAUSE / OK buttons cover the bottom-center keyboard hint
/// bar, so it is hidden there (keeping its layout space); without touch controls (desktop) it
/// stays visible.
#[test]
fn key_hint_bar_hidden_while_touch_controls_are_shown() {
    let displays = |h: &mut Harness| {
        let world = h.app.world_mut();
        world
            .query_filtered::<&Visibility, With<HintBar>>()
            .iter(world)
            .copied()
            .collect::<Vec<_>>()
    };
    for (w, hgt) in [(1280, 720), (852, 393)] {
        let mut ui = Harness::new(MenuScreen::MainMenu, None).with_layout(w, hgt);
        ui.frames(3);
        let desktop = displays(&mut ui);
        assert!(!desktop.is_empty());
        assert!(
            desktop.iter().all(|d| *d != Visibility::Hidden),
            "{w}x{hgt}: {desktop:?}"
        );

        ui.app
            .world_mut()
            .insert_resource(super::TouchControlsShown(true));
        for screen in [
            MenuScreen::Title,
            MenuScreen::MainMenu,
            MenuScreen::Settings(SettingsPane::Display),
            MenuScreen::MatchPaused(arcade_setup()),
        ] {
            ui.menu().screen = screen.clone();
            ui.frames(3);
            let touch = displays(&mut ui);
            assert!(!touch.is_empty(), "{screen:?}");
            assert!(
                touch.iter().all(|d| *d == Visibility::Hidden),
                "{w}x{hgt} {screen:?}: {touch:?}"
            );
        }
    }
}
