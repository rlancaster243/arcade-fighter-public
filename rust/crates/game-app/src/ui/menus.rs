//! Menu screens. The panel's children are rebuilt whenever the menu state changes; pulses and
//! entrance motion run on top from `Res<Time>`.

use app_logic::{
    ArcadeRunState, CharacterSelectContext, FighterRoster, MatchMode, MatchResultSummary,
    MatchSetup, MenuScreen, MenuShellState, SettingsPane, StageRoster, StageSelectContext,
};
use bevy::prelude::*;
use fight_core::{Difficulty, MatchRules, PlayerSlot};

use super::roster::{STAT_LABELS, STAT_MAX, fighter_profile, stage_name_for_index};
use super::state::ArcadeUiState;
use super::theme::*;
use super::{MenuBodyText, MenuPanel, MenuTitleText};

const MAIN_ITEMS: [(&str, &str); 4] = [
    ("ARCADE MODE", "Pick a fighter and take on the CPU."),
    ("LOCAL VERSUS", "Two players, one arena. Keyboard or gamepads."),
    ("SETTINGS", "Display, audio, and control reference."),
    ("QUIT", "Leave the arena."),
];
const PAUSE_ITEMS: [(&str, &str); 2] = [
    ("RESUME MATCH", "Back to the fight."),
    ("MAIN MENU", "Leave this match."),
];
const RESULT_ITEMS: [(&str, &str); 3] = [
    ("REMATCH", "Same fighters, same stage."),
    ("CHARACTER SELECT", "Choose another fighter."),
    ("MAIN MENU", "Return to the main menu."),
];

/// Fight controls as sampled by `input.rs`: action, P1, P2 (numpad / no-numpad alias).
const CONTROLS: [(&str, &str, &str); 5] = [
    ("MOVE", "W A S D", "ARROWS"),
    ("L.PUNCH", "U", "NUM4 / O"),
    ("H.PUNCH", "I", "NUM5 / P*"),
    ("L.KICK", "J", "NUM1 / L"),
    ("H.KICK", "K", "NUM2 / ;"),
];
/// `P`, `Tab`, and gamepad Start send the pause command. `Esc` and gamepad B send back, which also
/// pauses a running match.
const PAUSE_KEYS: &str = "ESC / TAB / P / PAD START / PAD B";
const P_KEY_NOTE: &str = "* P also pauses the match. Use NUM5 for P2 heavy punch.";

/// Child of `MenuPanel` that owns the current screen's nodes.
#[derive(Component)]
pub struct MenuCanvas;

/// Slides in when the screen changes.
#[derive(Component)]
pub struct EntranceMotion;

/// Brief scale pop on the focused item after each cursor move.
#[derive(Component)]
pub struct FocusPop;

/// Marks one roster card, by roster index.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RosterCard(#[cfg_attr(not(test), allow(dead_code))] pub usize);

#[derive(Component)]
pub struct StageCard(#[allow(dead_code)] pub usize);

/// Framed dialog box of the pause, result, and similar screens.
#[derive(Component)]
pub struct MenuModal;

/// Key hints along the bottom edge.
#[derive(Component)]
pub struct HintBar;

/// A fighter detail panel on character select.
#[derive(Component)]
pub struct FighterPanel;

pub fn spawn_menu_panel(root: &mut ChildSpawnerCommands) {
    root.spawn((MenuPanel, cover(), BackgroundColor(Color::NONE)))
        .with_children(|panel| {
            panel.spawn((MenuCanvas, cover()));
        });
}

// ---------------------------------------------------------------------------------------------
// Copy shared with `update_ui_overlay`
// ---------------------------------------------------------------------------------------------

/// Screen heading, shown in `MenuTitleText`.
pub fn headline(menu: &MenuShellState) -> &'static str {
    match &menu.screen {
        MenuScreen::Title => "ARCADE FIGHTER 2.5D",
        MenuScreen::MainMenu => "MAIN MENU",
        MenuScreen::CharacterSelect(CharacterSelectContext::Arcade { .. }) => "CHOOSE YOUR FIGHTER",
        MenuScreen::CharacterSelect(CharacterSelectContext::Versus { selecting, .. }) => {
            match selecting {
                PlayerSlot::P1 => "P1 CHOOSE YOUR FIGHTER",
                PlayerSlot::P2 => "P2 CHOOSE YOUR FIGHTER",
            }
        }
        MenuScreen::StageSelect(_) => "CHOOSE STAGE",
        MenuScreen::MatchPaused(_) => "PAUSED",
        MenuScreen::Result(_) => "MATCH RESULT",
        MenuScreen::Settings(_) => "SETTINGS",
        MenuScreen::ArcadeLadder => "ARCADE LADDER",
        MenuScreen::VersusSetup => "VERSUS SETUP",
        MenuScreen::RematchPrompt(_) => "REMATCH?",
        MenuScreen::InMatch(_) => "",
    }
}

/// Contextual line under the main content, shown in `MenuBodyText`.
pub fn description(menu: &MenuShellState) -> String {
    let item = |items: &[(&str, &str)]| {
        items
            .get(menu.cursor)
            .map(|i| i.1.to_string())
            .unwrap_or_default()
    };
    match &menu.screen {
        MenuScreen::Title => "PRESS ENTER / START".into(),
        MenuScreen::MainMenu => item(&MAIN_ITEMS),
        MenuScreen::CharacterSelect(_) => {
            fighter_profile(FighterRoster::id(menu.character_cursor as isize))
                .tagline
                .into_owned()
        }
        MenuScreen::StageSelect(_) => stage_name_for_index(menu.stage_cursor).into(),
        MenuScreen::MatchPaused(_) => item(&PAUSE_ITEMS),
        MenuScreen::Result(_) => item(&RESULT_ITEMS),
        MenuScreen::Settings(_) => "Current settings and default controls.".into(),
        MenuScreen::ArcadeLadder => {
            format!("{} opponents, rising difficulty.", ArcadeRunState::LADDER_LENGTH)
        }
        MenuScreen::VersusSetup => "Head-to-head rules.".into(),
        MenuScreen::RematchPrompt(_) => "Same fighters, same stage.".into(),
        MenuScreen::InMatch(_) => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------------------------

/// What the canvas currently shows, and for how long.
#[derive(Default)]
pub struct MenuView {
    shown: Option<MenuShellState>,
    screen_age: f32,
    focus_age: f32,
}

#[allow(clippy::type_complexity)]
pub fn sync_menu(
    mut commands: Commands,
    ui: Res<ArcadeUiState>,
    time: Res<Time>,
    asset_server: Option<Res<AssetServer>>,
    mut view: Local<MenuView>,
    mut panel: Query<(&mut Visibility, &mut BackgroundColor), With<MenuPanel>>,
    canvas: Query<Entity, With<MenuCanvas>>,
    mut entrance: Query<&mut UiTransform, (With<EntranceMotion>, Without<FocusPop>)>,
    mut focused: Query<&mut UiTransform, (With<FocusPop>, Without<EntranceMotion>)>,
) {
    let wanted = ui.menu_revealed().then_some(&ui.menu);
    for (mut vis, mut scrim) in &mut panel {
        *vis = if wanted.is_some() {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        scrim.0 = INK.with_alpha(scrim_alpha(&ui.menu.screen));
    }

    view.screen_age += time.delta_secs();
    view.focus_age += time.delta_secs();

    if view.shown.as_ref() != wanted {
        let same_screen = matches!((&view.shown, wanted), (Some(a), Some(b))
            if std::mem::discriminant(&a.screen) == std::mem::discriminant(&b.screen));
        if !same_screen {
            view.screen_age = 0.0;
        }
        view.focus_age = 0.0;
        view.shown = wanted.cloned();
        // The new nodes start in their rest pose; motion applies from the next frame on, except
        // for the entrance offset, which must be right on the first visible frame.
        let slide = entrance_offset(view.screen_age);
        for entity in &canvas {
            commands.entity(entity).despawn_related::<Children>();
            if let Some(menu) = wanted {
                commands
                    .entity(entity)
                    .with_children(|c| build_screen(c, menu, slide, asset_server.as_deref()));
            }
        }
        return;
    }

    for mut t in &mut entrance {
        t.translation.y = px(entrance_offset(view.screen_age));
    }
    for mut t in &mut focused {
        t.scale = Vec2::splat(1.0 + 0.035 * (1.0 - view.focus_age / 0.12).clamp(0.0, 1.0));
    }
}

fn entrance_offset(age: f32) -> f32 {
    let left = (1.0 - age / 0.2).clamp(0.0, 1.0);
    26.0 * left * left
}

fn scrim_alpha(screen: &MenuScreen) -> f32 {
    match screen {
        MenuScreen::Title => 0.28,
        MenuScreen::MainMenu | MenuScreen::CharacterSelect(_) => 0.38,
        MenuScreen::StageSelect(_) => 0.34,
        MenuScreen::Result(_) => 0.30,
        MenuScreen::InMatch(_) => 0.0,
        _ => 0.55,
    }
}

// ---------------------------------------------------------------------------------------------
// Screens
// ---------------------------------------------------------------------------------------------

fn build_screen(
    canvas: &mut ChildSpawnerCommands,
    menu: &MenuShellState,
    slide: f32,
    asset_server: Option<&AssetServer>,
) {
    canvas
        .spawn((
            EntranceMotion,
            Node {
                padding: UiRect::axes(px(40.0), px(24.0)),
                align_items: AlignItems::Center,
                flex_direction: FlexDirection::Column,
                ..cover()
            },
            UiTransform::from_translation(Val2::px(0.0, slide)),
        ))
        .with_children(|p| match &menu.screen {
            MenuScreen::Title => title_screen(p, menu),
            MenuScreen::MainMenu => main_menu(p, menu),
            MenuScreen::CharacterSelect(ctx) => character_select(p, menu, ctx, asset_server),
            MenuScreen::StageSelect(ctx) => stage_select_screen(p, menu, ctx),
            MenuScreen::MatchPaused(setup) => pause_screen(p, menu, setup),
            MenuScreen::Result(summary) => result_screen(p, menu, summary),
            MenuScreen::Settings(pane) => settings_screen(p, menu, *pane),
            MenuScreen::ArcadeLadder => ladder_screen(p, menu),
            MenuScreen::VersusSetup => versus_setup_screen(p, menu),
            MenuScreen::RematchPrompt(setup) => rematch_screen(p, menu, setup),
            MenuScreen::InMatch(_) => {}
        });
}

fn stage_select_screen(
    p: &mut ChildSpawnerCommands,
    menu: &MenuShellState,
    ctx: &StageSelectContext,
) {
    let (mode_label, p1, opp_label, opp) = match ctx {
        StageSelectContext::Arcade { p1, cpu } => ("ARCADE", p1, "CPU", cpu),
        StageSelectContext::Versus { p1, p2 } => ("VERSUS", p1, "P2", p2),
    };
    let p1_profile = fighter_profile(&p1.id);
    let opp_profile = fighter_profile(&opp.id);
    let p1_name: &str = &p1_profile.name;
    let opp_name: &str = &opp_profile.name;
    let count = StageRoster::count().max(1);
    let selected = menu.stage_cursor % count;

    p.spawn(Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        row_gap: px(8.0),
        padding: UiRect::axes(px(12.0), px(4.0)),
        max_width: px(560.0),
        ..default()
    })
    .with_children(|col| {
        col.spawn((
            MenuTitleText,
            Text::new(headline(menu)),
            TextFont::from_font_size(20.0),
            TextColor(GOLD),
        ));

        col.spawn((
            MenuBodyText,
            Text::new(description(menu)),
            TextFont::from_font_size(14.0),
            TextColor(Color::srgb(0.84, 0.87, 0.92)),
        ));

        col.spawn((
            Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::axes(px(10.0), px(4.0)),
                border: UiRect::all(px(1.0)),
                border_radius: BorderRadius::all(px(4.0)),
                ..row(8.0)
            },
            BackgroundColor(PANEL),
            BorderColor::all(EDGE),
        ))
        .with_children(|r| {
            badge(r, mode_label, 11.0, EDGE, WHITE);
            badge(r, "P1", 11.0, GOLD, INK);
            r.spawn(label(p1_name, 14.0, WHITE));
            r.spawn(label("VS", 12.0, GOLD));
            badge(r, opp_label, 11.0, RED, WHITE);
            r.spawn(label(opp_name, 14.0, WHITE));
        });

        col.spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(8.0),
            ..default()
        })
        .with_children(|grid| {
            for (row_idx, chunk) in StageRoster::ENTRIES.chunks(2).enumerate() {
                grid.spawn(Node {
                    justify_content: JustifyContent::Center,
                    ..row(10.0)
                })
                .with_children(|r| {
                    for (col_idx, _entry) in chunk.iter().enumerate() {
                        let idx = row_idx * 2 + col_idx;
                        let is_selected = idx == selected;
                        let border_w = if is_selected { 2.5 } else { 1.0 };
                        let bg = if is_selected {
                            Color::srgba(0.22, 0.18, 0.08, 0.92)
                        } else {
                            PANEL
                        };
                        let border_col = if is_selected { GOLD } else { EDGE };
                        let num_col = if is_selected {
                            GOLD
                        } else {
                            Color::srgb(0.68, 0.72, 0.78)
                        };
                        let name_col = if is_selected {
                            WHITE
                        } else {
                            Color::srgb(0.84, 0.86, 0.90)
                        };
                        let stage_num = format!("STAGE 0{}", idx + 1);

                        let mut card_cmd = r.spawn((
                            StageCard(idx),
                            Node {
                                flex_direction: FlexDirection::Column,
                                row_gap: px(3.0),
                                width: px(224.0),
                                padding: UiRect::axes(px(12.0), px(7.0)),
                                border: UiRect::all(px(border_w)),
                                border_radius: BorderRadius::all(px(6.0)),
                                ..default()
                            },
                            BackgroundColor(bg),
                            BorderColor::all(border_col),
                        ));
                        if is_selected {
                            card_cmd.insert(FocusPop);
                        }
                        card_cmd.with_children(|c| {
                            c.spawn(Node {
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::SpaceBetween,
                                ..row(6.0)
                            })
                            .with_children(|top| {
                                top.spawn(label(stage_num.as_str(), 11.0, num_col));
                                if is_selected {
                                    badge(top, "SELECTED", 10.0, GOLD, INK);
                                }
                            });
                            c.spawn(label(stage_name_for_index(idx), 15.0, name_col));
                        });
                    }
                });
            }
        });

        col.spawn(label(
            "LEFT/RIGHT/UP/DOWN: STAGE  ENTER: FIGHT  ESC: BACK",
            12.0,
            Color::srgb(0.76, 0.80, 0.86),
        ));
    });
}

fn title_screen(p: &mut ChildSpawnerCommands, menu: &MenuShellState) {
    spacer(p, 1.0);
    plate(
        p,
        LEAN,
        Node {
            width: pct(88.0),
            max_width: px(1080.0),
            height: px(158.0),
            flex_shrink: 0.0,
            ..default()
        },
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::vertical(px(6.0)),
            ..default()
        },
        (
            BackgroundColor(Color::srgba(0.03, 0.04, 0.10, 0.80)),
            BorderColor::all(GOLD),
            glow(GOLD.with_alpha(0.25), 2.0, 26.0),
        ),
        |logo| {
            accent_strip(logo, true, RED);
            accent_strip(logo, false, CYAN);
            heavy(logo, MenuTitleText, headline(menu), 68.0, GOLD, RED);
        },
    );
    p.spawn((
        Node {
            margin: UiRect::top(px(20.0)),
            ..default()
        },
        label("ONE ON ONE.  FIRST TO TWO ROUNDS.", 20.0, WHITE),
    ));
    spacer(p, 1.6);
    plate(
        p,
        LEAN,
        Node {
            width: px(460.0),
            height: px(56.0),
            flex_shrink: 0.0,
            ..default()
        },
        Node {
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(2.0)),
            ..default()
        },
        (
            BackgroundColor(PANEL),
            BorderColor::all(GOLD),
            Pulse {
                channel: PulseChannel::Border,
                from: GOLD.with_alpha(0.25),
                to: GOLD,
                hz: 0.8,
            },
        ),
        |prompt| {
            prompt.spawn((
                MenuBodyText,
                label(description(menu), 27.0, WHITE),
                Pulse {
                    channel: PulseChannel::Text,
                    from: WHITE.with_alpha(0.35),
                    to: WHITE,
                    hz: 0.8,
                },
            ));
        },
    );
    spacer(p, 0.7);
    hint_bar(
        p,
        &[
            ("ENTER / SPACE / PAD A", "START"),
            ("WASD + U I J K", "P1"),
            ("ARROWS + NUM 4 5 1 2", "P2"),
        ],
    );
}

fn main_menu(p: &mut ChildSpawnerCommands, menu: &MenuShellState) {
    header(p, menu, "ARCADE FIGHTER 2.5D", GOLD);
    spacer(p, 1.0);
    // Left-hand column keeps the live arena visible on the right.
    p.spawn(Node {
        width: pct(100.0),
        ..default()
    })
    .with_children(|wrap| {
        wrap.spawn(Node {
            width: px(500.0),
            max_width: pct(100.0),
            padding: UiRect::left(px(16.0)),
            ..column(16.0)
        })
        .with_children(|list| {
            if let Some(alert) = &menu.alert_message {
                notice(list, alert);
            }
            menu_items(list, &MAIN_ITEMS, menu.cursor, 56.0);
        });
    });
    spacer(p, 1.0);
    footer(p, menu, &[("UP / DOWN", "MOVE"), ("ENTER / A", "SELECT"), ("ESC / B", "BACK")]);
}

/// One side of character select.
struct SelectSide<'a> {
    side: usize,
    tag: &'a str,
    /// `None` until the player has something to show.
    fighter: Option<&'a str>,
    status: &'a str,
    active: bool,
}

fn character_select(
    p: &mut ChildSpawnerCommands,
    menu: &MenuShellState,
    ctx: &CharacterSelectContext,
    asset_server: Option<&AssetServer>,
) {
    let cursor = menu.character_cursor % FighterRoster::count();
    let hovered = FighterRoster::id(cursor as isize);
    // Same pairing rule the menu reducer uses to start an arcade run.
    let cpu = FighterRoster::id(cursor as isize + 1);

    let (kicker, left, right, p1_lock) = match ctx {
        CharacterSelectContext::Arcade { .. } => (
            "ARCADE MODE",
            SelectSide {
                side: 0,
                tag: "P1",
                fighter: Some(hovered),
                status: "SELECTING",
                active: true,
            },
            SelectSide {
                side: 1,
                tag: "CPU",
                fighter: Some(cpu),
                status: "FIRST OPPONENT",
                active: false,
            },
            None,
        ),
        CharacterSelectContext::Versus {
            selecting: PlayerSlot::P1,
            ..
        } => (
            "LOCAL VERSUS",
            SelectSide {
                side: 0,
                tag: "P1",
                fighter: Some(hovered),
                status: "SELECTING",
                active: true,
            },
            SelectSide {
                side: 1,
                tag: "P2",
                fighter: None,
                status: "WAITING",
                active: false,
            },
            None,
        ),
        CharacterSelectContext::Versus {
            selecting: PlayerSlot::P2,
            p1,
            ..
        } => {
            let locked = p1.as_ref().map(|f| f.id.as_str());
            (
                "LOCAL VERSUS",
                SelectSide {
                    side: 0,
                    tag: "P1",
                    fighter: locked,
                    status: "LOCKED IN",
                    active: false,
                },
                SelectSide {
                    side: 1,
                    tag: "P2",
                    fighter: Some(hovered),
                    status: "SELECTING",
                    active: true,
                },
                locked,
            )
        }
    };
    let active_side = if left.active { 0 } else { 1 };
    let cpu_pick = matches!(ctx, CharacterSelectContext::Arcade { .. }).then_some(cpu);

    header(p, menu, kicker, SIDE[active_side]);
    p.spawn(Node {
        width: pct(100.0),
        flex_grow: 1.0,
        // Never squeezed below the panels' height, so they cannot spill over the roster cards.
        flex_shrink: 0.0,
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        ..default()
    })
    .with_children(|mid| {
        fighter_panel(mid, &left, asset_server);
        mid.spawn(Node {
            align_items: AlignItems::Center,
            align_self: AlignSelf::FlexEnd,
            margin: UiRect::bottom(px(14.0)),
            ..column(8.0)
        })
        .with_children(|c| {
            heavy(c, (), "VS", 54.0, GOLD, RED);
            stage_badge(c, menu.stage_cursor);
        });
        fighter_panel(mid, &right, asset_server);
    });

    let count = FighterRoster::count();
    let dense = count > 7;
    p.spawn(Node {
        width: pct(100.0),
        flex_wrap: FlexWrap::Wrap,
        justify_content: JustifyContent::Center,
        flex_shrink: 0.0,
        column_gap: px(8.0),
        row_gap: px(8.0),
        margin: UiRect::vertical(px(6.0)),
        ..default()
    })
    .with_children(|grid| {
        for i in 0..count {
            let id = FighterRoster::id(i as isize);
            let mut tags = Vec::new();
            if p1_lock == Some(id) {
                tags.push(("P1", SIDE[0]));
            }
            if i == cursor {
                tags.push((["P1", "P2"][active_side], SIDE[active_side]));
            }
            if cpu_pick == Some(id) {
                tags.push(("CPU", SIDE[1]));
            }
            let focus = (i == cursor).then_some(SIDE[active_side]);
            let locked = (p1_lock == Some(id)).then_some(SIDE[0]);
            roster_card(grid, i, id, focus, locked, &tags, dense, asset_server);
        }
    });
    footer(
        p,
        menu,
        &[
            ("LEFT / RIGHT", "FIGHTER"),
            ("ENTER / A", "CONFIRM"),
            ("ESC / B", "BACK"),
        ],
    );
}

fn roster_card(
    grid: &mut ChildSpawnerCommands,
    index: usize,
    id: &str,
    focus: Option<Color>,
    locked: Option<Color>,
    tags: &[(&str, Color)],
    dense: bool,
    asset_server: Option<&AssetServer>,
) {
    let f = fighter_profile(id);
    let (width, crest) = if dense { (108.0, 56.0) } else { (128.0, 74.0) };
    let edge = match (locked, focus) {
        // Both players on one card: split the frame between their colors.
        (Some(lock), Some(cursor)) => BorderColor {
            left: lock,
            top: lock,
            right: cursor,
            bottom: cursor,
        },
        (lock, cursor) => BorderColor::all(cursor.or(lock).unwrap_or(EDGE)),
    };
    let lit = focus.is_some() || locked.is_some();
    let mut card = grid.spawn((
        RosterCard(index),
        Node {
            width: px(width),
            align_items: AlignItems::Center,
            padding: UiRect::axes(px(5.0), px(5.0)),
            border: UiRect::all(px(3.0)),
            border_radius: BorderRadius::all(px(8.0)),
            ..column(3.0)
        },
        BackgroundColor(if lit { PANEL_RAISED } else { PANEL }),
        edge,
        UiTransform::IDENTITY,
    ));
    if let Some(color) = focus {
        card.insert((
            FocusPop,
            glow(color, 2.0, 16.0),
            Pulse {
                channel: PulseChannel::Glow,
                from: color.with_alpha(0.3),
                to: color.with_alpha(0.95),
                hz: 1.1,
            },
        ));
    }
    card.with_children(|c| {
        portrait_box(c, id, &f.monogram(), f.accent, crest, asset_server);
        c.spawn(label(
            f.short.clone(),
            16.0,
            if lit { WHITE } else { MUTED },
        ));
        if !dense {
            c.spawn(label(f.archetype.clone(), 11.0, f.accent));
        }
        // Fixed-height row, so cards line up whether or not they carry a tag.
        c.spawn(Node {
            height: px(18.0),
            ..row(4.0)
        })
        .with_children(|r| {
            for (tag, color) in tags {
                badge(r, tag, 12.0, *color, INK);
            }
        });
    });
}

fn fighter_panel(
    parent: &mut ChildSpawnerCommands,
    s: &SelectSide,
    asset_server: Option<&AssetServer>,
) {
    let color = SIDE[s.side];
    parent
        .spawn((
            FighterPanel,
            Node {
                width: px(320.0),
                max_width: pct(42.0),
                padding: UiRect::axes(px(14.0), px(10.0)),
                border: if s.side == 0 {
                    UiRect::left(px(6.0))
                } else {
                    UiRect::right(px(6.0))
                },
                border_radius: BorderRadius::all(px(8.0)),
                ..column(6.0)
            },
            BackgroundColor(PANEL),
            BorderColor::all(if s.active { color } else { color.with_alpha(0.5) }),
            drop_shadow(),
        ))
        .with_children(|panel| {
            panel.spawn(row(10.0)).with_children(|r| {
                badge(r, s.tag, 16.0, color, INK);
                r.spawn(label(s.status, 14.0, if s.active { color } else { MUTED }));
            });
            let Some(id) = s.fighter else {
                panel
                    .spawn(Node {
                        height: px(150.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|empty| heavy(empty, (), "?", 72.0, MUTED, INK));
                return;
            };
            let f = fighter_profile(id);
            panel.spawn(row(12.0)).with_children(|r| {
                portrait_box(r, id, &f.monogram(), f.accent, 68.0, asset_server);
                r.spawn(Node {
                    flex_shrink: 1.0,
                    min_width: px(0.0),
                    ..column(3.0)
                })
                .with_children(|names| {
                    names.spawn(paragraph(f.name.clone(), 19.0, WHITE));
                    names.spawn(label(f.title.clone(), 13.0, MUTED));
                });
            });
            panel
                .spawn(Node {
                    justify_content: JustifyContent::SpaceBetween,
                    ..row(8.0)
                })
                .with_children(|r| {
                    badge(r, &f.archetype, 13.0, f.accent, INK);
                    r.spawn(label(format!("HP {}", f.health), 17.0, WHITE));
                });
            for (name, value) in STAT_LABELS.iter().zip(f.stats) {
                panel.spawn(row(8.0)).with_children(|r| {
                    r.spawn((
                        Node {
                            width: px(74.0),
                            ..default()
                        },
                        paragraph(*name, 13.0, MUTED),
                    ));
                    cells(r, i32::from(value), i32::from(STAT_MAX), f.accent, 10.0);
                });
            }
        });
}

fn pause_screen(p: &mut ChildSpawnerCommands, menu: &MenuShellState, setup: &MatchSetup) {
    spacer(p, 1.0);
    modal(p, 560.0, GOLD, |m| {
        modal_title(m, menu, GOLD);
        matchup(m, setup, None);
        menu_items(m, &PAUSE_ITEMS, menu.cursor, 56.0);
    });
    spacer(p, 1.0);
    footer(p, menu, &[("UP / DOWN", "MOVE"), ("ENTER / A", "SELECT"), ("ESC / B", "RESUME")]);
}

fn result_screen(p: &mut ChildSpawnerCommands, menu: &MenuShellState, r: &MatchResultSummary) {
    let color = match r.winner {
        Some(PlayerSlot::P1) => SIDE[0],
        Some(PlayerSlot::P2) => SIDE[1],
        None => GOLD,
    };
    // The HUD and the verdict banner (y = 108..212) own the top of the screen. At 1280x720, going
    // up from the bottom: 24 padding + 37 key hints + 30 description + 10 gap puts the modal's
    // bottom edge at y = 619. It is 8 border + 36 padding + 41 title + 48 matchup + 26 stage +
    // 3 * 44 items + 5 * 11 gaps = 346 tall, so its top edge is at y = 273: 61px clear.
    // `verdict_banner_clears_timer_and_result_modal` checks this against the real layout.
    spacer(p, 1.0);
    modal(p, 600.0, color, |m| {
        modal_title(m, menu, color);
        matchup(m, &r.setup, Some((r.p1_rounds_won, r.p2_rounds_won)));
        menu_items(m, &RESULT_ITEMS, menu.cursor, 44.0);
    });
    p.spawn(Node {
        height: px(10.0),
        flex_shrink: 0.0,
        ..default()
    });
    footer(p, menu, &[("UP / DOWN", "MOVE"), ("ENTER / A", "SELECT"), ("ESC / B", "MAIN MENU")]);
}

fn settings_screen(p: &mut ChildSpawnerCommands, menu: &MenuShellState, pane: SettingsPane) {
    let prefs = &menu.preferences;
    header(p, menu, "ARCADE FIGHTER 2.5D", CYAN);
    spacer(p, 1.0);
    // All panes stay visible (the menu has no tab-switch command); the current one is lit.
    p.spawn(Node {
        width: pct(100.0),
        max_width: px(1140.0),
        flex_wrap: FlexWrap::Wrap,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Stretch,
        column_gap: px(18.0),
        row_gap: px(18.0),
        ..default()
    })
    .with_children(|tabs| {
        settings_pane(tabs, "DISPLAY", pane == SettingsPane::Display, |b| {
            setting_row(b, "FULLSCREEN", if prefs.fullscreen { "ON" } else { "OFF" }, |r| {
                toggle(r, prefs.fullscreen);
            });
            setting_row(b, "WINDOW SCALE", &format!("{}X", prefs.window_scale), |r| {
                cells(r, prefs.window_scale, 5.max(prefs.window_scale), CYAN, 16.0);
            });
        });
        settings_pane(tabs, "AUDIO", pane == SettingsPane::Audio, |b| {
            let volume = prefs.sfx_volume_percent.clamp(0, 100);
            setting_row(b, "SFX VOLUME", &format!("{volume}%"), |r| slider(r, volume));
        });
        settings_pane(tabs, "CONTROLS", pane == SettingsPane::Controls, |b| {
            let mut line = |cells: &[(&str, f32, Color)]| {
                b.spawn(row(6.0)).with_children(|r| {
                    for &(text, width, color) in cells {
                        r.spawn((
                            Node {
                                width: px(width),
                                ..default()
                            },
                            paragraph(text, 14.0, color),
                        ));
                    }
                });
            };
            line(&[("", 78.0, MUTED), ("P1", 84.0, SIDE[0]), ("P2", 100.0, SIDE[1])]);
            for (action, p1, p2) in CONTROLS {
                line(&[(action, 78.0, MUTED), (p1, 84.0, WHITE), (p2, 100.0, WHITE)]);
            }
            line(&[("PAUSE", 78.0, MUTED), (PAUSE_KEYS, 210.0, WHITE)]);
            b.spawn(paragraph(P_KEY_NOTE, 12.0, GOLD));
        });
    });
    spacer(p, 1.0);
    footer(p, menu, &[("ESC / B", "BACK")]);
}

fn ladder_screen(p: &mut ChildSpawnerCommands, menu: &MenuShellState) {
    header(p, menu, "ARCADE MODE", GOLD);
    spacer(p, 1.0);
    modal(p, 620.0, GOLD, |m| {
        // Final opponent on top, like a tower.
        for i in (0..ArcadeRunState::LADDER_LENGTH).rev() {
            let (name, color) = difficulty_style(ArcadeRunState::difficulty_for_opponent(i));
            m.spawn((
                Node {
                    padding: UiRect::axes(px(16.0), px(12.0)),
                    border: UiRect::left(px(6.0)),
                    border_radius: BorderRadius::all(px(6.0)),
                    ..row(16.0)
                },
                BackgroundColor(PANEL_RAISED),
                BorderColor::all(color),
            ))
            .with_children(|r| {
                heavy(r, (), &format!("{}", i + 1), 30.0, color, INK);
                r.spawn(label(format!("OPPONENT {}", i + 1), 20.0, WHITE));
                spacer(r, 1.0);
                badge(r, name, 15.0, color, INK);
            });
        }
    });
    spacer(p, 1.0);
    footer(p, menu, &[("ESC / B", "MAIN MENU")]);
}

fn versus_setup_screen(p: &mut ChildSpawnerCommands, menu: &MenuShellState) {
    header(p, menu, "LOCAL VERSUS", GOLD);
    spacer(p, 1.0);
    modal(p, 620.0, GOLD, |m| {
        m.spawn(Node {
            justify_content: JustifyContent::Center,
            ..row(26.0)
        })
        .with_children(|r| {
            crest_box(r, "P1", SIDE[0], 84.0);
            heavy(r, (), "VS", 44.0, GOLD, RED);
            crest_box(r, "P2", SIDE[1], 84.0);
        });
        for (name, value) in [
            ("ROUNDS", format!("FIRST TO {}", MatchRules::ROUNDS_TO_WIN)),
            ("TIME", format!("{} SECONDS", MatchRules::ROUND_TICK_LIMIT / 60)),
            ("STAGE", format!("< {} >", stage_name_for_index(menu.stage_cursor))),
        ] {
            setting_row(m, name, &value, |_| {});
        }
    });
    spacer(p, 1.0);
    footer(
        p,
        menu,
        &[
            ("LEFT / RIGHT", "STAGE"),
            ("ENTER / A", "FIGHTERS"),
            ("ESC / B", "MAIN MENU"),
        ],
    );
}

fn rematch_screen(p: &mut ChildSpawnerCommands, menu: &MenuShellState, setup: &MatchSetup) {
    spacer(p, 1.0);
    modal(p, 600.0, GOLD, |m| {
        modal_title(m, menu, GOLD);
        matchup(m, setup, None);
    });
    spacer(p, 1.0);
    footer(p, menu, &[("ESC / B", "MAIN MENU")]);
}

// ---------------------------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------------------------

fn spacer(p: &mut ChildSpawnerCommands, grow: f32) {
    p.spawn(Node {
        flex_grow: grow,
        ..default()
    });
}

/// Colored bar on the leading or trailing edge of a plate.
fn accent_strip(p: &mut ChildSpawnerCommands, leading: bool, color: Color) {
    p.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: px(0.0),
            bottom: px(0.0),
            width: px(14.0),
            left: if leading { px(0.0) } else { Val::Auto },
            right: if leading { Val::Auto } else { px(0.0) },
            ..default()
        },
        BackgroundColor(color),
    ));
}

fn header(p: &mut ChildSpawnerCommands, menu: &MenuShellState, kicker: &str, accent: Color) {
    plate(
        p,
        LEAN,
        Node {
            width: pct(97.0),
            height: px(66.0),
            flex_shrink: 0.0,
            ..default()
        },
        Node {
            padding: UiRect::horizontal(px(30.0)),
            border: UiRect::bottom(px(4.0)),
            justify_content: JustifyContent::SpaceBetween,
            ..row(20.0)
        },
        (BackgroundColor(PANEL), BorderColor::all(accent), drop_shadow()),
        |bar| {
            accent_strip(bar, true, accent);
            heavy(bar, MenuTitleText, headline(menu), 36.0, WHITE, INK);
            bar.spawn(label(kicker, 18.0, accent));
        },
    );
}

/// Description line plus key hints.
fn footer(p: &mut ChildSpawnerCommands, menu: &MenuShellState, hints: &[(&str, &str)]) {
    p.spawn((
        Node {
            margin: UiRect::bottom(px(8.0)),
            flex_shrink: 0.0,
            ..default()
        },
        MenuBodyText,
        label(description(menu), 18.0, WHITE),
    ));
    hint_bar(p, hints);
}

fn hint_bar(p: &mut ChildSpawnerCommands, hints: &[(&str, &str)]) {
    p.spawn((
        HintBar,
        // One line: every hint set fits the reference width, and wrapping would trigger on
        // sub-pixel rounding at fractional UI scales.
        Node {
            justify_content: JustifyContent::Center,
            padding: UiRect::axes(px(18.0), px(7.0)),
            border_radius: BorderRadius::all(px(6.0)),
            flex_shrink: 0.0,
            ..row(22.0)
        },
        BackgroundColor(PANEL),
    ))
    .with_children(|bar| {
        for (key, action) in hints {
            bar.spawn(row(8.0)).with_children(|r| {
                r.spawn((
                    Node {
                        padding: UiRect::axes(px(8.0), px(2.0)),
                        border: UiRect::all(px(1.0)),
                        border_radius: BorderRadius::all(px(4.0)),
                        ..default()
                    },
                    BackgroundColor(PANEL_RAISED),
                    BorderColor::all(EDGE),
                ))
                .with_child(label(*key, 14.0, WHITE));
                r.spawn(label(*action, 14.0, MUTED));
            });
        }
    });
}

fn menu_items(
    p: &mut ChildSpawnerCommands,
    items: &[(&str, &str)],
    cursor: usize,
    height: f32,
) {
    for (i, (text, _)) in items.iter().enumerate() {
        let focused = i == cursor;
        let mut wrapper = p.spawn((
            Node {
                width: pct(100.0),
                // The focused card steps out of the column.
                padding: if focused {
                    UiRect::left(px(20.0))
                } else {
                    UiRect::right(px(20.0))
                },
                ..default()
            },
            UiTransform::IDENTITY,
        ));
        if focused {
            wrapper.insert(FocusPop);
        }
        wrapper.with_children(|w| {
            let outer = Node {
                width: pct(100.0),
                height: px(height),
                ..default()
            };
            let inner = Node {
                padding: UiRect::axes(px(30.0), px(0.0)),
                border: UiRect::all(px(2.0)),
                ..row(16.0)
            };
            let content = |b: &mut ChildSpawnerCommands| {
                accent_strip(b, true, if focused { GOLD } else { EDGE });
                if focused {
                    heavy(b, (), text, 26.0, WHITE, INK);
                    spacer(b, 1.0);
                    b.spawn((
                        label(">>", 26.0, GOLD),
                        Pulse {
                            channel: PulseChannel::Text,
                            from: GOLD.with_alpha(0.35),
                            to: GOLD,
                            hz: 1.4,
                        },
                    ));
                } else {
                    b.spawn(label(*text, 24.0, MUTED));
                }
            };
            if focused {
                let skin = (
                    BackgroundColor(Color::srgba(0.24, 0.19, 0.08, 0.95)),
                    BorderColor::all(GOLD),
                    glow(GOLD, 1.0, 16.0),
                    Pulse {
                        channel: PulseChannel::Glow,
                        from: GOLD.with_alpha(0.25),
                        to: GOLD.with_alpha(0.8),
                        hz: 1.1,
                    },
                );
                plate(w, LEAN, outer, inner, skin, content);
            } else {
                let skin = (BackgroundColor(PANEL), BorderColor::all(EDGE));
                plate(w, LEAN, outer, inner, skin, content);
            }
        });
    }
}

fn modal(
    p: &mut ChildSpawnerCommands,
    width: f32,
    accent: Color,
    content: impl FnOnce(&mut ChildSpawnerCommands),
) {
    p.spawn((
        MenuModal,
        Node {
            width: px(width),
            max_width: pct(96.0),
            flex_shrink: 0.0,
            padding: UiRect::axes(px(30.0), px(18.0)),
            border: UiRect::vertical(px(4.0)),
            border_radius: BorderRadius::all(px(10.0)),
            ..column(11.0)
        },
        BackgroundColor(PANEL),
        BorderColor::all(accent),
        drop_shadow(),
    ))
    .with_children(content);
}

fn modal_title(m: &mut ChildSpawnerCommands, menu: &MenuShellState, color: Color) {
    m.spawn(Node {
        justify_content: JustifyContent::Center,
        ..default()
    })
    .with_children(|t| heavy(t, MenuTitleText, headline(menu), 34.0, color, INK));
}

/// `P1 crest / score or VS / P2 crest` row with stage and mode underneath.
fn matchup(m: &mut ChildSpawnerCommands, setup: &MatchSetup, score: Option<(i32, i32)>) {
    let cpu = setup.mode == MatchMode::Arcade;
    m.spawn(Node {
        justify_content: JustifyContent::SpaceBetween,
        ..row(12.0)
    })
    .with_children(|r| {
        for (side, pick) in [&setup.p1, &setup.p2].into_iter().enumerate() {
            if side == 1 {
                let text = score.map_or("VS".to_string(), |(a, b)| format!("{a} - {b}"));
                heavy(r, (), &text, 32.0, GOLD, RED);
            }
            let f = fighter_profile(&pick.id);
            let tag = match (side, cpu) {
                (0, _) => "P1",
                (_, true) => "CPU",
                (_, false) => "P2",
            };
            r.spawn(Node {
                flex_direction: if side == 0 {
                    FlexDirection::Row
                } else {
                    FlexDirection::RowReverse
                },
                flex_basis: px(0.0),
                flex_grow: 1.0,
                ..row(10.0)
            })
            .with_children(|s| {
                crest_box(s, &f.monogram(), f.accent, 48.0);
                s.spawn(Node {
                    align_items: if side == 0 {
                        AlignItems::FlexStart
                    } else {
                        AlignItems::FlexEnd
                    },
                    ..column(4.0)
                })
                .with_children(|c| {
                    badge(c, tag, 12.0, SIDE[side], INK);
                    c.spawn(label(f.short.clone(), 18.0, WHITE));
                });
            });
        }
    });
    m.spawn(Node {
        justify_content: JustifyContent::Center,
        ..row(10.0)
    })
    .with_children(|r| {
        stage_badge(r, setup.stage_index);
        if cpu {
            let (name, color) = difficulty_style(setup.difficulty);
            badge(r, name, 13.0, color, INK);
        }
    });
}

fn difficulty_style(d: Difficulty) -> (&'static str, Color) {
    match d {
        Difficulty::Easy => ("EASY", Color::srgb(0.42, 0.90, 0.48)),
        Difficulty::Normal => ("NORMAL", GOLD),
        Difficulty::Hard => ("HARD", RED),
    }
}

fn stage_badge(p: &mut ChildSpawnerCommands, stage_index: usize) {
    p.spawn((
        Node {
            padding: UiRect::axes(px(10.0), px(4.0)),
            border: UiRect::all(px(1.0)),
            border_radius: BorderRadius::all(px(4.0)),
            ..row(8.0)
        },
        BackgroundColor(PANEL),
        BorderColor::all(EDGE),
    ))
    .with_children(|b| {
        b.spawn(label("STAGE", 12.0, GOLD));
        b.spawn(label(stage_name_for_index(stage_index), 13.0, WHITE));
    });
}

fn portrait_box(
    p: &mut ChildSpawnerCommands,
    fighter_id: &str,
    monogram: &str,
    accent: Color,
    size: f32,
    asset_server: Option<&AssetServer>,
) {
    if let Some(server) = asset_server {
        let handle: Handle<Image> =
            server.load(format!("content://UI/portraits/{fighter_id}.png"));
        p.spawn((
            Node {
                width: px(size),
                height: px(size),
                flex_shrink: 0.0,
                border: UiRect::all(px(2.0)),
                border_radius: BorderRadius::all(px(6.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(accent.mix(&INK, 0.72)),
            BorderColor::all(accent),
        ))
        .with_child((
            ImageNode::new(handle),
            Node {
                width: pct(100.0),
                height: pct(100.0),
                ..default()
            },
        ));
    } else {
        crest_box(p, monogram, accent, size);
    }
}

fn crest_box(p: &mut ChildSpawnerCommands, text: &str, accent: Color, size: f32) {
    p.spawn((
        Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(px(2.0)),
            border_radius: BorderRadius::all(px(7.0)),
            ..default()
        },
        BackgroundColor(accent.mix(&INK, 0.6)),
        BorderColor::all(accent),
    ))
    .with_children(|c| heavy(c, (), text, size * 0.56, accent.mix(&WHITE, 0.4), INK));
}

/// Segmented bar with `filled` of `total` cells lit.
fn cells(p: &mut ChildSpawnerCommands, filled: i32, total: i32, color: Color, height: f32) {
    p.spawn(Node {
        flex_grow: 1.0,
        height: px(height),
        ..row(3.0)
    })
    .with_children(|bar| {
        for i in 0..total {
            bar.spawn((
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0.0),
                    height: pct(100.0),
                    border_radius: BorderRadius::all(px(2.0)),
                    ..default()
                },
                BackgroundColor(if i < filled { color } else { SOCKET }),
            ));
        }
    });
}

fn slider(p: &mut ChildSpawnerCommands, percent: i32) {
    p.spawn((
        Node {
            flex_grow: 1.0,
            height: px(16.0),
            border: UiRect::all(px(2.0)),
            border_radius: BorderRadius::all(px(8.0)),
            ..default()
        },
        BackgroundColor(SOCKET),
        BorderColor::all(EDGE),
    ))
    .with_child((
        Node {
            width: pct(percent as f32),
            height: pct(100.0),
            border_radius: BorderRadius::all(px(6.0)),
            ..default()
        },
        BackgroundColor(CYAN),
    ));
}

fn toggle(p: &mut ChildSpawnerCommands, on: bool) {
    p.spawn((
        Node {
            width: px(58.0),
            height: px(26.0),
            padding: UiRect::all(px(3.0)),
            justify_content: if on {
                JustifyContent::FlexEnd
            } else {
                JustifyContent::FlexStart
            },
            border: UiRect::all(px(2.0)),
            border_radius: BorderRadius::all(px(13.0)),
            ..default()
        },
        BackgroundColor(if on { CYAN.mix(&INK, 0.4) } else { SOCKET }),
        BorderColor::all(if on { CYAN } else { EDGE }),
    ))
    .with_child((
        Node {
            width: px(16.0),
            height: px(16.0),
            border_radius: BorderRadius::all(px(8.0)),
            ..default()
        },
        BackgroundColor(if on { WHITE } else { MUTED }),
    ));
}

fn setting_row(
    p: &mut ChildSpawnerCommands,
    name: &str,
    value: &str,
    control: impl FnOnce(&mut ChildSpawnerCommands),
) {
    p.spawn(column(7.0)).with_children(|c| {
        c.spawn(Node {
            justify_content: JustifyContent::SpaceBetween,
            ..row(10.0)
        })
        .with_children(|r| {
            r.spawn(label(name, 15.0, MUTED));
            r.spawn(label(value, 17.0, WHITE));
        });
        c.spawn(row(0.0)).with_children(control);
    });
}

fn settings_pane(
    p: &mut ChildSpawnerCommands,
    name: &str,
    active: bool,
    body: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let edge = if active { CYAN } else { EDGE };
    p.spawn((
        Node {
            width: px(346.0),
            min_height: px(300.0),
            border: UiRect::all(px(2.0)),
            border_radius: BorderRadius::all(px(8.0)),
            ..column(0.0)
        },
        BackgroundColor(PANEL),
        BorderColor::all(edge),
    ))
    .with_children(|pane| {
        pane.spawn((
            Node {
                padding: UiRect::axes(px(16.0), px(8.0)),
                ..default()
            },
            BackgroundColor(if active { CYAN } else { PANEL_RAISED }),
        ))
        .with_child((
            Text::new(name),
            TextFont::from_font_size(19.0),
            TextColor(if active { INK } else { MUTED }),
        ));
        pane.spawn(Node {
            padding: UiRect::all(px(18.0)),
            ..column(17.0)
        })
        .with_children(body);
    });
}

fn notice(p: &mut ChildSpawnerCommands, text: &str) {
    p.spawn((
        Node {
            padding: UiRect::axes(px(14.0), px(9.0)),
            border: UiRect::left(px(5.0)),
            border_radius: BorderRadius::all(px(4.0)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.28, 0.05, 0.06, 0.94)),
        BorderColor::all(RED),
    ))
    .with_child(paragraph(format!("NOTICE: {text}"), 15.0, WHITE));
}
