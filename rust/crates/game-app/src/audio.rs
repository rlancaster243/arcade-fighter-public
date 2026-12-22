use std::collections::{BTreeMap, HashMap};
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
use std::path::Path;

use app_logic::{CombatPresentation, MoveMetadataTable};
use bevy::audio::{PlaybackMode, Volume};
use bevy::prelude::*;
use fight_core::{FighterDef, GameEvent, GameEventKind, GameSnapshot, MoveInputKind};
use serde::Deserialize;

#[cfg(target_arch = "wasm32")]
const EMBEDDED_AUDIO_MANIFEST: &[u8] =
    include_bytes!("../../../../Content/Audio/manifest.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AudioManifestFile {
    clips: Vec<AudioClipEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AudioClipEntry {
    id: String,
    file: String,
    gain_q8: i32,
    #[serde(rename = "loop", default)]
    looping: bool,
}

#[derive(Debug, Clone)]
pub struct LoadedSfxClip {
    pub handle: Handle<AudioSource>,
    pub gain: f32,
    pub looping: bool,
}

/// Tracks whether browser autoplay audio has been unlocked by a user gesture.
/// Always unlocked on native targets; unlocks on the first key, mouse, touch,
/// or gamepad press on `wasm32` so audio never fails or panics before interaction.
#[derive(Resource, Debug, Clone)]
pub struct AudioUnlockState {
    pub unlocked: bool,
}

impl Default for AudioUnlockState {
    fn default() -> Self {
        Self {
            unlocked: !cfg!(target_arch = "wasm32"),
        }
    }
}

pub fn unlock_audio_on_gesture(
    mut state: ResMut<AudioUnlockState>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    gamepads: Query<&Gamepad>,
) {
    if state.unlocked {
        return;
    }
    let interacted = keys.get_just_pressed().next().is_some()
        || mouse.get_just_pressed().next().is_some()
        || touches.any_just_pressed()
        || gamepads
            .iter()
            .any(|g| g.get_just_pressed().next().is_some());
    if interacted {
        state.unlocked = true;
    }
}

/// Loaded WAV clip table from `Content/Audio/manifest.json`.
#[derive(Resource, Default)]
pub struct SfxBank {
    pub clips: HashMap<String, LoadedSfxClip>,
    pub active_ambient_stage: Option<String>,
}

#[derive(Component)]
pub struct AmbientStageAudio;

impl SfxBank {
    fn from_manifest_bytes(bytes: &[u8], asset_server: &AssetServer) -> Self {
        let Ok(parsed) = serde_json::from_slice::<AudioManifestFile>(bytes) else {
            return Self::default();
        };

        let mut clips = HashMap::new();
        for entry in parsed.clips {
            let uri = format!("content://Audio/{}", entry.file);
            let handle: Handle<AudioSource> = asset_server.load(uri);
            let gain = (entry.gain_q8.clamp(0, 512) as f32) / 256.0;
            clips.insert(
                entry.id,
                LoadedSfxClip {
                    handle,
                    gain,
                    looping: entry.looping,
                },
            );
        }

        Self {
            clips,
            active_ambient_stage: None,
        }
    }

    pub fn load_from_content(content_dir: &Path, asset_server: &AssetServer) -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = content_dir;
            Self::from_manifest_bytes(EMBEDDED_AUDIO_MANIFEST, asset_server)
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let manifest_path = content_dir.join("Audio").join("manifest.json");
            let Ok(bytes) = fs::read(&manifest_path) else {
                return Self::default();
            };
            Self::from_manifest_bytes(&bytes, asset_server)
        }
    }

    pub fn play_clip(
        &self,
        commands: &mut Commands,
        clip_id: &str,
        master_volume: f32,
        audio_unlocked: bool,
    ) {
        if !audio_unlocked {
            return;
        }
        let Some(clip) = self.clips.get(clip_id) else {
            return;
        };
        let linear = (clip.gain * master_volume).clamp(0.0, 2.0);
        if linear <= 0.001 {
            return;
        }
        commands.spawn((
            AudioPlayer::new(clip.handle.clone()),
            PlaybackSettings {
                mode: PlaybackMode::Despawn,
                volume: Volume::Linear(linear),
                ..default()
            },
        ));
    }
}

/// Maps deduplicated `fight_core::GameEvent`s to `Content/Audio/manifest.json` clip IDs
/// matching Swift `SFXEventPlayer`. Normals sound heavy exactly when they look heavy.
pub fn clip_id_for_event(
    event: &GameEvent,
    snapshot: &GameSnapshot,
    move_meta: Option<&MoveMetadataTable>,
    definitions: &BTreeMap<String, FighterDef>,
) -> Option<&'static str> {
    match event.kind {
        GameEventKind::Hit => {
            if let Some(table) = move_meta {
                match table.move_input_kind_for_event(event, snapshot) {
                    Some(MoveInputKind::SuperMove) => return Some("super"),
                    Some(MoveInputKind::Special) => return Some("special"),
                    _ => {}
                }
            }
            if CombatPresentation::is_heavy(event, snapshot, definitions) {
                Some("hit_heavy")
            } else {
                Some("hit_light")
            }
        }
        GameEventKind::Block | GameEventKind::Chip | GameEventKind::ArmorAbsorb => Some("block"),
        GameEventKind::ThrowHit => Some("throw"),
        GameEventKind::Knockdown => Some("hit_heavy"),
        GameEventKind::RoundStart => Some("round_start"),
        GameEventKind::RoundEnd | GameEventKind::MatchWin => Some("ko"),
        GameEventKind::TimeOver => Some("time_over"),
        GameEventKind::Whiff => Some("whiff"),
        GameEventKind::None => None,
    }
}

/// Spawns or swaps looping stage ambient audio (e.g. `ambient_bells` on `stage2`).
pub fn sync_stage_ambient(
    commands: &mut Commands,
    bank: &mut SfxBank,
    ambient_query: &Query<Entity, With<AmbientStageAudio>>,
    stage_id: Option<&str>,
    master_volume: f32,
    audio_unlocked: bool,
) {
    let desired = if audio_unlocked {
        stage_id.map(str::to_string)
    } else {
        None
    };
    if bank.active_ambient_stage == desired {
        return;
    }
    for entity in ambient_query.iter() {
        commands.entity(entity).despawn();
    }
    bank.active_ambient_stage = desired.clone();

    if desired.as_deref() == Some("stage2") {
        if let Some(clip) = bank.clips.get("ambient_bells") {
            let linear = (clip.gain * master_volume * 0.65).clamp(0.0, 1.5);
            if linear > 0.001 {
                commands.spawn((
                    AmbientStageAudio,
                    AudioPlayer::new(clip.handle.clone()),
                    PlaybackSettings {
                        mode: if clip.looping {
                            PlaybackMode::Loop
                        } else {
                            PlaybackMode::Once
                        },
                        volume: Volume::Linear(linear),
                        ..default()
                    },
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use app_logic::{CombatPresentation, MatchSimulationFactory, MoveMetadataTable};
    use bevy::audio::{AudioSource, Decodable, Source};
    use fight_core::{
        ComboScaling, ContentPaths, GameEvent, GameEventKind, GameSnapshot, PlayerSlot,
    };

    use super::clip_id_for_event;

    #[test]
    fn hit_sound_follows_strength_not_scaled_damage() {
        let kestrel = MatchSimulationFactory::load_fighter("kestrel", &ContentPaths::repo_root());
        let meta = MoveMetadataTable::from_fighter_defs(std::slice::from_ref(&kestrel));
        let authored = |id: &str| kestrel.moves.iter().find(|m| m.id == id).unwrap().damage;
        // The seventh attack of a combo.
        let scaled = |id: &str| ComboScaling::damage(authored(id), 7, false);
        let (hp, hk) = (scaled("norm_hp"), scaled("norm_hk"));
        assert!(hp.max(hk) < CombatPresentation::HEAVY_DAMAGE_THRESHOLD);

        let definitions = BTreeMap::from([("kestrel".to_string(), kestrel.clone())]);
        let snapshot = GameSnapshot {
            fighter_ids: vec!["kestrel".to_string(), "kestrel".to_string()],
            ..Default::default()
        };
        for attacker in PlayerSlot::ALL {
            for (move_id, damage, clip) in [
                ("norm_hp", authored("norm_hp"), "hit_heavy"),
                ("norm_hp", hp, "hit_heavy"),
                ("norm_hk", hk, "hit_heavy"),
                ("norm_lp", 200, "hit_light"),
                ("norm_lk", 200, "hit_light"),
                ("sp_rime_hk", 10, "special"),
                ("super_whiteout", 10, "super"),
                // Projectiles are not in the move list, so their damage decides.
                ("projectile_1", CombatPresentation::HEAVY_DAMAGE_THRESHOLD, "hit_heavy"),
                ("projectile_1", CombatPresentation::HEAVY_DAMAGE_THRESHOLD - 1, "hit_light"),
            ] {
                let event = GameEvent {
                    kind: GameEventKind::Hit,
                    tick: 1,
                    attacker,
                    defender: attacker.opponent(),
                    move_id: move_id.to_string(),
                    damage,
                };
                assert_eq!(
                    clip_id_for_event(&event, &snapshot, Some(&meta), &definitions),
                    Some(clip),
                    "{move_id} for {damage}"
                );
            }
        }
    }

    /// Proves Bevy's `wav` feature is enabled so shipped 16-bit PCM WAV clips decode
    /// instead of panicking with `UnrecognizedFormat` (native and web).
    #[test]
    fn shipped_pcm_wav_decodes_via_bevy_audio_source() {
        let files = [
            "hit_light.wav",
            "hit_heavy.wav",
            "block.wav",
            "ko.wav",
            "ambient_bells.wav",
        ];
        for file in files {
            let bytes: &'static [u8] = match file {
                "hit_light.wav" => include_bytes!("../../../../Content/Audio/hit_light.wav"),
                "hit_heavy.wav" => include_bytes!("../../../../Content/Audio/hit_heavy.wav"),
                "block.wav" => include_bytes!("../../../../Content/Audio/block.wav"),
                "ko.wav" => include_bytes!("../../../../Content/Audio/ko.wav"),
                "ambient_bells.wav" => include_bytes!("../../../../Content/Audio/ambient_bells.wav"),
                _ => unreachable!(),
            };
            assert!(bytes.len() > 44 && &bytes[0..4] == b"RIFF", "{file} is a RIFF WAV");
            let source = AudioSource { bytes: bytes.into() };
            let mut decoder = Decodable::decoder(&source);
            let samples = decoder.by_ref().take(4096).count();
            assert!(samples > 0, "{file} decoded to zero samples");
            assert!(decoder.sample_rate().get() > 0, "{file} has a sample rate");
            assert!(decoder.channels().get() > 0, "{file} has channels");
        }
    }
}
