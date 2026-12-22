//! Arcade HUD and menu overlay.
//!
//! `main.rs` drives two entry points: `setup_ui_overlay` (Startup) and `update_ui_overlay`
//! (Update). The latter writes the basic values through its queries and publishes the same view
//! to `state::bridge()`. Setup also registers the PostUpdate systems below, which read that view
//! and `Res<Time>` to drive animation and rebuild menu screens in the same frame, before layout.

mod hud;
mod menus;
mod roster;
mod state;
mod theme;

use app_logic::{MenuScreen, MenuShellState};
use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::schedule::Schedules;
use bevy::prelude::*;
use bevy::ui::UiSystems;
use render_api::RenderSnapshot;

use roster::fighter_profile;
use state::{ArcadeUiState, ratio};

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
    commands
        .spawn((UiOverlayRoot, theme::cover()))
        .with_children(|root| {
            hud::spawn_hud(root);
            menus::spawn_menu_panel(root);
        });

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
            theme::animate_pulses,
        )
            .chain()
            .before(UiSystems::Prepare)
            .before(VisibilitySystems::VisibilityPropagate),
    );
}

/// Pulls the view published in Update into `ArcadeUiState` and advances every UI timer.
fn advance_ui_state(mut ui: ResMut<ArcadeUiState>, time: Res<Time>) {
    let bridge = state::bridge();
    if let Some(menu) = &bridge.menu {
        ui.advance(menu, bridge.frame.as_ref(), time.delta_secs());
    }
}

fn bar_width(cur: i32, cap: i32) -> Val {
    Val::Percent(ratio(cur, cap) * 100.0)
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
    mut bar_nodes: ParamSet<(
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
        // Exact simulation values; `hud::sync_hud` replaces them with eased widths.
        let h = &snap.hud;
        for mut n in bar_nodes.p0().iter_mut() {
            n.width = bar_width(h.p1_health, h.p1_health_cap);
        }
        for mut n in bar_nodes.p1().iter_mut() {
            n.width = bar_width(h.p1_damage_trail, h.p1_health_cap);
        }
        for mut n in bar_nodes.p2().iter_mut() {
            n.width = bar_width(h.p2_health, h.p2_health_cap);
        }
        for mut n in bar_nodes.p3().iter_mut() {
            n.width = bar_width(h.p2_damage_trail, h.p2_health_cap);
        }
        for mut n in bar_nodes.p4().iter_mut() {
            n.width = bar_width(h.p1_meter, h.meter_cap);
        }
        for mut n in bar_nodes.p5().iter_mut() {
            n.width = bar_width(h.p2_meter, h.meter_cap);
        }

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
