use app_logic::{
    CharacterSelectContext, FighterRoster, MenuScreen, MenuShellState, SettingsPane,
};
use bevy::prelude::*;
use fight_core::PlayerSlot;
use render_api::RenderSnapshot;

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

#[derive(Component)]
pub struct TimerText;

#[derive(Component)]
pub struct P1LabelText;

#[derive(Component)]
pub struct P2LabelText;

#[derive(Component)]
pub struct RoundBannerText;

#[derive(Component)]
pub struct MenuPanel;

#[derive(Component)]
pub struct MenuTitleText;

#[derive(Component)]
pub struct MenuBodyText;

pub fn setup_ui_overlay(mut commands: Commands) {
    commands
        .spawn((
            UiOverlayRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::all(Val::Px(18.0)),
                ..default()
            },
        ))
        .with_children(|root| {
            // --- Top In-Match HUD Bar ---
            root.spawn((
                HudContainer,
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(8.0),
                    ..default()
                },
            ))
            .with_children(|hud| {
                // Health bars + Timer row
                hud.spawn(Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: Val::Px(16.0),
                    ..default()
                })
                .with_children(|row| {
                    // P1 Health + Name + Meter
                    row.spawn(Node {
                        width: Val::Percent(43.0),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        ..default()
                    })
                    .with_children(|col| {
                        col.spawn((
                            P1LabelText,
                            Text::new("P1 KESTREL"),
                            TextFont {
                                font_size: FontSize::Px(18.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.95, 0.96, 1.0)),
                        ));
                        // Health track
                        col.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(22.0),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.08, 0.09, 0.12, 0.85)),
                        ))
                        .with_children(|track| {
                            track.spawn((
                                P1TrailFill,
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(0.0),
                                    top: Val::Px(0.0),
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.95, 0.55, 0.15)),
                            ));
                            track.spawn((
                                P1HealthFill,
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(0.0),
                                    top: Val::Px(0.0),
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.18, 0.82, 0.42)),
                            ));
                        });
                        // P1 Super meter track
                        col.spawn((
                            Node {
                                width: Val::Percent(75.0),
                                height: Val::Px(10.0),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.08, 0.10, 0.16, 0.8)),
                        ))
                        .with_children(|track| {
                            track.spawn((
                                P1MeterFill,
                                Node {
                                    width: Val::Percent(0.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.22, 0.72, 0.98)),
                            ));
                        });
                    });

                    // Center 99s Timer
                    row.spawn((
                        Node {
                            width: Val::Px(82.0),
                            height: Val::Px(54.0),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.06, 0.08, 0.12, 0.88)),
                    ))
                    .with_children(|timer_box| {
                        timer_box.spawn((
                            TimerText,
                            Text::new("99"),
                            TextFont {
                                font_size: FontSize::Px(32.0),
                                ..default()
                            },
                            TextColor(Color::srgb(1.0, 0.92, 0.55)),
                        ));
                    });

                    // P2 Health + Name + Meter
                    row.spawn(Node {
                        width: Val::Percent(43.0),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::FlexEnd,
                        row_gap: Val::Px(4.0),
                        ..default()
                    })
                    .with_children(|col| {
                        col.spawn((
                            P2LabelText,
                            Text::new("P2 BRUNO"),
                            TextFont {
                                font_size: FontSize::Px(18.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.95, 0.96, 1.0)),
                        ));
                        // Health track
                        col.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(22.0),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.08, 0.09, 0.12, 0.85)),
                        ))
                        .with_children(|track| {
                            track.spawn((
                                P2TrailFill,
                                Node {
                                    position_type: PositionType::Absolute,
                                    right: Val::Px(0.0),
                                    top: Val::Px(0.0),
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.95, 0.55, 0.15)),
                            ));
                            track.spawn((
                                P2HealthFill,
                                Node {
                                    position_type: PositionType::Absolute,
                                    right: Val::Px(0.0),
                                    top: Val::Px(0.0),
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.90, 0.28, 0.28)),
                            ));
                        });
                        // P2 Super meter track
                        col.spawn((
                            Node {
                                width: Val::Percent(75.0),
                                height: Val::Px(10.0),
                                justify_content: JustifyContent::FlexEnd,
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.08, 0.10, 0.16, 0.8)),
                        ))
                        .with_children(|track| {
                            track.spawn((
                                P2MeterFill,
                                Node {
                                    width: Val::Percent(0.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.95, 0.62, 0.20)),
                            ));
                        });
                    });
                });

                // Center round/KO banner
                hud.spawn((
                    RoundBannerText,
                    Text::new(""),
                    TextFont {
                        font_size: FontSize::Px(36.0),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.90, 0.35)),
                ));
            });

            // --- Center Menu Modal Panel ---
            root.spawn((
                MenuPanel,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(22.0),
                    top: Val::Percent(20.0),
                    width: Val::Percent(56.0),
                    padding: UiRect::all(Val::Px(24.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(12.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.05, 0.07, 0.11, 0.86)),
            ))
            .with_children(|panel| {
                panel.spawn((
                    MenuTitleText,
                    Text::new("ARCADE FIGHTER 2.5D"),
                    TextFont {
                        font_size: FontSize::Px(34.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.98, 0.90, 0.55)),
                ));
                panel.spawn((
                    MenuBodyText,
                    Text::new("Press ENTER or SPACE to start"),
                    TextFont {
                        font_size: FontSize::Px(20.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.90, 0.93, 0.98)),
                ));
            });
        });
}

fn pct(cur: i32, cap: i32) -> Val {
    if cap <= 0 {
        return Val::Percent(0.0);
    }
    let ratio = (cur as f32 / cap as f32).clamp(0.0, 1.0) * 100.0;
    Val::Percent(ratio)
}

fn round_pips(wins: i32) -> String {
    let w = wins.clamp(0, 2) as usize;
    format!("{}{}", "*".repeat(w), "-".repeat(2 - w))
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
    let in_match_view = matches!(
        menu.screen,
        MenuScreen::InMatch(_) | MenuScreen::MatchPaused(_) | MenuScreen::Result(_)
    );
    let show_menu_panel = !matches!(menu.screen, MenuScreen::InMatch(_));

    for mut v in hud_vis.iter_mut() {
        *v = if in_match_view {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    for mut v in panel_vis.iter_mut() {
        *v = if show_menu_panel {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    if let Some(snap) = snapshot {
        for mut n in bar_nodes.p0().iter_mut() {
            n.width = pct(snap.hud.p1_health, snap.hud.p1_health_cap);
        }
        for mut n in bar_nodes.p1().iter_mut() {
            n.width = pct(snap.hud.p1_damage_trail, snap.hud.p1_health_cap);
        }
        for mut n in bar_nodes.p2().iter_mut() {
            n.width = pct(snap.hud.p2_health, snap.hud.p2_health_cap);
        }
        for mut n in bar_nodes.p3().iter_mut() {
            n.width = pct(snap.hud.p2_damage_trail, snap.hud.p2_health_cap);
        }
        for mut n in bar_nodes.p4().iter_mut() {
            n.width = pct(snap.hud.p1_meter, snap.hud.meter_cap);
        }
        for mut n in bar_nodes.p5().iter_mut() {
            n.width = pct(snap.hud.p2_meter, snap.hud.meter_cap);
        }

        for mut t in texts.p0().iter_mut() {
            t.0 = format!("{:02}", snap.hud.timer_seconds.clamp(0, 99));
        }

        let p1_name = snap
            .fighters
            .first()
            .map(|f| f.fighter_id.to_ascii_uppercase())
            .unwrap_or_else(|| "P1".to_string());
        let p2_name = snap
            .fighters
            .get(1)
            .map(|f| f.fighter_id.to_ascii_uppercase())
            .unwrap_or_else(|| "P2".to_string());

        for mut t in texts.p1().iter_mut() {
            t.0 = format!("P1 {p1_name}  [{}]", round_pips(snap.round.p1_rounds_won));
        }
        for mut t in texts.p2().iter_mut() {
            t.0 = format!("[{}]  {p2_name} P2", round_pips(snap.round.p2_rounds_won));
        }

        let banner = if snap.round.match_over {
            match snap.round.winner_slot {
                Some(0) => format!("K.O. — P1 {p1_name} WINS!"),
                Some(1) => format!("K.O. — P2 {p2_name} WINS!"),
                _ => "DOUBLE K.O. — DRAW".to_string(),
            }
        } else if snap.round.round_over {
            format!("ROUND {} OVER", snap.round.round_number)
        } else if snap.tick < 60 {
            format!("ROUND {} — FIGHT!", snap.round.round_number)
        } else {
            String::new()
        };
        for mut t in texts.p3().iter_mut() {
            t.0 = banner.clone();
        }
    }

    let (title, body) = format_menu_panel(menu);
    for mut t in texts.p4().iter_mut() {
        t.0 = title.clone();
    }
    for mut t in texts.p5().iter_mut() {
        t.0 = body.clone();
    }
}

fn cursor_line(selected: bool, label: &str) -> String {
    if selected {
        format!("> {label}")
    } else {
        format!("  {label}")
    }
}

fn format_menu_panel(menu: &MenuShellState) -> (String, String) {
    match &menu.screen {
        MenuScreen::Title => (
            "ARCADE FIGHTER 2.5D".to_string(),
            "Press ENTER / SPACE / Gamepad A to Begin

P1: WASD + U/I/J/K   |   P2: Arrows + Numpad 4/5/1/2 (or O/P/L/;)".to_string(),
        ),
        MenuScreen::MainMenu => {
            let items = ["ARCADE MODE", "LOCAL VERSUS", "SETTINGS", "QUIT"];
            let mut lines: Vec<String> = items
                .iter()
                .enumerate()
                .map(|(i, label)| cursor_line(menu.cursor == i, label))
                .collect();
            if let Some(alert) = &menu.alert_message {
                lines.push(format!("
Notice: {alert}"));
            }
            ("MAIN MENU".to_string(), lines.join("
"))
        }
        MenuScreen::CharacterSelect(ctx) => {
            let roster_line: String = FighterRoster::ENTRIES
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    if i == menu.character_cursor {
                        format!("[{}]", id.to_ascii_uppercase())
                    } else {
                        id.to_ascii_uppercase()
                    }
                })
                .collect::<Vec<_>>()
                .join("   ");
            let prompt = match ctx {
                CharacterSelectContext::Arcade { .. } => "ARCADE — CHOOSE YOUR FIGHTER".to_string(),
                CharacterSelectContext::Versus {
                    selecting: PlayerSlot::P1,
                    ..
                } => "VERSUS — P1 CHOOSE FIGHTER".to_string(),
                CharacterSelectContext::Versus {
                    selecting: PlayerSlot::P2,
                    p1,
                    ..
                } => format!(
                    "VERSUS — P2 CHOOSE FIGHTER (P1: {})",
                    p1.as_ref().map(|p| p.id.to_ascii_uppercase()).unwrap_or_default()
                ),
            };
            (
                prompt,
                format!("{roster_line}

LEFT/RIGHT to select, ENTER to confirm, ESC to go back"),
            )
        }
        MenuScreen::MatchPaused(setup) => {
            let lines = [
                cursor_line(menu.cursor == 0, "RESUME MATCH"),
                cursor_line(menu.cursor == 1, "RETURN TO MAIN MENU"),
            ];
            (
                format!(
                    "PAUSED — {} vs {}",
                    setup.p1.id.to_ascii_uppercase(),
                    setup.p2.id.to_ascii_uppercase()
                ),
                lines.join("
"),
            )
        }
        MenuScreen::Result(summary) => {
            let winner = match summary.winner {
                Some(PlayerSlot::P1) => format!("P1 {} WINS", summary.setup.p1.id.to_ascii_uppercase()),
                Some(PlayerSlot::P2) => format!("P2 {} WINS", summary.setup.p2.id.to_ascii_uppercase()),
                None => "DRAW".to_string(),
            };
            let lines = [
                format!("Score: {} - {}
", summary.p1_rounds_won, summary.p2_rounds_won),
                cursor_line(menu.cursor == 0, "REMATCH"),
                cursor_line(menu.cursor == 1, "CHARACTER SELECT"),
                cursor_line(menu.cursor == 2, "MAIN MENU"),
            ];
            (format!("MATCH RESULT — {winner}"), lines.join("
"))
        }
        MenuScreen::Settings(pane) => {
            let tab = match pane {
                SettingsPane::Display => "Display",
                SettingsPane::Audio => "Audio",
                SettingsPane::Controls => "Controls",
            };
            (
                format!("SETTINGS ({tab})"),
                format!(
                    "SFX Volume: {}%
Window Scale: {}x
Fullscreen: {}

Press ESC to return",
                    menu.preferences.sfx_volume_percent,
                    menu.preferences.window_scale,
                    menu.preferences.fullscreen
                ),
            )
        }
        MenuScreen::ArcadeLadder => (
            "ARCADE LADDER".to_string(),
            "Press ESC to return to Main Menu".to_string(),
        ),
        MenuScreen::VersusSetup => (
            "VERSUS SETUP".to_string(),
            "Press ESC to return to Main Menu".to_string(),
        ),
        MenuScreen::RematchPrompt(_) => (
            "REMATCH?".to_string(),
            "Press ESC to return to Main Menu".to_string(),
        ),
        MenuScreen::InMatch(_) => (String::new(), String::new()),
    }
}
