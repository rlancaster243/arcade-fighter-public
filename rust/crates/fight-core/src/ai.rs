use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::collision::{CollisionMatchContext, CollisionResolver};
use crate::contracts::{
    AIController, Button, Difficulty, Direction, FighterDef, FighterState, FighterStateKind,
    Fixed, GameEventKind, GameSnapshot, InputFrame, MatchRules, PlayerSlot, SeededRNG,
};
use crate::data::{ContentPaths, FighterLoader, MoveJSON, StageBoundsLoader};
use crate::fighter::{FighterStateMachine, FighterStepper};
use crate::input::{MotionParser, MotionPattern, MoveCommand, MoveCommandTable};
use crate::match_rules::{MatchDirector, MatchMoveMetadataResolver};
use crate::simulation::{Simulation, SimulationBootstrap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DifficultyProfile {
    pub difficulty: Difficulty,
    pub reaction_delay_ticks: i32,
    pub input_accuracy_permille: i32,
    pub block_rate_permille: i32,
    pub special_rate_permille: i32,
    pub super_rate_permille: i32,
    pub decision_seed: u64,
}

struct BaseTier {
    reaction_min: i32,
    reaction_max: i32,
    accuracy: i32,
    block: i32,
    special: i32,
    super_move: i32,
}

impl DifficultyProfile {
    const fn base_tier(difficulty: Difficulty) -> BaseTier {
        match difficulty {
            Difficulty::Easy => BaseTier {
                reaction_min: 22,
                reaction_max: 36,
                accuracy: 620,
                block: 180,
                special: 70,
                super_move: 35,
            },
            Difficulty::Normal => BaseTier {
                reaction_min: 12,
                reaction_max: 20,
                accuracy: 820,
                block: 420,
                special: 200,
                super_move: 110,
            },
            Difficulty::Hard => BaseTier {
                reaction_min: 5,
                reaction_max: 11,
                accuracy: 960,
                block: 720,
                special: 380,
                super_move: 260,
            },
        }
    }

    pub fn seeded(difficulty: Difficulty, match_seed: u64) -> Self {
        let mut rng = SeededRNG::new(
            match_seed.wrapping_add(u64::from(difficulty as u8).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        );
        let base = Self::base_tier(difficulty);
        let reaction_span = (base.reaction_max - base.reaction_min).max(0);
        let reaction_delay =
            base.reaction_min + (rng.next_bounded((reaction_span + 1) as u64) as i32);

        let mut jittered = |center: i32, spread: i32| -> i32 {
            let delta = (rng.next_bounded((spread.wrapping_mul(2).wrapping_add(1)) as u64) as i32)
                - spread;
            (center + delta).clamp(0, 1000)
        };

        Self {
            difficulty,
            reaction_delay_ticks: reaction_delay.max(4),
            input_accuracy_permille: jittered(base.accuracy, 45),
            block_rate_permille: jittered(base.block, 60),
            special_rate_permille: jittered(base.special, 55),
            super_rate_permille: jittered(base.super_move, 40),
            decision_seed: rng.next(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Intent {
    Idle,
    WalkIn,
    WalkOut,
    DashIn,
    DashOut,
    Crouch,
    Jump,
    Attack(Button),
    Throw,
    Block,
    Special,
    SuperMove,
}

/// Special motions the CPU knows. One the fighter lacks comes out as the plain button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpecialMotion {
    Qcf,
    Qcb,
    Dp,
}

#[derive(Debug, Clone, Copy)]
pub struct CPUAIController {
    pub profile: DifficultyProfile,
}

impl CPUAIController {
    /// Closer than this, jabs and throws reach.
    const CLOSE_PX: i32 = 80;
    /// Closer than this, a stepping heavy or an advancing special reaches.
    const MID_PX: i32 = 135;

    pub const fn new(profile: DifficultyProfile) -> Self {
        Self { profile }
    }

    pub fn from_difficulty(difficulty: Difficulty, match_seed: u64) -> Self {
        Self {
            profile: DifficultyProfile::seeded(difficulty, match_seed),
        }
    }

    fn pick_intent(&self, distance_px: i32, rng: &mut SeededRNG) -> Intent {
        let by_range = |close: i32, mid: i32, far: i32| {
            if distance_px < Self::CLOSE_PX {
                close
            } else if distance_px < Self::MID_PX {
                mid
            } else {
                far
            }
        };
        let hesitation = (1000 - self.profile.input_accuracy_permille) / 2 + 40;
        let weights: [(Intent, i32); 15] = [
            (Intent::WalkIn, by_range(60, 340, 480)),
            (Intent::WalkOut, by_range(110, 110, 60)),
            (Intent::DashIn, by_range(0, 90, 170)),
            (Intent::DashOut, by_range(40, 20, 0)),
            (Intent::Crouch, 50),
            (Intent::Jump, by_range(30, 90, 60)),
            (Intent::Attack(Button::LightPunch), by_range(260, 30, 0)),
            (Intent::Attack(Button::LightKick), by_range(190, 90, 0)),
            (Intent::Attack(Button::HeavyPunch), by_range(130, 150, 0)),
            (Intent::Attack(Button::HeavyKick), by_range(110, 150, 0)),
            (Intent::Throw, by_range(110, 0, 0)),
            (Intent::Block, self.profile.block_rate_permille / 3),
            (Intent::Special, self.profile.special_rate_permille / by_range(3, 2, 2)),
            (Intent::SuperMove, self.profile.super_rate_permille / by_range(3, 3, 8)),
            (Intent::Idle, hesitation),
        ];
        let total: i32 = weights.iter().map(|(_, w)| *w).sum();
        let mut roll = rng.next_bounded(total.max(1) as u64) as i32;
        for (intent, w) in weights {
            if roll < w {
                return intent;
            }
            roll -= w;
        }
        Intent::Idle
    }

    fn frame_for_intent(
        intent: Intent,
        phase: i32,
        toward: Direction,
        rng: &mut SeededRNG,
    ) -> InputFrame {
        let back = Self::opposite(toward);
        let hold = |direction: Direction| InputFrame::new(direction, 0);
        // Tap, tap: a held button is a single press.
        let tapping = phase % 6 == 0;
        match intent {
            Intent::Idle => InputFrame::default(),
            Intent::WalkIn => hold(toward),
            Intent::WalkOut | Intent::Block => hold(back),
            Intent::DashIn => hold(if phase == 1 { Direction::Neutral } else { toward }),
            Intent::DashOut => hold(if phase == 0 || phase == 2 { back } else { Direction::Neutral }),
            Intent::Crouch => hold(Direction::Down),
            Intent::Jump => hold(Self::jump_component(toward)),
            Intent::Attack(button) => {
                let mut frame = hold(toward);
                frame.set(button, tapping);
                frame
            }
            Intent::Throw => {
                let mut frame = hold(toward);
                frame.set(Button::LightPunch, tapping);
                frame.set(Button::LightKick, tapping);
                frame
            }
            Intent::Special => {
                let (motion, button) = Self::pick_special(rng);
                Self::special_frame(motion, button, phase, toward)
            }
            Intent::SuperMove => Self::super_frame(phase, toward),
        }
    }

    fn pick_special(rng: &mut SeededRNG) -> (SpecialMotion, Button) {
        let motion = match rng.next_bounded(5) {
            0..=2 => SpecialMotion::Qcf,
            3 => SpecialMotion::Qcb,
            _ => SpecialMotion::Dp,
        };
        let button = Button::ALL[rng.next_bounded(Button::ALL.len() as u64) as usize];
        (motion, button)
    }

    fn special_frame(
        motion: SpecialMotion,
        button: Button,
        phase: i32,
        toward: Direction,
    ) -> InputFrame {
        let back = Self::opposite(toward);
        let path = match motion {
            SpecialMotion::Qcf => [Direction::Down, Self::down_and(toward), toward],
            SpecialMotion::Qcb => [Direction::Down, Self::down_and(back), back],
            SpecialMotion::Dp => [toward, Direction::Down, Self::down_and(toward)],
        };
        let Some(&direction) = usize::try_from(phase).ok().and_then(|p| path.get(p)) else {
            return InputFrame::default();
        };
        let mut frame = InputFrame::new(direction, 0);
        frame.set(button, phase == 2);
        frame
    }

    /// 236236 + HP+HK: whichever button the fighter's super uses is in the chord.
    fn super_frame(phase: i32, toward: Direction) -> InputFrame {
        let direction = match phase {
            0 | 3 => Direction::Down,
            1 | 4 => Self::down_and(toward),
            2 | 5 => toward,
            _ => Direction::Neutral,
        };
        let mut frame = InputFrame::new(direction, 0);
        frame.set(Button::HeavyPunch, phase == 5);
        frame.set(Button::HeavyKick, phase == 5);
        frame
    }

    /// Hit-confirms: once an attack has touched the opponent, continue the chain and finish with a
    /// special (or a super when the meter is there). Specials are kept for hits; a blocked string
    /// usually stops at the normals.
    fn combo_frame(
        &self,
        me: &FighterState,
        opponent: &FighterState,
        tick: i32,
        toward: Direction,
        rng: &mut SeededRNG,
    ) -> Option<InputFrame> {
        if !me.attack_contact || !FighterStateMachine::is_attack_state(me.kind) {
            return None;
        }
        let skill = ((self.profile.input_accuracy_permille - 400) * 3 / 2).clamp(100, 900);
        let confident = (rng.next_bounded(1000) as i32) < skill;
        let on_hit = opponent.kind == FighterStateKind::Hitstun;
        let risky = rng.next_bounded(4) == 0;
        let heavy = if rng.next_bounded(2) == 0 { Button::HeavyPunch } else { Button::HeavyKick };
        let (motion, button) = Self::pick_special(rng);
        if !confident {
            return Some(InputFrame::default());
        }
        let press = |button: Button| {
            let mut frame = InputFrame::default();
            frame.set(button, tick % 2 == 0);
            frame
        };
        Some(match me.active_move_id.rsplit('_').next() {
            Some("lp") if me.active_move_id.contains("norm") => press(Button::LightKick),
            Some("lk") if me.active_move_id.contains("norm") => press(heavy),
            _ if !on_hit && !risky => InputFrame::default(),
            _ if me.meter >= MatchRules::SUPER_METER_COST => Self::super_frame(tick % 7, toward),
            _ => Self::special_frame(motion, button, tick % 4, toward),
        })
    }

    /// Guards when an attack or projectile is on its way and the block roll for this stretch passes.
    fn guard_frame(
        &self,
        slot: PlayerSlot,
        snapshot: &GameSnapshot,
        distance_px: i32,
        toward: Direction,
        rng: &mut SeededRNG,
    ) -> Option<InputFrame> {
        let me = &snapshot.fighters[slot.index()];
        let opponent = &snapshot.fighters[slot.opponent().index()];
        let roll = rng.next_bounded(1000) as i32;
        let low = rng.next_bounded(3) == 0;
        let in_blockstun = matches!(
            me.kind,
            FighterStateKind::BlockstunStand | FighterStateKind::BlockstunCrouch
        );
        if !in_blockstun && !FighterStateMachine::can_start_move(me.kind) {
            return None;
        }
        let strike_coming = distance_px < Self::MID_PX
            && matches!(
                opponent.kind,
                FighterStateKind::AttackStartup | FighterStateKind::AttackActive
            )
            && opponent.state_tick >= self.profile.reaction_delay_ticks / 3;
        let projectile_coming = snapshot.projectiles.iter().any(|p| {
            let gap = p.position.x.raw - me.position.x.raw;
            p.active
                && p.owner != slot
                && gap.signum() != p.velocity.x.raw.signum()
                && gap.abs() < 90 * Fixed::SCALE
        });
        let threatened = in_blockstun || strike_coming || projectile_coming;
        if !threatened || roll >= self.profile.block_rate_permille {
            return None;
        }
        let back = Self::opposite(toward);
        Some(InputFrame::new(if low { Self::down_and(back) } else { back }, 0))
    }

    fn apply_input_accuracy(&self, frame: &mut InputFrame, rng: &mut SeededRNG) {
        if frame.buttons == 0 {
            return;
        }
        let miss = 1000 - self.profile.input_accuracy_permille;
        if miss <= 0 {
            return;
        }
        if (rng.next_bounded(1000) as i32) < miss {
            frame.buttons = 0;
        } else if (rng.next_bounded(1000) as i32) < miss / 2 {
            let alt = Button::from_raw(rng.next_bounded(4) as u8).unwrap_or(Button::LightPunch);
            frame.buttons = 0;
            frame.set(alt, true);
        }
    }

    fn toward_opponent(slot: PlayerSlot, snapshot: &GameSnapshot) -> Direction {
        let me = snapshot.fighters[slot.index()].position.x.raw;
        let opponent = snapshot.fighters[slot.opponent().index()].position.x.raw;
        if me < opponent { Direction::Right } else { Direction::Left }
    }

    const fn opposite(dir: Direction) -> Direction {
        match dir {
            Direction::Right => Direction::Left,
            _ => Direction::Right,
        }
    }

    const fn jump_component(dir: Direction) -> Direction {
        match dir {
            Direction::Right => Direction::UpRight,
            Direction::Left => Direction::UpLeft,
            _ => Direction::Up,
        }
    }

    const fn down_and(dir: Direction) -> Direction {
        match dir {
            Direction::Right => Direction::DownRight,
            Direction::Left => Direction::DownLeft,
            _ => Direction::Down,
        }
    }
}

impl AIController for CPUAIController {
    fn inputs(&self, slot: PlayerSlot, snapshot: &GameSnapshot, rng: &mut SeededRNG) -> InputFrame {
        if snapshot.fighters.len() < 2 {
            return InputFrame::default();
        }
        // One decision per period; six ticks is the shortest that fits a super motion.
        let period = self.profile.reaction_delay_ticks.max(6);
        let epoch = snapshot.tick / period;
        let phase = snapshot.tick % period;
        let mut epoch_rng = SeededRNG::new(
            self.profile.decision_seed
                ^ ((i64::from(epoch) as u64).wrapping_mul(0x85EB_CA6B))
                ^ (u64::from(slot as u8) << 48),
        );
        let me = &snapshot.fighters[slot.index()];
        let opponent = &snapshot.fighters[slot.opponent().index()];
        let toward = Self::toward_opponent(slot, snapshot);
        let distance_px =
            (me.position.x.raw - opponent.position.x.raw).abs() / Fixed::SCALE;

        // Draws happen in a fixed order, so every roll holds for the whole period.
        let combo = self.combo_frame(me, opponent, snapshot.tick, toward, &mut epoch_rng.clone());
        let guard = self.guard_frame(slot, snapshot, distance_px, toward, &mut epoch_rng.clone());
        let falling_in = me.kind == FighterStateKind::Airborne
            && me.velocity.y.raw > 0
            && distance_px < Self::CLOSE_PX;

        let mut frame = if let Some(frame) = combo.or(guard) {
            frame
        } else if falling_in {
            Self::frame_for_intent(
                Intent::Attack(Button::HeavyKick),
                snapshot.tick,
                toward,
                &mut epoch_rng,
            )
        } else {
            let intent = self.pick_intent(distance_px, &mut epoch_rng);
            Self::frame_for_intent(intent, phase, toward, &mut epoch_rng)
        };
        self.apply_input_accuracy(&mut frame, rng);
        frame
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AIMatchResult {
    pub seed: u64,
    pub ticks_simulated: i32,
    pub final_state_hash: u64,
    pub p1_health: i32,
    pub p2_health: i32,
    pub p1_rounds_won: i32,
    pub p2_rounds_won: i32,
    pub winner: Option<PlayerSlot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FightSimBatchConfig {
    pub batch_seed: u64,
    pub match_count: i32,
    pub ticks_per_match: i32,
    pub p1_difficulty: Difficulty,
    pub p2_difficulty: Difficulty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FightSimBatchReport {
    pub schema_version: i32,
    pub config: FightSimBatchConfig,
    pub matches: Vec<AIMatchResult>,
    pub p1_wins: i32,
    pub p2_wins: i32,
    pub draws: i32,
}

impl FightSimBatchReport {
    pub const SCHEMA_VERSION: i32 = 1;

    pub fn new(config: FightSimBatchConfig, matches: Vec<AIMatchResult>) -> Self {
        let mut p1_wins: i32 = 0;
        let mut p2_wins: i32 = 0;
        let mut draws: i32 = 0;
        for m in &matches {
            match m.winner {
                Some(PlayerSlot::P1) => p1_wins = p1_wins.wrapping_add(1),
                Some(PlayerSlot::P2) => p2_wins = p2_wins.wrapping_add(1),
                None => draws = draws.wrapping_add(1),
            }
        }
        Self {
            schema_version: Self::SCHEMA_VERSION,
            config,
            matches,
            p1_wins,
            p2_wins,
            draws,
        }
    }
}

pub struct AIMatchDriver;

impl AIMatchDriver {
    pub fn run_match(
        match_seed: u64,
        p1: DifficultyProfile,
        p2: DifficultyProfile,
        tick_limit: i32,
    ) -> (GameSnapshot, AIMatchResult) {
        let ai1 = CPUAIController::new(p1);
        let ai2 = CPUAIController::new(p2);
        let mut sim = Simulation::default();
        let mut snap = SimulationBootstrap::greybox_match(match_seed);
        let mut ticks: i32 = 0;
        let limit = if tick_limit > 0 {
            tick_limit
        } else {
            MatchRules::ROUND_TICK_LIMIT
        };
        while ticks < limit && !snap.rules.match_over {
            let mut rng = snap.rng;
            let frames = [
                ai1.inputs(PlayerSlot::P1, &snap, &mut rng),
                ai2.inputs(PlayerSlot::P2, &snap, &mut rng),
            ];
            snap.rng = rng;
            sim.step(&frames, &mut snap);
            ticks = ticks.wrapping_add(1);
        }
        let winner = if snap.rules.winner.is_some() {
            snap.rules.winner
        } else {
            let h1 = snap.fighters[0].health;
            let h2 = snap.fighters[1].health;
            if h1 > h2 {
                Some(PlayerSlot::P1)
            } else if h2 > h1 {
                Some(PlayerSlot::P2)
            } else {
                None
            }
        };
        let result = AIMatchResult {
            seed: match_seed,
            ticks_simulated: ticks,
            final_state_hash: snap.state_hash(),
            p1_health: snap.fighters[0].health,
            p2_health: snap.fighters[1].health,
            p1_rounds_won: snap.rules.p1_rounds_won,
            p2_rounds_won: snap.rules.p2_rounds_won,
            winner,
        };
        (snap, result)
    }

    pub fn run_batch(config: FightSimBatchConfig) -> FightSimBatchReport {
        let mut results = Vec::with_capacity(config.match_count.max(0) as usize);
        for i in 0..config.match_count {
            let match_seed = config
                .batch_seed
                .wrapping_add((i as u64).wrapping_mul(0xD1E2_3F45_6789_ABCD));
            let p1 = DifficultyProfile::seeded(config.p1_difficulty, match_seed ^ 0x1111);
            let p2 = DifficultyProfile::seeded(config.p2_difficulty, match_seed ^ 0x2222);
            let (_, res) = Self::run_match(match_seed, p1, p2, config.ticks_per_match);
            results.push(res);
        }
        FightSimBatchReport::new(config, results)
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RosterMatchError {
    #[error("seed range {0}...{1} is empty")]
    SeedRange(u64, u64),
    #[error("tick limit {0} must be positive")]
    TickLimit(i32),
    #[error("{0}")]
    LoadFailed(String),
    #[error("{0}")]
    CommandFailed(String),
    #[error("invalid state at seed {seed}: {detail}")]
    InvariantViolated { seed: u64, detail: String },
}

pub struct RosterCommandTable;

impl RosterCommandTable {
    pub fn commands(
        fighter_ids: &[&str],
        repo_root: &Path,
    ) -> Result<Vec<MoveCommand>, RosterMatchError> {
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        for &id in fighter_ids {
            if !seen.insert(id) {
                continue;
            }
            let dir = ContentPaths::fighter_directory(id, repo_root);
            let file_json = FighterLoader::load_fighter_json(&dir)
                .map_err(|e| RosterMatchError::CommandFailed(format!("could not read commands for {id}: {e}")))?;
            rows.extend(Self::commands_from_moves(&file_json.id, &file_json.moves)?);
        }
        Ok(rows)
    }

    pub fn commands_from_moves(
        fighter_id: &str,
        moves: &[MoveJSON],
    ) -> Result<Vec<MoveCommand>, RosterMatchError> {
        let mut rows = Vec::new();
        for m in moves {
            let motion = Self::motion_pattern(m)?;
            let masks = Self::button_masks(m)?;
            for mask in masks {
                rows.push(MoveCommand {
                    fighter_id: fighter_id.to_string(),
                    move_id: m.id.clone(),
                    motion,
                    buttons: mask,
                });
            }
        }
        Ok(rows)
    }

    fn motion_pattern(m: &MoveJSON) -> Result<Option<MotionPattern>, RosterMatchError> {
        if m.input.stance.as_deref() == Some("throw") {
            return Ok(None);
        }
        let Some(raw) = m.input.motion.as_deref() else {
            return Ok(None);
        };
        match raw {
            "236" => Ok(Some(MotionPattern::Qcf236)),
            "214" => Ok(Some(MotionPattern::Qcb214)),
            "623" => Ok(Some(MotionPattern::Dp623)),
            "236236" => Ok(Some(MotionPattern::Super236236)),
            _ => Err(RosterMatchError::CommandFailed(format!(
                "{} has unknown motion {raw}",
                m.id
            ))),
        }
    }

    fn button_masks(m: &MoveJSON) -> Result<Vec<u8>, RosterMatchError> {
        if m.input.stance.as_deref() == Some("throw") {
            return Ok(vec![
                MoveCommandTable::bit(Button::LightPunch)
                    | MoveCommandTable::bit(Button::LightKick),
            ]);
        }
        let Some(button) = m.input.button.as_deref() else {
            return Ok(Vec::new());
        };
        match button {
            "LP" => Ok(vec![MoveCommandTable::bit(Button::LightPunch)]),
            "HP" => Ok(vec![MoveCommandTable::bit(Button::HeavyPunch)]),
            "LK" => Ok(vec![MoveCommandTable::bit(Button::LightKick)]),
            "HK" => Ok(vec![MoveCommandTable::bit(Button::HeavyKick)]),
            "P" => Ok(vec![
                MoveCommandTable::bit(Button::LightPunch),
                MoveCommandTable::bit(Button::HeavyPunch),
            ]),
            "K" => Ok(vec![
                MoveCommandTable::bit(Button::LightKick),
                MoveCommandTable::bit(Button::HeavyKick),
            ]),
            "LP+LK" => Ok(vec![
                MoveCommandTable::bit(Button::LightPunch)
                    | MoveCommandTable::bit(Button::LightKick),
            ]),
            _ => Err(RosterMatchError::CommandFailed(format!(
                "{} has unknown button {button}",
                m.id
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterMatchConfig {
    pub p1_fighter_id: String,
    pub p2_fighter_id: String,
    pub stage_id: String,
    pub seed_start: u64,
    pub seed_end: u64,
    pub p1_difficulty: Difficulty,
    pub p2_difficulty: Difficulty,
    pub tick_limit: i32,
}

impl RosterMatchConfig {
    pub const DEFAULT_TICK_LIMIT: i32 = MatchRules::ROUND_TICK_LIMIT * MatchRules::MAX_ROUNDS * 2;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterSimMatch {
    pub seed: u64,
    pub ticks_simulated: i32,
    pub final_state_hash: u64,
    pub match_completed: bool,
    pub winner: Option<String>,
    pub p1_health: i32,
    pub p2_health: i32,
    pub p1_rounds_won: i32,
    pub p2_rounds_won: i32,
    pub p1_throws: i32,
    pub p2_throws: i32,
    pub engagement_distance_raw_sum: i64,
    pub engagement_samples: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterSimReport {
    pub schema_version: i32,
    #[serde(rename = "p1FighterID")]
    pub p1_fighter_id: String,
    #[serde(rename = "p2FighterID")]
    pub p2_fighter_id: String,
    #[serde(rename = "stageID")]
    pub stage_id: String,
    pub p1_difficulty: String,
    pub p2_difficulty: String,
    pub seed_start: u64,
    pub seed_end: u64,
    pub tick_limit: i32,
    pub matches: Vec<RosterSimMatch>,
    pub p1_wins: i32,
    pub p2_wins: i32,
    pub draws: i32,
    pub p1_throw_count: i32,
    pub p2_throw_count: i32,
    pub engagement_distance_raw_sum: i64,
    pub engagement_samples: i32,
}

impl RosterSimReport {
    pub const SCHEMA_VERSION: i32 = 1;

    pub fn new(config: &RosterMatchConfig, matches: Vec<RosterSimMatch>) -> Self {
        let mut p1_wins: i32 = 0;
        let mut p2_wins: i32 = 0;
        let mut draws: i32 = 0;
        let mut p1_throws: i32 = 0;
        let mut p2_throws: i32 = 0;
        let mut raw_sum: i64 = 0;
        let mut samples: i32 = 0;
        for m in &matches {
            match m.winner.as_deref() {
                Some("p1") => p1_wins = p1_wins.wrapping_add(1),
                Some("p2") => p2_wins = p2_wins.wrapping_add(1),
                _ => draws = draws.wrapping_add(1),
            }
            p1_throws = p1_throws.wrapping_add(m.p1_throws);
            p2_throws = p2_throws.wrapping_add(m.p2_throws);
            raw_sum += m.engagement_distance_raw_sum;
            samples = samples.wrapping_add(m.engagement_samples);
        }
        Self {
            schema_version: Self::SCHEMA_VERSION,
            p1_fighter_id: config.p1_fighter_id.clone(),
            p2_fighter_id: config.p2_fighter_id.clone(),
            stage_id: config.stage_id.clone(),
            p1_difficulty: config.p1_difficulty.as_str().to_string(),
            p2_difficulty: config.p2_difficulty.as_str().to_string(),
            seed_start: config.seed_start,
            seed_end: config.seed_end,
            tick_limit: config.tick_limit,
            matches,
            p1_wins,
            p2_wins,
            draws,
            p1_throw_count: p1_throws,
            p2_throw_count: p2_throws,
            engagement_distance_raw_sum: raw_sum,
            engagement_samples: samples,
        }
    }

    pub fn mean_engagement_distance_px(&self) -> f64 {
        if self.engagement_samples <= 0 {
            return 0.0;
        }
        (self.engagement_distance_raw_sum as f64)
            / (self.engagement_samples as f64)
            / (Fixed::SCALE as f64)
    }
}

struct LoadedStack {
    p1: FighterDef,
    p2: FighterDef,
    commands: Vec<MoveCommand>,
    play_left_px: i32,
    play_right_px: i32,
}

/// Per-tick sanity checks for a roster match. Read-only: running them never changes a simulation.
pub struct SnapshotInvariants;

impl SnapshotInvariants {
    /// Bodies are kept inside the walls on every unfrozen tick, so an anchor never leaves the stage.
    pub const STAGE_SLACK_PX: i32 = 0;
    pub const MAX_ALTITUDE_PX: i32 = 400;

    pub fn check(
        snapshot: &GameSnapshot,
        defs: [&FighterDef; 2],
        play_left_px: i32,
        play_right_px: i32,
    ) -> Result<(), String> {
        let tick = snapshot.tick;
        if snapshot.fighters.len() != 2 {
            return Err(format!("tick {tick}: {} fighters", snapshot.fighters.len()));
        }
        let min_x = (play_left_px - Self::STAGE_SLACK_PX) * Fixed::SCALE;
        let max_x = (play_right_px + Self::STAGE_SLACK_PX) * Fixed::SCALE;
        for (f, def) in snapshot.fighters.iter().zip(defs) {
            let fail = |what: String| Err(format!("tick {tick}: {} {what}", def.id));
            if !(min_x..=max_x).contains(&f.position.x.raw) {
                return fail(format!("x out of bounds: {}", f.position.x.raw));
            }
            if !(-Self::MAX_ALTITUDE_PX * Fixed::SCALE..=0).contains(&f.position.y.raw) {
                return fail(format!("y out of bounds: {}", f.position.y.raw));
            }
            if f.health > def.health {
                return fail(format!("health {} above cap {}", f.health, def.health));
            }
            if !(0..=MatchRules::METER_CAP).contains(&f.meter) {
                return fail(format!("meter out of range: {}", f.meter));
            }
            if f.armor_remaining < 0 || f.state_tick < 0 {
                return fail("negative armor or state tick".to_string());
            }
            if FighterStateMachine::is_attack_state(f.kind)
                && !def.moves.iter().any(|m| m.id == f.active_move_id)
            {
                return fail(format!("attacking with unknown move '{}'", f.active_move_id));
            }
        }
        if let Some(p) = snapshot
            .projectiles
            .iter()
            .find(|p| p.active && p.lifetime_ticks <= 0)
        {
            return Err(format!("tick {tick}: expired projectile {} still active", p.id));
        }
        Ok(())
    }
}

pub struct RosterMatchDriver;

impl RosterMatchDriver {
    pub fn run(
        config: &RosterMatchConfig,
        repo_root: &Path,
    ) -> Result<RosterSimReport, RosterMatchError> {
        Self::run_inner(config, repo_root, false)
    }

    /// Same matches and report as [`Self::run`], but fails on the first tick that breaks a
    /// [`SnapshotInvariants`] rule.
    pub fn run_checked(
        config: &RosterMatchConfig,
        repo_root: &Path,
    ) -> Result<RosterSimReport, RosterMatchError> {
        Self::run_inner(config, repo_root, true)
    }

    fn run_inner(
        config: &RosterMatchConfig,
        repo_root: &Path,
        checked: bool,
    ) -> Result<RosterSimReport, RosterMatchError> {
        if config.seed_end < config.seed_start {
            return Err(RosterMatchError::SeedRange(
                config.seed_start,
                config.seed_end,
            ));
        }
        if config.tick_limit <= 0 {
            return Err(RosterMatchError::TickLimit(config.tick_limit));
        }
        let loaded = Self::load_stack(config, repo_root)?;
        let count = (config.seed_end - config.seed_start + 1) as usize;
        let mut matches = Vec::with_capacity(count);
        let mut seed = config.seed_start;
        while seed <= config.seed_end {
            matches.push(Self::run_one(seed, config, &loaded, checked)?);
            if seed == u64::MAX {
                break;
            }
            seed += 1;
        }
        Ok(RosterSimReport::new(config, matches))
    }

    fn load_stack(
        config: &RosterMatchConfig,
        repo_root: &Path,
    ) -> Result<LoadedStack, RosterMatchError> {
        let p1_dir = ContentPaths::fighter_directory(&config.p1_fighter_id, repo_root);
        let p2_dir = ContentPaths::fighter_directory(&config.p2_fighter_id, repo_root);
        let p1 = FighterLoader::load_fighter(&p1_dir)
            .map_err(|e| RosterMatchError::LoadFailed(e.to_string()))?;
        let p2 = FighterLoader::load_fighter(&p2_dir)
            .map_err(|e| RosterMatchError::LoadFailed(e.to_string()))?;
        if p1.id != config.p1_fighter_id || p2.id != config.p2_fighter_id {
            return Err(RosterMatchError::LoadFailed(format!(
                "fighter id mismatch: {}, {}",
                p1.id, p2.id
            )));
        }
        let (play_left_px, play_right_px) =
            StageBoundsLoader::play_bounds(&config.stage_id, repo_root)
                .map_err(|e| RosterMatchError::LoadFailed(e.to_string()))?;
        let commands = RosterCommandTable::commands(&[&p1.id, &p2.id], repo_root)?;
        Ok(LoadedStack {
            p1,
            p2,
            commands,
            play_left_px,
            play_right_px,
        })
    }

    fn make_simulation(loaded: &LoadedStack) -> Simulation {
        let mut definitions = BTreeMap::new();
        definitions.insert(loaded.p1.id.clone(), loaded.p1.clone());
        definitions.insert(loaded.p2.id.clone(), loaded.p2.clone());
        let defs = vec![loaded.p1.clone(), loaded.p2.clone()];
        let context =
            CollisionMatchContext::new(defs.clone(), loaded.play_left_px, loaded.play_right_px);
        Simulation::new(
            Box::new(MotionParser::new(MoveCommandTable::new(
                loaded.commands.clone(),
            ))),
            Box::new(FighterStepper::new(definitions)),
            Box::new(CollisionResolver::new(context)),
            Box::new(MatchDirector::new(
                MatchMoveMetadataResolver::from_fighter_defs(&defs),
            )),
        )
    }

    fn initial_snapshot(seed: u64, loaded: &LoadedStack) -> GameSnapshot {
        let mut snap = SimulationBootstrap::greybox_match(seed);
        snap.fighter_ids = vec![loaded.p1.id.clone(), loaded.p2.id.clone()];
        snap.fighter_start_health = vec![loaded.p1.health, loaded.p2.health];
        snap.fighters[0].health = loaded.p1.health;
        snap.fighters[1].health = loaded.p2.health;
        snap
    }

    fn run_one(
        seed: u64,
        config: &RosterMatchConfig,
        loaded: &LoadedStack,
        checked: bool,
    ) -> Result<RosterSimMatch, RosterMatchError> {
        let profile1 = DifficultyProfile::seeded(config.p1_difficulty, seed ^ 0x1111);
        let profile2 = DifficultyProfile::seeded(config.p2_difficulty, seed ^ 0x2222);
        let ai1 = CPUAIController::new(profile1);
        let ai2 = CPUAIController::new(profile2);
        let mut sim = Self::make_simulation(loaded);
        let mut snap = Self::initial_snapshot(seed, loaded);
        let mut ticks: i32 = 0;
        let mut p1_throws: i32 = 0;
        let mut p2_throws: i32 = 0;
        let mut distance_raw_sum: i64 = 0;
        let mut distance_samples: i32 = 0;

        while ticks < config.tick_limit && !snap.rules.match_over {
            Self::sample_distance(&snap, &mut distance_raw_sum, &mut distance_samples);
            let mut rng = snap.rng;
            let frames = [
                ai1.inputs(PlayerSlot::P1, &snap, &mut rng),
                ai2.inputs(PlayerSlot::P2, &snap, &mut rng),
            ];
            snap.rng = rng;
            sim.step(&frames, &mut snap);
            if checked {
                SnapshotInvariants::check(
                    &snap,
                    [&loaded.p1, &loaded.p2],
                    loaded.play_left_px,
                    loaded.play_right_px,
                )
                .map_err(|detail| RosterMatchError::InvariantViolated { seed, detail })?;
            }
            for event in &snap.events {
                if event.kind == GameEventKind::ThrowHit {
                    match event.attacker {
                        PlayerSlot::P1 => p1_throws = p1_throws.wrapping_add(1),
                        PlayerSlot::P2 => p2_throws = p2_throws.wrapping_add(1),
                    }
                }
            }
            ticks = ticks.wrapping_add(1);
        }

        let winner = Self::decided_winner(&snap).map(|s| match s {
            PlayerSlot::P1 => "p1".to_string(),
            PlayerSlot::P2 => "p2".to_string(),
        });
        Ok(RosterSimMatch {
            seed,
            ticks_simulated: ticks,
            final_state_hash: snap.state_hash(),
            match_completed: snap.rules.match_over,
            winner,
            p1_health: snap.fighters[0].health,
            p2_health: snap.fighters[1].health,
            p1_rounds_won: snap.rules.p1_rounds_won,
            p2_rounds_won: snap.rules.p2_rounds_won,
            p1_throws,
            p2_throws,
            engagement_distance_raw_sum: distance_raw_sum,
            engagement_samples: distance_samples,
        })
    }

    fn sample_distance(snap: &GameSnapshot, raw_sum: &mut i64, samples: &mut i32) {
        if snap.fighters.len() < 2
            || snap.rules.round_over
            || snap.rules.match_over
            || snap.fighters[0].health <= 0
            || snap.fighters[1].health <= 0
        {
            return;
        }
        let dx = i64::from(snap.fighters[0].position.x.raw)
            - i64::from(snap.fighters[1].position.x.raw);
        *raw_sum += dx.abs();
        *samples = samples.wrapping_add(1);
    }

    fn decided_winner(snap: &GameSnapshot) -> Option<PlayerSlot> {
        if snap.rules.winner.is_some() {
            return snap.rules.winner;
        }
        if snap.fighters.len() < 2 {
            return None;
        }
        let h1 = snap.fighters[0].health;
        let h2 = snap.fighters[1].health;
        if h1 > h2 {
            Some(PlayerSlot::P1)
        } else if h2 > h1 {
            Some(PlayerSlot::P2)
        } else {
            None
        }
    }
}
