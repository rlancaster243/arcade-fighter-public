//! App-level tests: the real Startup -> Update -> PostUpdate wiring on a headless `App`.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use app_logic::{
    AppPreferences, CharacterSelectContext, FighterPick, FighterRoster, MatchMode,
    MatchResultSummary, MatchSetup, SettingsPane,
};
use bevy::time::TimeUpdateStrategy;
use fight_core::{Difficulty, PlayerSlot};
use render_api::{
    CameraSnapshot, FighterRenderState, FighterSkinId, HudRenderState, RoundRenderState, SparkKind,
    SparkRenderEvent,
};

use super::hud::{BannerRoot, ComboCallout, ComboText, HudPart};
use super::menus::RosterCard;
use super::theme::{GOLD, SOCKET};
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
    update_ui_overlay(&menu.0, snap.0.as_ref(), hud_vis, panel_vis, bar_nodes, texts);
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
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)))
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

    fn menu(&mut self) -> &mut MenuShellState {
        &mut self.app.world_mut().resource_mut::<TestMenu>().into_inner().0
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
fn result_waits_for_the_ko_beat() {
    let mut h = Harness::new(MenuScreen::InMatch(arcade_setup()), Some(snapshot()));
    h.frames(2);
    {
        let s = h.snap();
        s.tick = 1;
        s.hud.p2_health = 0;
        s.round.p1_rounds_won = 2;
        s.round.match_over = true;
        s.round.winner_slot = Some(0);
    }
    h.menu().screen = MenuScreen::Result(MatchResultSummary {
        setup: arcade_setup(),
        winner: Some(PlayerSlot::P1),
        p1_rounds_won: 2,
        p2_rounds_won: 0,
    });
    h.frames(10);
    assert!(h.texts::<RoundBannerText>().iter().all(|t| t == "K.O.!"));
    assert_eq!(h.visibility::<MenuPanel>(), Visibility::Hidden);

    h.frames(80);
    assert!(h.texts::<RoundBannerText>().iter().all(|t| t == "P1 WINS!"));
    assert_eq!(h.visibility::<MenuPanel>(), Visibility::Visible);
    assert!(h.all_text().iter().any(|t| t == "2 - 0"));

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
    assert!(texts.iter().any(|t| *t == expected), "hovered fighter panel");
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
