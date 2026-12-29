//! In-match HUD: health/super bars, round pips, timer, combo callouts, and center banners.

use app_logic::MenuScreen;
use bevy::prelude::*;
use fight_core::MatchRules;

use super::roster::{fighter_profile, stage_name};
use super::state::{ArcadeUiState, BannerCue, p2_is_cpu, ratio};
use super::theme::*;
use super::{
    HudContainer, P1HealthFill, P1LabelText, P1MeterFill, P1TrailFill, P2HealthFill, P2LabelText,
    P2MeterFill, P2TrailFill, RoundBannerText, TimerText,
};

/// Fraction of max health at which the danger pulse starts.
const DANGER: f32 = 0.25;
/// Seconds left at which the timer turns urgent.
const URGENT_SECONDS: i32 = 10;

const METER: [Color; 2] = [Color::srgb(0.16, 0.62, 1.00), Color::srgb(1.00, 0.56, 0.14)];
const TRAIL: Color = Color::srgb(1.00, 0.36, 0.10);

/// Every HUD node that is restyled each frame; `usize` is the side (0 = P1, 1 = P2).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudPart {
    Health(usize),
    HealthFrame(usize),
    Trail(usize),
    Meter(usize),
    MeterFrame(usize),
    MeterLabel(usize),
    /// Round-win socket `n`, counted from the timer outward.
    Pip(usize, i32),
    Crest(usize),
    CrestPortrait(usize),
    CrestText(usize),
    P2Tag,
    TimerFrame,
    RoundLabel,
    StageLabel,
}

/// Clipping box around a fighter name, by side.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameClip(#[cfg_attr(not(test), allow(dead_code))] pub usize);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComboCallout(pub usize);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComboText {
    Hits(usize),
    Damage(usize),
}

#[derive(Component)]
pub struct BannerRoot;

#[derive(Component)]
pub struct BannerRibbon;

#[derive(Component)]
pub struct BannerBody;

#[derive(Component, Clone)]
pub struct BannerSubtitle;

pub fn spawn_hud(root: &mut ChildSpawnerCommands) {
    root.spawn((HudContainer, cover(), Visibility::Hidden))
        .with_children(|hud| {
            hud.spawn(Node {
                position_type: PositionType::Absolute,
                left: px(0.0),
                right: px(0.0),
                top: px(0.0),
                padding: UiRect::axes(px(26.0), px(10.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::FlexStart,
                column_gap: px(20.0),
                ..default()
            })
            .with_children(|bar| {
                spawn_side(bar, 0);
                spawn_timer(bar);
                spawn_side(bar, 1);
            });
            spawn_combo(hud, 0);
            spawn_combo(hud, 1);
            spawn_banner(hud);
        });
}

/// Mirrors a left-to-right row for P2.
fn side_row(side: usize, gap: f32) -> Node {
    Node {
        flex_direction: if side == 0 {
            FlexDirection::Row
        } else {
            FlexDirection::RowReverse
        },
        ..row(gap)
    }
}

/// Bar fill anchored to one edge of its track.
fn anchored_fill(anchor_right: bool) -> Node {
    Node {
        position_type: PositionType::Absolute,
        top: px(0.0),
        width: pct(0.0),
        height: pct(100.0),
        left: if anchor_right { Val::Auto } else { px(0.0) },
        right: if anchor_right { px(0.0) } else { Val::Auto },
        ..default()
    }
}

fn spawn_side(parent: &mut ChildSpawnerCommands, side: usize) {
    let lean = if side == 0 { -LEAN } else { LEAN };
    let accent = SIDE[side];
    parent
        .spawn(Node {
            flex_grow: 1.0,
            flex_basis: px(0.0),
            min_width: px(0.0),
            max_width: px(620.0),
            ..side_row(side, 12.0)
        })
        .with_children(|side_root| {
            // Fighter crest.
            side_root
                .spawn((
                    HudPart::Crest(side),
                    Node {
                        width: px(62.0),
                        height: px(62.0),
                        flex_shrink: 0.0,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: UiRect::all(px(3.0)),
                        border_radius: BorderRadius::all(px(8.0)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(PANEL),
                    BorderColor::all(accent),
                    drop_shadow(),
                ))
                .with_children(|crest| {
                    crest.spawn((
                        HudPart::CrestPortrait(side),
                        ImageNode::default(),
                        Node {
                            position_type: PositionType::Absolute,
                            width: pct(100.0),
                            height: pct(100.0),
                            ..default()
                        },
                        Visibility::Hidden,
                    ));
                    heavy(crest, HudPart::CrestText(side), "", 38.0, WHITE, INK);
                });

            side_root
                .spawn(Node {
                    flex_grow: 1.0,
                    min_width: px(0.0),
                    ..column(5.0)
                })
                .with_children(|col| {
                    spawn_name_row(col, side);
                    spawn_health_bar(col, side, lean);
                    spawn_meter_row(col, side, lean);
                });
        });
}

fn spawn_name_row(col: &mut ChildSpawnerCommands, side: usize) {
    col.spawn(side_row(side, 9.0)).with_children(|names| {
        names
            .spawn((
                Node {
                    padding: UiRect::axes(px(8.0), px(1.0)),
                    border_radius: BorderRadius::all(px(3.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(SIDE[side]),
            ))
            .with_children(|tag| {
                let text = (
                    Text::new(format!("P{}", side + 1)),
                    TextFont::from_font_size(16.0),
                    TextColor(INK),
                );
                if side == 0 {
                    tag.spawn(text);
                } else {
                    tag.spawn((HudPart::P2Tag, text));
                }
            });
        // A long name is clipped here before it can push the pips into the timer.
        names
            .spawn((
                NameClip(side),
                Node {
                    min_width: px(0.0),
                    overflow: Overflow::clip_x(),
                    ..default()
                },
            ))
            .with_children(|clip| {
                let name = label("", 18.0, WHITE);
                if side == 0 {
                    clip.spawn((P1LabelText, name));
                } else {
                    clip.spawn((P2LabelText, name));
                }
            });
        names.spawn(Node {
            flex_grow: 1.0,
            ..default()
        });
        // Pips sit next to the timer; the first win fills the one closest to it.
        for n in (0..MatchRules::ROUNDS_TO_WIN).rev() {
            names.spawn((
                HudPart::Pip(side, n),
                Node {
                    width: px(15.0),
                    height: px(15.0),
                    margin: UiRect::horizontal(px(2.0)),
                    border: UiRect::all(px(2.0)),
                    border_radius: BorderRadius::all(px(2.0)),
                    flex_shrink: 0.0,
                    ..default()
                },
                UiTransform::from_rotation(Rot2::degrees(45.0)),
                BackgroundColor(SOCKET),
                BorderColor::all(EDGE),
                glow(Color::NONE, 1.0, 8.0),
            ));
        }
    });
}

fn spawn_health_bar(col: &mut ChildSpawnerCommands, side: usize, lean: f32) {
    let toward_center = side == 0;
    plate(
        col,
        lean,
        Node {
            width: pct(100.0),
            height: px(28.0),
            ..default()
        },
        Node {
            border: UiRect::all(px(3.0)),
            ..default()
        },
        (
            HudPart::HealthFrame(side),
            BackgroundColor(SOCKET),
            BorderColor::all(WHITE),
            drop_shadow(),
        ),
        |track| {
            // Remaining health hugs the timer, so damage drains from the outer edge inward.
            let trail = (
                HudPart::Trail(side),
                anchored_fill(toward_center),
                BackgroundColor(TRAIL),
            );
            let fill = (
                HudPart::Health(side),
                anchored_fill(toward_center),
                BackgroundColor(Color::NONE),
            );
            if side == 0 {
                track.spawn((P1TrailFill, trail));
                track.spawn((P1HealthFill, fill));
            } else {
                track.spawn((P2TrailFill, trail));
                track.spawn((P2HealthFill, fill));
            }
            // Bevel: light top half, dark bottom lip.
            track.spawn((
                Node {
                    bottom: pct(58.0),
                    ..cover()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.20)),
            ));
            track.spawn((
                Node {
                    top: pct(80.0),
                    ..cover()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.22)),
            ));
        },
    );
}

fn spawn_meter_row(col: &mut ChildSpawnerCommands, side: usize, lean: f32) {
    col.spawn(Node {
        margin: UiRect::horizontal(px(6.0)),
        ..side_row(side, 14.0)
    })
    .with_children(|meter_row| {
        plate(
            meter_row,
            lean,
            Node {
                width: pct(58.0),
                height: px(15.0),
                ..default()
            },
            Node {
                border: UiRect::all(px(2.0)),
                ..default()
            },
            (
                HudPart::MeterFrame(side),
                BackgroundColor(SOCKET),
                BorderColor::all(EDGE),
                glow(Color::NONE, 2.0, 12.0),
            ),
            |track| {
                let fill = (
                    HudPart::Meter(side),
                    anchored_fill(side == 1),
                    BackgroundColor(METER[side]),
                );
                if side == 0 {
                    track.spawn((P1MeterFill, fill));
                } else {
                    track.spawn((P2MeterFill, fill));
                }
                for quarter in 1..4 {
                    track.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: pct(25.0 * quarter as f32),
                            top: px(0.0),
                            width: px(3.0),
                            height: pct(100.0),
                            ..default()
                        },
                        BackgroundColor(INK),
                    ));
                }
            },
        );
        meter_row.spawn((HudPart::MeterLabel(side), label("SUPER", 14.0, MUTED)));
    });
}

fn spawn_timer(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn(Node {
            width: px(116.0),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            ..column(2.0)
        })
        .with_children(|col| {
            col.spawn((
                HudPart::TimerFrame,
                Node {
                    width: px(98.0),
                    height: px(64.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(px(4.0)),
                    border_radius: BorderRadius::all(px(12.0)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor::all(GOLD),
                drop_shadow(),
                UiTransform::IDENTITY,
            ))
            .with_children(|frame| heavy(frame, TimerText, "99", 46.0, GOLD, INK));
            col.spawn((HudPart::RoundLabel, label("", 14.0, WHITE)));
            col.spawn((HudPart::StageLabel, label("", 11.0, MUTED)));
        });
}

fn spawn_combo(hud: &mut ChildSpawnerCommands, side: usize) {
    let (left, right, align) = if side == 0 {
        (pct(4.0), Val::Auto, AlignItems::FlexStart)
    } else {
        (Val::Auto, pct(4.0), AlignItems::FlexEnd)
    };
    hud.spawn((
        ComboCallout(side),
        Node {
            position_type: PositionType::Absolute,
            left,
            right,
            // Below the banner (bottom edge at y = 212 of 720).
            top: pct(31.0),
            align_items: align,
            ..column(2.0)
        },
        UiTransform::IDENTITY,
        Visibility::Hidden,
    ))
    .with_children(|combo| {
        heavy(combo, ComboText::Hits(side), "", 46.0, GOLD, INK);
        combo.spawn((ComboText::Damage(side), label("", 18.0, WHITE)));
    });
}

/// Banner band. At 1280x720 it spans y = 108..212: right below the timer column (which ends at
/// y = 108) and more than 30px above the result modal (see `menus::result_screen`). The title
/// (62 * 1.2 = 74.4) and winner name (18 * 1.2 = 21.6) fill the 96px between its two borders.
const BANNER_TOP_PCT: f32 = 15.0;
const BANNER_HEIGHT: f32 = 104.0;

fn spawn_banner(hud: &mut ChildSpawnerCommands) {
    hud.spawn((
        BannerRoot,
        Node {
            position_type: PositionType::Absolute,
            left: px(0.0),
            right: px(0.0),
            top: pct(BANNER_TOP_PCT),
            height: px(BANNER_HEIGHT),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        Visibility::Hidden,
    ))
    .with_children(|root| {
        root.spawn((
            BannerRibbon,
            Node {
                justify_content: JustifyContent::Center,
                ..cover()
            },
            UiTransform::IDENTITY,
        ))
        .with_children(|ribbon| {
            plate(
                ribbon,
                LEAN,
                Node {
                    width: pct(74.0),
                    height: pct(100.0),
                    ..default()
                },
                Node {
                    border: UiRect::vertical(px(4.0)),
                    ..default()
                },
                (
                    BackgroundColor(Color::srgba(0.03, 0.04, 0.10, 0.82)),
                    BorderColor::all(GOLD),
                    drop_shadow(),
                ),
                |_| {},
            );
        });
        let (outer, inner) = shear(LEAN);
        root.spawn((BannerBody, Node::default(), UiTransform::IDENTITY))
            .with_children(|pop| {
                pop.spawn((Node::default(), outer)).with_children(|o| {
                    o.spawn((
                        Node {
                            align_items: AlignItems::Center,
                            ..column(0.0)
                        },
                        inner,
                    ))
                    .with_children(|text| {
                        heavy(text, RoundBannerText, "", 62.0, GOLD, RED);
                        text.spawn((BannerSubtitle, label("", 18.0, WHITE)));
                    });
                });
            });
    });
}

fn health_color(fraction: f32, seconds: f32) -> Color {
    let full = Color::srgb(0.24, 0.90, 0.42);
    let mid = Color::srgb(1.00, 0.82, 0.18);
    if fraction <= DANGER {
        RED.mix(&Color::srgb(1.0, 0.62, 0.30), wave(seconds, 2.5))
    } else if fraction < 0.55 {
        mid
    } else {
        full
    }
}

fn set_text(text: Option<Mut<Text>>, value: String) {
    if let Some(mut t) = text
        && t.0 != value
    {
        t.0 = value;
    }
}

#[allow(clippy::type_complexity)]
pub fn sync_hud(
    ui: Res<ArcadeUiState>,
    time: Res<Time>,
    asset_server: Option<Res<AssetServer>>,
    mut loaded_portraits: Local<[Option<String>; 2]>,
    mut parts: Query<(
        &HudPart,
        Option<&mut Node>,
        Option<&mut BackgroundColor>,
        Option<&mut BorderColor>,
        Option<&mut BoxShadow>,
        Option<&mut Text>,
        Option<&mut TextColor>,
        Option<&mut UiTransform>,
        Option<&mut ImageNode>,
        Option<&mut Visibility>,
    )>,
) {
    let Some(frame) = &ui.frame else { return };
    let secs = time.elapsed_secs_wrapped();
    let profiles = [0, 1].map(|s| fighter_profile(&frame.sides[s].fighter_id));

    for (part, node, fill, border, shadow, text, text_color, transform, image_node, visibility) in &mut parts {
        let set_width = |node: Option<Mut<Node>>, fraction: f32| {
            if let Some(mut n) = node {
                let width = pct(fraction * 100.0);
                // Writing through `Mut` marks the node changed, so skip bars at rest.
                if n.width != width {
                    n.width = width;
                }
            }
        };
        let paint = |fill: Option<Mut<BackgroundColor>>, color: Color| {
            if let Some(mut c) = fill {
                c.0 = color;
            }
        };
        let edge = |border: Option<Mut<BorderColor>>, color: Color| {
            if let Some(mut c) = border {
                c.set_all(color);
            }
        };
        let shine = |shadow: Option<Mut<BoxShadow>>, color: Color| {
            if let Some(mut s) = shadow {
                for style in &mut s.0 {
                    style.color = color;
                }
            }
        };
        let ink = |text_color: Option<Mut<TextColor>>, color: Color| {
            if let Some(mut c) = text_color {
                c.0 = color;
            }
        };
        let meter_full =
            |s: usize| frame.hud.meter_cap > 0 && frame.meter(s) >= frame.hud.meter_cap;

        match *part {
            HudPart::Health(s) => {
                set_width(node, ui.bars[s].health);
                let actual = ratio(frame.health(s), frame.health_cap(s));
                paint(fill, health_color(actual, secs));
            }
            HudPart::HealthFrame(s) => {
                let danger = ratio(frame.health(s), frame.health_cap(s)) <= DANGER;
                edge(
                    border,
                    if danger {
                        WHITE.mix(&RED, wave(secs, 2.5))
                    } else {
                        WHITE
                    },
                );
            }
            HudPart::Trail(s) => set_width(node, ui.bars[s].trail),
            HudPart::Meter(s) => {
                set_width(node, ui.bars[s].meter);
                paint(
                    fill,
                    if meter_full(s) {
                        GOLD.mix(&WHITE, 0.75 * wave(secs, 2.0))
                    } else {
                        METER[s]
                    },
                );
            }
            HudPart::MeterFrame(s) => {
                let full = meter_full(s);
                edge(border, if full { GOLD } else { EDGE });
                shine(
                    shadow,
                    if full {
                        GOLD.with_alpha(0.35 + 0.6 * wave(secs, 2.0))
                    } else {
                        Color::NONE
                    },
                );
            }
            HudPart::MeterLabel(s) => {
                let full = meter_full(s);
                set_text(text, if full { "MAX SUPER!" } else { "SUPER" }.into());
                ink(
                    text_color,
                    if full {
                        GOLD.mix(&WHITE, wave(secs, 2.0))
                    } else {
                        MUTED
                    },
                );
            }
            HudPart::Pip(s, n) => {
                let won = frame.wins(s) > n;
                paint(fill, if won { GOLD } else { SOCKET });
                edge(border, if won { WHITE } else { EDGE });
                shine(
                    shadow,
                    if won {
                        GOLD.with_alpha(0.8)
                    } else {
                        Color::NONE
                    },
                );
            }
            HudPart::Crest(s) => paint(fill, profiles[s].accent.mix(&INK, 0.55)),
            HudPart::CrestPortrait(s) => {
                if let Some(server) = asset_server.as_deref() {
                    let fid = frame.sides[s].fighter_id.as_str();
                    if !fid.is_empty() {
                        if let Some(mut img) = image_node {
                            if loaded_portraits[s].as_deref() != Some(fid) {
                                img.image = server.load(format!("content://UI/portraits/{fid}.png"));
                                loaded_portraits[s] = Some(fid.to_string());
                            }
                        }
                    }
                    // `Inherited`, not `Visible`: `Visible` ignores the hidden HUD container and
                    // leaked both corner portraits onto the title, menu, and select screens.
                    if let Some(mut vis) = visibility {
                        if *vis != Visibility::Inherited {
                            *vis = Visibility::Inherited;
                        }
                    }
                } else if let Some(mut vis) = visibility {
                    if *vis != Visibility::Hidden {
                        *vis = Visibility::Hidden;
                    }
                }
            }
            HudPart::CrestText(s) => {
                set_text(text, profiles[s].monogram());
                ink(text_color, profiles[s].accent.mix(&WHITE, 0.45));
                if let Some(mut vis) = visibility {
                    let want = if asset_server.is_some() {
                        Visibility::Hidden
                    } else {
                        Visibility::Inherited
                    };
                    if *vis != want {
                        *vis = want;
                    }
                }
            }
            HudPart::P2Tag => {
                set_text(text, if p2_is_cpu(&ui.menu) { "CPU" } else { "P2" }.into());
            }
            HudPart::TimerFrame => {
                let urgent = is_urgent(frame.hud.timer_seconds);
                edge(border, if urgent { RED } else { GOLD });
                if let Some(mut t) = transform {
                    let beat = if urgent { 0.07 * wave(secs, 1.0) } else { 0.0 };
                    t.scale = Vec2::splat(1.0 + beat);
                }
            }
            HudPart::RoundLabel => set_text(text, format!("ROUND {}", frame.round.round_number)),
            HudPart::StageLabel => set_text(text, stage_name(&frame.stage_id)),
        }
    }
}

fn is_urgent(seconds: i32) -> bool {
    seconds <= URGENT_SECONDS
}

pub fn sync_timer_color(
    ui: Res<ArcadeUiState>,
    time: Res<Time>,
    mut timer: Query<&mut TextColor, With<TimerText>>,
) {
    let Some(frame) = &ui.frame else { return };
    let color = if is_urgent(frame.hud.timer_seconds) {
        RED.mix(&GOLD, wave(time.elapsed_secs_wrapped(), 2.0))
    } else {
        GOLD
    };
    for mut c in &mut timer {
        c.0 = color;
    }
}

pub fn sync_combos(
    ui: Res<ArcadeUiState>,
    mut callouts: Query<(&ComboCallout, &mut Visibility, &mut UiTransform)>,
    mut texts: Query<(&ComboText, &mut Text, &mut TextColor, Option<&mut TextShadow>)>,
) {
    let paused = matches!(ui.menu.screen, MenuScreen::MatchPaused(_));
    for (callout, mut vis, mut transform) in &mut callouts {
        let combo = &ui.combos[callout.0];
        let show = !paused && combo.label().is_some();
        *vis = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        transform.scale = Vec2::splat(combo.scale());
    }
    for (kind, text, mut color, shadow) in &mut texts {
        let (side, base) = match *kind {
            ComboText::Hits(s) => (s, GOLD),
            ComboText::Damage(s) => (s, WHITE),
        };
        let combo = &ui.combos[side];
        let Some(hits) = combo.label() else { continue };
        set_text(
            Some(text),
            match kind {
                ComboText::Hits(_) => hits,
                ComboText::Damage(_) => format!("{} DAMAGE", combo.damage()),
            },
        );
        color.0 = base.with_alpha(combo.alpha());
        if let Some(mut s) = shadow {
            s.color = INK.with_alpha(0.9 * combo.alpha());
        }
    }
}

fn banner_color(cue: BannerCue) -> Color {
    match cue {
        BannerCue::Ko | BannerCue::DoubleKo | BannerCue::TimeOver => RED,
        BannerCue::Wins(slot) | BannerCue::RoundWins(slot) => SIDE[usize::from(slot).min(1)],
        _ => GOLD,
    }
}

#[allow(clippy::type_complexity)]
pub fn sync_banner(
    ui: Res<ArcadeUiState>,
    mut root: Query<&mut Visibility, With<BannerRoot>>,
    mut ribbon: Query<&mut UiTransform, (With<BannerRibbon>, Without<BannerBody>)>,
    mut body: Query<&mut UiTransform, (With<BannerBody>, Without<BannerRibbon>)>,
    mut title: Query<
        (&mut Text, &mut TextColor, Option<&mut TextShadow>),
        (With<RoundBannerText>, Without<BannerSubtitle>),
    >,
    mut subtitle: Query<(&mut Text, &mut TextColor), With<BannerSubtitle>>,
) {
    let paused = matches!(ui.menu.screen, MenuScreen::MatchPaused(_));
    let current = ui.banner.current().filter(|_| !paused);
    for mut vis in &mut root {
        *vis = if current.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    let Some((cue, age)) = current else {
        for (mut text, ..) in &mut title {
            if !text.0.is_empty() {
                text.0.clear();
            }
        }
        return;
    };

    let alpha = cue.alpha(age);
    for mut t in &mut ribbon {
        // Never exactly zero: a degenerate transform cannot be inverted.
        t.scale = Vec2::new(1.0, (cue.ribbon(age) * alpha).max(0.01));
    }
    for mut t in &mut body {
        t.scale = Vec2::splat(cue.scale(age));
    }
    let color = banner_color(cue);
    // The layered drop shadow contrasts with the face color.
    let shadow_color = if color == RED { INK } else { RED.mix(&INK, 0.45) };
    for (text, mut c, shadow) in &mut title {
        set_text(Some(text), cue.text());
        c.0 = color.with_alpha(alpha);
        if let Some(mut s) = shadow {
            s.color = shadow_color.with_alpha(alpha);
        }
    }
    let sub = match (cue, &ui.frame) {
        (BannerCue::Wins(slot) | BannerCue::RoundWins(slot), Some(f)) => {
            fighter_profile(&f.sides[usize::from(slot).min(1)].fighter_id)
                .name
                .into_owned()
        }
        _ => String::new(),
    };
    for (text, mut c) in &mut subtitle {
        set_text(Some(text), sub.clone());
        c.0 = WHITE.with_alpha(alpha);
    }
}
