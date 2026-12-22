use std::cmp::Reverse;

use crate::contracts::{
    Button, Direction, FighterState, FighterStateKind, GameSnapshot, InputFrame, MatchRules,
    MotionParsing, PlayerSlot,
};
use crate::fighter::{FighterConstants, FighterStateMachine};

/// Screen -> fighter-relative numpad (2 = down; 6 = toward opponent).
pub struct FacingInput;

impl FacingInput {
    pub const fn logical_numpad(direction: Direction, facing_right: bool) -> u8 {
        let screen = Self::numpad(direction);
        if screen == 0 {
            return 0;
        }
        if facing_right {
            screen
        } else {
            Self::mirror_numpad(screen)
        }
    }

    pub const fn numpad(direction: Direction) -> u8 {
        match direction {
            Direction::Neutral => 0,
            Direction::DownLeft => 1,
            Direction::Down => 2,
            Direction::DownRight => 3,
            Direction::Left => 4,
            Direction::Right => 6,
            Direction::UpLeft => 7,
            Direction::Up => 8,
            Direction::UpRight => 9,
        }
    }

    pub const fn mirror_numpad(n: u8) -> u8 {
        match n {
            1 => 3,
            3 => 1,
            4 => 6,
            6 => 4,
            7 => 9,
            9 => 7,
            _ => n,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputRingEntry {
    pub numpad: u8,
    pub buttons: u8,
}

/// Fixed-capacity ring of per-tick facing-normalised numpad inputs (32 frames).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputRingBuffer {
    storage: [InputRingEntry; Self::CAPACITY],
    count: usize,
    head: usize,
}

impl Default for InputRingBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl InputRingBuffer {
    pub const CAPACITY: usize = 32;

    pub fn new() -> Self {
        Self {
            storage: [InputRingEntry::default(); Self::CAPACITY],
            count: 0,
            head: 0,
        }
    }

    pub fn frame_count(&self) -> usize {
        self.count
    }

    /// `ago` 0 is the most recently pushed frame.
    pub fn entry(&self, ago: usize) -> Option<InputRingEntry> {
        if ago >= self.count {
            return None;
        }
        let idx = (self.head + Self::CAPACITY - 1 - ago) % Self::CAPACITY;
        Some(self.storage[idx])
    }

    pub fn push(&mut self, numpad: u8, buttons: u8) {
        self.storage[self.head] = InputRingEntry { numpad, buttons };
        self.head = (self.head + 1) % Self::CAPACITY;
        if self.count < Self::CAPACITY {
            self.count += 1;
        }
    }

    pub fn apply_facing_flip(&mut self) {
        for i in 0..self.count {
            let idx = (self.head + Self::CAPACITY - 1 - i) % Self::CAPACITY;
            self.storage[idx].numpad = FacingInput::mirror_numpad(self.storage[idx].numpad);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MotionPattern {
    Qcf236 = 0,
    Qcb214 = 1,
    Dp623 = 2,
    Super236236 = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(u8)]
pub enum InputPriority {
    #[default]
    Normal = 0,
    Special = 1,
    SuperMove = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResolvedInput {
    pub motion: Option<MotionPattern>,
    pub buttons: u8,
    pub priority: InputPriority,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveCommand {
    pub fighter_id: String,
    pub move_id: String,
    pub motion: Option<MotionPattern>,
    pub buttons: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MoveCommandTable {
    pub commands: Vec<MoveCommand>,
}

impl MoveCommandTable {
    const ATTACK_MASK: u8 = 0b0000_1111;

    pub fn new(commands: Vec<MoveCommand>) -> Self {
        Self { commands }
    }

    pub const fn bit(button: Button) -> u8 {
        1u8 << (button as u8)
    }

    /// The move for a resolved input. A motion the fighter has no move for falls back to the plain
    /// button, so a stray stick path can never swallow an attack.
    pub fn move_id(&self, fighter_id: &str, resolved: ResolvedInput) -> Option<&str> {
        resolved
            .motion
            .and_then(|motion| self.motion_move_id(fighter_id, motion, resolved.buttons))
            .or_else(|| self.normal_move_id(fighter_id, resolved.buttons))
    }

    pub fn motion_move_id(
        &self,
        fighter_id: &str,
        motion: MotionPattern,
        buttons: u8,
    ) -> Option<&str> {
        let pressed = buttons & Self::ATTACK_MASK;
        let matching = || {
            self.commands.iter().filter(move |c| {
                c.fighter_id == fighter_id
                    && c.motion == Some(motion)
                    && c.buttons != 0
                    && (pressed & c.buttons) == c.buttons
            })
        };
        matching()
            .find(|c| c.buttons == pressed)
            .or_else(|| matching().next())
            .map(|c| c.move_id.as_str())
    }

    /// LP+LK is the throw. Any other chord comes out as its strongest button.
    pub fn normal_move_id(&self, fighter_id: &str, buttons: u8) -> Option<&str> {
        let pressed = buttons & Self::ATTACK_MASK;
        let throw_mask = Self::bit(Button::LightPunch) | Self::bit(Button::LightKick);
        let wanted = if pressed == throw_mask {
            throw_mask
        } else {
            [Button::HeavyKick, Button::HeavyPunch, Button::LightKick, Button::LightPunch]
                .map(Self::bit)
                .into_iter()
                .find(|bit| pressed & bit != 0)?
        };
        self.commands
            .iter()
            .find(|c| c.fighter_id == fighter_id && c.motion.is_none() && c.buttons == wanted)
            .map(|c| c.move_id.as_str())
    }
}

/// Subsequence motion matching with tick-span leniency.
pub struct MotionMatcher;

struct MotionCandidate {
    pattern: MotionPattern,
    sequence: &'static [u8],
    priority: InputPriority,
    leniency: usize,
}

impl MotionMatcher {
    pub const SPECIAL_LENIENCY: usize = 11;
    pub const SUPER_LENIENCY: usize = 20;

    const CANDIDATES: [MotionCandidate; 5] = [
        MotionCandidate {
            pattern: MotionPattern::Super236236,
            sequence: &[2, 3, 6, 2, 3, 6],
            priority: InputPriority::SuperMove,
            leniency: Self::SUPER_LENIENCY,
        },
        MotionCandidate {
            pattern: MotionPattern::Dp623,
            sequence: &[6, 2, 3],
            priority: InputPriority::Special,
            leniency: Self::SPECIAL_LENIENCY,
        },
        MotionCandidate {
            pattern: MotionPattern::Dp623,
            sequence: &[6, 3, 2, 3],
            priority: InputPriority::Special,
            leniency: Self::SPECIAL_LENIENCY,
        },
        MotionCandidate {
            pattern: MotionPattern::Qcf236,
            sequence: &[2, 3, 6],
            priority: InputPriority::Special,
            leniency: Self::SPECIAL_LENIENCY,
        },
        MotionCandidate {
            pattern: MotionPattern::Qcb214,
            sequence: &[2, 1, 4],
            priority: InputPriority::Special,
            leniency: Self::SPECIAL_LENIENCY,
        },
    ];

    pub fn match_motion(buffer: &InputRingBuffer) -> Option<MotionPattern> {
        Self::ranked(buffer).into_iter().flatten().next()
    }

    /// Every motion in the buffer, best first: supers, then whichever special was finished most
    /// recently (walking forward into 236 is a fireball, not a 623), then table order.
    pub fn ranked(buffer: &InputRingBuffer) -> [Option<MotionPattern>; Self::CANDIDATES.len()] {
        let mut found = Self::CANDIDATES.each_ref().map(|c| {
            let (span, finished) = Self::locate(c.sequence, buffer)?;
            (span <= c.leniency).then_some((c.priority, finished, c.pattern))
        });
        // Stable sort: ties keep table order, and misses go last.
        found.sort_by_key(|m| {
            let key = m.map(|(priority, finished, _)| (Reverse(priority), finished));
            (key.is_none(), key)
        });
        found.map(|m| m.map(|(_, _, pattern)| pattern))
    }

    pub fn span_matches(pattern: &[u8], max_span: usize, buffer: &InputRingBuffer) -> bool {
        Self::matching_span(pattern, buffer).is_some_and(|span| span <= max_span)
    }

    pub fn matching_span(pattern: &[u8], buffer: &InputRingBuffer) -> Option<usize> {
        Self::locate(pattern, buffer).map(|(span, _)| span)
    }

    /// Ticks since the motion began (inclusive) and ticks since it was finished.
    fn locate(pattern: &[u8], buffer: &InputRingBuffer) -> Option<(usize, usize)> {
        let mut step = pattern.len().checked_sub(1)?;
        let mut finished = None;
        for ago in 0..buffer.frame_count() {
            let pad = buffer.entry(ago).map_or(0, |e| e.numpad);
            if pad == 0 || pad != pattern[step] {
                continue;
            }
            let finished = *finished.get_or_insert(ago);
            if step == 0 {
                return Some((ago + 1, finished));
            }
            step -= 1;
        }
        None
    }
}

/// Double-tap detection for dashes, on facing-relative numpad entries.
pub struct DashMatcher;

impl DashMatcher {
    /// Longest span from the first tap to the second. Letting go of a walk and stepping again after
    /// longer than this is just walking.
    pub const TAP_WINDOW_TICKS: usize = 12;

    /// The dash command completed by the newest entry: 6-neutral-6 or 4-neutral-4.
    pub fn command(buffer: &InputRingBuffer) -> Option<&'static str> {
        let pad = |ago: usize| buffer.entry(ago).map_or(0, |e| e.numpad);
        let direction = pad(0);
        let command = match direction {
            6 => FighterConstants::BUILTIN_DASH_FORWARD_COMMAND,
            4 => FighterConstants::BUILTIN_DASH_BACK_COMMAND,
            _ => return None,
        };
        let released = (1..Self::TAP_WINDOW_TICKS).take_while(|&ago| pad(ago) == 0).count();
        let tap = released + 1;
        let held = (tap..=Self::TAP_WINDOW_TICKS).take_while(|&ago| pad(ago) == direction).count();
        let tapped = released > 0 && held > 0 && tap + held <= Self::TAP_WINDOW_TICKS;
        tapped.then_some(command)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerTracker {
    pub buffer: InputRingBuffer,
    pub last_resolved: ResolvedInput,
    /// Facing the buffer is normalised to; a turn mirrors the whole buffer.
    facing_right: Option<bool>,
}

impl PlayerTracker {
    fn track(&mut self, direction: Direction, buttons: u8, facing_right: bool) -> u8 {
        if self.facing_right.replace(facing_right) == Some(!facing_right) {
            self.buffer.apply_facing_flip();
        }
        let numpad = FacingInput::logical_numpad(direction, facing_right);
        self.buffer.push(numpad, buttons);
        numpad
    }

    /// Buttons that went down on this tick, plus any that went down one tick earlier (so a chord
    /// need not be frame perfect). Zero when nothing new was pressed: holding is not pressing.
    fn pressed(&self) -> u8 {
        let buttons = |ago: usize| self.buffer.entry(ago).map_or(0, |e| e.buttons);
        let now = buttons(0) & !buttons(1);
        if now == 0 {
            return 0;
        }
        now | (buttons(0) & buttons(1) & !buttons(2))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MotionParser {
    pub trackers: [PlayerTracker; 2],
    pub commands: MoveCommandTable,
}

impl Default for MotionParser {
    fn default() -> Self {
        Self::new(MoveCommandTable::default())
    }
}

impl MotionParser {
    pub fn new(commands: MoveCommandTable) -> Self {
        Self {
            trackers: [PlayerTracker::default(), PlayerTracker::default()],
            commands,
        }
    }

    pub fn resolved_input(&self, slot: PlayerSlot) -> ResolvedInput {
        self.trackers[slot.index()].last_resolved
    }

    pub fn tracker(&self, slot: PlayerSlot) -> &PlayerTracker {
        &self.trackers[slot.index()]
    }

    pub fn push(
        &mut self,
        slot: PlayerSlot,
        direction: Direction,
        buttons: u8,
        facing_right: bool,
    ) -> ResolvedInput {
        let index = slot.index();
        self.trackers[index].track(direction, buttons, facing_right);
        let frame = InputFrame::new(direction, buttons);
        let resolved = Self::resolve(frame, &self.trackers[index].buffer);
        self.trackers[index].last_resolved = resolved;
        resolved
    }

    fn resolve(raw: InputFrame, buffer: &InputRingBuffer) -> ResolvedInput {
        if raw.buttons == 0 {
            return ResolvedInput {
                motion: None,
                buttons: 0,
                priority: InputPriority::Normal,
            };
        }
        if let Some(motion) = MotionMatcher::match_motion(buffer) {
            let priority = if motion == MotionPattern::Super236236 {
                InputPriority::SuperMove
            } else {
                InputPriority::Special
            };
            return ResolvedInput {
                motion: Some(motion),
                buttons: raw.buttons,
                priority,
            };
        }
        ResolvedInput {
            motion: None,
            buttons: raw.buttons,
            priority: InputPriority::Normal,
        }
    }

    /// The move for the buttons just pressed, trying every motion in the stick buffer. A super the
    /// fighter cannot pay for is skipped, so it comes out as the special inside the same motion.
    fn command_for(&self, fighter_id: &str, meter: i32, index: usize) -> Option<&str> {
        let pressed = self.trackers[index].pressed();
        if pressed == 0 {
            return None;
        }
        MotionMatcher::ranked(&self.trackers[index].buffer)
            .into_iter()
            .flatten()
            .filter(|&m| {
                m != MotionPattern::Super236236 || meter >= MatchRules::SUPER_METER_COST
            })
            .find_map(|motion| self.commands.motion_move_id(fighter_id, motion, pressed))
            .or_else(|| self.commands.normal_move_id(fighter_id, pressed))
    }

    fn buffer_command(&self, index: usize, snapshot: &mut GameSnapshot) {
        let fighter_id = snapshot.fighter_ids.get(index).map_or("", String::as_str);
        let meter = snapshot.fighters[index].meter;
        let command = self
            .command_for(fighter_id, meter, index)
            .or_else(|| DashMatcher::command(&self.trackers[index].buffer));
        if let Some(command) = command {
            let fighter = &mut snapshot.fighters[index];
            fighter.buffered_move_id = command.to_string();
            fighter.buffer_ticks = FighterConstants::INPUT_BUFFER_TICKS;
        }
    }

    /// Stick-driven state: walking, crouching and jumping when free, guard height in blockstun.
    fn steer(fighter: &mut FighterState, numpad: u8) {
        FighterStateMachine::release_guard(fighter);
        let kind = match (fighter.kind, numpad) {
            (FighterStateKind::BlockstunStand | FighterStateKind::BlockstunCrouch, 1..=3) => {
                fighter.kind = FighterStateKind::BlockstunCrouch;
                return;
            }
            (FighterStateKind::BlockstunStand | FighterStateKind::BlockstunCrouch, 4 | 7) => {
                fighter.kind = FighterStateKind::BlockstunStand;
                return;
            }
            (kind, _) if !FighterStateMachine::can_start_move(kind) => return,
            (_, 7..=9) => {
                fighter.active_move_id = match numpad {
                    7 => FighterConstants::BUILTIN_JUMP_BACK_COMMAND,
                    9 => FighterConstants::BUILTIN_JUMP_FORWARD_COMMAND,
                    _ => FighterConstants::BUILTIN_JUMP_COMMAND,
                }
                .to_string();
                return;
            }
            (_, 1..=3) => FighterStateKind::Crouch,
            (_, 4) => FighterStateKind::WalkBack,
            (_, 6) => FighterStateKind::WalkForward,
            _ => FighterStateKind::Idle,
        };
        if fighter.kind != kind {
            fighter.kind = kind;
            fighter.state_tick = 0;
        }
    }
}

impl MotionParsing for MotionParser {
    /// Presses are buffered on every tick, even while frozen or busy, and the fighter stepper uses
    /// them as soon as it can. The stick only moves a fighter that is not frozen by hitstop.
    fn apply(&mut self, inputs: &[InputFrame], snapshot: &mut GameSnapshot) {
        let frozen = snapshot.rules.hitstop_remaining > 0;
        for slot in PlayerSlot::ALL {
            let index = slot.index();
            if index >= inputs.len() || index >= snapshot.fighters.len() {
                continue;
            }
            let raw = inputs[index];
            let facing = snapshot.fighters[index].facing_right;
            let numpad = self.trackers[index].track(raw.direction, raw.buttons, facing);
            self.trackers[index].last_resolved = Self::resolve(raw, &self.trackers[index].buffer);
            self.buffer_command(index, snapshot);
            if !frozen {
                Self::steer(&mut snapshot.fighters[index], numpad);
            }
        }
    }
}
