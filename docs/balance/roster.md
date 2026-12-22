# Roster balance report

Generated from the shipped `fighter.json` files. Rules behind the numbers are in
[`../strike-mechanics.md`](../strike-mechanics.md); field meanings are in [`../fighter-schema.md`](../fighter-schema.md).

Advantage is in ticks (60 Hz): positive means the attacker recovers first. `KD` knocks down. `S/A/R` is
startup / active / recovery. Reach and step are in px; a standing opponent's body starts 25 px in front of
their anchor.

## 1. Character stats

| Fighter | Archetype | Health | Walk F / B (Q8) | Moves |
|---|---|---|---|---|
| Kestrel Vane | rushdown | 900 | 640 / 768 | 10 |
| Bruno "Anvil" Okafor | grappler | 1150 | 320 / 512 | 8 |
| Sister Ilse | zoner | 950 | 448 / 512 | 10 |
| Rook | armor/counter | 1000 | 448 / 512 | 9 |
| Solis Drax | all-rounder | 1000 | 512 / 576 | 12 |
| Vance Reyes | polearm duelist | 1020 | 384 / 448 | 10 |
| Vesper Nyx | mix-up trickster | 920 | 576 / 704 | 12 |
| Kuroi Ren | assassin | 860 | 832 / 896 | 12 |

## 2. Normals and throws

| Fighter | Button | S/A/R | Damage | On hit | On block | Reach | Step | Push hit / block | Hitstop |
|---|---|---|---|---|---|---|---|---|---|
| Kestrel Vane | LP | 4/3/6 | 48 | +6 | -1 | 54 | 14 | 14 / 14 | 7 |
| Kestrel Vane | HP | 7/3/14 | 92 | +2 | -7 | 60 | 26 | 22 / 24 | 12 |
| Kestrel Vane | LK | 5/3/9 | 62 | +5 | -3 | 58 | 18 | 16 / 16 | 9 |
| Kestrel Vane | HK | 9/4/15 | 94 | +3 | -8 | 62 | 26 | 26 / 26 | 12 |
| Kestrel Vane | LP+LK | 5/2/24 | 130 | KD | — | 25 | 0 | 40 / — | 9 |
| Bruno "Anvil" Okafor | LP | 5/3/7 | 60 | +7 | -1 | 56 | 14 | 12 / 12 | 8 |
| Bruno "Anvil" Okafor | HP | 9/4/16 | 128 | +2 | -7 | 62 | 28 | 20 / 20 | 13 |
| Bruno "Anvil" Okafor | LK | 6/3/10 | 78 | +6 | -3 | 60 | 18 | 14 / 14 | 10 |
| Bruno "Anvil" Okafor | HK | 11/4/17 | 134 | +3 | -8 | 64 | 30 | 24 / 22 | 13 |
| Bruno "Anvil" Okafor | LP+LK | 5/2/24 | 165 | KD | — | 25 | 0 | 40 / — | 9 |
| Sister Ilse | LP | 4/3/7 | 46 | +6 | -1 | 52 | 6 | 18 / 20 | 7 |
| Sister Ilse | HP | 8/3/14 | 94 | +2 | -7 | 76 | 8 | 36 / 34 | 12 |
| Sister Ilse | LK | 5/3/9 | 60 | +5 | -3 | 62 | 8 | 24 / 24 | 9 |
| Sister Ilse | HK | 9/4/15 | 96 | +3 | -8 | 74 | 8 | 38 / 34 | 12 |
| Sister Ilse | LP+LK | 5/2/24 | 120 | KD | — | 25 | 0 | 40 / — | 9 |
| Rook | LP | 5/3/7 | 50 | +7 | -1 | 54 | 10 | 16 / 16 | 7 |
| Rook | HP | 10/3/16 | 118 | +2 | -7 | 60 | 22 | 30 / 28 | 12 |
| Rook | LK | 6/3/9 | 66 | +6 | -3 | 58 | 12 | 18 / 18 | 9 |
| Rook | HK | 9/4/15 | 92 | +3 | -8 | 62 | 18 | 28 / 26 | 12 |
| Rook | LP+LK | 5/2/24 | 130 | KD | — | 25 | 0 | 40 / — | 9 |
| Solis Drax | LP | 4/3/6 | 48 | +6 | -1 | 52 | 12 | 14 / 14 | 7 |
| Solis Drax | HP | 8/3/14 | 94 | +2 | -7 | 58 | 22 | 24 / 24 | 12 |
| Solis Drax | LK | 5/3/9 | 62 | +5 | -3 | 56 | 16 | 16 / 16 | 9 |
| Solis Drax | HK | 9/4/15 | 98 | +3 | -8 | 60 | 24 | 26 / 26 | 12 |
| Solis Drax | LP+LK | 5/2/24 | 130 | KD | — | 25 | 0 | 40 / — | 9 |
| Vance Reyes | LP | 6/3/8 | 52 | +8 | -1 | 74 | 8 | 18 / 18 | 7 |
| Vance Reyes | HP | 10/4/17 | 104 | +2 | -7 | 92 | 14 | 30 / 28 | 12 |
| Vance Reyes | LK | 7/3/10 | 58 | +7 | -3 | 60 | 10 | 20 / 20 | 9 |
| Vance Reyes | HK | 12/4/18 | 102 | +3 | -8 | 88 | 14 | 32 / 28 | 12 |
| Vance Reyes | LP+LK | 5/2/24 | 130 | KD | — | 25 | 0 | 40 / — | 9 |
| Vesper Nyx | LP | 4/3/6 | 48 | +6 | -1 | 50 | 12 | 14 / 14 | 7 |
| Vesper Nyx | HP | 8/3/13 | 96 | +2 | -7 | 58 | 22 | 22 / 22 | 12 |
| Vesper Nyx | LK | 5/3/8 | 64 | +5 | -3 | 56 | 14 | 16 / 16 | 9 |
| Vesper Nyx | HK | 9/3/14 | 100 | +3 | -8 | 60 | 24 | 24 / 24 | 12 |
| Vesper Nyx | LP+LK | 5/2/24 | 125 | KD | — | 25 | 0 | 40 / — | 9 |
| Kuroi Ren | LP | 3/2/6 | 44 | +5 | -1 | 54 | 14 | 12 / 12 | 6 |
| Kuroi Ren | HP | 6/4/13 | 48+54 | +2 | -7 | 58 | 24 | 20 / 20 | 11 |
| Kuroi Ren | LK | 4/3/8 | 62 | +4 | -3 | 56 | 18 | 14 / 14 | 8 |
| Kuroi Ren | HK | 8/5/14 | 52+58 | +3 | -8 | 60 | 26 | 22 / 22 | 11 |
| Kuroi Ren | LP+LK | 5/2/24 | 115 | KD | — | 25 | 0 | 40 / — | 9 |

## 3. Specials and supers

| Fighter | Move | Input | S/A/R | Damage | On hit | On block | Travel | Guard | Properties |
|---|---|---|---|---|---|---|---|---|---|
| Kestrel Vane | Rime Slide | 236+LK | 8/8/15 | 86 | +2 | -9 | 72 | low | — |
| Kestrel Vane | Rime Slide | 236+HK | 11/10/19 | 102 | KD | -13 | 116 | low | — |
| Kestrel Vane | Crag Hook | 623+LP | 5/6/20 | 96 | KD | -18 | 14 | high | — |
| Kestrel Vane | Crag Hook | 623+HP | 6/7/26 | 122 | KD | -24 | 20 | high | invulnerable 0–5 |
| Kestrel Vane | Whiteout Line | 236236+P | 5/12/22 | 44+44+44+44+98 | KD | -15 | 110 | mid | invulnerable 0–4 |
| Bruno "Anvil" Okafor | Forge Quake | 214+P | 13/2/19 | 96 | +1 | -5 | 0 | mid | projectile 1024 speed, 96 damage, ground only |
| Bruno "Anvil" Okafor | Bellows Lift | 236+K | 5/3/24 | 160 | KD | — | 26 | throw | command grab |
| Bruno "Anvil" Okafor | Anvil Drop | 236236+P | 6/4/30 | 320 | KD | — | 36 | throw | invulnerable 0–5; command grab |
| Sister Ilse | Prayer Bead | 236+LP | 12/3/17 | 72 | +0 | -5 | 0 | mid | projectile 768 speed, 72 damage |
| Sister Ilse | Prayer Bead | 236+HP | 13/3/19 | 86 | -2 | -7 | 0 | mid | projectile 1792 speed, 86 damage |
| Sister Ilse | Vesper Step | 214+LK | 5/1/16 | — | — | — | 36 | — | — |
| Sister Ilse | Vesper Step | 214+HK | 5/1/16 | — | — | — | -36 | — | — |
| Sister Ilse | Rosary Storm | 236236+P | 6/6/24 | 66 | -6 | -12 | 0 | mid | projectile 1280 speed, 66 damage x4 |
| Rook | Rocket Jab | 236+LP | 8/4/15 | 94 | +1 | -9 | 46 | mid | — |
| Rook | Rocket Jab | 236+HP | 12/5/21 | 122 | KD | -12 | 72 | mid | armor 1 |
| Rook | Guard Protocol | 214+P | 4/8/14 | — | — | — | 0 | — | counter 0–11 into rook_norm_hp |
| Rook | Overclock Barrage | 236236+K | 5/11/22 | 46+46+46+46+96 | KD | -15 | 86 | mid | invulnerable 0–4 |
| Solis Drax | Sunflare Bolt | 236+LP | 12/3/20 | 62 | -3 | -8 | 0 | mid | projectile 896 speed, 62 damage |
| Solis Drax | Sunflare Bolt | 236+HP | 14/3/21 | 76 | -4 | -9 | 0 | mid | projectile 1536 speed, 76 damage |
| Solis Drax | Dawnbreak Arc | 623+LP | 5/6/20 | 94 | KD | -18 | 16 | high | — |
| Solis Drax | Dawnbreak Arc | 623+HP | 5/7/27 | 122 | KD | -25 | 22 | high | invulnerable 0–4 |
| Solis Drax | Corona Drive | 214+LK | 9/5/14 | 88 | +2 | -7 | 66 | mid | — |
| Solis Drax | Corona Drive | 214+HK | 13/7/18 | 54+66 | KD | -11 | 112 | mid | — |
| Solis Drax | Zenith Burst | 236236+P | 6/11/24 | 44+44+44+44+98 | KD | -17 | 34 | mid | invulnerable 0–5 |
| Vance Reyes | Crescent Reave | 236+LP | 10/4/17 | 92 | +1 | -9 | 24 | mid | — |
| Vance Reyes | Crescent Reave | 236+HP | 13/7/20 | 54+68 | KD | -12 | 40 | mid | — |
| Vance Reyes | Vaulting Lance | 236+LK | 11/4/16 | 94 | +2 | -8 | 56 | mid | — |
| Vance Reyes | Vaulting Lance | 236+HK | 14/5/19 | 118 | KD | -11 | 88 | mid | — |
| Vance Reyes | Horizon Cleaver | 236236+P | 8/12/24 | 58+58+58+110 | KD | -17 | 60 | mid | invulnerable 0–7 |
| Vesper Nyx | Gloamfall | 236+LP | 14/4/14 | 92 | +2 | -6 | 46 | mid | overhead |
| Vesper Nyx | Gloamfall | 236+HP | 17/4/16 | 116 | +3 | -9 | 70 | mid | overhead |
| Vesper Nyx | Undertow Reap | 236+LK | 8/4/13 | 82 | +2 | -7 | 44 | low | — |
| Vesper Nyx | Undertow Reap | 236+HK | 10/7/17 | 46+62 | KD | -11 | 74 | low | — |
| Vesper Nyx | Hollow Step | 214+LK | 4/1/13 | — | — | — | 80 | — | invulnerable 2–6 |
| Vesper Nyx | Hollow Step | 214+HK | 4/1/13 | — | — | — | -80 | — | invulnerable 2–6 |
| Vesper Nyx | Midnight Masquerade | 236236+K | 6/13/22 | 38+38+38+38+38+96 | KD | -15 | 92 | mid | invulnerable 0–5 |
| Kuroi Ren | Static Rend | 236+LP | 7/5/14 | 42+50 | +1 | -7 | 58 | mid | — |
| Kuroi Ren | Static Rend | 236+HP | 9/9/18 | 36+36+56 | KD | -11 | 96 | mid | — |
| Kuroi Ren | Arc Talon | 623+LK | 5/6/20 | 42+54 | KD | -15 | 16 | high | — |
| Kuroi Ren | Arc Talon | 623+HK | 5/7/26 | 50+68 | KD | -21 | 22 | high | invulnerable 0–4 |
| Kuroi Ren | Ghostwire Dash | 214+LK | 3/1/9 | — | — | — | 84 | — | invulnerable 1–3 |
| Kuroi Ren | Ghostwire Dash | 214+HK | 3/1/9 | — | — | — | -84 | — | invulnerable 1–3 |
| Kuroi Ren | Blackout Protocol | 236236+P | 5/14/22 | 30+30+30+30+30+30+92 | KD | -15 | 116 | mid | invulnerable 0–4 |

Projectile advantage is at point blank; it improves with distance.

## 4. Win rates

`fight-sim --roster-matrix --seed-start 1 --seed-end 100` (hard vs hard, stage1, both sides, 6400 matches):

| | Overall win % |
|---|---|
| kestrel | 52.9 |
| bruno | 51.6 |
| ilse | 47.4 |
| rook | 54.9 |
| solis | 49.0 |
| vance | 50.9 |
| vesper | 48.6 |
| kuroi | 44.6 |

Every pairing is between 32% and 68%. The CPU plays every fighter with the same general plan, so these figures
catch broken numbers; they do not replace play testing.

The reports in `sim/` and `fix-d-summary.md` were recorded under older rules and are kept as history.
