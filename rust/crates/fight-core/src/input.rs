use crate::contracts::{Button, Direction, FighterStateKind, GameSnapshot, InputFrame, MotionParsing, PlayerSlot};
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

    pub fn move_id(&self, fighter_id: &str, resolved: ResolvedInput) -> Option<&str> {
        let pressed = resolved.buttons & Self::ATTACK_MASK;
        if pressed == 0 {
            return None;
        }
        let mine = || self.commands.iter().filter(|c| c.fighter_id == fighter_id);
        if let Some(motion) = resolved.motion {
            let mut first_hit: Option<&str> = None;
            for cmd in mine() {
                if cmd.motion == Some(motion)
                    && cmd.buttons != 0
                    && (pressed & cmd.buttons) == cmd.buttons
                {
                    if cmd.buttons == pressed {
                        return Some(cmd.move_id.as_str());
                    }
                    if first_hit.is_none() {
                        first_hit = Some(cmd.move_id.as_str());
                    }
                }
            }
            return first_hit;
        }
        let throw_mask = Self::bit(Button::LightPunch) | Self::bit(Button::LightKick);
        if pressed == throw_mask {
            return mine()
                .find(|c| c.motion.is_none() && c.buttons == throw_mask)
                .map(|c| c.move_id.as_str());
        }
        if pressed.count_ones() != 1 {
            return None;
        }
        mine()
            .find(|c| c.motion.is_none() && c.buttons == pressed)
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
        let mut best: Option<(MotionPattern, InputPriority)> = None;
        for c in &Self::CANDIDATES {
            if !Self::span_matches(c.sequence, c.leniency, buffer) {
                continue;
            }
            match best {
                Some((_, cur_prio)) if c.priority > cur_prio => {
                    best = Some((c.pattern, c.priority));
                }
                None => {
                    best = Some((c.pattern, c.priority));
                }
                _ => {}
            }
        }
        best.map(|(p, _)| p)
    }

    pub fn span_matches(pattern: &[u8], max_span: usize, buffer: &InputRingBuffer) -> bool {
        Self::matching_span(pattern, buffer).is_some_and(|span| span <= max_span)
    }

    pub fn matching_span(pattern: &[u8], buffer: &InputRingBuffer) -> Option<usize> {
        if pattern.is_empty() || buffer.frame_count() == 0 {
            return None;
        }
        let mut step = pattern.len() - 1;
        for ago in 0..buffer.frame_count() {
            let pad = buffer.entry(ago).map_or(0, |e| e.numpad);
            if pad == 0 {
                continue;
            }
            if pad == pattern[step] {
                if step == 0 {
                    return Some(ago + 1);
                }
                step -= 1;
            }
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerTracker {
    pub buffer: InputRingBuffer,
    pub last_resolved: ResolvedInput,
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
        let numpad = FacingInput::logical_numpad(direction, facing_right);
        self.trackers[index].buffer.push(numpad, buttons);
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

    fn apply_resolved(
        &self,
        resolved: ResolvedInput,
        logical_numpad: u8,
        index: usize,
        snapshot: &mut GameSnapshot,
    ) {
        if !FighterStateMachine::can_start_move(snapshot.fighters[index].kind) {
            return;
        }
        let fighter_id = snapshot
            .fighter_ids
            .get(index)
            .map(String::as_str)
            .unwrap_or("");
        if let Some(move_id) = self.commands.move_id(fighter_id, resolved) {
            snapshot.fighters[index].active_move_id = move_id.to_string();
            return;
        }
        if matches!(logical_numpad, 7 | 8 | 9) {
            snapshot.fighters[index].active_move_id =
                FighterConstants::BUILTIN_JUMP_COMMAND.to_string();
            return;
        }
        snapshot.fighters[index].kind = Self::locomotion_kind(logical_numpad);
    }

    const fn locomotion_kind(numpad: u8) -> FighterStateKind {
        match numpad {
            1..=3 => FighterStateKind::Crouch,
            4 => FighterStateKind::WalkBack,
            6 => FighterStateKind::WalkForward,
            _ => FighterStateKind::Idle,
        }
    }
}

impl MotionParsing for MotionParser {
    fn apply(&mut self, inputs: &[InputFrame], snapshot: &mut GameSnapshot) {
        for slot in PlayerSlot::ALL {
            let index = slot.index();
            if index >= inputs.len() || index >= snapshot.fighters.len() {
                continue;
            }
            let raw = inputs[index];
            let facing = snapshot.fighters[index].facing_right;
            let numpad = FacingInput::logical_numpad(raw.direction, facing);
            self.trackers[index].buffer.push(numpad, raw.buttons);
            let resolved = Self::resolve(raw, &self.trackers[index].buffer);
            self.trackers[index].last_resolved = resolved;
            self.apply_resolved(resolved, numpad, index, snapshot);
        }
    }
}
