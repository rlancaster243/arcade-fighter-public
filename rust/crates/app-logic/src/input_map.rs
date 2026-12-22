use std::collections::HashSet;

use fight_core::{Button, Direction, InputFrame};
use serde::{Deserialize, Serialize};

/// Platform-neutral logical key codes (replaces macOS-only `MacVirtualKeyCode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyCode {
    KeyA,
    KeyD,
    KeyS,
    KeyW,
    KeyU,
    KeyI,
    KeyJ,
    KeyK,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Numpad1,
    Numpad2,
    Numpad4,
    Numpad5,
    Enter,
    Escape,
    Space,
    Tab,
}

/// Combines orthogonal direction holds into an 8-way `Direction` (numpad notation).
pub struct DirectionComposer;

impl DirectionComposer {
    pub const fn compose(up: bool, down: bool, left: bool, right: bool) -> Direction {
        if down && left {
            return Direction::DownLeft;
        }
        if down && right {
            return Direction::DownRight;
        }
        if up && left {
            return Direction::UpLeft;
        }
        if up && right {
            return Direction::UpRight;
        }
        if down {
            return Direction::Down;
        }
        if up {
            return Direction::Up;
        }
        if left {
            return Direction::Left;
        }
        if right {
            return Direction::Right;
        }
        Direction::Neutral
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerKeyBindings {
    pub up: KeyCode,
    pub down: KeyCode,
    pub left: KeyCode,
    pub right: KeyCode,
    pub light_punch: KeyCode,
    pub heavy_punch: KeyCode,
    pub light_kick: KeyCode,
    pub heavy_kick: KeyCode,
}

impl PlayerKeyBindings {
    pub const fn default_p1() -> Self {
        Self {
            up: KeyCode::KeyW,
            down: KeyCode::KeyS,
            left: KeyCode::KeyA,
            right: KeyCode::KeyD,
            light_punch: KeyCode::KeyU,
            heavy_punch: KeyCode::KeyI,
            light_kick: KeyCode::KeyJ,
            heavy_kick: KeyCode::KeyK,
        }
    }

    pub const fn default_p2() -> Self {
        Self {
            up: KeyCode::ArrowUp,
            down: KeyCode::ArrowDown,
            left: KeyCode::ArrowLeft,
            right: KeyCode::ArrowRight,
            light_punch: KeyCode::Numpad4,
            heavy_punch: KeyCode::Numpad5,
            light_kick: KeyCode::Numpad1,
            heavy_kick: KeyCode::Numpad2,
        }
    }

    pub fn sample(&self, held: &HashSet<KeyCode>) -> InputFrame {
        let dir = DirectionComposer::compose(
            held.contains(&self.up),
            held.contains(&self.down),
            held.contains(&self.left),
            held.contains(&self.right),
        );
        let mut frame = InputFrame::new(dir, 0);
        frame.set(Button::LightPunch, held.contains(&self.light_punch));
        frame.set(Button::HeavyPunch, held.contains(&self.heavy_punch));
        frame.set(Button::LightKick, held.contains(&self.light_kick));
        frame.set(Button::HeavyKick, held.contains(&self.heavy_kick));
        frame
    }
}
