//! Shared arcade look: palette, text styles, sheared plates, and time-driven pulses.
//!
//! Sizes are logical pixels at a 1280x720 reference; `fit_ui_scale` scales them to the window.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

pub const GOLD: Color = Color::srgb(1.00, 0.80, 0.25);
pub const CYAN: Color = Color::srgb(0.25, 0.84, 1.00);
pub const RED: Color = Color::srgb(1.00, 0.24, 0.22);
pub const WHITE: Color = Color::srgb(0.96, 0.97, 1.00);
pub const MUTED: Color = Color::srgb(0.66, 0.71, 0.82);
pub const INK: Color = Color::srgb(0.03, 0.04, 0.08);
pub const PANEL: Color = Color::srgba(0.045, 0.06, 0.12, 0.90);
pub const PANEL_RAISED: Color = Color::srgba(0.09, 0.12, 0.21, 0.94);
pub const EDGE: Color = Color::srgba(0.42, 0.50, 0.70, 0.55);
pub const SOCKET: Color = Color::srgba(0.02, 0.025, 0.05, 0.90);

/// Side identity: P1 cyan, P2 red-orange.
pub const SIDE: [Color; 2] = [CYAN, Color::srgb(1.00, 0.42, 0.26)];

/// Horizontal lean of the arcade italic (negative leans the top edge right).
pub const LEAN: f32 = -0.22;

pub fn pct(v: f32) -> Val {
    Val::Percent(v)
}

pub fn row(gap: f32) -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: px(gap),
        ..default()
    }
}

pub fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        ..default()
    }
}

/// Absolutely positioned node covering its parent.
pub fn cover() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(0.0),
        right: px(0.0),
        top: px(0.0),
        bottom: px(0.0),
        ..default()
    }
}

pub fn glow(color: Color, spread: f32, blur: f32) -> BoxShadow {
    BoxShadow::new(color, px(0.0), px(0.0), px(spread), px(blur))
}

pub fn drop_shadow() -> BoxShadow {
    BoxShadow::new(
        Color::srgba(0.0, 0.0, 0.0, 0.55),
        px(0.0),
        px(4.0),
        px(0.0),
        px(12.0),
    )
}

/// Single-line text with a drop shadow, so it reads over the live 3D stage.
pub fn label(text: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont::from_font_size(size),
        TextColor(color),
        TextLayout::no_wrap(),
        TextShadow {
            offset: Vec2::splat((size * 0.07).max(1.0)),
            color: Color::srgba(0.0, 0.0, 0.0, 0.75),
        },
    )
}

/// Wrapping body copy.
pub fn paragraph(text: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont::from_font_size(size),
        TextColor(color),
    )
}

/// Bold display text. The built-in font has a single weight, so weight comes from stacking
/// slightly offset copies; `marker` lands on every copy so queries update them together.
pub fn heavy<M: Bundle + Clone>(
    parent: &mut ChildSpawnerCommands,
    marker: M,
    text: &str,
    size: f32,
    color: Color,
    shadow: Color,
) {
    let shift = size * 0.022;
    parent.spawn(Node::default()).with_children(|stack| {
        stack.spawn((
            marker.clone(),
            Text::new(text),
            TextFont::from_font_size(size),
            TextColor(color),
            TextLayout::no_wrap(),
            TextShadow {
                offset: Vec2::splat((size * 0.075).max(1.5)),
                color: shadow,
            },
        ));
        for dx in [-shift, shift] {
            stack.spawn((
                marker.clone(),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(dx),
                    top: px(0.0),
                    ..default()
                },
                Text::new(text),
                TextFont::from_font_size(size),
                TextColor(color),
                TextLayout::no_wrap(),
            ));
        }
    });
}

/// Small solid tag such as `P1`, `CPU`, or an archetype badge.
pub fn badge(parent: &mut ChildSpawnerCommands, text: &str, size: f32, fill: Color, ink: Color) {
    parent
        .spawn((
            Node {
                padding: UiRect::axes(px(size * 0.55), px(size * 0.16)),
                border_radius: BorderRadius::all(px(3.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(fill),
        ))
        .with_child((
            Text::new(text),
            TextFont::from_font_size(size),
            TextColor(ink),
            TextLayout::no_wrap(),
        ));
}

/// `UiTransform` has no shear, but a shear factors (SVD) into rotate * scale * rotate, which two
/// concentric nested nodes can express exactly. Returns `(outer, inner)` for `x' = x + lean * y`.
pub fn shear(lean: f32) -> (UiTransform, UiTransform) {
    let half = lean / 2.0;
    let q = (1.0 + half * half).sqrt();
    let a1 = half.atan2(0.0);
    let a2 = (-half).atan2(1.0);
    (
        UiTransform {
            rotation: Rot2::radians((a2 + a1) / 2.0),
            scale: Vec2::new(q + half.abs(), q - half.abs()),
            ..default()
        },
        UiTransform::from_rotation(Rot2::radians((a2 - a1) / 2.0)),
    )
}

/// Spawns a sheared plate. `outer` sizes it in the parent layout (it must have a definite size,
/// and no padding or border so both nodes stay concentric); `inner` lays out and styles the
/// content and is stretched to cover `outer`.
pub fn plate(
    parent: &mut ChildSpawnerCommands,
    lean: f32,
    outer: Node,
    inner: Node,
    skin: impl Bundle,
    children: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let (outer_tf, inner_tf) = shear(lean);
    let inner = Node {
        position_type: PositionType::Absolute,
        left: px(0.0),
        top: px(0.0),
        width: pct(100.0),
        height: pct(100.0),
        ..inner
    };
    parent.spawn((outer, outer_tf)).with_children(|o| {
        o.spawn((inner, inner_tf, skin)).with_children(children);
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PulseChannel {
    Border,
    Text,
    Glow,
}

/// Oscillates one color channel between two colors.
#[derive(Component, Debug, Clone, Copy)]
pub struct Pulse {
    pub channel: PulseChannel,
    pub from: Color,
    pub to: Color,
    /// Cycles per second.
    pub hz: f32,
}

/// 0..=1 cosine wave.
pub fn wave(seconds: f32, hz: f32) -> f32 {
    0.5 - 0.5 * (seconds * hz * std::f32::consts::TAU).cos()
}

pub fn animate_pulses(
    time: Res<Time>,
    mut pulses: Query<(
        &Pulse,
        Option<&mut BorderColor>,
        Option<&mut TextColor>,
        Option<&mut BoxShadow>,
    )>,
) {
    for (pulse, border, text, shadow) in &mut pulses {
        let color = pulse
            .from
            .mix(&pulse.to, wave(time.elapsed_secs_wrapped(), pulse.hz));
        match pulse.channel {
            PulseChannel::Border => {
                if let Some(mut c) = border {
                    c.set_all(color);
                }
            }
            PulseChannel::Text => {
                if let Some(mut c) = text {
                    c.0 = color;
                }
            }
            PulseChannel::Glow => {
                if let Some(mut s) = shadow {
                    for style in &mut s.0 {
                        style.color = color;
                    }
                }
            }
        }
    }
}

/// Low enough that phone-width browser viewports still get the full reference width.
const MIN_UI_SCALE: f32 = 0.30;

/// UI scale for a window size: fits the 1280x720 reference down to ~384x216, and is stepped
/// so that dragging a window edge does not rasterize a new font atlas every frame.
pub fn ui_scale_for(width: f32, height: f32) -> f32 {
    let fit = (width / 1280.0).min(height / 720.0);
    ((fit * 20.0).floor() / 20.0).clamp(MIN_UI_SCALE, 3.0)
}

pub fn fit_ui_scale(
    windows: Query<&Window, With<PrimaryWindow>>,
    scale: Option<ResMut<UiScale>>,
) {
    let (Ok(window), Some(mut scale)) = (windows.single(), scale) else {
        return;
    };
    let wanted = ui_scale_for(window.width(), window.height());
    if scale.0 != wanted {
        scale.0 = wanted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_transforms_compose_to_a_pure_shear() {
        for lean in [-0.6, LEAN, -0.01, 0.0, 0.22, 0.5] {
            let (outer, inner) = shear(lean);
            let mat = |t: UiTransform| Mat2::from(t.rotation) * Mat2::from_diagonal(t.scale);
            let composed = mat(outer) * mat(inner);
            let expected = Mat2::from_cols(Vec2::X, Vec2::new(lean, 1.0));
            assert!(
                composed.abs_diff_eq(expected, 1e-5),
                "lean {lean}: {composed:?}"
            );
        }
    }

    #[test]
    fn ui_scale_fits_reference_and_small_viewports() {
        assert_eq!(ui_scale_for(1280.0, 720.0), 1.0);
        assert_eq!(ui_scale_for(1920.0, 1080.0), 1.5);
        assert_eq!(ui_scale_for(640.0, 360.0), 0.5);
        assert_eq!(ui_scale_for(390.0, 844.0), 0.3);
        assert_eq!(ui_scale_for(200.0, 100.0), MIN_UI_SCALE);
        assert!(ui_scale_for(1000.0, 720.0) < 0.8);
    }
}
