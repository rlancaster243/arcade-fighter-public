# Audio credits

`hit_light.wav`, `hit_heavy.wav`, `block.wav`, `throw.wav` and `ko.wav` are trimmed, converted
and (for `block`) low-pass filtered excerpts of two CC0 packs from OpenGameArt. CC0 needs no
attribution; credit is given here anyway.

| Clip | Source pack | Source file |
|---|---|---|
| `hit_light` | [37 hits/punches](https://opengameart.org/content/37-hitspunches) (CC0) | `hit10` |
| `hit_heavy` | [37 hits/punches](https://opengameart.org/content/37-hitspunches) (CC0) | `hit22` |
| `block` | [12 wet towel hitting/falling/punching floor sounds](https://opengameart.org/content/12-wet-towel-hittingfallingpunching-floor-sounds) (CC0) | `wet_towel_on_floor-03` |
| `throw` | same wet towel pack | `wet_towel_on_floor-07` |
| `ko` | same wet towel pack | `wet_towel_on_floor-12` (from the floor impact onward) |

The license shown on both OpenGameArt pages is CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/).
The towel pack's bundled `*-info.txt` carries a generic multi-license header (MIT/zlib/BSD);
the OpenGameArt page, which lists CC0, is treated as authoritative.
To stay safe under either reading, its notice is retained here: wet towel sounds
Copyright 2009 Iwan Gabovitch (http://qubodup.net), distributed via OpenGameArt; also offered
under the MIT, zlib and new-BSD licenses, which permit use, modification and redistribution
provided this notice is kept.

Processing is reproducible with `scripts/audio/build_cc0_sfx.py` (macOS `afconvert` plus the
Python standard library): FLAC to 44.1 kHz mono 16-bit WAV, leading silence trimmed, tail faded,
peak-normalised to 0.9. Playback level is set by `gainQ8` in `manifest.json`.

The remaining clips (`special`, `super`, `round_start`, `whiff`, `time_over`, `ambient_bells`)
are synthesized by `FightCore/Tests/ContentTests/L10/helpers/gen_l10_assets.sh`.


## Itch.io combat SFX upgrade (2026-12-22)

`hit_light.wav`, `hit_heavy.wav`, `block.wav`, `special.wav`, `super.wav`, `throw.wav`, `ko.wav` and `whiff.wav`
now come from "Combat & Impacts SFX — 34 Free Sound Effects" by synthforge-sfx
(https://synthforge-sfx.itch.io/combat-impacts-sfx-free), under its royalty-free commercial license;
no attribution is required, and credit is given here anyway. `whiff.wav` (`swing_whoosh_01`) has its
leading ~45 ms of near-silence trimmed. `round_start.wav`, `time_over.wav` and `ambient_bells.wav`
are unchanged synthesized cues. The earlier CC0 and synthesized versions of the 8 replaced clips are
kept outside the repo in the original backup; the notes above describe those earlier versions.
