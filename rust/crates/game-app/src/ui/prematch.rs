use bevy::prelude::*;

use super::theme::{EDGE as BORDER, GOLD, INK, PANEL, RED, WHITE};

#[derive(Debug, Clone, PartialEq)]
pub enum PreMatchPhase {
    Inactive,
    WaitingForFighters {
        total_secs: f32,
    },
    Failed {
        reason: String,
    },
    OpeningIntro {
        remaining_secs: f32,
    },
    Live,
}

#[derive(Resource, Debug, Clone)]
pub struct PreMatchState {
    pub phase: PreMatchPhase,
    pub loaded_assets: usize,
    pub total_assets: usize,
}

impl Default for PreMatchState {
    fn default() -> Self {
        Self {
            phase: PreMatchPhase::Inactive,
            loaded_assets: 0,
            total_assets: 0,
        }
    }
}

impl PreMatchState {
    pub fn sim_allowed(&self) -> bool {
        matches!(self.phase, PreMatchPhase::Live)
    }
}

#[derive(Component)]
pub struct PreMatchOverlayRoot;

#[derive(Component)]
pub struct PreMatchTitleText;

#[derive(Component)]
pub struct PreMatchDetailText;

#[derive(Component)]
pub struct PreMatchHintText;

pub fn setup_overlay(mut commands: Commands) {
    commands
        .spawn((
            PreMatchOverlayRoot,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(0.0),
                right: Val::Px(0.0),
                bottom: Val::Px(0.0),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                display: Display::None,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::all(Val::Px(16.0)),
                ..default()
            },
            BackgroundColor(INK.with_alpha(0.78)),
            ZIndex(50),
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    Node {
                        width: Val::Percent(92.0),
                        max_width: Val::Px(560.0),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        row_gap: Val::Px(12.0),
                        padding: UiRect::axes(Val::Px(24.0), Val::Px(22.0)),
                        border: UiRect::all(Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(PANEL),
                    BorderColor::from(BORDER),
                ))
                .with_children(|card| {
                    card.spawn((
                        PreMatchTitleText,
                        Text::new("LOADING FIGHTERS..."),
                        TextFont::from_font_size(26.0),
                        TextColor(GOLD),
                    ));
                    card.spawn((
                        PreMatchDetailText,
                        Text::new("PREPARING ARENA..."),
                        TextFont::from_font_size(16.0),
                        TextColor(WHITE),
                    ));
                    card.spawn((
                        PreMatchHintText,
                        Text::new("HOLD ON - MATCH STARTS WHEN BOTH FIGHTERS ARE READY"),
                        TextFont::from_font_size(13.0),
                        TextColor(WHITE.with_alpha(0.75)),
                    ));
                });
        });
}

pub fn sync_overlay(
    state: Res<PreMatchState>,
    mut root: Query<&mut Node, With<PreMatchOverlayRoot>>,
    mut title: Query<
        (&mut Text, &mut TextColor),
        (
            With<PreMatchTitleText>,
            Without<PreMatchDetailText>,
            Without<PreMatchHintText>,
        ),
    >,
    mut detail: Query<
        &mut Text,
        (
            With<PreMatchDetailText>,
            Without<PreMatchTitleText>,
            Without<PreMatchHintText>,
        ),
    >,
    mut hint: Query<
        &mut Text,
        (
            With<PreMatchHintText>,
            Without<PreMatchTitleText>,
            Without<PreMatchDetailText>,
        ),
    >,
) {
    let paused = super::state::bridge()
        .menu
        .as_ref()
        .is_some_and(|m| matches!(m.screen, app_logic::MenuScreen::MatchPaused(_)));
    if paused {
        for mut node in &mut root {
            node.display = Display::None;
        }
        return;
    }

    match &state.phase {
        PreMatchPhase::WaitingForFighters { .. } => {
            for mut node in &mut root {
                node.display = Display::Flex;
            }
            for (mut text, mut color) in &mut title {
                *text = Text::new("LOADING FIGHTERS...");
                *color = TextColor(GOLD);
            }
            let detail_msg = if state.total_assets == 0 {
                "PREPARING ARENA...".to_string()
            } else {
                format!("{}/{} ASSETS", state.loaded_assets, state.total_assets)
            };
            for mut text in &mut detail {
                *text = Text::new(detail_msg.clone());
            }
            for mut text in &mut hint {
                *text = Text::new("HOLD ON - MATCH STARTS WHEN BOTH FIGHTERS ARE READY");
            }
        }
        PreMatchPhase::Failed { reason } => {
            for mut node in &mut root {
                node.display = Display::Flex;
            }
            for (mut text, mut color) in &mut title {
                *text = Text::new("LOAD FAILED");
                *color = TextColor(RED);
            }
            for mut text in &mut detail {
                *text = Text::new(reason.clone());
            }
            for mut text in &mut hint {
                *text = Text::new("ENTER / A: RETRY   ESC / B: BACK TO STAGE SELECT");
            }
        }
        PreMatchPhase::Inactive
        | PreMatchPhase::OpeningIntro { .. }
        | PreMatchPhase::Live => {
            for mut node in &mut root {
                node.display = Display::None;
            }
        }
    }
}
