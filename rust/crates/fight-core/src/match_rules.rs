use std::collections::BTreeMap;

use crate::contracts::{
    FighterDef, FighterState, FighterStateKind, Fixed, GameEvent, GameEventKind, GameSnapshot,
    MatchDirecting, MatchRules, MoveInputKind, PlayerSlot, StrikeStrength, Vec2,
};
use crate::fighter::{FighterConstants, FighterStateMachine};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct MatchMoveMetadata {
    pub meter_gain: i32,
    pub hitstop: i32,
    pub is_super: bool,
}

pub struct MoveMetadataKey;

impl MoveMetadataKey {
    pub fn compose(fighter_id: &str, move_id: &str) -> String {
        format!("{fighter_id}::{move_id}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MatchMoveMetadataResolver {
    by_fighter_move: BTreeMap<String, MatchMoveMetadata>,
    flat_fallback: BTreeMap<String, MatchMoveMetadata>,
}

impl MatchMoveMetadataResolver {
    pub fn from_fighter_defs(fighter_defs: &[FighterDef]) -> Self {
        let mut by_fighter_move = BTreeMap::new();
        for def in fighter_defs {
            for m in &def.moves {
                by_fighter_move.insert(
                    MoveMetadataKey::compose(&def.id, &m.id),
                    MatchMoveMetadata {
                        meter_gain: m.meter_gain,
                        hitstop: m.hitstop,
                        is_super: m.input_kind == MoveInputKind::SuperMove,
                    },
                );
            }
        }
        Self {
            by_fighter_move,
            flat_fallback: BTreeMap::new(),
        }
    }

    pub fn from_flat(flat: BTreeMap<String, MatchMoveMetadata>) -> Self {
        Self {
            by_fighter_move: BTreeMap::new(),
            flat_fallback: flat,
        }
    }

    pub fn metadata(
        &self,
        slot: PlayerSlot,
        move_id: &str,
        snapshot: &GameSnapshot,
    ) -> MatchMoveMetadata {
        if move_id.is_empty() {
            return MatchMoveMetadata::default();
        }
        if let Some(fighter_id) = snapshot.fighter_ids.get(slot.index()) {
            let key = MoveMetadataKey::compose(fighter_id, move_id);
            if let Some(&meta) = self.by_fighter_move.get(&key) {
                return meta;
            }
        }
        self.flat_fallback
            .get(move_id)
            .copied()
            .unwrap_or_default()
    }
}

pub struct RosterStartHealth;

impl RosterStartHealth {
    pub fn health(slot: PlayerSlot, snapshot: &GameSnapshot) -> i32 {
        snapshot
            .fighter_start_health
            .get(slot.index())
            .copied()
            .unwrap_or(1000)
    }

    pub fn caps(snapshot: &GameSnapshot) -> (i32, i32) {
        (
            Self::health(PlayerSlot::P1, snapshot),
            Self::health(PlayerSlot::P2, snapshot),
        )
    }
}

/// Freeze length per contact. The collision resolver is the only caller that starts a freeze.
pub struct HitstopRules;

impl HitstopRules {
    pub const BLOCK_MINIMUM: i32 = 4;
    /// A single freeze never runs longer than this, so stacked bonuses cannot stall the match.
    pub const MAXIMUM: i32 = 20;

    /// `base` is the authored hitstop. Blocked hits freeze for three quarters of it; counter-hits
    /// add a bonus that grows with the strength of the blow.
    pub fn ticks(base: i32, strength: StrikeStrength, blocked: bool, counter_hit: bool) -> i32 {
        if base <= 0 {
            return 0;
        }
        if blocked {
            return (base * 3 / 4).max(Self::BLOCK_MINIMUM);
        }
        let bonus = match (counter_hit, strength) {
            (false, _) => 0,
            (true, StrikeStrength::Light) => 2,
            (true, StrikeStrength::Medium) => 3,
            (true, _) => 5,
        };
        (base + bonus).min(Self::MAXIMUM)
    }

    /// A contact event means the freeze was set this very tick, so it must not start counting yet.
    pub fn contact_this_tick(snapshot: &GameSnapshot) -> bool {
        snapshot.events.iter().any(|e| {
            matches!(
                e.kind,
                GameEventKind::Hit
                    | GameEventKind::Block
                    | GameEventKind::Chip
                    | GameEventKind::ThrowHit
                    | GameEventKind::ArmorAbsorb
            )
        })
    }
}

pub struct MeterRules;

impl MeterRules {
    pub fn clamp(value: &mut i32) {
        *value = (*value).clamp(0, MatchRules::METER_CAP);
    }

    pub fn add(amount: i32, meter: &mut i32) {
        if amount <= 0 {
            return;
        }
        *meter = meter.wrapping_add(amount);
        Self::clamp(meter);
    }

    pub fn spend(amount: i32, meter: &mut i32) -> bool {
        if amount <= 0 || *meter < amount {
            return false;
        }
        *meter = meter.wrapping_sub(amount);
        true
    }

    pub fn apply_events(snapshot: &mut GameSnapshot, metadata: &MatchMoveMetadataResolver) {
        if snapshot.fighters.len() < 2 {
            return;
        }
        let events = snapshot.events.clone();
        for event in &events {
            let meta = metadata.metadata(event.attacker, &event.move_id, snapshot);
            let attacker_idx = event.attacker.index();
            let defender_idx = event.defender.index();
            if attacker_idx >= snapshot.fighters.len() || defender_idx >= snapshot.fighters.len() {
                continue;
            }
            match event.kind {
                GameEventKind::Hit | GameEventKind::ThrowHit => {
                    Self::add(meta.meter_gain, &mut snapshot.fighters[attacker_idx].meter);
                    let defender_gain = event.damage * 25 / 100;
                    Self::add(defender_gain, &mut snapshot.fighters[defender_idx].meter);
                }
                GameEventKind::Block => {
                    Self::add(
                        meta.meter_gain / 2,
                        &mut snapshot.fighters[attacker_idx].meter,
                    );
                }
                GameEventKind::Chip => {
                    Self::add(
                        meta.meter_gain / 2,
                        &mut snapshot.fighters[attacker_idx].meter,
                    );
                    let defender_gain = event.damage * 25 / 100;
                    Self::add(defender_gain, &mut snapshot.fighters[defender_idx].meter);
                }
                _ => {}
            }
        }
        for f in &mut snapshot.fighters {
            Self::clamp(&mut f.meter);
        }
    }

    pub fn spend_super_on_startup(
        snapshot: &mut GameSnapshot,
        metadata: &MatchMoveMetadataResolver,
    ) {
        for i in 0..snapshot.fighters.len() {
            let fighter = &snapshot.fighters[i];
            if fighter.kind != FighterStateKind::AttackStartup || fighter.state_tick != 0 {
                continue;
            }
            let slot = if i == 0 {
                PlayerSlot::P1
            } else {
                PlayerSlot::P2
            };
            let meta = metadata.metadata(slot, &fighter.active_move_id, snapshot);
            if meta.is_super {
                Self::spend(MatchRules::SUPER_METER_COST, &mut snapshot.fighters[i].meter);
            }
        }
    }
}

pub struct PostMatchSettle;

impl PostMatchSettle {
    pub const MAX_TICKS: i32 = 120;

    pub fn any_aloft(snapshot: &GameSnapshot) -> bool {
        snapshot
            .fighters
            .iter()
            .any(|f| f.position.y.raw < FighterConstants::GROUND_Y)
    }

    pub fn step(snapshot: &mut GameSnapshot, gravities: &[i32]) -> bool {
        for i in 0..snapshot.fighters.len() {
            if snapshot.fighters[i].position.y.raw >= FighterConstants::GROUND_Y {
                continue;
            }
            let has_launch_gravity = snapshot.fighters[i].launch_gravity > 0;
            let gravity = if has_launch_gravity {
                snapshot.fighters[i].launch_gravity
            } else {
                gravities.get(i).copied().unwrap_or(1).max(1)
            };
            let (vy, y) = if has_launch_gravity {
                let next_vy = (i64::from(snapshot.fighters[i].velocity.y.raw)
                    + i64::from(gravity))
                    .clamp(i64::from(i32::MIN), 4096) as i32;
                let candidate_y =
                    i64::from(snapshot.fighters[i].position.y.raw) + i64::from(next_vy);
                if candidate_y < -102_400 {
                    (if next_vy < 0 { 0 } else { next_vy }, -102_400)
                } else {
                    (
                        next_vy,
                        candidate_y.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                    )
                }
            } else {
                let vy = snapshot.fighters[i].velocity.y.raw + gravity;
                let y = snapshot.fighters[i].position.y.raw + vy;
                (vy, y)
            };
            if y >= FighterConstants::GROUND_Y {
                snapshot.fighters[i].position.y = Fixed::new(FighterConstants::GROUND_Y);
                snapshot.fighters[i].velocity = Vec2::ZERO;
                if snapshot.fighters[i].kind == FighterStateKind::Airborne {
                    snapshot.fighters[i].kind = FighterStateKind::Idle;
                }
                FighterStateMachine::clear_launch_state(&mut snapshot.fighters[i]);
            } else {
                snapshot.fighters[i].position.y = Fixed::new(y);
                snapshot.fighters[i].velocity.y = Fixed::new(vy);
            }
        }
        Self::any_aloft(snapshot)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RoundOutcome {
    winner: Option<PlayerSlot>,
    reason: GameEventKind,
}

struct RoundRules;

impl RoundRules {
    fn spawn_fighter(slot: PlayerSlot, start_health: i32) -> FighterState {
        let x_pixels = if slot == PlayerSlot::P1 { -80 } else { 80 };
        FighterState {
            position: Vec2::new(Fixed::from_pixels(x_pixels), Fixed::ZERO),
            facing_right: slot == PlayerSlot::P1,
            health: start_health,
            ..Default::default()
        }
    }

    fn round_winner_if_over(snapshot: &GameSnapshot) -> Option<RoundOutcome> {
        if snapshot.fighters.len() < 2 {
            return None;
        }
        let p1_health = snapshot.fighters[0].health;
        let p2_health = snapshot.fighters[1].health;

        if p1_health <= 0 || p2_health <= 0 {
            let winner = if p1_health <= 0 && p2_health <= 0 {
                None
            } else if p1_health <= 0 {
                Some(PlayerSlot::P2)
            } else {
                Some(PlayerSlot::P1)
            };
            return Some(RoundOutcome {
                winner,
                reason: GameEventKind::RoundEnd,
            });
        }

        if snapshot.rules.round_tick >= MatchRules::ROUND_TICK_LIMIT {
            let winner = if p1_health > p2_health {
                Some(PlayerSlot::P1)
            } else if p2_health > p1_health {
                Some(PlayerSlot::P2)
            } else {
                None
            };
            return Some(RoundOutcome {
                winner,
                reason: GameEventKind::TimeOver,
            });
        }

        None
    }

    fn mark_ko_states(snapshot: &mut GameSnapshot) {
        if snapshot.fighters.len() < 2 {
            return;
        }
        if snapshot.fighters[0].health <= 0 {
            snapshot.fighters[0].kind = FighterStateKind::Ko;
            FighterStateMachine::clear_launch_state(&mut snapshot.fighters[0]);
        }
        if snapshot.fighters[1].health <= 0 {
            snapshot.fighters[1].kind = FighterStateKind::Ko;
            FighterStateMachine::clear_launch_state(&mut snapshot.fighters[1]);
        }
    }

    fn apply_round_win_states(snapshot: &mut GameSnapshot, winner: Option<PlayerSlot>) {
        if snapshot.fighters.len() < 2 {
            return;
        }
        match winner {
            Some(PlayerSlot::P1) => {
                snapshot.fighters[0].kind = FighterStateKind::Win;
                snapshot.fighters[1].kind = FighterStateKind::Ko;
                FighterStateMachine::clear_launch_state(&mut snapshot.fighters[0]);
                FighterStateMachine::clear_launch_state(&mut snapshot.fighters[1]);
            }
            Some(PlayerSlot::P2) => {
                snapshot.fighters[1].kind = FighterStateKind::Win;
                snapshot.fighters[0].kind = FighterStateKind::Ko;
                FighterStateMachine::clear_launch_state(&mut snapshot.fighters[0]);
                FighterStateMachine::clear_launch_state(&mut snapshot.fighters[1]);
            }
            None => {}
        }
    }

    fn begin_next_round(snapshot: &mut GameSnapshot) {
        snapshot.rules.round_over = false;
        snapshot.rules.round_tick = 0;
        snapshot.rules.hitstop_remaining = 0;
        snapshot.rules.round_number = snapshot.rules.round_number.wrapping_add(1);
        let p1_hp = RosterStartHealth::health(PlayerSlot::P1, snapshot);
        let p2_hp = RosterStartHealth::health(PlayerSlot::P2, snapshot);
        snapshot.fighters[0] = Self::spawn_fighter(PlayerSlot::P1, p1_hp);
        snapshot.fighters[1] = Self::spawn_fighter(PlayerSlot::P2, p2_hp);
        snapshot.projectiles.clear();
        snapshot.events.push(GameEvent {
            kind: GameEventKind::RoundStart,
            tick: snapshot.tick,
            attacker: PlayerSlot::P1,
            defender: PlayerSlot::P2,
            move_id: String::new(),
            damage: 0,
        });
    }
}

#[derive(Debug, Clone, Default)]
pub struct MatchDirector {
    pub metadata: MatchMoveMetadataResolver,
}

impl MatchDirector {
    pub fn new(metadata: MatchMoveMetadataResolver) -> Self {
        Self { metadata }
    }

    fn finish_round(&mut self, snapshot: &mut GameSnapshot, outcome: RoundOutcome) {
        if snapshot.rules.round_over {
            return;
        }
        for fighter in &mut snapshot.fighters {
            FighterStateMachine::clear_launch_state(fighter);
        }
        snapshot.rules.round_over = true;
        RoundRules::apply_round_win_states(snapshot, outcome.winner);

        if let Some(winner) = outcome.winner {
            match winner {
                PlayerSlot::P1 => {
                    snapshot.rules.p1_rounds_won = snapshot.rules.p1_rounds_won.wrapping_add(1);
                }
                PlayerSlot::P2 => {
                    snapshot.rules.p2_rounds_won = snapshot.rules.p2_rounds_won.wrapping_add(1);
                }
            }
        }

        let end_kind = if outcome.reason == GameEventKind::TimeOver {
            GameEventKind::TimeOver
        } else {
            GameEventKind::RoundEnd
        };
        snapshot.events.push(GameEvent {
            kind: end_kind,
            tick: snapshot.tick,
            attacker: PlayerSlot::P1,
            defender: PlayerSlot::P2,
            move_id: String::new(),
            damage: 0,
        });

        if snapshot.rules.p1_rounds_won >= MatchRules::ROUNDS_TO_WIN {
            snapshot.rules.match_over = true;
            snapshot.rules.winner = Some(PlayerSlot::P1);
            snapshot.events.push(GameEvent {
                kind: GameEventKind::MatchWin,
                tick: snapshot.tick,
                attacker: PlayerSlot::P1,
                defender: PlayerSlot::P2,
                move_id: String::new(),
                damage: 0,
            });
            return;
        }
        if snapshot.rules.p2_rounds_won >= MatchRules::ROUNDS_TO_WIN {
            snapshot.rules.match_over = true;
            snapshot.rules.winner = Some(PlayerSlot::P2);
            snapshot.events.push(GameEvent {
                kind: GameEventKind::MatchWin,
                tick: snapshot.tick,
                attacker: PlayerSlot::P2,
                defender: PlayerSlot::P1,
                move_id: String::new(),
                damage: 0,
            });
            return;
        }

        if snapshot.rules.round_number >= MatchRules::MAX_ROUNDS {
            snapshot.rules.match_over = true;
            if snapshot.rules.p1_rounds_won > snapshot.rules.p2_rounds_won {
                snapshot.rules.winner = Some(PlayerSlot::P1);
                snapshot.events.push(GameEvent {
                    kind: GameEventKind::MatchWin,
                    tick: snapshot.tick,
                    attacker: PlayerSlot::P1,
                    defender: PlayerSlot::P2,
                    move_id: String::new(),
                    damage: 0,
                });
            } else if snapshot.rules.p2_rounds_won > snapshot.rules.p1_rounds_won {
                snapshot.rules.winner = Some(PlayerSlot::P2);
                snapshot.events.push(GameEvent {
                    kind: GameEventKind::MatchWin,
                    tick: snapshot.tick,
                    attacker: PlayerSlot::P2,
                    defender: PlayerSlot::P1,
                    move_id: String::new(),
                    damage: 0,
                });
            } else {
                snapshot.rules.winner = None;
            }
            return;
        }

        RoundRules::begin_next_round(snapshot);
    }
}

impl MatchDirecting for MatchDirector {
    fn apply_rules(&mut self, snapshot: &mut GameSnapshot) {
        if snapshot.fighters.len() < 2 {
            return;
        }

        let frozen_at_start = snapshot.rules.hitstop_remaining > 0;
        if frozen_at_start && !HitstopRules::contact_this_tick(snapshot) {
            snapshot.rules.hitstop_remaining = snapshot.rules.hitstop_remaining.wrapping_sub(1);
        }

        if !snapshot.rules.match_over {
            MeterRules::spend_super_on_startup(snapshot, &self.metadata);
            MeterRules::apply_events(snapshot, &self.metadata);
            RoundRules::mark_ko_states(snapshot);
        }

        if !snapshot.rules.match_over && !frozen_at_start && !snapshot.rules.round_over {
            snapshot.rules.round_tick = snapshot.rules.round_tick.wrapping_add(1);
            if let Some(outcome) = RoundRules::round_winner_if_over(snapshot) {
                self.finish_round(snapshot, outcome);
            }
        }

        snapshot.tick = snapshot.tick.wrapping_add(1);
    }
}
