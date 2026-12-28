use crate::contracts::{
    CollisionResolving, FighterDef, FighterState, FighterStateKind, Fixed, GameEvent,
    GameEventKind, GameSnapshot, GuardLevel, Hitbox, LaunchProfile, MoveDef, MoveInputKind,
    PlayerSlot, SlideProfile, StrikeStrength, Vec2,
};
use crate::fighter::{
    FighterConstants, FighterStateMachine, HurtboxQueryKind, HurtboxSelector, ResolvedHurtboxes,
    ThrowLogic,
};
use crate::match_rules::{HitstopRules, MeterRules};

#[derive(Default)]
struct RecoilAccumulator {
    amounts: [i32; 2],
    // Per attacker slot: profiles of nonzero corner recoils, in application order.
    profiles: [Vec<Option<SlideProfile>>; 2],
    // Per defender slot: Some(profile) if this fighter received a defender contact this tick.
    incoming: [Option<Option<SlideProfile>>; 2],
    // Per defender slot: true once a launch or fourth-hit launch knockdown resolves this pass.
    launched: [bool; 2],
}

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
        let scale = Self::SCALE as i64;
        let left = anchor_x as i64 + local.x as i64 * scale;
        let bottom = anchor_y as i64 + local.y as i64 * scale;
        let right = left + local.w as i64 * scale;
        let top = bottom + local.h as i64 * scale;
        WorldBox {
            left: left as i32,
            right: right as i32,
            bottom: bottom as i32,
            top: top as i32,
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

/// Damage and hitstun proration over a combo, counted in attacks (a multi-hit move counts once).
pub struct ComboScaling;

impl ComboScaling {
    const DAMAGE_PERCENT: [i32; 8] = [100, 100, 85, 70, 60, 50, 40, 30];
    /// From this attack on, hitstun shrinks with every further attack until links stop working.
    pub const DECAY_FROM: i32 = 4;
    const DECAY_TICKS_PER_ATTACK: i32 = 2;
    const MIN_HITSTUN: i32 = 6;
    const COUNTER_HIT_DAMAGE_PERCENT: i32 = 120;
    const COUNTER_HIT_STUN_BONUS: i32 = 4;

    /// `combo_count` is 1 for the attack that starts the combo.
    pub fn damage(base: i32, combo_count: i32, counter_hit: bool) -> i32 {
        if base <= 0 {
            return 0;
        }
        let step = (combo_count - 1).clamp(0, Self::DAMAGE_PERCENT.len() as i32 - 1) as usize;
        let boosted =
            if counter_hit { base * Self::COUNTER_HIT_DAMAGE_PERCENT / 100 } else { base };
        (boosted * Self::DAMAGE_PERCENT[step] / 100).max(1)
    }

    pub fn hitstun(base: i32, combo_count: i32, counter_hit: bool) -> i32 {
        let decay = (combo_count - Self::DECAY_FROM + 1).max(0) * Self::DECAY_TICKS_PER_ATTACK;
        let bonus = if counter_hit { Self::COUNTER_HIT_STUN_BONUS } else { 0 };
        (base + bonus - decay).max(Self::MIN_HITSTUN.min(base))
    }
}

struct HitResolution {
    attacker: PlayerSlot,
    defender: PlayerSlot,
    move_def: MoveDef,
    blocked: bool,
    counter_hit: bool,
    /// Last (or only) hit of the attack: the one that pushes fully and may knock down.
    final_hit: bool,
    /// Travel direction (world X sign) when a projectile made the contact.
    projectile_direction: Option<i32>,
    /// Effective launch profile for this contact, if any.
    launch: Option<LaunchProfile>,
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
    /// Most two overlapping bodies move apart in one tick, in total.
    const MAX_SEPARATION_PX: i32 = 20;
    /// Jump attacks aim down at a standing opponent: their hitboxes reach this much lower.
    const AIR_NORMAL_DROP_PX: i32 = 34;
    /// Upward speed (Q8 px/tick) of a fighter struck out of the air.
    const AIR_HIT_POP: i32 = -1280;
    /// Early hits of a multi-hit move push this fraction of the authored distance, to stay in range.
    const EARLY_HIT_PUSHBACK_DIVISOR: i32 = 4;

    pub fn new(context: CollisionMatchContext) -> Self {
        Self { context }
    }

    /// Distance in Q8 px from the fighter's pushbox to the left and right walls (negative = past it).
    fn wall_room(&self, slot: PlayerSlot, snapshot: &GameSnapshot) -> (i32, i32) {
        let body = self.world_pushbox(&snapshot.fighters[slot.index()], slot, snapshot);
        (
            body.left - self.context.play_left_px * BoxMath::SCALE,
            self.context.play_right_px * BoxMath::SCALE - body.right,
        )
    }

    fn resolve_launch_walls(&self, snapshot: &mut GameSnapshot) {
        for slot in PlayerSlot::ALL {
            if !snapshot.fighters[slot.index()].launch_active {
                continue;
            }
            let (left, right) = self.wall_room(slot, snapshot);
            let fighter = &mut snapshot.fighters[slot.index()];
            let outward_right = fighter.velocity.x.raw > 0 && right <= 0;
            let outward_left = fighter.velocity.x.raw < 0 && left <= 0;
            if outward_right || outward_left {
                fighter.velocity.x.raw = 0;
                if fighter.wall_splat_ticks > 0
                    && !fighter.secondary_used
                    && fighter.position.y.raw < 0
                {
                    fighter.wall_hold_left = fighter.wall_splat_ticks;
                    fighter.velocity = Vec2::ZERO;
                    fighter.secondary_used = true;
                    fighter.wall_splat_ticks = 0;
                }
            }
        }
    }

    fn clamp_to_stage(&self, snapshot: &mut GameSnapshot) {
        for slot in PlayerSlot::ALL {
            let (left, right) = self.wall_room(slot, snapshot);
            let position = &mut snapshot.fighters[slot.index()].position;
            if left < 0 {
                position.x.raw -= left;
            } else if right < 0 {
                position.x.raw += right;
            }
            position.y.raw = position.y.raw.min(StageBounds::FLOOR_PX * BoxMath::SCALE);
        }
    }

    /// Pushes overlapping bodies apart, half each. Whatever a fighter against a wall cannot give up
    /// is taken by the other one, so nobody is ever pushed out of the stage. A deep overlap (landing
    /// on someone) is resolved over several ticks instead of teleporting both fighters.
    fn separate_pushboxes(&self, snapshot: &mut GameSnapshot) {
        let [p1, p2] = PlayerSlot::ALL
            .map(|slot| self.world_pushbox(&snapshot.fighters[slot.index()], slot, snapshot));
        if !p1.overlaps(&p2) {
            return;
        }
        let total =
            BoxMath::horizontal_overlap(p1, p2).min(Self::MAX_SEPARATION_PX * BoxMath::SCALE);
        let p1_is_left = snapshot.fighters[0].position.x.raw <= snapshot.fighters[1].position.x.raw;
        let (left, right) =
            if p1_is_left { PlayerSlot::ALL.into() } else { (PlayerSlot::P2, PlayerSlot::P1) };
        let left_room = self.wall_room(left, snapshot).0.max(0);
        let right_room = self.wall_room(right, snapshot).1.max(0);

        let right_shift = (total - (total / 2).min(left_room)).min(right_room);
        let left_shift = (total - right_shift).min(left_room);
        snapshot.fighters[left.index()].position.x.raw -= left_shift;
        snapshot.fighters[right.index()].position.x.raw += right_shift;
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

    pub fn resolved_pushbox(fighter: &FighterState, def: &FighterDef) -> Hitbox {
        Self::pushbox(fighter, def)
    }

    /// Resolves live local `(hit_boxes, throw_boxes)` for `fighter` on its current tick.
    pub fn resolved_attack_boxes(fighter: &FighterState, def: &FighterDef) -> (Vec<Hitbox>, Vec<Hitbox>) {
        if !Self::can_attack_hit(fighter) {
            return (Vec::new(), Vec::new());
        }
        let Some(move_def) = def.moves.iter().find(|m| m.id == fighter.active_move_id) else {
            return (Vec::new(), Vec::new());
        };
        let active_index = Self::active_frame_index(fighter, move_def);
        if active_index < 0 {
            return (Vec::new(), Vec::new());
        }
        if move_def.guard_level == GuardLevel::ThrowAttack {
            let throw_boxes = move_def
                .frames
                .throw_boxes
                .get(active_index as usize)
                .copied()
                .into_iter()
                .collect();
            (Vec::new(), throw_boxes)
        } else {
            let drop = if FighterStateMachine::is_air_normal(fighter, move_def) {
                Self::AIR_NORMAL_DROP_PX
            } else {
                0
            };
            let hit_boxes = move_def
                .frames
                .hit
                .get(active_index as usize)
                .map(|&b| Hitbox { h: b.h + drop, ..b })
                .into_iter()
                .collect();
            (hit_boxes, Vec::new())
        }
    }

    fn pushbox(fighter: &FighterState, def: &FighterDef) -> Hitbox {
        let mut body = Self::grounded_pushbox(fighter, def);
        if FighterStateMachine::is_aloft(fighter) {
            // Legs tucked: a jump clears a standing body instead of snagging on its head.
            body.h /= 2;
        }
        body
    }

    fn grounded_pushbox(fighter: &FighterState, def: &FighterDef) -> Hitbox {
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

    fn select_hurtboxes(
        fighter: &FighterState,
        def: Option<&FighterDef>,
        query: HurtboxQueryKind,
    ) -> ResolvedHurtboxes {
        let Some(def) = def else {
            return ResolvedHurtboxes::default();
        };
        HurtboxSelector::select(fighter, def, fighter.state_tick, fighter.attack_contact, query)
    }

    const fn can_attack_hit(fighter: &FighterState) -> bool {
        matches!(fighter.kind, FighterStateKind::AttackActive)
    }

    /// The combo count outlives hitstun until the defender's next step, so it also protects the tick on
    /// which hitstun runs out: nobody is grabbed before they have had a chance to act.
    const fn can_be_thrown(fighter: &FighterState) -> bool {
        fighter.combo_count == 0
            && !matches!(
                fighter.kind,
                FighterStateKind::Hitstun
                    | FighterStateKind::BlockstunStand
                    | FighterStateKind::BlockstunCrouch
                    | FighterStateKind::JumpStartup
            )
            && !FighterStateMachine::is_aloft(fighter)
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

    /// Starts the defender's pushback slide. When the stage wall leaves less room than the slide
    /// needs, a grounded melee attacker slides back by the difference instead. That goes into `recoil`
    /// (per slot), which the caller adds once every contact of the tick has landed: in a trade both
    /// fighters are attacker and defender, and neither slide may overwrite the other.
    fn push_back(
        &self,
        hit: &HitResolution,
        distance_px: i32,
        profile: Option<SlideProfile>,
        snapshot: &mut GameSnapshot,
        recoil: &mut RecoilAccumulator,
    ) {
        let (a_idx, d_idx) = (hit.attacker.index(), hit.defender.index());
        let gap =
            snapshot.fighters[d_idx].position.x.raw - snapshot.fighters[a_idx].position.x.raw;
        let sign = hit.projectile_direction.unwrap_or(match gap.signum() {
            0 if snapshot.fighters[a_idx].facing_right => 1,
            0 => -1,
            side => side,
        });
        let distance = distance_px * BoxMath::SCALE;
        let (left, right) = self.wall_room(hit.defender, snapshot);
        let slide = distance.min(if sign > 0 { right } else { left }.max(0));
        let defender = &mut snapshot.fighters[d_idx];
        defender.pushback_remaining = sign * slide;
        recoil.incoming[d_idx] = Some(profile);
        if let Some(slide_profile) = profile.filter(|_| defender.pushback_remaining != 0) {
            FighterStateMachine::set_slide_profile(defender, slide_profile);
        } else {
            FighterStateMachine::clear_slide_profile(defender);
        }
        let attacker = &snapshot.fighters[a_idx];
        if hit.projectile_direction.is_none() && !FighterStateMachine::is_aloft(attacker) {
            let delta = -sign * (distance - slide);
            if delta != 0 {
                recoil.amounts[a_idx] += delta;
                recoil.profiles[a_idx].push(profile);
            }
        }
    }

    /// Applies one contact and returns how long both fighters freeze for it.
    fn apply_hit(
        &self,
        hit: &HitResolution,
        snapshot: &mut GameSnapshot,
        recoil: &mut RecoilAccumulator,
    ) -> i32 {
        let (a_idx, d_idx) = (hit.attacker.index(), hit.defender.index());
        let move_def = &hit.move_def;
        let tick = snapshot.tick;
        let event = |kind: GameEventKind, damage: i32| GameEvent {
            kind,
            tick,
            attacker: hit.attacker,
            defender: hit.defender,
            move_id: move_def.id.clone(),
            damage,
        };

        // A traded or fire-and-forget hit must not hand its owner a cancel for some other action.
        let owns_contact = Self::owns_contact(&self.context, hit, snapshot);
        let attacker = &mut snapshot.fighters[a_idx];
        let first_contact = !(owns_contact && attacker.attack_contact);
        if owns_contact {
            attacker.attack_contact = true;
            attacker.momentum_x = 0;
        }

        if move_def.guard_level == GuardLevel::ThrowAttack {
            let mut thrower = snapshot.fighters[a_idx].clone();
            ThrowLogic::begin_throw_states(&mut thrower, &mut snapshot.fighters[d_idx], move_def);
            snapshot.fighters[a_idx] = thrower;
            snapshot.fighters[d_idx].health -= move_def.damage;
            snapshot.fighters[d_idx].combo_count = 1;
            self.push_back(hit, move_def.pushback_hit, None, snapshot, recoil);
            snapshot.events.push(event(GameEventKind::ThrowHit, move_def.damage));
            return HitstopRules::ticks(move_def.hitstop, move_def.strength, false, false);
        }

        let defender_before = &snapshot.fighters[d_idx];
        let aloft = FighterStateMachine::is_aloft(defender_before);
        let crouching = Self::guard_stance(defender_before.kind) == Some(GuardStance::Crouching);
        let prev_launch_active = defender_before.launch_active;
        let prev_juggle_count = defender_before.juggle_count;
        let prev_secondary_used = defender_before.secondary_used;
        let prev_vel_y = defender_before.velocity.y.raw;
        let pending_bounce = prev_launch_active
            && defender_before.position.y.raw == FighterConstants::GROUND_Y
            && prev_vel_y < 0;
        let had_launch_state = prev_launch_active
            || prev_juggle_count != 0
            || defender_before.launch_gravity != 0
            || defender_before.bounce_y != 0
            || defender_before.wall_splat_ticks != 0
            || defender_before.wall_hold_left != 0
            || prev_secondary_used;

        let launch_eligible =
            !hit.blocked && hit.projectile_direction.is_none() && move_def.projectile.is_none();
        let selected_launch = if launch_eligible {
            hit.launch.and_then(|profile| {
                let vector = if aloft { profile.air } else { profile.ground }?;
                Some((profile, vector))
            })
        } else {
            None
        };

        if let Some((profile, vector)) = selected_launch {
            let gap = i64::from(snapshot.fighters[d_idx].position.x.raw)
                - i64::from(snapshot.fighters[a_idx].position.x.raw);
            let sign: i64 = match gap.signum() {
                0 if snapshot.fighters[a_idx].facing_right => 1,
                0 => -1,
                side => side,
            };
            let base_gravity = match profile.gravity {
                Some(g) => i64::from(g),
                None => self
                    .context
                    .def(hit.defender, snapshot)
                    .map_or(160, |d| i64::from(d.gravity).clamp(160, 384)),
            };

            let defender = &mut snapshot.fighters[d_idx];
            FighterStateMachine::clear_attack(defender);
            FighterStateMachine::clear_buffer(defender);
            defender.pushback_remaining = 0;
            FighterStateMachine::clear_slide_profile(defender);
            defender.momentum_x = 0;
            defender.velocity = Vec2::ZERO;

            if first_contact || defender.combo_count == 0 {
                defender.combo_count += 1;
            }
            let damage =
                ComboScaling::damage(move_def.damage, defender.combo_count, hit.counter_hit);
            defender.health -= damage;

            let n = prev_juggle_count + 1;
            let knockdown = n >= 4;
            if !knockdown {
                let g = (base_gravity + i64::from(n - 1) * i64::from(profile.gravity_step))
                    .clamp(160, 512) as i32;
                defender.kind = FighterStateKind::Hitstun;
                defender.timer =
                    ComboScaling::hitstun(move_def.hitstun, defender.combo_count, hit.counter_hit);
                defender.state_tick = 0;
                defender.velocity = Vec2 {
                    x: Fixed::new((sign * i64::from(vector.x)) as i32),
                    y: Fixed::new(vector.y),
                };
                defender.launch_active = true;
                defender.juggle_count = n;
                defender.launch_gravity = g;
                if !prev_secondary_used {
                    defender.bounce_y = profile.bounce_y;
                    defender.wall_splat_ticks = profile.wall_splat_ticks;
                } else {
                    defender.bounce_y = 0;
                    defender.wall_splat_ticks = 0;
                }
                defender.wall_hold_left = 0;
            } else {
                defender.kind = FighterStateKind::Knockdown;
                defender.timer = FighterConstants::DEFAULT_KNOCKDOWN_TICKS;
                defender.velocity = Vec2 { x: Fixed::ZERO, y: Fixed::new(prev_vel_y.max(0)) };
                defender.launch_active = false;
                defender.bounce_y = 0;
                defender.wall_splat_ticks = 0;
                defender.wall_hold_left = 0;
            }
            if defender.health <= 0 {
                FighterStateMachine::clear_launch_state(defender);
            }
            recoil.launched[d_idx] = true;
            snapshot.events.push(event(GameEventKind::Hit, damage));
            if knockdown {
                snapshot.events.push(event(GameEventKind::Knockdown, 0));
            }
            return HitstopRules::ticks(move_def.hitstop, move_def.strength, false, hit.counter_hit);
        }

        let pushback =
            if hit.blocked { move_def.pushback_block } else { move_def.pushback_hit };
        let pushback =
            if hit.final_hit { pushback } else { pushback / Self::EARLY_HIT_PUSHBACK_DIVISOR };
        let slide_profile =
            if hit.final_hit && hit.projectile_direction.is_none() && move_def.projectile.is_none()
            {
                if hit.blocked { move_def.slide_block } else { move_def.slide_hit }
            } else {
                None
            };
        self.push_back(hit, pushback, slide_profile, snapshot, recoil);
        if hit.projectile_direction.is_some() {
            // Melee meter comes from the match director, which knows moves by id.
            let gain = if hit.blocked { move_def.meter_gain / 2 } else { move_def.meter_gain };
            MeterRules::add(gain, &mut snapshot.fighters[a_idx].meter);
        }

        let defender = &mut snapshot.fighters[d_idx];
        FighterStateMachine::clear_attack(defender);
        FighterStateMachine::clear_buffer(defender);
        defender.momentum_x = 0;
        defender.velocity = Vec2::ZERO;

        if hit.blocked {
            let chip = Self::chip_damage(move_def, defender.health);
            defender.health -= chip;
            defender.kind = if crouching {
                FighterStateKind::BlockstunCrouch
            } else {
                FighterStateKind::BlockstunStand
            };
            defender.timer = move_def.blockstun;
            if had_launch_state {
                defender.launch_active = false;
                defender.bounce_y = 0;
                defender.wall_splat_ticks = 0;
                defender.wall_hold_left = 0;
            }
            if defender.health <= 0 {
                FighterStateMachine::clear_launch_state(defender);
            }
            let kind = if chip > 0 { GameEventKind::Chip } else { GameEventKind::Block };
            snapshot.events.push(event(kind, chip));
            return HitstopRules::ticks(move_def.hitstop, move_def.strength, true, false);
        }

        if first_contact || defender.combo_count == 0 {
            defender.combo_count += 1;
        }
        let damage =
            ComboScaling::damage(move_def.damage, defender.combo_count, hit.counter_hit);
        defender.health -= damage;
        // Strong hits swat a jumper down; light ones pop them away to recover in the air.
        let knockdown = hit.final_hit
            && (move_def.knockdown
                || (aloft && !pending_bounce && move_def.strength >= StrikeStrength::Heavy));
        if knockdown {
            defender.kind = FighterStateKind::Knockdown;
            defender.timer = FighterConstants::DEFAULT_KNOCKDOWN_TICKS;
        } else {
            defender.kind = FighterStateKind::Hitstun;
            defender.timer =
                ComboScaling::hitstun(move_def.hitstun, defender.combo_count, hit.counter_hit);
        }
        if aloft && !pending_bounce {
            defender.velocity.y = Fixed::new(Self::AIR_HIT_POP);
        }
        if had_launch_state {
            defender.launch_active = false;
            defender.bounce_y = 0;
            defender.wall_splat_ticks = 0;
            defender.wall_hold_left = 0;
        }
        if defender.health <= 0 {
            FighterStateMachine::clear_launch_state(defender);
        }
        snapshot.events.push(event(GameEventKind::Hit, damage));
        if knockdown {
            snapshot.events.push(event(GameEventKind::Knockdown, 0));
        }
        HitstopRules::ticks(move_def.hitstop, move_def.strength, false, hit.counter_hit)
    }

    /// Whether this contact belongs to the action the attacker is performing right now.
    fn owns_contact(
        context: &CollisionMatchContext,
        hit: &HitResolution,
        snapshot: &GameSnapshot,
    ) -> bool {
        let attacker = &snapshot.fighters[hit.attacker.index()];
        if !FighterStateMachine::is_attack_state(attacker.kind) {
            return false;
        }
        hit.projectile_direction.is_none()
            || context.def(hit.attacker, snapshot).is_some_and(|def| {
                def.moves
                    .iter()
                    .any(|m| m.id == attacker.active_move_id && m.projectile.is_some())
            })
    }

    /// Specials and supers chip on block (a quarter of their damage unless authored) but never kill.
    fn chip_damage(move_def: &MoveDef, health: i32) -> i32 {
        if !matches!(move_def.input_kind, MoveInputKind::Special | MoveInputKind::SuperMove) {
            return 0;
        }
        let chip = if move_def.chip == 0 { move_def.damage / 4 } else { move_def.chip };
        chip.clamp(0, (health - 1).max(0))
    }

    fn armor_event(
        attacker: PlayerSlot,
        defender: PlayerSlot,
        move_def: &MoveDef,
        tick: i32,
    ) -> GameEvent {
        GameEvent {
            kind: GameEventKind::ArmorAbsorb,
            tick,
            attacker,
            defender,
            move_id: move_def.id.clone(),
            damage: 0,
        }
    }

    const fn is_counter_hit(defender: &FighterState) -> bool {
        matches!(
            defender.kind,
            FighterStateKind::AttackStartup | FighterStateKind::AttackActive
        )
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
                let atk_world = BoxMath::world_box(
                    projectile.position.x.raw,
                    projectile.position.y.raw,
                    projectile.hitbox,
                    true,
                );
                if !projectile.hits_airborne
                    && FighterStateMachine::is_aloft(&snapshot.fighters[d_idx])
                {
                    continue;
                }
                if FighterStateMachine::is_untouchable(&snapshot.fighters[d_idx]) {
                    continue;
                }
                let selection = Self::select_hurtboxes(
                    &snapshot.fighters[d_idx],
                    def,
                    HurtboxQueryKind::Strike,
                );
                if selection.explicitly_invulnerable {
                    continue;
                }
                let hurt_boxes = selection.all();
                for hurt in hurt_boxes {
                    let dx = snapshot.fighters[d_idx].position.x.raw;
                    let dy = snapshot.fighters[d_idx].position.y.raw;
                    let df = snapshot.fighters[d_idx].facing_right;
                    let def_world = BoxMath::world_box(dx, dy, hurt, df);
                    if atk_world.overlaps(&def_world) {
                        projectile.active = false;
                        snapshot.projectiles[p_index] = projectile;
                        let impact = projectile.impact;
                        let move_def = MoveDef {
                            id: format!("projectile_{}", projectile.id),
                            name: "Projectile".to_string(),
                            input_kind: MoveInputKind::Special,
                            damage: projectile.damage,
                            chip: projectile.damage / 4,
                            hitstun: impact.hitstun,
                            blockstun: impact.blockstun,
                            pushback_hit: impact.pushback_hit,
                            pushback_block: impact.pushback_block,
                            meter_gain: impact.meter_gain,
                            hitstop: impact.hitstop,
                            strength: impact.strength,
                            guard_level: GuardLevel::Mid,
                            ..Default::default()
                        };
                        let defender = &mut snapshot.fighters[d_idx];
                        let blocked = Self::blocks(&move_def, defender);
                        if !blocked && defender.armor_remaining > 0 {
                            defender.armor_remaining -= 1;
                            snapshot.events.push(Self::armor_event(
                                owner,
                                defender_slot,
                                &move_def,
                                snapshot.tick,
                            ));
                            break;
                        }
                        let counter_hit = Self::is_counter_hit(defender);
                        pending.push(HitResolution {
                            attacker: owner,
                            defender: defender_slot,
                            move_def,
                            blocked,
                            counter_hit,
                            final_hit: true,
                            projectile_direction: Some(if projectile.velocity.x.raw < 0 {
                                -1
                            } else {
                                1
                            }),
                            launch: None,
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
        self.resolve_launch_walls(snapshot);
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
        let mut freeze: i32 = 0;
        let mut recoil = RecoilAccumulator::default();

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

            let final_hit = move_def.hits.iter().all(|h| h.active_frame <= active_index);
            let mut resolved_move = move_def;
            let mut launch = if final_hit { resolved_move.launch } else { None };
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
                if spec.launch.is_some() {
                    launch = spec.launch;
                }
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
                let drop = if FighterStateMachine::is_air_normal(&attacker, &resolved_move) {
                    Self::AIR_NORMAL_DROP_PX
                } else {
                    0
                };
                vec![Hitbox { h: b.h + drop, ..b }]
            };

            for defender_slot in PlayerSlot::ALL {
                if defender_slot == attacker_slot {
                    continue;
                }
                let d_idx = defender_slot.index();
                if d_idx >= snapshot.fighters.len() {
                    continue;
                }
                if FighterStateMachine::is_untouchable(&snapshot.fighters[d_idx]) {
                    continue;
                }
                let def_ref = self.context.def(defender_slot, snapshot);
                let query = if is_throw {
                    HurtboxQueryKind::Throw
                } else {
                    HurtboxQueryKind::Strike
                };
                let selection = Self::select_hurtboxes(&snapshot.fighters[d_idx], def_ref, query);
                if selection.explicitly_invulnerable {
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

                let hurt_boxes = selection.all();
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
                    let follow_up_launch = follow_up
                        .hits
                        .iter()
                        .map(|h| h.active_frame)
                        .max()
                        .map_or(follow_up.launch, |active| follow_up.launch_for_hit(active));
                    let counter_hit = HitResolution {
                        attacker: defender_slot,
                        defender: attacker_slot,
                        move_def: follow_up.clone(),
                        blocked: false,
                        counter_hit: true,
                        final_hit: true,
                        projectile_direction: None,
                        launch: follow_up_launch,
                    };
                    freeze = freeze.max(self.apply_hit(&counter_hit, snapshot, &mut recoil));
                    let counter_user = &mut snapshot.fighters[d_idx];
                    counter_user.active_move_id = follow_up.id.clone();
                    counter_user.executing_move_id = follow_up.id;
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
                    snapshot.events.push(Self::armor_event(
                        attacker_slot,
                        defender_slot,
                        &resolved_move,
                        snapshot.tick,
                    ));
                    freeze = freeze.max(HitstopRules::ticks(
                        resolved_move.hitstop,
                        resolved_move.strength,
                        true,
                        false,
                    ));
                    continue;
                }
                snapshot.fighters[a_idx].strike_spent = true;
                pending.push(HitResolution {
                    attacker: attacker_slot,
                    defender: defender_slot,
                    move_def: resolved_move.clone(),
                    blocked: block,
                    counter_hit: Self::is_counter_hit(&snapshot.fighters[d_idx]),
                    final_hit,
                    projectile_direction: None,
                    launch,
                });
            }
        }

        self.resolve_projectiles(snapshot, &mut pending);

        // A strike beats a throw that connects on the same tick.
        let struck = PlayerSlot::ALL.map(|slot| {
            pending.iter().any(|h| {
                h.defender == slot
                    && !h.blocked
                    && h.move_def.guard_level != GuardLevel::ThrowAttack
            })
        });
        // Whose command grab lands this tick. Known before any grab is applied, so that two grabs
        // meeting are settled by what they are and not by which player is resolved first.
        let command_grabs = PlayerSlot::ALL.map(|slot| {
            !struck[slot.index()]
                && pending
                    .iter()
                    .any(|h| h.attacker == slot && ThrowLogic::is_command_grab(&h.move_def))
        });
        for hit in &pending {
            if recoil.launched[hit.defender.index()] {
                continue;
            }
            if hit.move_def.guard_level == GuardLevel::ThrowAttack {
                let thrower = &snapshot.fighters[hit.attacker.index()];
                if struck[hit.attacker.index()] || thrower.kind != FighterStateKind::AttackActive {
                    continue;
                }
                let defender = &snapshot.fighters[hit.defender.index()];
                let meets_command_grab = command_grabs[hit.defender.index()];
                let broken = if ThrowLogic::is_command_grab(&hit.move_def) {
                    meets_command_grab
                } else if meets_command_grab {
                    // A command grab beats a normal throw.
                    continue;
                } else {
                    self.context
                        .def(hit.defender, snapshot)
                        .is_some_and(|def| ThrowLogic::breaks(&hit.move_def, defender, def))
                };
                if broken {
                    if recoil.launched[hit.attacker.index()]
                        || recoil.launched[hit.defender.index()]
                    {
                        continue;
                    }
                    let away = (thrower.position.x.raw - defender.position.x.raw).signum();
                    let away = if away == 0 { -1 } else { away };
                    ThrowLogic::break_throw(&mut snapshot.fighters[hit.attacker.index()], away);
                    ThrowLogic::break_throw(&mut snapshot.fighters[hit.defender.index()], -away);
                    continue;
                }
            } else if snapshot.fighters[hit.defender.index()].kind == FighterStateKind::BeingThrown {
                // Grabbed earlier in this loop: a projectile landing with the throw must not free them.
                continue;
            }
            freeze = freeze.max(self.apply_hit(hit, snapshot, &mut recoil));
        }
        const MAX_SLIDE_BALANCE: i64 = 2048 * BoxMath::SCALE as i64;
        for (i, fighter) in snapshot.fighters.iter_mut().enumerate().take(2) {
            let amount = recoil.amounts[i];
            let recoil_profiles = &recoil.profiles[i];
            if amount == 0 && recoil_profiles.is_empty() {
                continue;
            }
            let incoming_profile = recoil.incoming[i].flatten();
            let recoil_profile = recoil_profiles.iter().copied().flatten().next();
            let has_existing_slide = fighter.slide_ticks_left > 0;
            let configured_involved =
                has_existing_slide || incoming_profile.is_some() || recoil_profile.is_some();
            if !configured_involved {
                fighter.pushback_remaining += amount;
                continue;
            }
            let sum = (fighter.pushback_remaining as i64 + amount as i64)
                .clamp(-MAX_SLIDE_BALANCE, MAX_SLIDE_BALANCE) as i32;
            let chosen = incoming_profile.or(recoil_profile);
            fighter.pushback_remaining = sum;
            if let Some(profile) = chosen.filter(|_| sum != 0) {
                FighterStateMachine::set_slide_profile(fighter, profile);
            } else {
                FighterStateMachine::clear_slide_profile(fighter);
            }
        }
        snapshot.rules.hitstop_remaining = snapshot.rules.hitstop_remaining.max(freeze);
    }
}
