use std::collections::BTreeMap;

use crate::contracts::{
    FighterDef, FighterState, FighterStateKind, FighterStepping, Fixed, GameEvent, GameEventKind,
    GameSnapshot, GuardLevel, Hitbox, MatchRules, MoveDef, MoveFrameBoxes, MoveInputKind,
    PlayerSlot, Projectile, ProjectileImpact, ProjectileSpawn, SlideProfile, Vec2,
};

pub struct FighterConstants;

impl FighterConstants {
    pub const GROUND_Y: i32 = 0;
    pub const JUMP_STARTUP_TICKS: i32 = 4;
    pub const LANDING_TICKS: i32 = 3;
    pub const DEFAULT_GETUP_TICKS: i32 = 11;
    pub const DEFAULT_KNOCKDOWN_TICKS: i32 = 21;

    /// A button or dash pressed this many ticks (counting its own) before the fighter is free
    /// still comes out on the first free tick. The count holds still during hitstop.
    pub const INPUT_BUFFER_TICKS: i32 = 6;
    /// After contact, an attack can be cancelled during its active frames and this far into recovery.
    pub const CANCEL_RECOVERY_TICKS: i32 = 6;
    /// A grounded normal may still become a throw this early in startup, so LP+LK need not land on
    /// one tick.
    pub const THROW_CHORD_LENIENCY_TICKS: i32 = 2;

    pub const BUILTIN_JUMP_COMMAND: &'static str = "__jump__";
    pub const BUILTIN_JUMP_FORWARD_COMMAND: &'static str = "__jump_forward__";
    pub const BUILTIN_JUMP_BACK_COMMAND: &'static str = "__jump_back__";
    pub const BUILTIN_DASH_FORWARD_COMMAND: &'static str = "__dash_forward__";
    pub const BUILTIN_DASH_BACK_COMMAND: &'static str = "__dash_back__";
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
            ..Default::default()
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

/// Which interaction is querying a fighter's hurtboxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HurtboxQueryKind {
    /// Strikes, projectiles, and diagnostics: `hurtByTick` plus `whiffByRecovery` extras.
    Strike,
    /// Throws: restricted to legacy body selection (active `frames.hurt` -> state -> idle).
    Throw,
}

/// Result of [`HurtboxSelector::select`], separating base regions from whiff-recovery extras.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResolvedHurtboxes {
    /// True when explicit `invulnerable_frames` protects the queried tick.
    pub explicitly_invulnerable: bool,
    /// Base vulnerable boxes (`hurtByTick`, legacy active `frames.hurt`, state, or idle).
    pub base: Vec<Hitbox>,
    /// Extra limb boxes appended from `whiffByRecovery` on whiff recovery.
    pub whiff_extras: Vec<Hitbox>,
}

impl ResolvedHurtboxes {
    pub fn all(&self) -> Vec<Hitbox> {
        let mut out = Vec::with_capacity(self.base.len() + self.whiff_extras.len());
        out.extend_from_slice(&self.base);
        out.extend_from_slice(&self.whiff_extras);
        out
    }

    pub fn is_invulnerable(&self) -> bool {
        self.explicitly_invulnerable
            || (self.base.is_empty() && self.whiff_extras.is_empty())
            || self
                .base
                .iter()
                .chain(self.whiff_extras.iter())
                .all(|b| b.w <= 0 || b.h <= 0)
    }
}

/// Pure hurtbox selector shared by collision resolution, invulnerability checks, and diagnostics.
pub struct HurtboxSelector;

impl HurtboxSelector {
    fn legacy_hurtboxes(
        fighter: &FighterState,
        def: &FighterDef,
        move_def: Option<&MoveDef>,
        tick: i32,
    ) -> Vec<Hitbox> {
        if let Some(m) = move_def {
            if tick >= m.startup && tick < m.startup + m.active {
                let active_idx = (tick - m.startup) as usize;
                if active_idx < m.frames.hurt.len() {
                    return vec![m.frames.hurt[active_idx]];
                }
            }
        }
        if let Some(set) = def.hurtboxes.iter().find(|s| s.state == fighter.kind) {
            return set.boxes.clone();
        }
        def.hurtboxes
            .iter()
            .find(|s| s.state == FighterStateKind::Idle)
            .map(|s| s.boxes.clone())
            .unwrap_or_default()
    }

    /// Selects resolved hurtboxes for `fighter` and `def` at absolute move `tick` and `attack_contact`.
    pub fn select(
        fighter: &FighterState,
        def: &FighterDef,
        tick: i32,
        attack_contact: bool,
        query: HurtboxQueryKind,
    ) -> ResolvedHurtboxes {
        let move_def = if FighterStateMachine::is_attack_state(fighter.kind) {
            def.moves.iter().find(|m| m.id == fighter.active_move_id)
        } else {
            None
        };

        if let Some(m) = move_def {
            if m.invulnerable_frames.contains(&tick) {
                return ResolvedHurtboxes {
                    explicitly_invulnerable: true,
                    base: Vec::new(),
                    whiff_extras: Vec::new(),
                };
            }
        }

        if query == HurtboxQueryKind::Throw {
            return ResolvedHurtboxes {
                explicitly_invulnerable: false,
                base: Self::legacy_hurtboxes(fighter, def, move_def, tick),
                whiff_extras: Vec::new(),
            };
        }

        let Some(m) = move_def else {
            return ResolvedHurtboxes {
                explicitly_invulnerable: false,
                base: Self::legacy_hurtboxes(fighter, def, None, tick),
                whiff_extras: Vec::new(),
            };
        };

        let base = if let Some(by_tick) = m.frames.hurt_by_tick.as_deref() {
            let entry = if tick < 0 {
                None
            } else if (tick as usize) < by_tick.len() {
                by_tick[tick as usize].as_ref()
            } else if FighterStateMachine::is_air_normal(fighter, m) {
                by_tick.last().and_then(Option::as_ref)
            } else {
                None
            };
            match entry {
                Some(boxes) => boxes.clone(),
                None => Self::legacy_hurtboxes(fighter, def, Some(m), tick),
            }
        } else {
            Self::legacy_hurtboxes(fighter, def, Some(m), tick)
        };

        let mut whiff_extras = Vec::new();
        if !attack_contact && fighter.kind == FighterStateKind::AttackRecovery {
            let rec_idx = i64::from(tick) - i64::from(m.startup) - i64::from(m.active);
            if rec_idx >= 0 {
                if let Some(by_rec) = m.frames.whiff_by_recovery.as_deref() {
                    if !by_rec.is_empty() {
                        let idx = if (rec_idx as usize) < by_rec.len() {
                            Some(rec_idx as usize)
                        } else if FighterStateMachine::is_air_normal(fighter, m) {
                            Some(by_rec.len() - 1)
                        } else {
                            None
                        };
                        if let Some(i) = idx {
                            whiff_extras = by_rec[i].clone();
                        }
                    }
                }
            }
        }

        ResolvedHurtboxes {
            explicitly_invulnerable: false,
            base,
            whiff_extras,
        }
    }
}

/// Grounded movement: friction, walk acceleration, pushback slides, dash curves and jump arcs.
/// All values are Q8 px/tick.
pub struct GroundMotion;

impl GroundMotion {
    /// Speeds at or below this snap to rest, so friction always finishes.
    const REST_SPEED: i32 = 64;
    const MIN_SLIDE_STEP: i32 = 128;
    const SLIDE_DIVISOR: i32 = 5;

    pub const DASH_FORWARD_TICKS: i32 = 14;
    pub const DASH_BACK_TICKS: i32 = 16;
    /// A forward dash can be cancelled into an attack from this tick on.
    pub const DASH_ATTACK_TICK: i32 = 4;
    pub const BACKDASH_INVULNERABLE_TICKS: i32 = 6;

    /// Halves the speed every tick, coming to rest within a few ticks at any fighter speed.
    pub const fn friction(speed: i32) -> i32 {
        if speed.abs() <= Self::REST_SPEED { 0 } else { speed / 2 }
    }

    /// Retains `keep_q8 / 256` of `speed` (truncated toward zero), snapping to rest at `REST_SPEED`.
    pub fn friction_with(speed: i32, keep_q8: i32) -> i32 {
        let s = i64::from(speed);
        if s.abs() <= i64::from(Self::REST_SPEED) {
            return 0;
        }
        let next = (s * i64::from(keep_q8)) / 256;
        next.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }

    /// Closes half the gap to `target` every tick.
    pub const fn accelerate(speed: i32, target: i32) -> i32 {
        let gap = target - speed;
        if gap.abs() <= Self::REST_SPEED { target } else { speed + gap / 2 }
    }

    /// Closes `walk_accel_q8 / 256` of the remaining gap to `target`, stepping by at least 1.
    pub fn accelerate_with(speed: i32, target: i32, walk_accel_q8: i32) -> i32 {
        let gap = i64::from(target) - i64::from(speed);
        let abs_gap = gap.abs();
        if abs_gap <= i64::from(Self::REST_SPEED) {
            return target;
        }
        let step = ((abs_gap * i64::from(walk_accel_q8)) / 256).max(1);
        let next = i64::from(speed) + gap.signum() * step;
        next.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }

    /// This tick's share of a pushback slide: fast at first, easing out, exact in total.
    pub fn slide_step(remaining: i32) -> i32 {
        let eased = (remaining / Self::SLIDE_DIVISOR).abs().max(Self::MIN_SLIDE_STEP);
        eased.min(remaining.abs()) * remaining.signum()
    }

    /// This tick's share of a configured exponential pushback slide.
    ///
    /// Uses integer weights `w[0] = 65536`, `w[k + 1] = max(1, floor(w[k] * keep_q8 / 256))`,
    /// spending `sign(r) * min(|r|, ceil(|r| * w[idx] / sum(w[idx..total])))` at `idx = total - left`.
    pub fn configured_slide_step(
        remaining: i32,
        total_ticks: i32,
        ticks_left: i32,
        keep_q8: i32,
    ) -> i32 {
        let r = i64::from(remaining);
        if r == 0 || ticks_left <= 0 {
            return 0;
        }
        let total = total_ticks.max(ticks_left);
        let idx = total - ticks_left;
        let keep = i64::from(keep_q8.max(0));
        let mut w: i64 = 65_536;
        let mut w_idx: i64 = 0;
        let mut sum: i64 = 0;
        for k in 0..total {
            if k == idx {
                w_idx = w;
            }
            if k >= idx {
                sum += w;
            }
            w = ((w * keep) / 256).max(1);
        }
        if sum <= 0 {
            return remaining;
        }
        let abs_r = r.abs();
        let step_abs = ((abs_r * w_idx + sum - 1) / sum).min(abs_r);
        let signed = if r > 0 { step_abs } else { -step_abs };
        signed as i32
    }

    /// Total duration of a dash state for `def`.
    pub fn dash_ticks(kind: FighterStateKind, def: &FighterDef) -> i32 {
        match kind {
            FighterStateKind::DashForward => def.movement.dash_forward_pct.len() as i32,
            FighterStateKind::DashBack => def.movement.dash_back_pct.len() as i32,
            _ => 0,
        }
    }

    /// Facing-relative dash speed; positive is forward.
    pub fn dash_speed(kind: FighterStateKind, tick: i32, def: &FighterDef) -> i32 {
        let (curve, peak): (&[i32], i64) = match kind {
            FighterStateKind::DashForward => {
                (&def.movement.dash_forward_pct, 768 + i64::from(def.walk_forward))
            }
            FighterStateKind::DashBack => {
                (&def.movement.dash_back_pct, -(640 + i64::from(def.walk_back)))
            }
            _ => return 0,
        };
        let percent = usize::try_from(tick).ok().and_then(|t| curve.get(t)).copied().unwrap_or(0);
        let speed = (peak * i64::from(percent)) / 100;
        speed.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }

    /// Facing-relative exact dash velocity samples for ticks `0..dash_ticks`.
    pub fn dash_samples(kind: FighterStateKind, def: &FighterDef) -> Vec<i32> {
        let ticks = Self::dash_ticks(kind, def);
        (0..ticks).map(|tick| Self::dash_speed(kind, tick, def)).collect()
    }

    /// Sum of absolute facing-relative dash samples in raw Q8 units.
    pub fn dash_travel_target(kind: FighterStateKind, def: &FighterDef) -> i64 {
        Self::dash_samples(kind, def)
            .into_iter()
            .map(|sample| i64::from(sample).abs())
            .sum()
    }

    /// This tick's pushback slide step for `fighter`, using either its configured profile or legacy easing.
    pub fn slide_step_for(fighter: &FighterState) -> i32 {
        if fighter.slide_ticks_left > 0 {
            Self::configured_slide_step(
                fighter.pushback_remaining,
                fighter.slide_total_ticks,
                fighter.slide_ticks_left,
                fighter.slide_keep_q8,
            )
        } else {
            Self::slide_step(fighter.pushback_remaining)
        }
    }

    /// Credited root travel along intended world X velocity `v`, discounting slide `s` and clipping `dx`.
    pub fn travel_credit(v: i64, s: i64, dx: i64) -> i64 {
        if v == 0 {
            return 0;
        }
        let d = v.signum();
        let intended = v.saturating_abs();
        let along_dx = d.saturating_mul(dx);
        let without_slide = d.saturating_mul(dx.saturating_sub(s));
        intended.min(along_dx).min(without_slide).max(0)
    }

    /// True when `tick` is an isolated large X jump (`|x| > 8192` raw with zero-X neighbors).
    pub fn is_teleport_sample(move_def: &MoveDef, tick: i32) -> bool {
        let Some(idx) = usize::try_from(tick).ok() else {
            return false;
        };
        let Some(sample) = move_def.velocities.get(idx) else {
            return false;
        };
        if i64::from(sample.x).abs() <= 8192 {
            return false;
        }
        let prev_zero = idx == 0 || move_def.velocities[idx - 1].x == 0;
        let next_zero = move_def
            .velocities
            .get(idx + 1)
            .map_or(true, |next| next.x == 0);
        prev_zero && next_zero
    }

    /// Cumulative absolute authored X over `0..=startup` for a supported unidirectional grounded lunge.
    pub fn lunge_travel_target(move_def: &MoveDef) -> Option<i64> {
        if move_def.input_kind == MoveInputKind::ThrowMove
            || move_def.guard_level == GuardLevel::ThrowAttack
            || move_def.startup < 0
        {
            return None;
        }
        let mut sign: i64 = 0;
        let mut target: i64 = 0;
        for tick in 0..=move_def.startup {
            let idx = tick as usize;
            let Some(sample) = move_def.velocities.get(idx) else {
                continue;
            };
            if sample.y != 0 || Self::is_teleport_sample(move_def, tick) {
                return None;
            }
            let x = i64::from(sample.x);
            if x != 0 {
                let cur_sign = x.signum();
                if sign != 0 && sign != cur_sign {
                    return None;
                }
                sign = cur_sign;
                target = target.checked_add(x.abs())?;
            }
        }
        if target == 0 { None } else { Some(target) }
    }

    fn jump_speed(command: &str, def: &FighterDef) -> i32 {
        match command {
            FighterConstants::BUILTIN_JUMP_FORWARD_COMMAND => def.movement.jump_forward_x,
            FighterConstants::BUILTIN_JUMP_BACK_COMMAND => -def.movement.jump_back_x,
            _ => 0,
        }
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

    pub const fn is_grounded(kind: FighterStateKind) -> bool {
        !matches!(kind, FighterStateKind::Airborne | FighterStateKind::JumpStartup)
    }

    pub const fn is_aloft(fighter: &FighterState) -> bool {
        fighter.position.y.raw < FighterConstants::GROUND_Y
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

    pub const fn is_dash(kind: FighterStateKind) -> bool {
        matches!(kind, FighterStateKind::DashForward | FighterStateKind::DashBack)
    }

    /// States no attack may touch: being thrown or throwing, lying down, getting up, and the first
    /// ticks of a backdash.
    pub const fn is_untouchable(fighter: &FighterState) -> bool {
        match fighter.kind {
            FighterStateKind::Knockdown
            | FighterStateKind::Getup
            | FighterStateKind::Throwing
            | FighterStateKind::BeingThrown
            | FighterStateKind::Ko
            | FighterStateKind::Win => true,
            FighterStateKind::DashBack => {
                fighter.state_tick < GroundMotion::BACKDASH_INVULNERABLE_TICKS
            }
            _ => false,
        }
    }

    /// A normal used during a jump: it keeps the jump's arc and lasts until landing.
    pub fn is_air_normal(fighter: &FighterState, move_def: &MoveDef) -> bool {
        move_def.input_kind == MoveInputKind::Normal
            && Self::is_attack_state(fighter.kind)
            && Self::is_aloft(fighter)
    }

    /// Cancel rules. Only contact (hit, block or armor) opens the window: normals chain upwards in
    /// strength and into specials and supers, specials only into supers.
    pub fn can_cancel(fighter: &FighterState, current: &MoveDef, next: &MoveDef) -> bool {
        if current.input_kind == MoveInputKind::Normal
            && next.input_kind == MoveInputKind::ThrowMove
            && fighter.kind == FighterStateKind::AttackStartup
            && fighter.state_tick < FighterConstants::THROW_CHORD_LENIENCY_TICKS
            && !Self::is_aloft(fighter)
        {
            return true;
        }
        let window_end =
            current.startup + current.active + FighterConstants::CANCEL_RECOVERY_TICKS;
        if !fighter.attack_contact
            || Self::is_aloft(fighter)
            || !(current.startup..window_end).contains(&fighter.state_tick)
        {
            return false;
        }
        match (current.input_kind, next.input_kind) {
            (MoveInputKind::Normal, MoveInputKind::Normal) => next.strength > current.strength,
            (MoveInputKind::Normal, MoveInputKind::Special | MoveInputKind::SuperMove)
            | (MoveInputKind::Special, MoveInputKind::SuperMove) => true,
            _ => false,
        }
    }

    pub fn begin_attack(fighter: &mut FighterState, move_def: &MoveDef) {
        fighter.kind = FighterStateKind::AttackStartup;
        fighter.active_move_id = move_def.id.clone();
        fighter.executing_move_id = move_def.id.clone();
        fighter.state_tick = 0;
        fighter.timer = 0;
        fighter.attack_contact = false;
        fighter.strike_spent = false;
        fighter.armor_remaining = move_def.armor_hits;
    }

    /// Drops everything about the current attack. Being hit, blocking and finishing a move all go
    /// through here, so an interrupted attack can never resume.
    pub fn clear_attack(fighter: &mut FighterState) {
        fighter.active_move_id.clear();
        fighter.executing_move_id.clear();
        fighter.state_tick = 0;
        fighter.timer = 0;
        fighter.attack_contact = false;
        fighter.strike_spent = false;
        fighter.armor_remaining = 0;
    }

    pub fn clear_buffer(fighter: &mut FighterState) {
        fighter.buffered_move_id.clear();
        fighter.buffer_ticks = 0;
    }

    /// Clears any active configured pushback slide profile, returning the fighter to legacy decay.
    pub fn clear_slide_profile(fighter: &mut FighterState) {
        fighter.slide_total_ticks = 0;
        fighter.slide_ticks_left = 0;
        fighter.slide_keep_q8 = 0;
    }

    /// Arms a configured pushback slide profile on `fighter`.
    pub fn set_slide_profile(fighter: &mut FighterState, profile: SlideProfile) {
        fighter.slide_total_ticks = profile.ticks;
        fighter.slide_ticks_left = profile.ticks;
        fighter.slide_keep_q8 = profile.keep_q8;
    }

    /// Resets all launch-reaction runtime fields to their defaults without touching attack state.
    pub fn clear_launch_state(fighter: &mut FighterState) {
        fighter.launch_active = false;
        fighter.juggle_count = 0;
        fighter.launch_gravity = 0;
        fighter.bounce_y = 0;
        fighter.wall_splat_ticks = 0;
        fighter.wall_hold_left = 0;
        fighter.secondary_used = false;
    }

    fn enter(fighter: &mut FighterState, kind: FighterStateKind) {
        fighter.kind = kind;
        fighter.timer = 0;
        fighter.state_tick = 0;
    }

    pub fn advance_attack(fighter: &mut FighterState, move_def: &MoveDef) {
        fighter.state_tick = fighter.state_tick.wrapping_add(1);
        if Self::is_air_normal(fighter, move_def) {
            // Hold the last recovery frame until the feet touch down.
            fighter.state_tick = fighter.state_tick.min(MovePhaseMath::total_frames(move_def) - 1);
        }
        match MovePhaseMath::attack_phase(fighter.state_tick, move_def) {
            Some(phase) => fighter.kind = MovePhaseMath::attack_kind(phase),
            None => {
                fighter.kind = Self::recovered_kind(fighter);
                Self::clear_attack(fighter);
            }
        }
    }

    fn advance_jump(fighter: &mut FighterState, def: &FighterDef) {
        match fighter.kind {
            FighterStateKind::JumpStartup => {
                fighter.timer = fighter.timer.wrapping_add(1);
                if fighter.timer >= FighterConstants::JUMP_STARTUP_TICKS {
                    Self::enter(fighter, FighterStateKind::Airborne);
                    fighter.velocity = Vec2::new(
                        Fixed::new(fighter.momentum_x),
                        Fixed::new(def.jump_velocity_y),
                    );
                    fighter.momentum_x = 0;
                }
            }
            FighterStateKind::Landing => {
                fighter.timer = fighter.timer.wrapping_add(1);
                if fighter.timer >= def.movement.landing_ticks {
                    Self::enter(fighter, FighterStateKind::Idle);
                }
            }
            _ => {}
        }
    }

    fn advance_dash(fighter: &mut FighterState, def: &FighterDef) {
        let total = GroundMotion::dash_ticks(fighter.kind, def);
        if total <= 0 {
            return;
        }
        if fighter.state_tick >= total {
            Self::enter(fighter, FighterStateKind::Idle);
        }
    }

    pub const fn recovered_kind(fighter: &FighterState) -> FighterStateKind {
        if Self::is_aloft(fighter) {
            FighterStateKind::Airborne
        } else {
            FighterStateKind::Idle
        }
    }

    /// Ends a finished blockstun or getup. This happens at the start of a tick, just before the stick
    /// is read, rather than when the timer runs out: hits resolve at the end of a tick, so freeing the
    /// fighter there would leave one tick on which holding back could not block.
    pub fn release_guard(fighter: &mut FighterState) {
        if Self::is_guard_lingering(fighter) {
            fighter.kind = Self::recovered_kind(fighter);
            Self::clear_attack(fighter);
        }
    }

    /// Blockstun or getup that has run out but still protects until the fighter's next input.
    pub const fn is_guard_lingering(fighter: &FighterState) -> bool {
        fighter.timer <= 0
            && matches!(
                fighter.kind,
                FighterStateKind::BlockstunStand
                    | FighterStateKind::BlockstunCrouch
                    | FighterStateKind::Getup
            )
    }

    pub fn advance_timer_states(fighter: &mut FighterState) {
        if fighter.launch_active && fighter.kind == FighterStateKind::Hitstun {
            if fighter.wall_hold_left <= 0 {
                fighter.timer = fighter.timer.saturating_sub(1).max(1);
            }
            return;
        }
        if !matches!(
            fighter.kind,
            FighterStateKind::Hitstun
                | FighterStateKind::BlockstunStand
                | FighterStateKind::BlockstunCrouch
                | FighterStateKind::Knockdown
                | FighterStateKind::BeingThrown
                | FighterStateKind::Getup
                | FighterStateKind::Throwing
        ) {
            return;
        }
        fighter.timer = fighter.timer.wrapping_sub(1);
        if fighter.timer > 0 {
            return;
        }
        match fighter.kind {
            // Still falling: stay down until the floor.
            FighterStateKind::Knockdown if Self::is_aloft(fighter) => fighter.timer = 1,
            FighterStateKind::Knockdown => {
                Self::enter(fighter, FighterStateKind::Getup);
                fighter.timer = FighterConstants::DEFAULT_GETUP_TICKS;
            }
            FighterStateKind::BeingThrown => {
                Self::enter(fighter, FighterStateKind::Knockdown);
                fighter.timer = FighterConstants::DEFAULT_KNOCKDOWN_TICKS;
            }
            FighterStateKind::Hitstun | FighterStateKind::Throwing => {
                fighter.kind = Self::recovered_kind(fighter);
                Self::clear_attack(fighter);
            }
            // Blockstun and getup wait for `release_guard`.
            _ => fighter.timer = 0,
        }
    }

    /// Sets this tick's velocity from the state: walk ramp, dash curve, attack step-in, or friction.
    fn drive(fighter: &mut FighterState, def: &FighterDef, attack: Option<&MoveDef>) {
        let sign = if fighter.facing_right { 1 } else { -1 };
        match fighter.kind {
            FighterStateKind::Airborne => return,
            FighterStateKind::JumpStartup => {
                // `momentum_x` already holds the jump speed; lean into it before leaving the floor.
                fighter.velocity = Vec2::new(Fixed::new(fighter.momentum_x / 2), Fixed::ZERO);
                return;
            }
            FighterStateKind::WalkForward => {
                fighter.momentum_x = GroundMotion::accelerate_with(
                    fighter.momentum_x,
                    sign * def.walk_forward,
                    def.movement.walk_accel_q8,
                );
            }
            FighterStateKind::WalkBack => {
                fighter.momentum_x = GroundMotion::accelerate_with(
                    fighter.momentum_x,
                    -sign * def.walk_back,
                    def.movement.walk_accel_q8,
                );
            }
            FighterStateKind::DashForward | FighterStateKind::DashBack => {
                fighter.momentum_x =
                    sign * GroundMotion::dash_speed(fighter.kind, fighter.state_tick, def);
            }
            FighterStateKind::Idle => {
                fighter.momentum_x =
                    GroundMotion::friction_with(fighter.momentum_x, def.movement.idle_keep_q8);
            }
            FighterStateKind::Crouch => {
                fighter.momentum_x =
                    GroundMotion::friction_with(fighter.momentum_x, def.movement.crouch_keep_q8);
            }
            FighterStateKind::Landing => {
                fighter.momentum_x =
                    GroundMotion::friction_with(fighter.momentum_x, def.movement.landing_keep_q8);
            }
            kind if Self::is_attack_state(kind) => {
                fighter.momentum_x =
                    GroundMotion::friction_with(fighter.momentum_x, def.movement.attack_keep_q8);
            }
            _ => fighter.momentum_x = GroundMotion::friction(fighter.momentum_x),
        }
        fighter.velocity.x = Fixed::new(fighter.momentum_x);

        let Some(move_def) = attack else { return };
        let sample = usize::try_from(fighter.state_tick)
            .ok()
            .and_then(|t| move_def.velocities.get(t));
        let (mut x, y) = sample.map_or((0, 0), |v| (v.x, v.y));
        // A normal plants on impact instead of ploughing through its target.
        if fighter.attack_contact && move_def.input_kind == MoveInputKind::Normal {
            x = x.min(0);
        }
        fighter.velocity = Vec2::new(
            Fixed::new(fighter.momentum_x.wrapping_add(x.wrapping_mul(sign))),
            Fixed::new(y),
        );
    }

    const MAX_WORLD_X_RAW: i64 = 8192 * (Fixed::SCALE as i64);
    const MIN_LAUNCH_Y_RAW: i64 = -400 * (Fixed::SCALE as i64);
    const MAX_LAUNCH_VY_RAW: i64 = 4096;

    fn consume_pushback_slide(fighter: &mut FighterState) -> i32 {
        let step = GroundMotion::slide_step_for(fighter);
        if fighter.slide_ticks_left > 0 {
            fighter.pushback_remaining -= step;
            fighter.slide_ticks_left -= 1;
            if fighter.pushback_remaining == 0 || fighter.slide_ticks_left <= 0 {
                Self::clear_slide_profile(fighter);
            }
            step
        } else {
            fighter.pushback_remaining -= step;
            step
        }
    }

    /// Integrates a launch-owned fighter for one unfrozen tick, bypassing ground drive.
    fn integrate_launch_position(fighter: &mut FighterState) {
        if fighter.wall_hold_left > 0 {
            fighter.velocity = Vec2::ZERO;
            fighter.wall_hold_left -= 1;
            return;
        }

        let vy = (i64::from(fighter.velocity.y.raw) + i64::from(fighter.launch_gravity))
            .min(Self::MAX_LAUNCH_VY_RAW);
        fighter.velocity.y = Fixed::new(vy.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);

        let slide = Self::consume_pushback_slide(fighter);
        let next_x = (i64::from(fighter.position.x.raw)
            + i64::from(fighter.velocity.x.raw)
            + i64::from(slide))
        .clamp(-Self::MAX_WORLD_X_RAW, Self::MAX_WORLD_X_RAW);
        fighter.position.x = Fixed::new(next_x as i32);

        let next_y = i64::from(fighter.position.y.raw) + vy;
        if next_y < Self::MIN_LAUNCH_Y_RAW {
            fighter.position.y = Fixed::new(Self::MIN_LAUNCH_Y_RAW as i32);
            fighter.velocity.y = Fixed::ZERO;
        } else if next_y >= i64::from(FighterConstants::GROUND_Y) {
            fighter.position.y = Fixed::new(FighterConstants::GROUND_Y);
            if fighter.bounce_y < 0 && !fighter.secondary_used {
                fighter.velocity.y = Fixed::new(fighter.bounce_y);
                fighter.velocity.x = Fixed::new((i64::from(fighter.velocity.x.raw) / 2) as i32);
                fighter.secondary_used = true;
                fighter.bounce_y = 0;
            } else {
                fighter.velocity = Vec2::ZERO;
                fighter.momentum_x = 0;
                Self::clear_launch_state(fighter);
            }
        } else {
            fighter.position.y = Fixed::new(next_y as i32);
        }
    }

    /// Moves the fighter one tick. `free_fall` is false while an attack authors its own height.
    fn integrate_position(fighter: &mut FighterState, gravity: i32, free_fall: bool) {
        let falling = free_fall
            && (fighter.kind == FighterStateKind::Airborne || Self::is_aloft(fighter));
        if falling {
            if fighter.launch_gravity > 0 {
                let next_vy = (i64::from(fighter.velocity.y.raw) + i64::from(gravity))
                    .clamp(i64::from(i32::MIN), 4096) as i32;
                fighter.velocity.y = Fixed::new(next_vy);
            } else {
                fighter.velocity.y = Fixed::new(fighter.velocity.y.raw.wrapping_add(gravity));
            }
        }
        let slide = Self::consume_pushback_slide(fighter);

        let next_x = fighter
            .position
            .x
            .raw
            .wrapping_add(fighter.velocity.x.raw)
            .wrapping_add(slide);
        let next_y = if falling && fighter.launch_gravity > 0 {
            let candidate_y =
                i64::from(fighter.position.y.raw) + i64::from(fighter.velocity.y.raw);
            if candidate_y < -102_400 {
                if fighter.velocity.y.raw < 0 {
                    fighter.velocity.y = Fixed::ZERO;
                }
                -102_400
            } else {
                candidate_y.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
            }
        } else {
            fighter.position.y.raw.wrapping_add(fighter.velocity.y.raw)
        };

        fighter.position = Vec2::new(Fixed::new(next_x), Fixed::new(next_y));

        if fighter.position.y.raw >= FighterConstants::GROUND_Y {
            fighter.position.y = Fixed::new(FighterConstants::GROUND_Y);
            fighter.velocity.y = Fixed::ZERO;
            let jumped = fighter.kind == FighterStateKind::Airborne
                || Self::is_attack_state(fighter.kind);
            if falling && jumped {
                fighter.momentum_x = fighter.velocity.x.raw;
                Self::clear_attack(fighter);
                Self::enter(fighter, FighterStateKind::Landing);
            }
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
        impact: ProjectileImpact,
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
            impact,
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
    pub const BREAK_TICKS: i32 = 12;
    pub const BREAK_PUSHBACK_PX: i32 = 28;

    /// Puts both fighters into the throw. Damage and pushback are the caller's job.
    pub fn begin_throw_states(
        attacker: &mut FighterState,
        defender: &mut FighterState,
        move_def: &MoveDef,
    ) {
        attacker.kind = FighterStateKind::Throwing;
        attacker.state_tick = 0;
        attacker.timer = move_def.hitstun + 6;

        FighterStateMachine::clear_attack(defender);
        FighterStateMachine::clear_buffer(defender);
        FighterStateMachine::clear_launch_state(defender);
        defender.kind = FighterStateKind::BeingThrown;
        defender.timer = move_def.hitstun;
        defender.velocity = Vec2::ZERO;
        defender.momentum_x = 0;
    }

    /// Every grab except the normal throw is a command grab.
    pub fn is_command_grab(move_def: &MoveDef) -> bool {
        move_def.guard_level == GuardLevel::ThrowAttack
            && move_def.input_kind != MoveInputKind::ThrowMove
    }

    /// A normal throw that meets another normal throw is broken, even one still starting up. Command
    /// grabs only break against a command grab landing on the same tick, which the resolver decides.
    pub fn breaks(move_def: &MoveDef, defender: &FighterState, defender_def: &FighterDef) -> bool {
        move_def.input_kind == MoveInputKind::ThrowMove
            && matches!(
                defender.kind,
                FighterStateKind::AttackStartup | FighterStateKind::AttackActive
            )
            && defender_def.moves.iter().any(|m| {
                m.id == defender.active_move_id && m.input_kind == MoveInputKind::ThrowMove
            })
    }

    /// Both fighters shove off each other. `away` is the sign of the direction to slide.
    pub fn break_throw(fighter: &mut FighterState, away: i32) {
        FighterStateMachine::clear_attack(fighter);
        FighterStateMachine::clear_buffer(fighter);
        FighterStateMachine::clear_launch_state(fighter);
        fighter.kind = FighterStateKind::BlockstunStand;
        fighter.timer = Self::BREAK_TICKS;
        fighter.velocity = Vec2::ZERO;
        fighter.momentum_x = 0;
        fighter.pushback_remaining = away * Self::BREAK_PUSHBACK_PX * Fixed::SCALE;
        FighterStateMachine::clear_slide_profile(fighter);
    }
}

/// Frame-data executor and fighter state machine. It holds no state of its own: everything a
/// fighter is doing or has queued lives in `FighterState`, and therefore in the state hash.
/// Uses `BTreeMap` so fallback lookup order is deterministic.
#[derive(Debug, Clone, Default)]
pub struct FighterStepper {
    pub definitions: BTreeMap<String, FighterDef>,
}

impl FighterStepper {
    pub fn new(definitions: BTreeMap<String, FighterDef>) -> Self {
        Self { definitions }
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
        if Self::current_move(fighter, def).is_none() {
            return false;
        }
        HurtboxSelector::select(
            fighter,
            def,
            fighter.state_tick,
            fighter.attack_contact,
            HurtboxQueryKind::Strike,
        )
        .is_invulnerable()
    }

    fn current_move<'a>(fighter: &FighterState, def: &'a FighterDef) -> Option<&'a MoveDef> {
        if !FighterStateMachine::is_attack_state(fighter.kind) {
            return None;
        }
        def.moves.iter().find(|m| m.id == fighter.active_move_id)
    }

    fn step_one_fighter(
        fighter: &mut FighterState,
        def: &FighterDef,
        slot: PlayerSlot,
        snapshot: &mut GameSnapshot,
    ) {
        if !matches!(
            fighter.kind,
            FighterStateKind::Hitstun | FighterStateKind::BeingThrown | FighterStateKind::Knockdown
        ) {
            fighter.combo_count = 0;
        }

        FighterStateMachine::release_guard(fighter);

        // The parser issues a jump by naming it as the active move of a free fighter.
        let jump = if FighterStateMachine::can_start_move(fighter.kind) {
            std::mem::take(&mut fighter.active_move_id)
        } else {
            String::new()
        };

        let started = Self::try_buffered_command(fighter, def);
        if !started {
            if !jump.is_empty() {
                let sign = if fighter.facing_right { 1 } else { -1 };
                FighterStateMachine::enter(fighter, FighterStateKind::JumpStartup);
                fighter.momentum_x = sign * GroundMotion::jump_speed(&jump, def);
            } else if FighterStateMachine::is_attack_state(fighter.kind) {
                Self::advance_attack(fighter, def, slot, snapshot);
            } else {
                fighter.state_tick = fighter.state_tick.wrapping_add(1).max(0);
            }
        }

        let attack = Self::current_move(fighter, def);
        if let Some(move_def) = attack {
            Self::maybe_spawn_projectile(fighter, move_def, slot, snapshot);
        }

        FighterStateMachine::advance_jump(fighter, def);
        FighterStateMachine::advance_dash(fighter, def);
        FighterStateMachine::advance_timer_states(fighter);

        if !fighter.launch_active
            && (fighter.juggle_count != 0 || fighter.launch_gravity != 0 || fighter.secondary_used)
        {
            let free = FighterStateMachine::can_start_move(fighter.kind)
                || matches!(
                    fighter.kind,
                    FighterStateKind::Airborne
                        | FighterStateKind::JumpStartup
                        | FighterStateKind::Landing
                        | FighterStateKind::Ko
                        | FighterStateKind::Win
                        | FighterStateKind::BeingThrown
                )
                || FighterStateMachine::is_attack_state(fighter.kind);
            if free {
                FighterStateMachine::clear_launch_state(fighter);
            }
        }

        let was_aloft_before_integration = FighterStateMachine::is_aloft(fighter);
        if fighter.launch_active {
            FighterStateMachine::integrate_launch_position(fighter);
        } else {
            let air_normal = attack.is_some_and(|m| FighterStateMachine::is_air_normal(fighter, m));
            if !air_normal {
                FighterStateMachine::drive(fighter, def, attack);
            }
            FighterStateMachine::integrate_position(
                fighter,
                if fighter.launch_gravity > 0 { fighter.launch_gravity } else { def.gravity },
                attack.is_none() || air_normal,
            );
        }

        if !fighter.launch_active
            && fighter.position.y.raw >= FighterConstants::GROUND_Y
            && fighter.kind == FighterStateKind::Knockdown
        {
            FighterStateMachine::clear_launch_state(fighter);
        }
        if !fighter.launch_active
            && was_aloft_before_integration
            && fighter.position.y.raw >= FighterConstants::GROUND_Y
        {
            FighterStateMachine::clear_launch_state(fighter);
        }

        if fighter.buffer_ticks > 0 {
            fighter.buffer_ticks -= 1;
        }
        if fighter.buffer_ticks == 0 {
            FighterStateMachine::clear_buffer(fighter);
        }
    }

    fn advance_attack(
        fighter: &mut FighterState,
        def: &FighterDef,
        slot: PlayerSlot,
        snapshot: &mut GameSnapshot,
    ) {
        let Some(move_def) = Self::current_move(fighter, def) else {
            return;
        };
        let was_active = fighter.kind == FighterStateKind::AttackActive;
        let connected = fighter.attack_contact;
        FighterStateMachine::advance_attack(fighter, move_def);
        if was_active && fighter.kind != FighterStateKind::AttackActive && !connected {
            snapshot.events.push(GameEvent {
                kind: GameEventKind::Whiff,
                tick: snapshot.tick,
                attacker: slot,
                defender: slot.opponent(),
                move_id: move_def.id.clone(),
                damage: 0,
            });
        }
    }

    /// Runs the buffered command if the fighter is free, or if the current attack can cancel into it.
    /// Returns whether a new state began. A command that cannot come out yet stays buffered.
    fn try_buffered_command(fighter: &mut FighterState, def: &FighterDef) -> bool {
        if fighter.launch_active || fighter.buffered_move_id.is_empty() {
            return false;
        }
        let free = FighterStateMachine::can_start_move(fighter.kind);
        let dash = match fighter.buffered_move_id.as_str() {
            FighterConstants::BUILTIN_DASH_FORWARD_COMMAND => Some(FighterStateKind::DashForward),
            FighterConstants::BUILTIN_DASH_BACK_COMMAND => Some(FighterStateKind::DashBack),
            _ => None,
        };
        if let Some(kind) = dash {
            if free {
                FighterStateMachine::enter(fighter, kind);
                FighterStateMachine::clear_buffer(fighter);
            }
            return free;
        }

        let Some(next) = def.moves.iter().find(|m| m.id == fighter.buffered_move_id) else {
            FighterStateMachine::clear_buffer(fighter);
            return false;
        };
        let allowed = free
            || match fighter.kind {
                FighterStateKind::DashForward => {
                    fighter.state_tick >= GroundMotion::DASH_ATTACK_TICK
                }
                FighterStateKind::Airborne => next.input_kind == MoveInputKind::Normal,
                _ => Self::current_move(fighter, def)
                    .is_some_and(|m| FighterStateMachine::can_cancel(fighter, m, next)),
            };
        if !allowed {
            return false;
        }
        if next.input_kind == MoveInputKind::SuperMove {
            if fighter.meter < MatchRules::SUPER_METER_COST {
                FighterStateMachine::clear_buffer(fighter);
                return false;
            }
            fighter.meter = fighter.meter.wrapping_sub(MatchRules::SUPER_METER_COST);
        }
        FighterStateMachine::begin_attack(fighter, next);
        FighterStateMachine::clear_buffer(fighter);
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
        let impact = ProjectileImpact {
            hitstun: move_def.hitstun,
            blockstun: move_def.blockstun,
            pushback_hit: move_def.pushback_hit,
            pushback_block: move_def.pushback_block,
            hitstop: move_def.hitstop,
            meter_gain: move_def.meter_gain,
            strength: move_def.strength,
        };
        let projectile = ProjectileLogic::make_projectile(
            id,
            slot,
            fighter.facing_right,
            spawn,
            fighter.position,
            impact,
        );
        snapshot.projectiles.push(projectile);
    }

    /// Turns every free, landing or rising fighter towards the opponent. Attacks, jumps, dashes and
    /// stun keep the facing they started with.
    fn face_opponents(snapshot: &mut GameSnapshot) {
        if snapshot.fighters.len() < 2 {
            return;
        }
        let x = [0, 1].map(|i: usize| snapshot.fighters[i].position.x.raw);
        for (i, fighter) in snapshot.fighters.iter_mut().take(2).enumerate() {
            let can_turn = FighterStateMachine::can_start_move(fighter.kind)
                || FighterStateMachine::is_guard_lingering(fighter)
                || matches!(fighter.kind, FighterStateKind::Landing | FighterStateKind::Getup);
            if can_turn && x[i] != x[1 - i] {
                fighter.facing_right = x[i] < x[1 - i];
            }
        }
    }
}

impl FighterStepping for FighterStepper {
    fn step_fighters(&mut self, snapshot: &mut GameSnapshot) {
        if snapshot.rules.hitstop_remaining > 0 {
            return;
        }
        ProjectileLogic::step_projectiles(&mut snapshot.projectiles);

        for slot in PlayerSlot::ALL {
            let idx = slot.index();
            if idx >= snapshot.fighters.len() {
                continue;
            }
            let def_id = snapshot.fighter_ids.get(idx).map_or("", String::as_str);
            let Some(def) = self.lookup_def(def_id) else {
                continue;
            };
            let mut fighter = snapshot.fighters[idx].clone();
            Self::step_one_fighter(&mut fighter, def, slot, snapshot);
            snapshot.fighters[idx] = fighter;
        }

        Self::face_opponents(snapshot);
    }
}
