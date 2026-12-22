//! Presentation metadata (names, archetypes, stat bars, accents) for fighters and stages.
//!
//! The *set* and order of selectable fighters always comes from `FighterRoster`; this table only
//! decorates IDs. Unknown IDs get a neutral, deterministic fallback so new content never breaks
//! the character select screen.

use std::borrow::Cow;

use bevy::prelude::*;

/// Labels for `FighterProfile::stats`, in order.
pub const STAT_LABELS: [&str; 4] = ["POWER", "SPEED", "RANGE", "DEFENSE"];
pub const STAT_MAX: u8 = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct FighterProfile {
    /// Full display name, upper-cased for the arcade type treatment.
    pub name: Cow<'static, str>,
    /// Short name for cards and win banners.
    pub short: Cow<'static, str>,
    pub title: Cow<'static, str>,
    pub archetype: Cow<'static, str>,
    pub tagline: Cow<'static, str>,
    pub health: i32,
    /// POWER, SPEED, RANGE, DEFENSE on a 0..=10 scale.
    pub stats: [u8; 4],
    pub accent: Color,
}

impl FighterProfile {
    pub fn monogram(&self) -> String {
        self.short.chars().take(1).collect()
    }
}

struct Entry {
    id: &'static str,
    name: &'static str,
    short: &'static str,
    title: &'static str,
    archetype: &'static str,
    tagline: &'static str,
    health: i32,
    stats: [u8; 4],
    accent: Color,
}

const ENTRIES: [Entry; 8] = [
    Entry {
        id: "kestrel",
        name: "KESTREL VANE",
        short: "KESTREL",
        title: "THE WHITEOUT",
        archetype: "RUSHDOWN",
        tagline: "Ice-dash pressure up close.",
        health: 900,
        stats: [6, 9, 5, 4],
        accent: Color::srgb(0.30, 0.80, 1.00),
    },
    Entry {
        id: "bruno",
        name: "BRUNO \"ANVIL\" OKAFOR",
        short: "BRUNO",
        title: "THE ANVIL",
        archetype: "GRAPPLER",
        tagline: "Slow steps, crushing throws.",
        health: 1150,
        stats: [9, 3, 4, 10],
        accent: Color::srgb(1.00, 0.52, 0.18),
    },
    Entry {
        id: "ilse",
        name: "SISTER ILSE",
        short: "ILSE",
        title: "THE CLOISTER",
        archetype: "ZONER",
        tagline: "Bead volleys and teleports.",
        health: 950,
        stats: [5, 5, 10, 5],
        accent: Color::srgb(0.74, 0.52, 1.00),
    },
    Entry {
        id: "rook",
        name: "ROOK",
        short: "ROOK",
        title: "GUARD PROTOCOL",
        archetype: "ARMOR / COUNTER",
        tagline: "Absorb the hit, answer harder.",
        health: 1000,
        stats: [9, 5, 6, 7],
        accent: Color::srgb(0.42, 0.90, 0.48),
    },
    Entry {
        id: "solis",
        name: "SOLIS DRAX",
        short: "SOLIS",
        title: "ALL-ROUNDER",
        archetype: "ALL-ROUNDER",
        tagline: "An answer for every range.",
        health: 1000,
        stats: [7, 7, 6, 6],
        accent: Color::srgb(1.00, 0.80, 0.24),
    },
    Entry {
        id: "vance",
        name: "VANCE REYES",
        short: "VANCE",
        title: "WEAPON SPECIALIST",
        archetype: "WEAPON MASTER",
        tagline: "Long reach, steady control.",
        health: 1020,
        stats: [7, 5, 9, 7],
        accent: Color::srgb(0.36, 0.60, 1.00),
    },
    Entry {
        id: "vesper",
        name: "VESPER NYX",
        short: "VESPER",
        title: "MIX-UP TRICKSTER",
        archetype: "TRICKSTER",
        tagline: "Keeps every opponent guessing.",
        health: 920,
        stats: [6, 8, 7, 4],
        accent: Color::srgb(1.00, 0.40, 0.78),
    },
    Entry {
        id: "kuroi",
        name: "KUROI REN",
        short: "KUROI",
        title: "ASSASSIN",
        archetype: "ASSASSIN",
        tagline: "Fast, lethal, and fragile.",
        health: 860,
        stats: [8, 10, 4, 2],
        accent: Color::srgb(0.96, 0.24, 0.34),
    },
];

/// Looks up display metadata for any fighter ID; never fails.
pub fn fighter_profile(id: &str) -> FighterProfile {
    if let Some(e) = ENTRIES.iter().find(|e| e.id.eq_ignore_ascii_case(id)) {
        return FighterProfile {
            name: e.name.into(),
            short: e.short.into(),
            title: e.title.into(),
            archetype: e.archetype.into(),
            tagline: e.tagline.into(),
            health: e.health,
            stats: e.stats,
            accent: e.accent,
        };
    }
    fallback_profile(id)
}

/// Neutral stats, engine-default health (1000), and an accent hue hashed from the ID.
fn fallback_profile(id: &str) -> FighterProfile {
    let words: Vec<String> = id
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_uppercase)
        .collect();
    let (name, short) = if words.is_empty() {
        ("UNKNOWN".to_string(), "UNKNOWN".to_string())
    } else {
        (words.join(" "), words[0].clone())
    };
    // FNV-1a: stable across platforms and runs, unlike `DefaultHasher`.
    let hash = id.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    FighterProfile {
        name: name.into(),
        short: short.into(),
        title: "NEW CHALLENGER".into(),
        archetype: "CHALLENGER".into(),
        tagline: "A new challenger approaches.".into(),
        health: 1000,
        stats: [5; 4],
        accent: Color::hsl((hash % 360) as f32, 0.85, 0.64),
    }
}

/// Display name for a stage ID (`stage1`, `stage2`, ...).
pub fn stage_name(stage_id: &str) -> String {
    match stage_id {
        "stage1" => "GLACIER FORGE QUARRY".to_string(),
        "stage2" => "BELL TOWER CLOISTER".to_string(),
        "stage3" => "NEON HARBOR DRYDOCK".to_string(),
        "stage4" => "SUNSPIRE DESERT RUINS".to_string(),
        other => other.replace(['_', '-'], " ").to_ascii_uppercase(),
    }
}

/// Display name for a `MatchSetup::stage_index`, wrapped the same way the match loader wraps it.
pub fn stage_name_for_index(index: usize) -> String {
    stage_name(crate::STAGE_IDS[index % crate::STAGE_IDS.len()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_logic::{FighterRoster, MatchSimulationFactory};
    use fight_core::ContentPaths;

    #[test]
    fn known_fighters_have_rich_metadata() {
        let expected = [
            ("kestrel", "KESTREL VANE", "RUSHDOWN", 900),
            ("bruno", "BRUNO \"ANVIL\" OKAFOR", "GRAPPLER", 1150),
            ("ilse", "SISTER ILSE", "ZONER", 950),
            ("rook", "ROOK", "ARMOR / COUNTER", 1000),
            ("solis", "SOLIS DRAX", "ALL-ROUNDER", 1000),
            ("vance", "VANCE REYES", "WEAPON MASTER", 1020),
            ("vesper", "VESPER NYX", "TRICKSTER", 920),
            ("kuroi", "KUROI REN", "ASSASSIN", 860),
        ];
        for (id, name, archetype, hp) in expected {
            let p = fighter_profile(id);
            assert_eq!(p.name, name);
            assert_eq!(p.archetype, archetype);
            assert_eq!(p.health, hp);
            assert!(p.stats.iter().all(|s| (1..=STAT_MAX).contains(s)), "{id}");
        }
    }

    /// The hand-written names and HP must not drift from the shipped fighter data.
    #[test]
    fn shipped_metadata_matches_fighter_content() {
        let root = ContentPaths::repo_root();
        for id in FighterRoster::ENTRIES {
            let def = MatchSimulationFactory::load_fighter(id, &root);
            let p = fighter_profile(id);
            assert_eq!(p.health, def.health, "{id} health");
            assert_eq!(p.name, def.display_name.to_uppercase(), "{id} name");
        }
    }

    #[test]
    fn unknown_fighter_falls_back_deterministically() {
        let a = fighter_profile("iron_monk");
        assert_eq!(a, fighter_profile("iron_monk"));
        assert_eq!(a.name, "IRON MONK");
        assert_eq!(a.short, "IRON");
        assert_eq!(a.monogram(), "I");
        assert_eq!(a.health, 1000);
        assert_ne!(a.accent, fighter_profile("tide_caller").accent);
        assert_eq!(fighter_profile("").name, "UNKNOWN");
    }

    #[test]
    fn every_selectable_fighter_resolves() {
        for i in 0..FighterRoster::count() {
            let p = fighter_profile(FighterRoster::id(i as isize));
            assert!(!p.name.is_empty() && !p.monogram().is_empty());
        }
    }

    #[test]
    fn stage_index_wraps_like_the_match_loader() {
        assert_eq!(stage_name_for_index(0), "GLACIER FORGE QUARRY");
        assert_eq!(stage_name_for_index(1), "BELL TOWER CLOISTER");
        assert_eq!(stage_name_for_index(2), "NEON HARBOR DRYDOCK");
        assert_eq!(stage_name_for_index(3), "SUNSPIRE DESERT RUINS");
        assert_eq!(stage_name_for_index(4), stage_name_for_index(0));
    }
}
