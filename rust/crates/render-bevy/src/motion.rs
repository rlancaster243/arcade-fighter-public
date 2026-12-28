//! Syncs animation with the simulation: which part of a clip shows on which tick, how one motion
//! blends into the next, and how the whole body leans, hops and shakes.
//!
//! Everything is a function of simulation ticks, which hold still during hitstop, so a hit freezes
//! both fighters without any extra bookkeeping. Only the end of a round runs on wall-clock time,
//! because the simulation stops there.

use super::*;
use bevy::animation::AnimatedBy;
use render_api::{MotionPhase, MotionRenderState};

/// Where a strike clip does what, as fractions of its length. The fractions were measured on the
/// shipped GLBs by following hands and feet relative to the hips: `contact` is where the striking
/// limb is furthest out. The clips run 1 to 7 seconds while strikes last about half a second, so
/// playing them from the start at any fixed speed ends the move before the limb ever extends.
/// Each stretch may also run backwards through the clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct StrikeKeys {
    /// Limb cocked; shown on the first startup tick.
    windup: f32,
    /// Limb fully extended; shown on the first active tick.
    pub(super) contact: f32,
    /// Limb still extended; reached as the active frames end.
    follow: f32,
    /// Where recovery picks up. Differs from `follow` when the clip holds or repeats in between.
    retract: f32,
    /// Limb back at the body.
    end: f32,
}

const fn keys(windup: f32, contact: f32, follow: f32, retract: f32, end: f32) -> StrikeKeys {
    StrikeKeys { windup, contact, follow, retract, end }
}

pub(super) fn strike_keys(clip: &str, heavy: bool) -> StrikeKeys {
    match (clip, heavy) {
        // Tripo3D clips. Heavies wind up from further back and follow through for longer.
        ("box_01", false) => keys(0.14, 0.27, 0.29, 0.30, 0.50),
        ("box_01", true) => keys(0.12, 0.27, 0.34, 0.36, 0.60),
        ("box_03", false) => keys(0.17, 0.27, 0.285, 0.29, 0.50),
        ("box_03", true) => keys(0.14, 0.27, 0.30, 0.31, 0.56),
        // A flurry: the light uses its quick cross, the heavy its last and longest one. That one
        // never retracts in the clip, so recovery plays the extension backwards.
        ("box_02", false) => keys(0.59, 0.65, 0.66, 0.665, 0.75),
        ("box_02", true) => keys(0.73, 0.81, 0.84, 0.79, 0.745),
        // The leg passes body height on the way up and again on the way down.
        ("front_kick_01", false) => keys(0.20, 0.325, 0.335, 0.62, 0.75),
        ("front_kick_01", true) => keys(0.19, 0.36, 0.43, 0.57, 0.80),
        // A spinning kick. The light has no time to spin: it lifts the leg straight up along the
        // path it comes down on, played backwards.
        ("front_kick_02", false) => keys(0.88, 0.70, 0.69, 0.70, 0.90),
        ("front_kick_02", true) => keys(0.40, 0.68, 0.715, 0.725, 0.95),
        ("slash" | "chop", _) => keys(0.235, 0.315, 0.335, 0.335, 0.53),
        ("cast_a_spell", _) => keys(0.41, 0.50, 0.62, 0.69, 0.84),
        // Meshy clips.
        ("Left_Jab_from_Guard", _) => keys(0.14, 0.30, 0.34, 0.34, 0.60),
        ("Right_Uppercut_from_Guard", _) => keys(0.33, 0.667, 0.75, 0.77, 0.98),
        ("Simple_Kick", _) => keys(0.20, 0.39, 0.43, 0.43, 0.72),
        ("Lunge_Roundhouse_Kick_inplace", _) => keys(0.60, 0.767, 0.79, 0.79, 0.97),
        ("Flying_Fist_Kick", _) => keys(0.55, 0.633, 0.645, 0.645, 0.72),
        ("Triple_Combo_Attack", _) => keys(0.30, 0.36, 0.38, 0.38, 0.47),
        ("Over_Shoulder_Throw", _) => keys(0.13, 0.233, 0.40, 0.45, 0.85),
        ("Charged_Ground_Slam", _) => keys(0.40, 0.56, 0.76, 0.80, 0.97),
        ("Grip_and_Throw_Down", _) => keys(0.60, 0.74, 0.80, 0.80, 0.97),
        ("Charged_Spell_Cast", _) => keys(0.72, 0.90, 0.93, 0.93, 0.99),
        ("mage_soell_cast", _) => keys(0.20, 0.60, 0.78, 0.78, 0.98),
        ("Punch_Forward_with_Both_Fists", _) => keys(0.36, 0.435, 0.62, 0.66, 0.80),
        ("Punch_Combo_3", _) => keys(0.22, 0.30, 0.34, 0.34, 0.50),
        _ => keys(0.10, 0.35, 0.45, 0.45, 0.90),
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0., 1.)
}

fn ratio(tick: f32, total: i32) -> f32 {
    (tick / total.max(1) as f32).clamp(0., 1.)
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powf(1.5)
}

/// Startup gathers speed, so the blow snaps out instead of drifting, and a limb that is still out
/// from the last hit has time to draw back.
fn snap(m: &MotionRenderState) -> f32 {
    ratio(m.tick as f32, m.startup).powi(2)
}

fn total(m: &MotionRenderState) -> i32 {
    m.tick + m.remaining
}

const fn knows_frames(m: &MotionRenderState) -> bool {
    m.startup + m.active + m.recovery > 0
}

fn lunge_progress(m: &MotionRenderState) -> f32 {
    if m.phase == MotionPhase::Strike && m.travel_valid && m.travel_target_raw > 0 {
        let travel = (m.travel_raw as f32 / m.travel_target_raw as f32).clamp(0., 1.);
        (0.5 * snap(m) + 0.5 * travel).min(0.95)
    } else {
        snap(m)
    }
}

fn supports_lunge(clip: &str) -> bool {
    matches!(
        clip,
        "box_01" | "box_02" | "box_03" | "front_kick_01" | "front_kick_02" | "slash" | "chop"
            | "cast_a_spell" | "Left_Jab_from_Guard" | "Right_Uppercut_from_Guard"
            | "Simple_Kick" | "Lunge_Roundhouse_Kick_inplace" | "Triple_Combo_Attack"
            | "Charged_Ground_Slam" | "Charged_Spell_Cast" | "mage_soell_cast"
            | "Punch_Forward_with_Both_Fists" | "Punch_Combo_3"
    )
}

fn strike_fraction(m: &MotionRenderState, k: StrikeKeys, lunge: bool) -> f32 {
    /// Part of a landed throw spent holding on before letting go.
    const GRIP: f32 = 0.35;
    if m.phase == MotionPhase::Throwing {
        let p = ratio(m.tick as f32, total(m));
        return if p < GRIP {
            lerp(k.contact, k.follow, p / GRIP)
        } else {
            lerp(k.retract, k.end, ease_out((p - GRIP) / (1. - GRIP)))
        };
    }
    let active = m.tick - m.startup;
    let recovery = active - m.active;
    if active < 0 {
        lerp(k.windup, k.contact, if lunge { lunge_progress(m) } else { snap(m) })
    } else if recovery < 0 {
        lerp(k.contact, k.follow, ratio(active as f32, m.active))
    } else {
        lerp(k.retract, k.end, ease_out(ratio(recovery as f32, m.recovery)))
    }
}

/// How far out the striking limb is, from 0 at rest to 1 at full extension. `None` when no strike
/// with known frame data is playing.
pub(super) fn strike_extension(m: &MotionRenderState) -> Option<f32> {
    match m.phase {
        MotionPhase::Strike | MotionPhase::Throwing if knows_frames(m) => {
            let unit = keys(0., 1., 1., 1., 0.);
            Some(strike_fraction(m, unit, true))
        }
        _ => None,
    }
}

/// Meters the Tripo3D walk clip covers: four steps by a fighter of average height.
const WALK_CLIP_METERS: f32 = 3.;
/// Default walk stride in Q8 raw units per clip cycle (`3 * 48 * 256`).
const DEFAULT_WALK_STRIDE_RAW: i64 = 3 * 48 * 256;
/// Clip fraction per tick above which steps blur together.
const MAX_WALK_RATE: f32 = 0.0175;
/// Speed at which every fighter leaves the floor, in Q8 px per tick.
const LAUNCH_SPEED: f32 = 3584.;

fn walk_stride_raw(fighter_id: &str) -> i64 {
    match fighter_id {
        "kestrel" => 34099,
        "bruno" => 34789,
        "ilse" => 35535,
        "rook" => 33812,
        "solis" => 35005,
        "vance" => 32271,
        "vesper" => 33843,
        "kuroi" => 32864,
        _ => DEFAULT_WALK_STRIDE_RAW,
    }
}

/// The fraction of `clip` to show, or `None` to let the manifest's own playback speed decide.
/// `ticks` is the motion's age; see [`Motion::ticks`].
#[cfg(test)]
pub(super) fn clip_fraction(clip: &str, m: &MotionRenderState, ticks: f32) -> Option<f32> {
    clip_fraction_with_stride(clip, m, ticks, DEFAULT_WALK_STRIDE_RAW)
}

/// Like [`clip_fraction`], using the measured per-rig walk stride for valid walking motions.
pub(super) fn calibrated_clip_fraction(
    fighter_id: &str,
    clip: &str,
    m: &MotionRenderState,
    ticks: f32,
) -> Option<f32> {
    clip_fraction_with_stride(clip, m, ticks, walk_stride_raw(fighter_id))
}

fn clip_fraction_with_stride(
    clip: &str,
    m: &MotionRenderState,
    ticks: f32,
    walk_stride_raw: i64,
) -> Option<f32> {
    use MotionPhase as P;
    if m.launch_active && m.wall_hold_left > 0 {
        return match clip {
            "hit_to_body_01" => Some(0.32),
            "fall" => Some(0.42),
            "jump" => Some(0.55),
            _ => None,
        };
    }
    if m.launch_active && m.phase == P::Hitstun {
        return match clip {
            "jump" => Some(0.55 - 0.07 * (m.rise_speed as f32 / 3072.).clamp(-1., 1.)),
            "fall" => {
                if m.rise_speed < 0 {
                    Some(0.42 + 0.18 * (-(m.rise_speed as f32) / 4096.).clamp(0., 1.))
                } else {
                    Some(0.42)
                }
            }
            "hit_to_body_01" => {
                if m.rise_speed < 0 {
                    Some(lerp(
                        0.32,
                        0.60,
                        (-(m.rise_speed as f32) / 4096.).clamp(0., 1.),
                    ))
                } else {
                    Some(0.32)
                }
            }
            _ => None,
        };
    }
    Some(match (m.phase, clip) {
        (P::Strike | P::Throwing, _) if knows_frames(m) => {
            strike_fraction(m, strike_keys(clip, m.heavy), supports_lunge(clip))
        }
        (P::WalkForward | P::WalkBack, "walk") if m.travel_valid => {
            let phase = (m.travel_raw as i64).rem_euclid(walk_stride_raw) as f32
                / walk_stride_raw as f32;
            if m.phase == P::WalkBack { 1. - phase } else { phase }
        }
        (P::WalkForward | P::WalkBack, "walk") if m.walk_speed > 0 => {
            let meters = m.walk_speed as f32 / 256. / PIXELS_PER_METER;
            let walked = (ticks * (meters / WALK_CLIP_METERS).min(MAX_WALK_RATE)).fract();
            if m.phase == P::WalkBack { 1. - walked } else { walked }
        }
        // One long stride from the rear leg to the front leg, and the same stride undone. The
        // backdash plants early because its last ticks stand still.
        (P::DashForward, "walk") if m.travel_valid && m.travel_target_raw > 0 => {
            let progress = (m.travel_raw as f32 / m.travel_target_raw as f32).clamp(0., 1.);
            lerp(0.11, 0.37, ease_out(progress))
        }
        (P::DashForward, "walk") => lerp(0.11, 0.37, ease_out(ratio(ticks, total(m)))),
        (P::DashBack, "walk") if m.travel_valid && m.travel_target_raw > 0 => {
            let progress = (m.travel_raw as f32 / m.travel_target_raw as f32).clamp(0., 1.);
            if progress >= 1. { 0.11 } else { lerp(0.37, 0.11, ease_out(progress)) }
        }
        (P::DashBack, "walk") => {
            let p = backdash_progress(ticks, m);
            if p >= 1. { 0.11 } else { lerp(0.37, 0.11, ease_out(p)) }
        }
        // Sink, then follow the jump's arc: legs trail on the way up, tuck at the top, reach down.
        (P::JumpStartup, "jump") => lerp(0.435, 0.46, ratio(ticks, total(m))),
        (P::Airborne, "jump") => {
            let launch = if m.launch_speed_raw != 0 {
                m.launch_speed_raw.abs() as f32
            } else {
                LAUNCH_SPEED
            };
            0.55 - 0.07 * (m.rise_speed as f32 / launch).clamp(-1., 1.)
        }
        (P::Landing, "jump") => lerp(0.625, 0.655, ratio(ticks, total(m))),
        // The fall clip passes through a guarded squat on its way down.
        (P::Crouch, "fall") => 0.44 + 0.003 * (ticks * 0.08).sin(),
        (P::BlockCrouch, "fall") => 0.45,
        // The hit clip opens in a high guard.
        (P::BlockStand, "hit_to_body_01") => lerp(0.12, 0.03, ratio(ticks, total(m))),
        // Already folding on the frame of impact, then back in guard as hitstun ends.
        (P::Hitstun, "hit_to_body_01") => {
            const FOLD: i32 = 4;
            if ticks < FOLD as f32 {
                lerp(0.25, 0.32, ratio(ticks, FOLD))
            } else {
                lerp(0.32, 0.97, ratio(ticks - FOLD as f32, total(m) - FOLD))
            }
        }
        (P::Thrown, "hit_to_body_01") => lerp(0.25, 0.40, ratio(ticks, total(m))),
        // Drop to the floor quickly, then settle.
        (P::Knockdown, "fall") => {
            let drop = (total(m) / 2).clamp(1, 10);
            if ticks < drop as f32 {
                lerp(0.42, 0.60, ratio(ticks, drop))
            } else {
                lerp(0.60, 0.76, ratio(ticks - drop as f32, total(m) - drop))
            }
        }
        // Falling played backwards.
        (P::Getup, "fall") => lerp(0.56, 0.30, ratio(ticks, total(m))),
        (P::Ko, "fall") => {
            if ticks < 16. {
                lerp(0.42, 0.60, ticks / 16.)
            } else {
                lerp(0.60, 0.99, (ticks - 16.) / 70.)
            }
        }
        _ => return None,
    })
}

/// How many ticks the pose showing now takes to dissolve into the start of `to`. 0 cuts.
pub(super) fn fade_ticks(from: MotionPhase, to: &MotionRenderState, hitstop: bool) -> i32 {
    use MotionPhase as P;
    // A blend would freeze halfway for the whole of hitstop, and a new round is a clean cut.
    if hitstop || from.is_final() {
        return 0;
    }
    match to.phase {
        P::Strike => {
            // Cancels start from an extended limb and get a little longer to travel, but every
            // strike must be fully itself by the time it can hit.
            let wanted = if from == P::Strike {
                (to.startup / 2).clamp(2, 4)
            } else {
                (to.startup / 3).clamp(1, 3)
            };
            if knows_frames(to) { wanted.min(to.startup - 1).max(0) } else { wanted }
        }
        P::Throwing | P::Hitstun | P::Thrown | P::BlockStand | P::BlockCrouch => 0,
        P::Knockdown | P::Ko | P::JumpStartup | P::Landing | P::DashForward | P::DashBack => 2,
        P::Airborne | P::Getup => 3,
        P::Neutral | P::WalkForward | P::WalkBack | P::Crouch => match from {
            P::Strike | P::Throwing => 7,
            P::Hitstun | P::BlockStand | P::BlockCrouch | P::Getup => 5,
            _ => 4,
        },
        P::Win => 8,
    }
}

/// Per-rig animation state, on the same entity as its `AnimationPlayer`.
#[derive(Component, Default)]
pub(super) struct Motion {
    phase: MotionPhase,
    serial: u32,
    /// Ticks since the motion began: the simulation's count, or wall-clock time once a round ends.
    pub(super) ticks: f32,
    pub(super) fade: i32,
    /// Pose on screen when the motion began. Fading from a still pose rather than from the old
    /// clip lets a move blend into another run of the same clip, and keeps interrupted fades smooth.
    from: Vec<(Entity, Transform)>,
}

impl Motion {
    /// Share of the new motion in the displayed pose.
    pub(super) fn weight(&self) -> f32 {
        let t = ((self.ticks + 1.) / (self.fade + 1) as f32).clamp(0., 1.);
        // Only settling back down is worth an S-curve; it would make strikes and cancels start late.
        if self.fade > 4 { t * t * (3. - 2. * t) } else { t }
    }
}

/// Notices new motions and remembers the pose they start from. Runs before clips are sampled, while
/// the bones still hold what was last on screen.
pub(super) fn advance(
    mut commands: Commands,
    latest: Res<LatestRenderSnapshot>,
    time: Option<Res<Time>>,
    mut rigs: Query<(Entity, &fighter::Playback, Option<&mut Motion>)>,
    bones: Query<(Entity, &AnimatedBy, &Transform)>,
) {
    let Some(s) = &latest.0 else { return };
    let hitstop = s.hitstop_remaining > 0;
    for (rig, playback, motion) in &mut rigs {
        let Some(f) = s.fighters.iter().find(|f| f.slot == playback.slot) else {
            continue;
        };
        let m = &f.motion;
        let ticks = m.tick as f32;
        let Some(mut motion) = motion else {
            commands.entity(rig).insert(Motion {
                phase: m.phase,
                serial: m.serial,
                ticks: if m.phase.is_final() { 0. } else { ticks },
                ..default()
            });
            continue;
        };
        let began = motion.serial != m.serial || motion.phase != m.phase;
        if began {
            motion.fade = fade_ticks(motion.phase, m, hitstop);
            motion.from.clear();
            if motion.fade > 0 {
                motion.from.extend(
                    bones
                        .iter()
                        .filter(|(_, by, _)| by.0 == rig)
                        .map(|(bone, _, pose)| (bone, *pose)),
                );
            }
            motion.phase = m.phase;
            motion.serial = m.serial;
        }
        motion.ticks = if !m.phase.is_final() {
            ticks
        } else if began {
            0.
        } else if hitstop {
            motion.ticks
        } else {
            motion.ticks + time.as_ref().map_or(0., |t| t.delta_secs()) * assets_meshy::SIM_TICK_HZ
        };
        if m.phase == MotionPhase::Strike && knows_frames(m) && m.tick >= m.startup {
            motion.fade = 0;
            motion.from.clear();
        }
    }
}

/// Mixes the remembered pose into the freshly sampled one.
pub(super) fn blend(rigs: Query<&Motion>, mut bones: Query<&mut Transform>) {
    for motion in &rigs {
        let weight = motion.weight();
        if weight >= 1. {
            continue;
        }
        for (bone, from) in &motion.from {
            if let Ok(mut pose) = bones.get_mut(*bone) {
                pose.translation = from.translation.lerp(pose.translation, weight);
                pose.rotation = from.rotation.slerp(pose.rotation, weight);
                pose.scale = from.scale.lerp(pose.scale, weight);
            }
        }
    }
}

/// Radians the whole body tips towards the way it faces.
pub(super) fn lean(m: &MotionRenderState) -> f32 {
    use MotionPhase as P;
    let left = 1. - ratio(m.tick as f32, total(m));
    // In over three ticks, out over the last third.
    let burst = ratio((m.tick + 1) as f32, 3) * (left * 3.).min(1.);
    match m.phase {
        P::DashForward => 0.28 * burst,
        P::DashBack => -0.20 * burst,
        // Harder hits stun for longer and rock the body further back.
        P::Hitstun => -(total(m) as f32 * 0.009).clamp(0.08, 0.24) * left * left,
        P::BlockStand | P::BlockCrouch => -0.07 * left * left,
        _ => 0.,
    }
}

/// Progress through the moving part of a backdash: `L = (tick + remaining) - 5`.
fn backdash_progress(ticks: f32, m: &MotionRenderState) -> f32 {
    let l = (m.tick + m.remaining) - 5;
    if l <= 0 || ticks >= l as f32 {
        1.
    } else {
        (ticks / l as f32).clamp(0., 1.)
    }
}

/// Meters a backdash lifts off the floor.
pub(super) fn hop(m: &MotionRenderState) -> f32 {
    if m.phase != MotionPhase::DashBack {
        return 0.;
    }
    let p = backdash_progress(m.tick as f32, m);
    if p >= 1. { 0. } else { 0.06 * (p * std::f32::consts::PI).sin() }
}

/// Sideways jitter in meters for the fighter who was hit. It dies down as hitstop runs out; the
/// attacker stays perfectly still.
pub(super) fn shake(phase: MotionPhase, hitstop: i32, tick: i32) -> f32 {
    if hitstop <= 0 || !phase.is_struck() {
        return 0.;
    }
    let size = (0.012 + 0.0025 * hitstop as f32).min(0.045);
    if tick % 2 == 0 { size } else { -size }
}

/// Tips, lifts and shakes whole fighters. `fighter::sync` has just placed them, so this starts
/// from a clean transform every frame.
pub(super) fn body(
    latest: Res<LatestRenderSnapshot>,
    mut leans: Local<([f32; 2], i32)>,
    mut fighters: Query<(&fighter::Fighter, &mut Transform)>,
) {
    let Some(s) = &latest.0 else { return };
    let (leans, last_tick) = &mut *leans;
    let elapsed = (s.tick - *last_tick).clamp(0, 8);
    *last_tick = s.tick;
    let hitstop = s.hitstop_remaining > 0;
    for (rig, mut transform) in &mut fighters {
        let Some(f) = s.fighters.iter().find(|f| f.slot == rig.slot) else {
            continue;
        };
        let Some(current) = leans.get_mut(rig.slot as usize) else {
            continue;
        };
        let target = lean(&f.motion);
        if f.motion.phase.is_struck() {
            *current = target;
        } else if !hitstop {
            // Ease, so an attack out of a dash straightens up instead of popping upright.
            *current = target + (*current - target) * 0.5f32.powi(elapsed);
        }
        let forward = if f.facing_right { 1. } else { -1. };
        transform.rotation = Quat::from_rotation_z(-forward * *current) * transform.rotation;
        transform.translation.x += shake(f.motion.phase, s.hitstop_remaining, s.tick);
        transform.translation.y += hop(&f.motion);
    }
}

#[cfg(test)]
mod tests;
