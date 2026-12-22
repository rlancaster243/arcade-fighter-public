use std::collections::BTreeMap;

use crate::contracts::{
    FighterDef, FighterState, FighterStateKind, FighterStepping, Fixed, GameEvent, GameEventKind,
    GameSnapshot, Hitbox, MatchRules, MoveDef, MoveFrameBoxes, MoveInputKind, PlayerSlot,
    Projectile, ProjectileSpawn, Vec2,
};

pub struct FighterConstants;

impl FighterConstants {
    pub const GROUND_Y: i32 = 0;
    pub const JUMP_STARTUP_TICKS: i32 = 4;
    pub const LANDING_TICKS: i32 = 3;
    pub const THROW_TECH_WINDOW_TICKS: i32 = 7;
    pub const THROW_RANGE_RAW: i32 = 48 * Fixed::SCALE;
    pub const NORMAL_RECOVERY_CANCEL_FRAMES: i32 = 2;
    pub const DEFAULT_GETUP_TICKS: i32 = 11;
    pub const DEFAULT_KNOCKDOWN_TICKS: i32 = 21;
    pub const BUILTIN_JUMP_COMMAND: &'static str = "__jump__";
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FighterRuntimeSlot {
    pub armor_hits_remaining: i32,
    pub queued_move_id: String,
    pub jump_queued: bool,
    pub executing_move_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackPhase {
    Startup,
    Active,
    Recovery,
}

pub struct MovePhaseMath;

impl MovePhaseMath {
    pub const fn attack_phase(state_tick: i32, move_def: &MoveDef) -> Option<AttackPhase> {
        if state_tick < 0 {
            return None;
        }
        if state_tick < move_def.startup {
            return Some(AttackPhase::Startup);
        }
        let active_end = move_def.startup + move_def.active;
        if state_tick < active_end {
            return Some(AttackPhase::Active);
        }
        let recovery_end = active_end + move_def.recovery;
        if state_tick < recovery_end {
            return Some(AttackPhase::Recovery);
        }
        None
    }

    pub const fn attack_kind(phase: AttackPhase) -> FighterStateKind {
        match phase {
            AttackPhase::Startup => FighterStateKind::AttackStartup,
            AttackPhase::Active => FighterStateKind::AttackActive,
            AttackPhase::Recovery => FighterStateKind::AttackRecovery,
        }
    }

    pub const fn total_frames(move_def: &MoveDef) -> i32 {
        move_def.startup + move_def.active + move_def.recovery
    }

    pub fn frame_boxes(move_def: &MoveDef, state_tick: i32) -> MoveFrameBoxes {
        let Some(phase) = Self::attack_phase(state_tick, move_def) else {
            return MoveFrameBoxes::default();
        };
        let index = match phase {
            AttackPhase::Startup => {
                return MoveFrameBoxes {
                    hurt: move_def.frames.hurt.clone(),
                    ..Default::default()
                };
            }
            AttackPhase::Active => state_tick - move_def.startup,
            AttackPhase::Recovery => state_tick - move_def.startup - move_def.active,
        };

        let pick = |boxes: &[Hitbox], idx: i32| -> Vec<Hitbox> {
            if boxes.is_empty() {
                return Vec::new();
            }
            let i = idx.clamp(0, (boxes.len() - 1) as i32) as usize;
            vec![boxes[i]]
        };

        MoveFrameBoxes {
            hit: pick(&move_def.frames.hit, index),
            hurt: pick(&move_def.frames.hurt, index),
            push: pick(&move_def.frames.push, index),
            throw_boxes: pick(&move_def.frames.throw_boxes, index),
        }
    }

    pub fn is_invulnerable_frame(boxes: &MoveFrameBoxes) -> bool {
        if boxes.hurt.is_empty() {
            return true;
        }
        boxes.hurt.iter().all(|b| b.w <= 0 || b.h <= 0)
    }

    pub const fn armor_hits(move_def: &MoveDef) -> i32 {
        move_def.armor_hits
    }
}

pub struct FighterStateMachine;

impl FighterStateMachine {
    pub const fn can_start_move(kind: FighterStateKind) -> bool {
        matches!(
            kind,
            FighterStateKind::Idle
                | FighterStateKind::WalkForward
                | FighterStateKind::WalkBack
                | FighterStateKind::Crouch
        )
    }

    pub const fn can_cancel_from_recovery(kind: FighterStateKind) -> bool {
        matches!(kind, FighterStateKind::AttackRecovery)
    }

    pub const fn is_grounded(kind: FighterStateKind) -> bool {
        !matches!(kind, FighterStateKind::Airborne | FighterStateKind::JumpStartup)
    }

    pub const fn is_attack_state(kind: FighterStateKind) -> bool {
        matches!(
            kind,
            FighterStateKind::AttackStartup
                | FighterStateKind::AttackActive
                | FighterStateKind::AttackRecovery
        )
    }

    pub const fn is_hitstun_like(kind: FighterStateKind) -> bool {
        matches!(
            kind,
            FighterStateKind::Hitstun
                | FighterStateKind::BlockstunStand
                | FighterStateKind::BlockstunCrouch
                | FighterStateKind::Knockdown
                | FighterStateKind::BeingThrown
        )
    }

    pub fn apply_walk_velocity(fighter: &mut FighterState, walk_forward: i32, walk_back: i32) {
        match fighter.kind {
            FighterStateKind::WalkForward => {
                let raw = if fighter.facing_right {
                    walk_forward
                } else {
                    -walk_forward
                };
                fighter.velocity = Vec2::new(Fixed::new(raw), Fixed::ZERO);
            }
            FighterStateKind::WalkBack => {
                let raw = if fighter.facing_right {
                    -walk_back
                } else {
                    walk_back
                };
                fighter.velocity = Vec2::new(Fixed::new(raw), Fixed::ZERO);
            }
            _ => {
                if Self::is_grounded(fighter.kind) {
                    fighter.velocity = Vec2::new(Fixed::ZERO, fighter.velocity.y);
                }
            }
        }
    }

    pub fn integrate_position(fighter: &mut FighterState, gravity: i32) {
        let vx = fighter.velocity.x.raw;
        let mut vy = fighter.velocity.y.raw;

        let aloft = fighter.position.y.raw < FighterConstants::GROUND_Y
            && !Self::is_attack_state(fighter.kind);
        if !Self::is_grounded(fighter.kind) || aloft {
            vy = vy.wrapping_add(gravity);
            fighter.velocity.y = Fixed::new(vy);
        }

        fighter.position = Vec2::new(
            Fixed::new(fighter.position.x.raw.wrapping_add(vx)),
            Fixed::new(fighter.position.y.raw.wrapping_add(vy)),
        );

        if fighter.position.y.raw > FighterConstants::GROUND_Y {
            fighter.position.y = Fixed::new(FighterConstants::GROUND_Y);
            fighter.velocity.y = Fixed::ZERO;
            if fighter.kind == FighterStateKind::Airborne {
                fighter.kind = FighterStateKind::Landing;
                fighter.timer = 0;
                fighter.state_tick = 0;
            }
        }
    }

    pub fn begin_attack(
        fighter: &mut FighterState,
        move_id: &str,
        runtime: &mut FighterRuntimeSlot,
        move_def: &MoveDef,
    ) {
        fighter.kind = FighterStateKind::AttackStartup;
        fighter.active_move_id = move_id.to_string();
        fighter.executing_move_id = move_id.to_string();
        fighter.state_tick = 0;
        fighter.timer = 0;
        runtime.executing_move_id = move_id.to_string();
        runtime.armor_hits_remaining = MovePhaseMath::armor_hits(move_def);
        runtime.queued_move_id.clear();
        fighter.attack_contact = false;
        fighter.strike_spent = false;
        fighter.armor_remaining = move_def.armor_hits;
    }

    pub fn apply_move_velocity(fighter: &mut FighterState, move_def: &MoveDef) {
        let index = fighter.state_tick;
        if index < 0 || (index as usize) >= move_def.velocities.len() {
            return;
        }
        let sample = move_def.velocities[index as usize];
        let sign: i32 = if fighter.facing_right { 1 } else { -1 };
        fighter.velocity = Vec2::new(
            Fixed::new(sample.x.wrapping_mul(sign)),
            Fixed::new(sample.y),
        );
    }

    pub fn advance_attack(
        fighter: &mut FighterState,
        runtime: &mut FighterRuntimeSlot,
        move_def: &MoveDef,
    ) {
        fighter.state_tick = fighter.state_tick.wrapping_add(1);
        let Some(phase) = MovePhaseMath::attack_phase(fighter.state_tick, move_def) else {
            fighter.kind = Self::recovered_kind(fighter);
            fighter.active_move_id.clear();
            fighter.executing_move_id.clear();
            fighter.state_tick = 0;
            fighter.timer = 0;
            fighter.attack_contact = false;
            fighter.strike_spent = false;
            fighter.armor_remaining = 0;
            runtime.executing_move_id.clear();
            runtime.armor_hits_remaining = 0;
            return;
        };
        fighter.kind = MovePhaseMath::attack_kind(phase);
    }

    pub fn advance_jump(fighter: &mut FighterState, jump_velocity_y: i32) {
        match fighter.kind {
            FighterStateKind::JumpStartup => {
                fighter.timer = fighter.timer.wrapping_add(1);
                if fighter.timer >= FighterConstants::JUMP_STARTUP_TICKS {
                    fighter.kind = FighterStateKind::Airborne;
                    fighter.velocity.y = Fixed::new(jump_velocity_y);
                    fighter.timer = 0;
                }
            }
            FighterStateKind::Landing => {
                fighter.timer = fighter.timer.wrapping_add(1);
                if fighter.timer >= FighterConstants::LANDING_TICKS {
                    fighter.kind = FighterStateKind::Idle;
                    fighter.timer = 0;
                    fighter.state_tick = 0;
                }
            }
            _ => {}
        }
    }

    pub const fn recovered_kind(fighter: &FighterState) -> FighterStateKind {
        if fighter.position.y.raw < FighterConstants::GROUND_Y {
            FighterStateKind::Airborne
        } else {
            FighterStateKind::Idle
        }
    }

    pub fn advance_timer_states(fighter: &mut FighterState) {
        match fighter.kind {
            FighterStateKind::Hitstun
            | FighterStateKind::BlockstunStand
            | FighterStateKind::BlockstunCrouch
            | FighterStateKind::Knockdown
            | FighterStateKind::BeingThrown
            | FighterStateKind::Getup => {
                if fighter.timer <= 0 {
                    fighter.kind = Self::recovered_kind(fighter);
                    fighter.timer = 0;
                    fighter.active_move_id.clear();
                    return;
                }
                fighter.timer = fighter.timer.wrapping_sub(1);
                if fighter.timer == 0 {
                    if fighter.kind == FighterStateKind::Knockdown
                        && fighter.position.y.raw < FighterConstants::GROUND_Y
                    {
                        fighter.timer = 1;
                    } else if fighter.kind == FighterStateKind::Knockdown {
                        fighter.kind = FighterStateKind::Getup;
                        fighter.timer = FighterConstants::DEFAULT_GETUP_TICKS;
                    } else {
                        fighter.kind = Self::recovered_kind(fighter);
                        fighter.active_move_id.clear();
                    }
                }
            }
            FighterStateKind::Throwing => {
                fighter.timer = fighter.timer.wrapping_sub(1);
                if fighter.timer <= 0 {
                    fighter.kind = Self::recovered_kind(fighter);
                    fighter.active_move_id.clear();
                }
            }
            _ => {}
        }
    }
}

pub struct ProjectileLogic;

impl ProjectileLogic {
    pub fn spawn_id(snapshot: &GameSnapshot) -> u32 {
        let mut max_id: u32 = 0;
        for p in &snapshot.projectiles {
            if p.active && p.id > max_id {
                max_id = p.id;
            }
        }
        max_id.wrapping_add(1)
    }

    pub fn move_spawns_projectile(move_def: &MoveDef, state_tick: i32) -> bool {
        let Some(projectile) = move_def.projectile else {
            return false;
        };
        if MovePhaseMath::attack_phase(state_tick, move_def) != Some(AttackPhase::Active) {
            return false;
        }
        let active_index = state_tick - move_def.startup;
        active_index >= 0 && active_index < projectile.spawn_count
    }

    pub fn active_count(owner: PlayerSlot, snapshot: &GameSnapshot) -> i32 {
        let mut count: i32 = 0;
        for p in &snapshot.projectiles {
            if p.active && p.owner == owner {
                count = count.wrapping_add(1);
            }
        }
        count
    }

    pub fn make_projectile(
        id: u32,
        owner: PlayerSlot,
        facing_right: bool,
        spawn: ProjectileSpawn,
        position: Vec2,
    ) -> Projectile {
        let speed = Fixed::new(if facing_right { spawn.speed } else { -spawn.speed });
        Projectile {
            id,
            owner,
            position,
            velocity: Vec2::new(speed, Fixed::ZERO),
            hitbox: spawn.hitbox,
            damage: spawn.damage,
            lifetime_ticks: spawn.lifetime,
            active: true,
            hits_airborne: spawn.hits_airborne,
        }
    }

    pub fn step_projectiles(projectiles: &mut Vec<Projectile>) {
        for p in projectiles.iter_mut() {
            if !p.active {
                continue;
            }
            let v = p.velocity;
            p.position = Vec2::new(
                Fixed::new(p.position.x.raw.wrapping_add(v.x.raw)),
                Fixed::new(p.position.y.raw.wrapping_add(v.y.raw)),
            );
            p.lifetime_ticks = p.lifetime_ticks.wrapping_sub(1);
            if p.lifetime_ticks <= 0 {
                p.active = false;
            }
        }
        projectiles.retain(|p| p.active);
    }
}

pub struct ThrowLogic;

impl ThrowLogic {
    pub fn horizontal_distance(a: &FighterState, b: &FighterState) -> i32 {
        let dx = a.position.x.raw - b.position.x.raw;
        if dx < 0 { -dx } else { dx }
    }

    pub fn can_connect_throw(
        attacker: &FighterState,
        defender: &FighterState,
        move_def: &MoveDef,
    ) -> bool {
        if move_def.input_kind != MoveInputKind::ThrowMove {
            return false;
        }
        if Self::horizontal_distance(attacker, defender) > FighterConstants::THROW_RANGE_RAW {
            return false;
        }
        if FighterStateMachine::is_hitstun_like(defender.kind) {
            return false;
        }
        if defender.kind == FighterStateKind::BeingThrown {
            return false;
        }
        defender.position.y.raw >= FighterConstants::GROUND_Y
    }

    pub fn begin_throw_states(
        attacker: &mut FighterState,
        defender: &mut FighterState,
        move_def: &MoveDef,
    ) {
        attacker.kind = FighterStateKind::Throwing;
        attacker.timer = move_def.recovery + 2;
        attacker.active_move_id = move_def.id.clone();

        defender.kind = FighterStateKind::BeingThrown;
        defender.timer = move_def.hitstun;
        defender.active_move_id = move_def.id.clone();
        defender.velocity = Vec2::ZERO;
    }

    pub fn tech_throw(defender: &mut FighterState, attacker: &mut FighterState) {
        defender.kind = FighterStateMachine::recovered_kind(defender);
        defender.timer = 0;
        defender.active_move_id.clear();
        attacker.kind = FighterStateKind::AttackRecovery;
        attacker.timer = 0;
    }
}

/// Frame-data executor and fighter state machine.
/// Uses `BTreeMap` so fallback lookup order is deterministic.
#[derive(Debug, Clone, Default)]
pub struct FighterStepper {
    pub definitions: BTreeMap<String, FighterDef>,
    runtime: Vec<FighterRuntimeSlot>,
}

impl FighterStepper {
    pub fn new(definitions: BTreeMap<String, FighterDef>) -> Self {
        Self {
            definitions,
            runtime: Vec::new(),
        }
    }

    pub fn register_definition(&mut self, def: FighterDef) {
        self.definitions.insert(def.id.clone(), def);
    }

    fn lookup_def(&self, def_id: &str) -> Option<&FighterDef> {
        self.definitions
            .get(def_id)
            .or_else(|| self.definitions.values().next())
    }

    pub fn is_invulnerable(&self, fighter: &FighterState, def_id: &str) -> bool {
        let Some(def) = self.lookup_def(def_id) else {
            return false;
        };
        if !FighterStateMachine::is_attack_state(fighter.kind) {
            return false;
        }
        let Some(move_def) = def.moves.iter().find(|m| m.id == fighter.active_move_id) else {
            return false;
        };
        if move_def.invulnerable_frames.contains(&fighter.state_tick) {
            return true;
        }
        let boxes = MovePhaseMath::frame_boxes(move_def, fighter.state_tick);
        MovePhaseMath::is_invulnerable_frame(&boxes)
    }

    pub fn armor_hits_remaining(&self, slot: PlayerSlot) -> i32 {
        self.runtime
            .get(slot.index())
            .map_or(0, |r| r.armor_hits_remaining)
    }

    pub fn consume_armor_hit(&mut self, slot: PlayerSlot, snapshot: &mut GameSnapshot) -> bool {
        let idx = slot.index();
        if idx >= snapshot.fighters.len() || snapshot.fighters[idx].armor_remaining <= 0 {
            return false;
        }
        snapshot.fighters[idx].armor_remaining =
            snapshot.fighters[idx].armor_remaining.wrapping_sub(1);
        if let Some(rt) = self.runtime.get_mut(idx) {
            rt.armor_hits_remaining = snapshot.fighters[idx].armor_remaining;
        }
        true
    }

    fn ensure_runtime(&mut self, count: usize) {
        if self.runtime.len() < count {
            self.runtime.resize_with(count, FighterRuntimeSlot::default);
        }
    }

    fn step_one_fighter(
        fighter: &mut FighterState,
        runtime: &mut FighterRuntimeSlot,
        def: &FighterDef,
        slot: PlayerSlot,
        snapshot: &mut GameSnapshot,
    ) {
        runtime.executing_move_id = fighter.executing_move_id.clone();
        runtime.armor_hits_remaining = fighter.armor_remaining;
        Self::capture_queued_commands(fighter, runtime);

        let mut started_this_step = false;
        if FighterStateMachine::can_start_move(fighter.kind) {
            started_this_step = Self::try_start_queued(fighter, runtime, def);
        }

        if runtime.jump_queued
            && FighterStateMachine::is_grounded(fighter.kind)
            && FighterStateMachine::can_start_move(fighter.kind)
        {
            fighter.kind = FighterStateKind::JumpStartup;
            fighter.timer = 0;
            runtime.jump_queued = false;
        }

        if FighterStateMachine::is_attack_state(fighter.kind) {
            if let Some(move_def) = def.moves.iter().find(|m| m.id == fighter.active_move_id) {
                if !Self::try_cancel(fighter, runtime, def, move_def) {
                    if !started_this_step {
                        let was_active = fighter.kind == FighterStateKind::AttackActive;
                        let connected = fighter.attack_contact;
                        let move_id = fighter.active_move_id.clone();
                        FighterStateMachine::advance_attack(fighter, runtime, move_def);
                        if was_active
                            && fighter.kind != FighterStateKind::AttackActive
                            && !connected
                            && move_def.active > 0
                        {
                            snapshot.events.push(GameEvent {
                                kind: GameEventKind::Whiff,
                                tick: snapshot.tick,
                                attacker: slot,
                                defender: slot.opponent(),
                                move_id,
                                damage: 0,
                            });
                        }
                    }
                    if FighterStateMachine::is_attack_state(fighter.kind) {
                        Self::maybe_spawn_projectile(fighter, move_def, slot, snapshot);
                    }
                }
            }
        }

        FighterStateMachine::advance_jump(fighter, def.jump_velocity_y);
        FighterStateMachine::advance_timer_states(fighter);
        FighterStateMachine::apply_walk_velocity(fighter, def.walk_forward, def.walk_back);
        if FighterStateMachine::is_attack_state(fighter.kind) {
            if let Some(move_def) = def.moves.iter().find(|m| m.id == fighter.active_move_id) {
                if !move_def.velocities.is_empty() {
                    FighterStateMachine::apply_move_velocity(fighter, move_def);
                }
            }
        }
        FighterStateMachine::integrate_position(fighter, def.gravity);
    }

    fn capture_queued_commands(fighter: &mut FighterState, runtime: &mut FighterRuntimeSlot) {
        if fighter.active_move_id == FighterConstants::BUILTIN_JUMP_COMMAND {
            runtime.jump_queued = true;
            if !FighterStateMachine::is_attack_state(fighter.kind) {
                fighter.active_move_id.clear();
            }
            return;
        }

        if fighter.active_move_id.is_empty() {
            return;
        }

        if FighterStateMachine::is_attack_state(fighter.kind) {
            let executing = runtime.executing_move_id.clone();
            if !executing.is_empty() && fighter.active_move_id != executing {
                runtime.queued_move_id = fighter.active_move_id.clone();
            }
            fighter.active_move_id = executing;
            return;
        }

        runtime.queued_move_id = std::mem::take(&mut fighter.active_move_id);
    }

    fn try_start_queued(
        fighter: &mut FighterState,
        runtime: &mut FighterRuntimeSlot,
        def: &FighterDef,
    ) -> bool {
        if runtime.queued_move_id.is_empty() {
            return false;
        }
        let move_id = runtime.queued_move_id.clone();
        let Some(move_def) = def.moves.iter().find(|m| m.id == move_id) else {
            runtime.queued_move_id.clear();
            return false;
        };
        if move_def.input_kind == MoveInputKind::SuperMove
            && fighter.meter < MatchRules::SUPER_METER_COST
        {
            runtime.queued_move_id.clear();
            return false;
        }
        runtime.queued_move_id.clear();
        FighterStateMachine::begin_attack(fighter, &move_id, runtime, move_def);
        if move_def.input_kind == MoveInputKind::SuperMove {
            fighter.meter = fighter.meter.wrapping_sub(MatchRules::SUPER_METER_COST);
        }
        true
    }

    fn try_cancel(
        fighter: &mut FighterState,
        runtime: &mut FighterRuntimeSlot,
        def: &FighterDef,
        move_def: &MoveDef,
    ) -> bool {
        if fighter.kind != FighterStateKind::AttackRecovery {
            return false;
        }
        if fighter.position.y.raw < FighterConstants::GROUND_Y {
            return false;
        }
        if runtime.queued_move_id.is_empty() {
            return false;
        }
        let frames_into_recovery = fighter.state_tick - move_def.startup - move_def.active;
        if frames_into_recovery < move_def.recovery - FighterConstants::NORMAL_RECOVERY_CANCEL_FRAMES
        {
            return false;
        }
        let next_id = std::mem::take(&mut runtime.queued_move_id);
        let Some(next_move) = def.moves.iter().find(|m| m.id == next_id) else {
            return false;
        };
        FighterStateMachine::begin_attack(fighter, &next_id, runtime, next_move);
        true
    }

    fn maybe_spawn_projectile(
        fighter: &FighterState,
        move_def: &MoveDef,
        slot: PlayerSlot,
        snapshot: &mut GameSnapshot,
    ) {
        let Some(spawn) = move_def.projectile else {
            return;
        };
        if !ProjectileLogic::move_spawns_projectile(move_def, fighter.state_tick) {
            return;
        }
        let on_screen = ProjectileLogic::active_count(slot, snapshot);
        if on_screen >= spawn.max_on_screen {
            return;
        }
        let id = ProjectileLogic::spawn_id(snapshot);
        let projectile =
            ProjectileLogic::make_projectile(id, slot, fighter.facing_right, spawn, fighter.position);
        snapshot.projectiles.push(projectile);
    }

    fn handle_throw_resolution(&mut self, snapshot: &mut GameSnapshot) {
        if snapshot.fighters.len() < 2 {
            return;
        }
        for attacker_slot in PlayerSlot::ALL {
            let a_idx = attacker_slot.index();
            let mut attacker = snapshot.fighters[a_idx].clone();
            if attacker.kind != FighterStateKind::AttackActive || attacker.strike_spent {
                continue;
            }
            let Some(def_id) = snapshot.fighter_ids.get(a_idx).map(String::as_str) else {
                continue;
            };
            let Some(def) = self.lookup_def(def_id) else {
                continue;
            };
            let Some(move_def) = def
                .moves
                .iter()
                .find(|m| m.id == attacker.active_move_id)
                .cloned()
            else {
                continue;
            };
            if move_def.input_kind != MoveInputKind::ThrowMove {
                continue;
            }

            let defender_idx = if a_idx == 0 { 1 } else { 0 };
            let mut defender = snapshot.fighters[defender_idx].clone();
            let defender_queued = self
                .runtime
                .get(defender_idx)
                .map(|r| r.queued_move_id.as_str())
                .unwrap_or("");

            if move_def.whiffs_vs_airborne && defender.kind == FighterStateKind::Airborne {
                continue;
            }

            if defender.active_move_id == move_def.id || defender_queued == move_def.id {
                if let Some(rt) = self.runtime.get_mut(defender_idx) {
                    rt.queued_move_id.clear();
                }
                ThrowLogic::tech_throw(&mut defender, &mut attacker);
                attacker.attack_contact = true;
                attacker.strike_spent = true;
                snapshot.fighters[a_idx] = attacker;
                snapshot.fighters[defender_idx] = defender;
                continue;
            }

            if !ThrowLogic::can_connect_throw(&attacker, &defender, &move_def) {
                continue;
            }
            ThrowLogic::begin_throw_states(&mut attacker, &mut defender, &move_def);
            attacker.attack_contact = true;
            attacker.strike_spent = true;
            snapshot.fighters[a_idx] = attacker;
            snapshot.fighters[defender_idx] = defender;
            snapshot.events.push(GameEvent {
                kind: GameEventKind::ThrowHit,
                tick: snapshot.tick,
                attacker: attacker_slot,
                defender: if defender_idx == 0 {
                    PlayerSlot::P1
                } else {
                    PlayerSlot::P2
                },
                move_id: move_def.id,
                damage: move_def.damage,
            });
        }
    }
}

impl FighterStepping for FighterStepper {
    fn step_fighters(&mut self, snapshot: &mut GameSnapshot) {
        if snapshot.rules.hitstop_remaining > 0 {
            return;
        }
        self.ensure_runtime(snapshot.fighters.len());
        ProjectileLogic::step_projectiles(&mut snapshot.projectiles);

        for slot in PlayerSlot::ALL {
            let idx = slot.index();
            if idx >= snapshot.fighters.len() {
                continue;
            }
            let def_id = snapshot
                .fighter_ids
                .get(idx)
                .map(String::as_str)
                .unwrap_or("");
            let Some(def) = self.lookup_def(def_id).cloned() else {
                continue;
            };

            let mut fighter = snapshot.fighters[idx].clone();
            let mut slot_runtime = self.runtime[idx].clone();
            Self::step_one_fighter(&mut fighter, &mut slot_runtime, &def, slot, snapshot);
            self.runtime[idx] = slot_runtime;
            snapshot.fighters[idx] = fighter;
        }

        self.handle_throw_resolution(snapshot);
    }
}
