use crate::contracts::{
    CollisionResolving, FighterDef, FighterState, FighterStateKind, Fixed, GameEvent,
    GameEventKind, GameSnapshot, GuardLevel, Hitbox, MatchRules, MoveDef, MoveInputKind,
    PlayerSlot,
};
use crate::fighter::{FighterConstants, FighterStateMachine};

pub struct StageBounds;

impl StageBounds {
    pub const PLAY_LEFT_PX: i32 = -168;
    pub const PLAY_RIGHT_PX: i32 = 168;
    pub const FLOOR_PX: i32 = 0;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldBox {
    pub left: i32,
    pub right: i32,
    pub bottom: i32,
    pub top: i32,
}

impl WorldBox {
    pub const fn overlaps(&self, other: &WorldBox) -> bool {
        self.left < other.right
            && self.right > other.left
            && self.bottom < other.top
            && self.top > other.bottom
    }
}

pub struct BoxMath;

impl BoxMath {
    pub const SCALE: i32 = Fixed::SCALE;

    pub const fn mirror_x(box_: Hitbox, facing_right: bool) -> Hitbox {
        if facing_right {
            box_
        } else {
            Hitbox {
                x: -box_.x - box_.w,
                y: box_.y,
                w: box_.w,
                h: box_.h,
            }
        }
    }

    pub const fn world_box(
        anchor_x: i32,
        anchor_y: i32,
        box_: Hitbox,
        facing_right: bool,
    ) -> WorldBox {
        let local = Self::mirror_x(box_, facing_right);
        let left = anchor_x + local.x * Self::SCALE;
        let bottom = anchor_y + local.y * Self::SCALE;
        let right = left + local.w * Self::SCALE;
        let top = bottom + local.h * Self::SCALE;
        WorldBox {
            left,
            right,
            bottom,
            top,
        }
    }

    pub fn horizontal_overlap(a: WorldBox, b: WorldBox) -> i32 {
        let amount = a.right.min(b.right) - a.left.max(b.left);
        amount.max(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollisionMatchContext {
    pub fighter_defs: Vec<FighterDef>,
    pub play_left_px: i32,
    pub play_right_px: i32,
}

impl Default for CollisionMatchContext {
    fn default() -> Self {
        Self {
            fighter_defs: Vec::new(),
            play_left_px: StageBounds::PLAY_LEFT_PX,
            play_right_px: StageBounds::PLAY_RIGHT_PX,
        }
    }
}

impl CollisionMatchContext {
    pub fn new(fighter_defs: Vec<FighterDef>, play_left_px: i32, play_right_px: i32) -> Self {
        Self {
            fighter_defs,
            play_left_px,
            play_right_px,
        }
    }

    pub fn def(&self, slot: PlayerSlot, snapshot: &GameSnapshot) -> Option<&FighterDef> {
        let idx = slot.index();
        if idx >= self.fighter_defs.len() {
            return None;
        }
        if let Some(id) = snapshot.fighter_ids.get(idx) {
            if self.fighter_defs[idx].id == *id {
                return Some(&self.fighter_defs[idx]);
            }
            return self.fighter_defs.iter().find(|d| d.id == *id);
        }
        Some(&self.fighter_defs[idx])
    }
}

struct HitResolution {
    attacker: PlayerSlot,
    defender: PlayerSlot,
    move_def: MoveDef,
    blocked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GuardStance {
    Standing,
    Crouching,
}

#[derive(Debug, Clone, Default)]
pub struct CollisionResolver {
    pub context: CollisionMatchContext,
}

impl CollisionResolver {
    pub fn new(context: CollisionMatchContext) -> Self {
        Self { context }
    }

    fn clamp_to_stage(&self, snapshot: &mut GameSnapshot) {
        let left_raw = self.context.play_left_px * BoxMath::SCALE;
        let right_raw = self.context.play_right_px * BoxMath::SCALE;
        let floor_raw = StageBounds::FLOOR_PX * BoxMath::SCALE;

        for i in 0..snapshot.fighters.len() {
            let slot = PlayerSlot::from_raw(i as u8).unwrap_or(PlayerSlot::P1);
            let Some(def) = self.context.def(slot, snapshot) else {
                continue;
            };
            let push = Self::pushbox(&snapshot.fighters[i], def);
            let mirrored = BoxMath::mirror_x(push, snapshot.fighters[i].facing_right);
            let pos = snapshot.fighters[i].position.x.raw;
            let body_left = pos + mirrored.x * BoxMath::SCALE;
            let body_right = body_left + mirrored.w * BoxMath::SCALE;

            let delta = if body_left < left_raw {
                left_raw - body_left
            } else if body_right > right_raw {
                right_raw - body_right
            } else {
                0
            };
            if delta != 0 {
                snapshot.fighters[i].position.x.raw += delta;
            }
            if snapshot.fighters[i].position.y.raw > floor_raw {
                snapshot.fighters[i].position.y.raw = floor_raw;
            }
        }
    }

    fn separate_pushboxes(&self, snapshot: &mut GameSnapshot) {
        if snapshot.fighters.len() < 2 {
            return;
        }
        let a = self.world_pushbox(&snapshot.fighters[0], PlayerSlot::P1, snapshot);
        let b = self.world_pushbox(&snapshot.fighters[1], PlayerSlot::P2, snapshot);
        if !a.overlaps(&b) {
            return;
        }
        let overlap = BoxMath::horizontal_overlap(a, b);
        if overlap <= 0 {
            return;
        }

        let half = overlap / 2;
        let remainder = overlap % 2;
        if snapshot.fighters[0].position.x.raw <= snapshot.fighters[1].position.x.raw {
            snapshot.fighters[0].position.x.raw -= half;
            snapshot.fighters[1].position.x.raw += half + remainder;
        } else {
            snapshot.fighters[1].position.x.raw -= half;
            snapshot.fighters[0].position.x.raw += half + remainder;
        }
    }

    fn world_pushbox(
        &self,
        fighter: &FighterState,
        slot: PlayerSlot,
        snapshot: &GameSnapshot,
    ) -> WorldBox {
        let fallback = FighterDef::fallback("fallback");
        let def = self.context.def(slot, snapshot).unwrap_or(&fallback);
        let push = Self::pushbox(fighter, def);
        BoxMath::world_box(
            fighter.position.x.raw,
            fighter.position.y.raw,
            push,
            fighter.facing_right,
        )
    }

    fn pushbox(fighter: &FighterState, def: &FighterDef) -> Hitbox {
        if FighterStateMachine::is_attack_state(fighter.kind) {
            if let Some(move_def) = def.moves.iter().find(|m| m.id == fighter.active_move_id) {
                let index = Self::active_frame_index(fighter, move_def);
                if index >= 0 && (index as usize) < move_def.frames.push.len() {
                    return move_def.frames.push[index as usize];
                }
            }
        }
        def.pushbox
    }

    fn hurtboxes(fighter: &FighterState, def: Option<&FighterDef>) -> Vec<Hitbox> {
        let Some(def) = def else {
            return Vec::new();
        };
        if FighterStateMachine::is_attack_state(fighter.kind) {
            if let Some(move_def) = def.moves.iter().find(|m| m.id == fighter.active_move_id) {
                let index = Self::active_frame_index(fighter, move_def);
                if index >= 0 && (index as usize) < move_def.frames.hurt.len() {
                    return vec![move_def.frames.hurt[index as usize]];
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

    const fn can_attack_hit(fighter: &FighterState) -> bool {
        matches!(fighter.kind, FighterStateKind::AttackActive)
    }

    const fn can_be_thrown(fighter: &FighterState) -> bool {
        !matches!(
            fighter.kind,
            FighterStateKind::Hitstun
                | FighterStateKind::BlockstunStand
                | FighterStateKind::BlockstunCrouch
                | FighterStateKind::Knockdown
                | FighterStateKind::BeingThrown
                | FighterStateKind::Ko
                | FighterStateKind::Win
        )
    }

    fn active_frame_index(fighter: &FighterState, move_def: &MoveDef) -> i32 {
        let t = fighter.state_tick;
        let startup = move_def.startup;
        let active = move_def.active;
        if t >= startup && t < startup + active {
            t - startup
        } else {
            -1
        }
    }

    const fn guard_stance(kind: FighterStateKind) -> Option<GuardStance> {
        match kind {
            FighterStateKind::WalkBack | FighterStateKind::BlockstunStand => {
                Some(GuardStance::Standing)
            }
            FighterStateKind::Crouch | FighterStateKind::BlockstunCrouch => {
                Some(GuardStance::Crouching)
            }
            _ => None,
        }
    }

    fn blocks(move_def: &MoveDef, defender: &FighterState) -> bool {
        let Some(stance) = Self::guard_stance(defender.kind) else {
            return false;
        };
        match move_def.guard_level {
            GuardLevel::High => stance == GuardStance::Standing,
            GuardLevel::Mid => !move_def.overhead || stance == GuardStance::Standing,
            GuardLevel::Low => stance == GuardStance::Crouching,
            GuardLevel::ThrowAttack => false,
        }
    }

    fn data_invulnerable(fighter: &FighterState, def: Option<&FighterDef>) -> bool {
        let Some(def) = def else {
            return false;
        };
        if !FighterStateMachine::is_attack_state(fighter.kind) {
            return false;
        }
        let Some(move_def) = def.moves.iter().find(|m| m.id == fighter.active_move_id) else {
            return false;
        };
        move_def.invulnerable_frames.contains(&fighter.state_tick)
    }

    fn counter_follow_up(
        &self,
        defender: &FighterState,
        defender_slot: PlayerSlot,
        incoming: &MoveDef,
        snapshot: &GameSnapshot,
    ) -> Option<MoveDef> {
        if incoming.guard_level == GuardLevel::ThrowAttack {
            return None;
        }
        let def = self.context.def(defender_slot, snapshot)?;
        let stance = def.moves.iter().find(|m| m.id == defender.active_move_id)?;
        let counter = stance.counter.as_ref()?;
        if defender.state_tick < counter.start_tick || defender.state_tick >= counter.end_tick {
            return None;
        }
        def.moves
            .iter()
            .find(|m| m.id == counter.follow_up_move_id)
            .cloned()
    }

    fn apply_hit(hit: &HitResolution, snapshot: &mut GameSnapshot) -> bool {
        let a_idx = hit.attacker.index();
        let d_idx = hit.defender.index();
        if hit.move_def.guard_level == GuardLevel::ThrowAttack
            && snapshot.fighters[d_idx].position.y.raw < FighterConstants::GROUND_Y
        {
            return false;
        }
        snapshot.fighters[a_idx].attack_contact = true;

        let tick = snapshot.tick;
        let pushback_px = if hit.blocked {
            hit.move_def.pushback_block
        } else {
            hit.move_def.pushback_hit
        };
        let sign: i32 = if snapshot.fighters[a_idx].position.x.raw
            < snapshot.fighters[d_idx].position.x.raw
        {
            1
        } else {
            -1
        };
        snapshot.fighters[d_idx].position.x.raw += sign * pushback_px * BoxMath::SCALE;

        if hit.move_def.guard_level == GuardLevel::ThrowAttack {
            snapshot.fighters[d_idx].health -= hit.move_def.damage;
            snapshot.fighters[d_idx].kind = FighterStateKind::BeingThrown;
            snapshot.fighters[d_idx].timer = hit.move_def.hitstun;
            snapshot.events.push(GameEvent {
                kind: GameEventKind::ThrowHit,
                tick,
                attacker: hit.attacker,
                defender: hit.defender,
                move_id: hit.move_def.id.clone(),
                damage: hit.move_def.damage,
            });
            return true;
        }

        if hit.blocked {
            let mut chip_damage = hit.move_def.chip;
            if matches!(
                hit.move_def.input_kind,
                MoveInputKind::Special | MoveInputKind::SuperMove
            ) {
                if chip_damage == 0 && hit.move_def.damage > 0 {
                    chip_damage = hit.move_def.damage / 4;
                }
                if snapshot.fighters[d_idx].health - chip_damage < 1 {
                    chip_damage = (snapshot.fighters[d_idx].health - 1).max(0);
                }
            } else {
                chip_damage = 0;
            }
            snapshot.fighters[d_idx].health -= chip_damage;
            snapshot.fighters[d_idx].kind = if hit.move_def.guard_level == GuardLevel::Low {
                FighterStateKind::BlockstunCrouch
            } else {
                FighterStateKind::BlockstunStand
            };
            snapshot.fighters[d_idx].timer = hit.move_def.blockstun;
            snapshot.fighters[a_idx].meter =
                (snapshot.fighters[a_idx].meter + hit.move_def.meter_gain / 2)
                    .min(MatchRules::METER_CAP);
            snapshot.events.push(GameEvent {
                kind: if chip_damage > 0 {
                    GameEventKind::Chip
                } else {
                    GameEventKind::Block
                },
                tick,
                attacker: hit.attacker,
                defender: hit.defender,
                move_id: hit.move_def.id.clone(),
                damage: chip_damage,
            });
            return true;
        }

        snapshot.fighters[d_idx].health -= hit.move_def.damage;
        snapshot.fighters[d_idx].kind = FighterStateKind::Hitstun;
        snapshot.fighters[d_idx].timer = hit.move_def.hitstun;
        let meter_gain_def = hit.move_def.damage / 4;
        snapshot.fighters[d_idx].meter =
            (snapshot.fighters[d_idx].meter + meter_gain_def).min(MatchRules::METER_CAP);

        snapshot.fighters[a_idx].meter =
            (snapshot.fighters[a_idx].meter + hit.move_def.meter_gain).min(MatchRules::METER_CAP);

        snapshot.events.push(GameEvent {
            kind: GameEventKind::Hit,
            tick,
            attacker: hit.attacker,
            defender: hit.defender,
            move_id: hit.move_def.id.clone(),
            damage: hit.move_def.damage,
        });
        true
    }

    fn resolve_projectiles(
        &self,
        snapshot: &mut GameSnapshot,
        pending: &mut Vec<HitResolution>,
    ) {
        for p_index in 0..snapshot.projectiles.len() {
            let mut projectile = snapshot.projectiles[p_index];
            if !projectile.active {
                continue;
            }
            let owner = projectile.owner;
            for defender_slot in PlayerSlot::ALL {
                if defender_slot == owner {
                    continue;
                }
                let d_idx = defender_slot.index();
                if d_idx >= snapshot.fighters.len() {
                    continue;
                }
                let def = self.context.def(defender_slot, snapshot);
                let hurt_boxes = Self::hurtboxes(&snapshot.fighters[d_idx], def);
                let atk_world = BoxMath::world_box(
                    projectile.position.x.raw,
                    projectile.position.y.raw,
                    projectile.hitbox,
                    true,
                );
                if !projectile.hits_airborne
                    && snapshot.fighters[d_idx].kind == FighterStateKind::Airborne
                {
                    continue;
                }
                if Self::data_invulnerable(&snapshot.fighters[d_idx], def) {
                    continue;
                }
                for hurt in hurt_boxes {
                    let dx = snapshot.fighters[d_idx].position.x.raw;
                    let dy = snapshot.fighters[d_idx].position.y.raw;
                    let df = snapshot.fighters[d_idx].facing_right;
                    let def_world = BoxMath::world_box(dx, dy, hurt, df);
                    if atk_world.overlaps(&def_world) {
                        projectile.active = false;
                        snapshot.projectiles[p_index] = projectile;
                        let probe_move = MoveDef {
                            id: format!("projectile_{}", projectile.id),
                            name: "Projectile".to_string(),
                            guard_level: GuardLevel::Mid,
                            ..Default::default()
                        };
                        let blocked = Self::blocks(&probe_move, &snapshot.fighters[d_idx]);
                        if !blocked && snapshot.fighters[d_idx].armor_remaining > 0 {
                            snapshot.fighters[d_idx].armor_remaining =
                                snapshot.fighters[d_idx].armor_remaining.wrapping_sub(1);
                            let owner_idx = owner.index();
                            if owner_idx < snapshot.fighters.len() {
                                snapshot.fighters[owner_idx].attack_contact = true;
                            }
                            break;
                        }
                        let pseudo_move = MoveDef {
                            id: format!("projectile_{}", projectile.id),
                            name: "Projectile".to_string(),
                            input_kind: MoveInputKind::Special,
                            damage: projectile.damage,
                            chip: projectile.damage / 4,
                            hitstun: 12,
                            blockstun: 8,
                            hitstop: 8,
                            guard_level: GuardLevel::Mid,
                            ..Default::default()
                        };
                        let is_blocked = Self::blocks(&pseudo_move, &snapshot.fighters[d_idx]);
                        pending.push(HitResolution {
                            attacker: owner,
                            defender: defender_slot,
                            move_def: pseudo_move,
                            blocked: is_blocked,
                        });
                        break;
                    }
                }
            }
        }
    }
}

impl CollisionResolving for CollisionResolver {
    fn resolve_movement(&mut self, snapshot: &mut GameSnapshot) {
        if snapshot.rules.hitstop_remaining > 0
            || snapshot.fighters.len() < 2
            || self.context.fighter_defs.is_empty()
        {
            return;
        }
        self.clamp_to_stage(snapshot);
        self.separate_pushboxes(snapshot);
    }

    fn resolve_hits(&mut self, snapshot: &mut GameSnapshot) {
        if snapshot.rules.hitstop_remaining > 0
            || snapshot.fighters.len() < 2
            || self.context.fighter_defs.is_empty()
        {
            return;
        }

        let mut pending: Vec<HitResolution> = Vec::with_capacity(4);

        for attacker_slot in PlayerSlot::ALL {
            let a_idx = attacker_slot.index();
            if a_idx >= snapshot.fighters.len() {
                continue;
            }
            let attacker = snapshot.fighters[a_idx].clone();
            if !Self::can_attack_hit(&attacker) {
                continue;
            }
            let Some(atk_def) = self.context.def(attacker_slot, snapshot) else {
                continue;
            };
            let Some(move_def) = atk_def
                .moves
                .iter()
                .find(|m| m.id == attacker.active_move_id)
                .cloned()
            else {
                continue;
            };

            if move_def.hits.is_empty() && attacker.strike_spent {
                continue;
            }

            let active_index = Self::active_frame_index(&attacker, &move_def);
            if active_index < 0 {
                continue;
            }

            let mut resolved_move = move_def;
            if !resolved_move.hits.is_empty() {
                let Some(spec) = resolved_move
                    .hits
                    .iter()
                    .find(|h| h.active_frame == active_index)
                    .copied()
                else {
                    continue;
                };
                resolved_move.damage = spec.damage;
                resolved_move.hitstun = spec.hitstun;
                resolved_move.blockstun = spec.blockstun;
                resolved_move.hitstop = spec.hitstop;
            }

            let is_throw = resolved_move.guard_level == GuardLevel::ThrowAttack;
            let atk_boxes: Vec<Hitbox> = if is_throw {
                let Some(&b) = resolved_move.frames.throw_boxes.get(active_index as usize) else {
                    continue;
                };
                vec![b]
            } else {
                let Some(&b) = resolved_move.frames.hit.get(active_index as usize) else {
                    continue;
                };
                vec![b]
            };

            for defender_slot in PlayerSlot::ALL {
                if defender_slot == attacker_slot {
                    continue;
                }
                let d_idx = defender_slot.index();
                if d_idx >= snapshot.fighters.len() {
                    continue;
                }
                if resolved_move.whiffs_vs_airborne
                    && snapshot.fighters[d_idx].kind == FighterStateKind::Airborne
                {
                    continue;
                }
                let def_ref = self.context.def(defender_slot, snapshot);
                if Self::data_invulnerable(&snapshot.fighters[d_idx], def_ref) {
                    continue;
                }
                if is_throw && !Self::can_be_thrown(&snapshot.fighters[d_idx]) {
                    continue;
                }
                if resolved_move.guard_level == GuardLevel::High
                    && matches!(
                        snapshot.fighters[d_idx].kind,
                        FighterStateKind::Crouch | FighterStateKind::BlockstunCrouch
                    )
                {
                    continue;
                }

                let hurt_boxes = Self::hurtboxes(&snapshot.fighters[d_idx], def_ref);
                let ax = snapshot.fighters[a_idx].position.x.raw;
                let ay = snapshot.fighters[a_idx].position.y.raw;
                let facing = snapshot.fighters[a_idx].facing_right;

                let mut connected = false;
                for &atk_box in &atk_boxes {
                    let atk_world = BoxMath::world_box(ax, ay, atk_box, facing);
                    for &hurt in &hurt_boxes {
                        let dx = snapshot.fighters[d_idx].position.x.raw;
                        let dy = snapshot.fighters[d_idx].position.y.raw;
                        let df = snapshot.fighters[d_idx].facing_right;
                        let def_world = BoxMath::world_box(dx, dy, hurt, df);
                        if atk_world.overlaps(&def_world) {
                            connected = true;
                            break;
                        }
                    }
                    if connected {
                        break;
                    }
                }
                if !connected {
                    continue;
                }

                if let Some(follow_up) = self.counter_follow_up(
                    &snapshot.fighters[d_idx],
                    defender_slot,
                    &resolved_move,
                    snapshot,
                ) {
                    snapshot.fighters[a_idx].attack_contact = true;
                    snapshot.fighters[a_idx].strike_spent = true;
                    let counter_hit = HitResolution {
                        attacker: defender_slot,
                        defender: attacker_slot,
                        move_def: follow_up.clone(),
                        blocked: false,
                    };
                    Self::apply_hit(&counter_hit, snapshot);
                    let counter_user = &mut snapshot.fighters[d_idx];
                    counter_user.active_move_id = follow_up.id.clone();
                    counter_user.executing_move_id = follow_up.id.clone();
                    counter_user.kind = FighterStateKind::AttackRecovery;
                    counter_user.state_tick = follow_up.startup + follow_up.active;
                    counter_user.timer = 0;
                    counter_user.attack_contact = true;
                    continue;
                }

                let block = !is_throw && Self::blocks(&resolved_move, &snapshot.fighters[d_idx]);
                if !is_throw && !block && snapshot.fighters[d_idx].armor_remaining > 0 {
                    snapshot.fighters[d_idx].armor_remaining =
                        snapshot.fighters[d_idx].armor_remaining.wrapping_sub(1);
                    snapshot.fighters[a_idx].attack_contact = true;
                    snapshot.fighters[a_idx].strike_spent = true;
                    continue;
                }
                snapshot.fighters[a_idx].strike_spent = true;
                pending.push(HitResolution {
                    attacker: attacker_slot,
                    defender: defender_slot,
                    move_def: resolved_move.clone(),
                    blocked: block,
                });
            }
        }

        self.resolve_projectiles(snapshot, &mut pending);

        if pending.is_empty() {
            return;
        }

        let mut max_hitstop: i32 = 0;
        for hit in &pending {
            if !Self::apply_hit(hit, snapshot) {
                snapshot.fighters[hit.attacker.index()].strike_spent = false;
                continue;
            }
            if hit.move_def.hitstop > max_hitstop {
                max_hitstop = hit.move_def.hitstop;
            }
        }
        if max_hitstop > 0 {
            snapshot.rules.hitstop_remaining = snapshot.rules.hitstop_remaining.max(max_hitstop);
        }
    }
}
