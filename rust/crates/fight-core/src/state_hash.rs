use crate::contracts::GameSnapshot;

/// FNV-1a 64-bit hash over canonical `GameSnapshot` bytes.
pub struct StateHash;

impl StateHash {
    const OFFSET_BASIS: u64 = 0xCBF2_9CE4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01B3;

    pub fn fnv1a64(data: &[u8]) -> u64 {
        let mut hash = Self::OFFSET_BASIS;
        for &byte in data {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(Self::PRIME);
        }
        hash
    }

    pub fn canonical_bytes(snapshot: &GameSnapshot) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(512);
        Self::append_varint_i32(snapshot.tick, &mut bytes);
        Self::append_varint_i64(snapshot.rng.state as i64, &mut bytes);
        Self::append_string_list(&snapshot.fighter_ids, &mut bytes);
        Self::append_varint_i32(snapshot.fighter_start_health.len() as i32, &mut bytes);
        for &health in &snapshot.fighter_start_health {
            Self::append_varint_i32(health, &mut bytes);
        }
        for f in &snapshot.fighters {
            Self::append_varint_i32(f.kind as i32, &mut bytes);
            Self::append_varint_i32(f.timer, &mut bytes);
            Self::append_varint_i32(f.position.x.raw, &mut bytes);
            Self::append_varint_i32(f.position.y.raw, &mut bytes);
            Self::append_varint_i32(f.velocity.x.raw, &mut bytes);
            Self::append_varint_i32(f.velocity.y.raw, &mut bytes);
            bytes.push(u8::from(f.facing_right));
            Self::append_varint_i32(f.health, &mut bytes);
            Self::append_varint_i32(f.meter, &mut bytes);
            Self::append_string(&f.active_move_id, &mut bytes);
            Self::append_string(&f.executing_move_id, &mut bytes);
            Self::append_varint_i32(f.state_tick, &mut bytes);
            bytes.push(u8::from(f.attack_contact));
            bytes.push(u8::from(f.strike_spent));
            Self::append_varint_i32(f.armor_remaining, &mut bytes);
            Self::append_string(&f.buffered_move_id, &mut bytes);
            Self::append_varint_i32(f.buffer_ticks, &mut bytes);
            Self::append_varint_i32(f.momentum_x, &mut bytes);
            Self::append_varint_i32(f.pushback_remaining, &mut bytes);
            Self::append_varint_i32(f.combo_count, &mut bytes);
        }
        Self::append_varint_i32(snapshot.projectiles.len() as i32, &mut bytes);
        for p in &snapshot.projectiles {
            Self::append_varint_i32(p.id as i32, &mut bytes);
            Self::append_varint_i32(p.owner as i32, &mut bytes);
            Self::append_varint_i32(p.position.x.raw, &mut bytes);
            Self::append_varint_i32(p.position.y.raw, &mut bytes);
            Self::append_varint_i32(p.velocity.x.raw, &mut bytes);
            Self::append_varint_i32(p.velocity.y.raw, &mut bytes);
            Self::append_varint_i32(p.damage, &mut bytes);
            Self::append_varint_i32(p.lifetime_ticks, &mut bytes);
            bytes.push(u8::from(p.active));
            bytes.push(u8::from(p.hits_airborne));
            Self::append_varint_i32(p.impact.hitstun, &mut bytes);
            Self::append_varint_i32(p.impact.blockstun, &mut bytes);
            Self::append_varint_i32(p.impact.pushback_hit, &mut bytes);
            Self::append_varint_i32(p.impact.pushback_block, &mut bytes);
            Self::append_varint_i32(p.impact.hitstop, &mut bytes);
            Self::append_varint_i32(p.impact.meter_gain, &mut bytes);
            Self::append_varint_i32(p.impact.strength as i32, &mut bytes);
        }
        let r = &snapshot.rules;
        Self::append_varint_i32(r.round_number, &mut bytes);
        Self::append_varint_i32(r.p1_rounds_won, &mut bytes);
        Self::append_varint_i32(r.p2_rounds_won, &mut bytes);
        Self::append_varint_i32(r.round_tick, &mut bytes);
        Self::append_varint_i32(r.hitstop_remaining, &mut bytes);
        bytes.push(u8::from(r.round_over));
        bytes.push(u8::from(r.match_over));
        if let Some(w) = r.winner {
            bytes.push(1);
            bytes.push(w as u8);
        } else {
            bytes.push(0);
        }
        Self::append_varint_i32(snapshot.events.len() as i32, &mut bytes);
        for e in &snapshot.events {
            Self::append_varint_i32(e.kind as i32, &mut bytes);
            Self::append_varint_i32(e.tick, &mut bytes);
            Self::append_varint_i32(e.attacker as i32, &mut bytes);
            Self::append_varint_i32(e.defender as i32, &mut bytes);
            Self::append_string(&e.move_id, &mut bytes);
            Self::append_varint_i32(e.damage, &mut bytes);
        }
        let has_slide_profile = snapshot.fighters.iter().any(|f| {
            f.slide_total_ticks != 0 || f.slide_ticks_left != 0 || f.slide_keep_q8 != 0
        });
        let has_launch_state = snapshot.fighters.iter().any(|f| {
            f.launch_active
                || f.juggle_count != 0
                || f.launch_gravity != 0
                || f.bounce_y != 0
                || f.wall_splat_ticks != 0
                || f.wall_hold_left != 0
                || f.secondary_used
        });
        if has_slide_profile || has_launch_state {
            bytes.extend_from_slice(b"AFP1");
            if has_slide_profile {
                bytes.push(1);
                Self::append_varint_i32(snapshot.fighters.len() as i32, &mut bytes);
                for f in &snapshot.fighters {
                    Self::append_varint_i32(f.slide_total_ticks, &mut bytes);
                    Self::append_varint_i32(f.slide_ticks_left, &mut bytes);
                    Self::append_varint_i32(f.slide_keep_q8, &mut bytes);
                }
            }
            if has_launch_state {
                bytes.push(2);
                Self::append_varint_i32(snapshot.fighters.len() as i32, &mut bytes);
                for f in &snapshot.fighters {
                    bytes.push(u8::from(f.launch_active));
                    Self::append_varint_i32(f.juggle_count, &mut bytes);
                    Self::append_varint_i32(f.launch_gravity, &mut bytes);
                    Self::append_varint_i32(f.bounce_y, &mut bytes);
                    Self::append_varint_i32(f.wall_splat_ticks, &mut bytes);
                    Self::append_varint_i32(f.wall_hold_left, &mut bytes);
                    bytes.push(u8::from(f.secondary_used));
                }
            }
        }
        bytes
    }

    pub fn hash(snapshot: &GameSnapshot) -> u64 {
        Self::fnv1a64(&Self::canonical_bytes(snapshot))
    }

    fn append_varint_i32(value: i32, bytes: &mut Vec<u8>) {
        Self::append_varint_i64(i64::from(value), bytes);
    }

    fn append_varint_i64(mut v: i64, bytes: &mut Vec<u8>) {
        loop {
            if (-64..64).contains(&v) {
                bytes.push(v as u8);
                return;
            }
            bytes.push(((v & 0x7F) | 0x80) as u8);
            v >>= 7;
        }
    }

    fn append_string(s: &str, bytes: &mut Vec<u8>) {
        let utf8 = s.as_bytes();
        Self::append_varint_i32(utf8.len() as i32, bytes);
        bytes.extend_from_slice(utf8);
    }

    fn append_string_list(list: &[String], bytes: &mut Vec<u8>) {
        Self::append_varint_i32(list.len() as i32, bytes);
        for s in list {
            Self::append_string(s, bytes);
        }
    }
}
