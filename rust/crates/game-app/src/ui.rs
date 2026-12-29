//! Arcade HUD and menu overlay.
//!
//! `main.rs` drives two entry points: `setup_ui_overlay` (Startup) and `update_ui_overlay`
//! (Update). The latter writes visibility and basic text through its queries and publishes the same view
//! to `state::bridge()`. Setup also registers the PostUpdate systems below, which read that view
//! and `Res<Time>` to drive animation and rebuild menu screens in the same frame, before layout.

mod hud;
mod menus;
pub mod prematch;
mod roster;
mod state;
mod theme;

pub use prematch::{PreMatchPhase, PreMatchState};

use app_logic::{MenuScreen, MenuShellState};
use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::schedule::Schedules;
use bevy::prelude::*;
use bevy::ui::UiSystems;
use render_api::RenderSnapshot;

use roster::fighter_profile;
use state::ArcadeUiState;

#[derive(Component)]
pub struct UiOverlayRoot;

#[derive(Component)]
pub struct HudContainer;

#[derive(Component)]
pub struct P1HealthFill;

#[derive(Component)]
pub struct P1TrailFill;

#[derive(Component)]
pub struct P2HealthFill;

#[derive(Component)]
pub struct P2TrailFill;

#[derive(Component)]
pub struct P1MeterFill;

#[derive(Component)]
pub struct P2MeterFill;

// `Clone` because display text is drawn as several stacked copies sharing one marker.
#[derive(Component, Clone)]
pub struct TimerText;

#[derive(Component)]
pub struct P1LabelText;

#[derive(Component)]
pub struct P2LabelText;

/// Written by `hud::sync_banner`, which owns banner timing.
#[derive(Component, Clone)]
pub struct RoundBannerText;

#[derive(Component)]
pub struct MenuPanel;

#[derive(Component, Clone)]
pub struct MenuTitleText;

#[derive(Component)]
pub struct MenuBodyText;

pub fn setup_ui_overlay(mut commands: Commands, mut schedules: ResMut<Schedules>) {
    commands.init_resource::<ArcadeUiState>();
    commands.init_resource::<PreMatchState>();
    detect_touch_controls(commands.reborrow());
    commands
        .spawn((UiOverlayRoot, theme::cover()))
        .with_children(|root| {
            hud::spawn_hud(root);
            menus::spawn_menu_panel(root);
        });
    commands.run_system_cached(prematch::setup_overlay);

    // Only the running schedule is checked out of `Schedules`, so PostUpdate can be extended from
    // Startup and first runs with these systems later in this same frame.
    schedules.add_systems(
        PostUpdate,
        (
            theme::fit_ui_scale,
            advance_ui_state,
            hud::sync_hud,
            hud::sync_timer_color,
            hud::sync_combos,
            hud::sync_banner,
            menus::sync_menu,
            prematch::sync_overlay,
            hide_hint_bars_under_touch_controls,
            theme::animate_pulses,
        )
            .chain()
            .before(UiSystems::Prepare)
            .before(VisibilitySystems::VisibilityPropagate),
    );
}

/// Pulls the view published in Update into `ArcadeUiState` and advances every UI timer.
fn advance_ui_state(
    mut ui: ResMut<ArcadeUiState>,
    time: Res<Time>,
    prematch: Option<Res<PreMatchState>>,
    mut was_waiting: Local<bool>,
) {
    let bridge = state::bridge();
    if let Some(menu) = &bridge.menu {
        let waiting = prematch.as_ref().is_some_and(|p| {
            matches!(
                p.phase,
                PreMatchPhase::WaitingForFighters { .. } | PreMatchPhase::Failed { .. }
            )
        });
        if waiting {
            ui.advance(menu, bridge.frame.as_ref(), 0.0);
            ui.banner = state::BannerDirector::default();
            *was_waiting = true;
        } else {
            ui.advance(menu, bridge.frame.as_ref(), time.delta_secs());
            if *was_waiting {
                *was_waiting = false;
                if let Some(frame) = &bridge.frame {
                    ui.banner.start_match(frame);
                }
            }
        }
    }
}

fn write_text(mut query: Query<&mut Text, impl bevy::ecs::query::QueryFilter>, value: &str) {
    for mut t in query.iter_mut() {
        if t.0 != value {
            t.0 = value.to_string();
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_ui_overlay(
    menu: &MenuShellState,
    snapshot: Option<&RenderSnapshot>,
    mut hud_vis: Query<&mut Visibility, (With<HudContainer>, Without<MenuPanel>)>,
    mut panel_vis: Query<&mut Visibility, (With<MenuPanel>, Without<HudContainer>)>,
    // Bar widths belong to `hud::sync_hud`; writing them here too would mark them changed each frame.
    _bar_nodes: ParamSet<(
        Query<&mut Node, With<P1HealthFill>>,
        Query<&mut Node, With<P1TrailFill>>,
        Query<&mut Node, With<P2HealthFill>>,
        Query<&mut Node, With<P2TrailFill>>,
        Query<&mut Node, With<P1MeterFill>>,
        Query<&mut Node, With<P2MeterFill>>,
    )>,
    mut texts: ParamSet<(
        Query<&mut Text, With<TimerText>>,
        Query<&mut Text, With<P1LabelText>>,
        Query<&mut Text, With<P2LabelText>>,
        Query<&mut Text, With<RoundBannerText>>,
        Query<&mut Text, With<MenuTitleText>>,
        Query<&mut Text, With<MenuBodyText>>,
    )>,
) {
    state::publish(menu, snapshot);

    let in_match_view = matches!(
        menu.screen,
        MenuScreen::InMatch(_) | MenuScreen::MatchPaused(_) | MenuScreen::Result(_)
    );
    let show_menu_panel = !matches!(menu.screen, MenuScreen::InMatch(_));
    let shown = |on| {
        if on {
            Visibility::Visible
        } else {
            Visibility::Hidden
        }
    };
    for mut v in hud_vis.iter_mut() {
        *v = shown(in_match_view && snapshot.is_some());
    }
    for mut v in panel_vis.iter_mut() {
        *v = shown(show_menu_panel);
    }

    if let Some(snap) = snapshot {
        let h = &snap.hud;
        write_text(texts.p0(), &format!("{:02}", h.timer_seconds.clamp(0, 99)));
        let name = |slot: usize| {
            snap.fighters
                .get(slot)
                .map(|f| fighter_profile(&f.fighter_id).name)
                .unwrap_or_default()
        };
        write_text(texts.p1(), &name(0));
        write_text(texts.p2(), &name(1));
    }

    write_text(texts.p4(), menus::headline(menu));
    write_text(texts.p5(), &menus::description(menu));
}

#[cfg(test)]
mod tests;

/// True when the page shows the on-screen touch controls (`(pointer: coarse)`, as in
/// `web/index.html`). Those controls cover the bottom-center keyboard hint bar, so the bar is
/// hidden there. Always false on native builds.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct TouchControlsShown(pub bool);

fn detect_touch_controls(mut commands: Commands) {
    #[cfg(target_arch = "wasm32")]
    let shown = web_sys::window()
        .and_then(|win| win.match_media("(pointer: coarse)").ok().flatten())
        .is_some_and(|m| m.matches());
    #[cfg(not(target_arch = "wasm32"))]
    let shown = false;
    commands.insert_resource(TouchControlsShown(shown));
}

/// Hides the keyboard hint bars while the touch controls are on screen (they overlap them).
/// Hiding with Visibility keeps the bar's layout space, so the screens above it do not shift
/// down into the touch buttons.
fn hide_hint_bars_under_touch_controls(
    touch: Option<Res<TouchControlsShown>>,
    mut bars: Query<&mut Visibility, With<menus::HintBar>>,
) {
    if !touch.is_some_and(|t| t.0) {
        return;
    }
    for mut vis in &mut bars {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }
}
