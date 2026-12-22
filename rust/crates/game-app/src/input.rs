use std::collections::HashSet;

use app_logic::{DirectionComposer, KeyCode as LogicKeyCode, MenuCommand, PlayerKeyBindings};
use bevy::prelude::*;
use fight_core::{Button, Direction, InputFrame};

#[derive(Resource)]
pub struct MatchInputState {
    pub p1_bindings: PlayerKeyBindings,
    pub p2_bindings: PlayerKeyBindings,
    pub p1_frame: InputFrame,
    pub p2_frame: InputFrame,
}

impl Default for MatchInputState {
    fn default() -> Self {
        Self {
            p1_bindings: PlayerKeyBindings::default_p1(),
            p2_bindings: PlayerKeyBindings::default_p2(),
            p1_frame: InputFrame::default(),
            p2_frame: InputFrame::default(),
        }
    }
}

fn map_bevy_key(key: KeyCode) -> Option<LogicKeyCode> {
    match key {
        KeyCode::KeyA => Some(LogicKeyCode::KeyA),
        KeyCode::KeyD => Some(LogicKeyCode::KeyD),
        KeyCode::KeyS => Some(LogicKeyCode::KeyS),
        KeyCode::KeyW => Some(LogicKeyCode::KeyW),
        KeyCode::KeyU => Some(LogicKeyCode::KeyU),
        KeyCode::KeyI => Some(LogicKeyCode::KeyI),
        KeyCode::KeyJ => Some(LogicKeyCode::KeyJ),
        KeyCode::KeyK => Some(LogicKeyCode::KeyK),
        KeyCode::ArrowUp => Some(LogicKeyCode::ArrowUp),
        KeyCode::ArrowDown => Some(LogicKeyCode::ArrowDown),
        KeyCode::ArrowLeft => Some(LogicKeyCode::ArrowLeft),
        KeyCode::ArrowRight => Some(LogicKeyCode::ArrowRight),
        KeyCode::Numpad1 => Some(LogicKeyCode::Numpad1),
        KeyCode::Numpad2 => Some(LogicKeyCode::Numpad2),
        KeyCode::Numpad4 => Some(LogicKeyCode::Numpad4),
        KeyCode::Numpad5 => Some(LogicKeyCode::Numpad5),
        KeyCode::Enter => Some(LogicKeyCode::Enter),
        KeyCode::Escape => Some(LogicKeyCode::Escape),
        KeyCode::Space => Some(LogicKeyCode::Space),
        KeyCode::Tab => Some(LogicKeyCode::Tab),
        _ => None,
    }
}

fn sample_gamepad_frame(gamepad: &Gamepad) -> InputFrame {
    const DEADZONE: f32 = 0.35;
    let lx = gamepad.get(GamepadAxis::LeftStickX).unwrap_or(0.0);
    let ly = gamepad.get(GamepadAxis::LeftStickY).unwrap_or(0.0);

    let up = ly > DEADZONE || gamepad.pressed(GamepadButton::DPadUp);
    let down = ly < -DEADZONE || gamepad.pressed(GamepadButton::DPadDown);
    let left = lx < -DEADZONE || gamepad.pressed(GamepadButton::DPadLeft);
    let right = lx > DEADZONE || gamepad.pressed(GamepadButton::DPadRight);

    let dir = DirectionComposer::compose(up, down, left, right);
    let mut frame = InputFrame::new(dir, 0);
    frame.set(Button::LightPunch, gamepad.pressed(GamepadButton::West));
    frame.set(Button::HeavyPunch, gamepad.pressed(GamepadButton::North));
    frame.set(Button::LightKick, gamepad.pressed(GamepadButton::South));
    frame.set(Button::HeavyKick, gamepad.pressed(GamepadButton::East));
    frame
}

fn merge_frames(kb: InputFrame, pad: InputFrame) -> InputFrame {
    let dir = if pad.direction != Direction::Neutral {
        pad.direction
    } else {
        kb.direction
    };
    InputFrame::new(dir, kb.buttons | pad.buttons)
}

/// Samples keyboard + connected gamepads into `MatchInputState` each Update frame.
pub fn sample_combat_inputs(
    keys: Res<ButtonInput<KeyCode>>,
    gamepads: Query<&Gamepad>,
    mut state: ResMut<MatchInputState>,
) {
    let mut held = HashSet::new();
    for &k in keys.get_pressed() {
        if let Some(mapped) = map_bevy_key(k) {
            held.insert(mapped);
        }
    }

    let mut p1 = state.p1_bindings.sample(&held);
    let mut p2 = state.p2_bindings.sample(&held);

    // Optional laptop-friendly P2 attack aliases (O/P/L/Semicolon) when no numpad is present.
    if keys.pressed(KeyCode::KeyO) {
        p2.set(Button::LightPunch, true);
    }
    if keys.pressed(KeyCode::KeyP) {
        p2.set(Button::HeavyPunch, true);
    }
    if keys.pressed(KeyCode::KeyL) {
        p2.set(Button::LightKick, true);
    }
    if keys.pressed(KeyCode::Semicolon) {
        p2.set(Button::HeavyKick, true);
    }

    let mut pads = gamepads.iter();
    if let Some(pad1) = pads.next() {
        p1 = merge_frames(p1, sample_gamepad_frame(pad1));
    }
    if let Some(pad2) = pads.next() {
        p2 = merge_frames(p2, sample_gamepad_frame(pad2));
    }

    state.p1_frame = p1;
    state.p2_frame = p2;
}

/// Translates edge-triggered keyboard & gamepad presses into `app_logic::MenuCommand`s.
pub fn collect_menu_commands(
    keys: &ButtonInput<KeyCode>,
    gamepads: &Query<&Gamepad>,
) -> Vec<MenuCommand> {
    let mut cmds = Vec::new();
    if keys.just_pressed(KeyCode::ArrowUp) || keys.just_pressed(KeyCode::KeyW) {
        cmds.push(MenuCommand::Up);
    }
    if keys.just_pressed(KeyCode::ArrowDown) || keys.just_pressed(KeyCode::KeyS) {
        cmds.push(MenuCommand::Down);
    }
    if keys.just_pressed(KeyCode::ArrowLeft) || keys.just_pressed(KeyCode::KeyA) {
        cmds.push(MenuCommand::Left);
    }
    if keys.just_pressed(KeyCode::ArrowRight) || keys.just_pressed(KeyCode::KeyD) {
        cmds.push(MenuCommand::Right);
    }
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
        cmds.push(MenuCommand::Confirm);
    }
    if keys.just_pressed(KeyCode::Escape) {
        cmds.push(MenuCommand::Back);
    }
    if keys.just_pressed(KeyCode::KeyP) || keys.just_pressed(KeyCode::Tab) {
        cmds.push(MenuCommand::Pause);
    }

    for pad in gamepads.iter() {
        if pad.just_pressed(GamepadButton::DPadUp) {
            cmds.push(MenuCommand::Up);
        }
        if pad.just_pressed(GamepadButton::DPadDown) {
            cmds.push(MenuCommand::Down);
        }
        if pad.just_pressed(GamepadButton::DPadLeft) {
            cmds.push(MenuCommand::Left);
        }
        if pad.just_pressed(GamepadButton::DPadRight) {
            cmds.push(MenuCommand::Right);
        }
        if pad.just_pressed(GamepadButton::South) {
            cmds.push(MenuCommand::Confirm);
        }
        if pad.just_pressed(GamepadButton::East) {
            cmds.push(MenuCommand::Back);
        }
        if pad.just_pressed(GamepadButton::Start) {
            cmds.push(MenuCommand::Pause);
        }
    }

    cmds
}
