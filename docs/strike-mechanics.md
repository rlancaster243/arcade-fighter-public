# Strike mechanics

How attacks move, connect and link together in `fight-core`. Constants live in `fighter.rs`
(`FighterConstants`, `GroundMotion`), `collision.rs` (`ComboScaling`) and `match_rules.rs` (`HitstopRules`).
`rust/crates/fight-core/tests/strike_mechanics.rs` pins every rule here with real inputs.

## Reading input

- A press is a button going down; holding a button attacks once.
- Presses and dashes are buffered for 6 ticks and come out on the first tick they can. The buffer keeps
  filling during hitstop but does not run down.
- Motions are tried best first: super, then the most recently finished special, then the plain button. A
  motion the fighter has no move for never swallows the press, and a super without meter comes out as the
  special inside it.
- LP+LK may be one tick apart.

## Moving

- Walks ramp up and friction halves leftover speed each tick, so a fighter stops within 6 ticks.
- 66 dashes (14 ticks) and can be cancelled into an attack from tick 4, carrying momentum. 44 backdashes
  (16 ticks), untouchable for the first 6 and standing still for the last 4.
- Jumps go up, forward or back. One normal per jump; it follows the arc and ends on landing.
- Fighters turn to face each other whenever they are free, landing or getting up, never mid-attack.
- Normals step in with an eased lunge that peaks as the limb extends and plants on impact.

## Hitting

| Strength | Button | On hit | On block |
|---|---|---|---|
| Light | LP | links into LP | -1, safe |
| Medium | LK | links into LP | -3, safe |
| Heavy | HP, HK | small advantage | -7 or worse, punishable |
| Special | motion | small advantage or knockdown | -6 or worse, punishable |

- **Cancels** need contact (hit, block or armor), during active frames or the first 6 recovery ticks:
  LP > LK > HP or HK > special > super. Normals never chain sideways or down.
- **Counter-hit** (hitting an attack in startup or active): 20% more damage, 4 more ticks of hitstun, more
  hitstop.
- **Combo scaling**, per attack: 100, 100, 85, 70, 60, 50, 40, then 30% damage. From the 4th attack hitstun
  drops by 2 ticks per attack, which ends every link loop.
- **Corner**: pushback the wall leaves over goes to the attacker.
- **Knockdown** and getup are untouchable. Guard is available from the first tick after getup or blockstun.
- **Trades**: two strikes both land; a strike beats a throw or command grab. When two grabs connect on the
  same tick, a command grab (special or super) beats a normal throw, and equals break: normal against normal,
  or any command grab against any other. A break deals no damage and shoves both fighters apart. A normal
  throw also breaks against one still starting up; a command grab does not. Player slot never matters.

## Showing it

`render-bevy/src/motion.rs` fits animation to these numbers, so new frame data needs no animation work.

- `strike_keys` lists where each clip winds up, connects and returns. A strike is fully extended on its first
  active tick, whatever its startup. A new clip needs a row there, with values measured from the GLB.
- All timing runs on simulation ticks, so hitstop freezes both fighters. Only the defender shakes.
- Hits and blocks cut straight to the impact pose. Strikes blend in within 1 to 4 ticks, always before they can
  hit. Recovery takes 7 ticks to settle.

After changing clips or keys, check every fighter's real rig (about 2 minutes, needs the assets):

```
cargo test -p render-bevy shipped_rigs -- --ignored
```

## Changing the numbers

Any change to rules or frame data changes the golden hashes. After checking the change is intended:

```
cargo test -p app-logic --test golden_parity regenerate -- --ignored
```
