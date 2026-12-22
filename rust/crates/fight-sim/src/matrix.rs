//! `--roster-matrix`: every ordered pairing of a fighter list, with per-tick invariant checks.
//! Each pair is played from both sides on the same seeds so side/AI-seed bias cancels out.

use std::path::Path;

use fight_core::{Difficulty, RosterMatchConfig, RosterMatchDriver, RosterMatchError};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatrixConfig {
    pub fighters: Vec<String>,
    pub stage_id: String,
    pub seed_start: u64,
    pub seed_end: u64,
    pub p1_difficulty: Difficulty,
    pub p2_difficulty: Difficulty,
    pub tick_limit: i32,
}

/// Record of `fighter` against `opponent`, summed over both sides.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatrixCell {
    pub fighter: String,
    pub opponent: String,
    pub wins: i32,
    pub losses: i32,
    pub draws: i32,
    /// Draws count as half a win. Mirrors are not a win-rate signal and report 0.5.
    pub win_rate: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FighterTotal {
    pub fighter: String,
    pub wins: i32,
    pub losses: i32,
    pub draws: i32,
    pub win_rate: f64,
}

/// A non-mirror pairing one side never took anything from: 100% for `winner`, 0% for `loser`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DegenerateMatchup {
    pub winner: String,
    pub loser: String,
    pub matches: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatrixReport {
    pub schema_version: i32,
    pub fighters: Vec<String>,
    #[serde(rename = "stageID")]
    pub stage_id: String,
    pub p1_difficulty: String,
    pub p2_difficulty: String,
    pub seed_start: u64,
    pub seed_end: u64,
    pub tick_limit: i32,
    pub matches_run: usize,
    pub incomplete_matches: usize,
    pub cells: Vec<MatrixCell>,
    /// Non-mirror matches only.
    pub totals: Vec<FighterTotal>,
    /// Only meaningful over enough seeds: a one-seed run flags most pairings by chance.
    pub degenerate_matchups: Vec<DegenerateMatchup>,
}

fn rate(wins: i32, losses: i32, draws: i32) -> f64 {
    let n = wins + losses + draws;
    if n == 0 {
        return 0.5;
    }
    (f64::from(wins) + f64::from(draws) * 0.5) / f64::from(n)
}

fn degenerate_matchups(cells: &[MatrixCell]) -> Vec<DegenerateMatchup> {
    cells
        .iter()
        .filter(|c| c.fighter != c.opponent && c.wins > 0 && c.losses == 0 && c.draws == 0)
        .map(|c| DegenerateMatchup {
            winner: c.fighter.clone(),
            loser: c.opponent.clone(),
            matches: c.wins,
        })
        .collect()
}

pub fn run(config: &MatrixConfig, repo_root: &Path) -> Result<MatrixReport, RosterMatchError> {
    let n = config.fighters.len();
    // wins[a][b]: matches `a` won against `b`, from either side.
    let mut wins = vec![vec![0i32; n]; n];
    let mut draws = vec![vec![0i32; n]; n];
    let mut matches_run = 0;
    let mut incomplete_matches = 0;

    for (a, p1) in config.fighters.iter().enumerate() {
        for (b, p2) in config.fighters.iter().enumerate() {
            let report = RosterMatchDriver::run_checked(
                &RosterMatchConfig {
                    p1_fighter_id: p1.clone(),
                    p2_fighter_id: p2.clone(),
                    stage_id: config.stage_id.clone(),
                    seed_start: config.seed_start,
                    seed_end: config.seed_end,
                    p1_difficulty: config.p1_difficulty,
                    p2_difficulty: config.p2_difficulty,
                    tick_limit: config.tick_limit,
                },
                repo_root,
            )?;
            matches_run += report.matches.len();
            incomplete_matches += report.matches.iter().filter(|m| !m.match_completed).count();
            wins[a][b] += report.p1_wins;
            wins[b][a] += report.p2_wins;
            draws[a][b] += report.draws;
            if a != b {
                draws[b][a] += report.draws;
            }
        }
    }

    let mut cells = Vec::with_capacity(n * n);
    let mut totals = Vec::with_capacity(n);
    for (a, fighter) in config.fighters.iter().enumerate() {
        let (mut w, mut l, mut d) = (0, 0, 0);
        for (b, opponent) in config.fighters.iter().enumerate() {
            let (cw, cl, cd) = (wins[a][b], wins[b][a], draws[a][b]);
            cells.push(MatrixCell {
                fighter: fighter.clone(),
                opponent: opponent.clone(),
                wins: cw,
                losses: cl,
                draws: cd,
                win_rate: if a == b { 0.5 } else { rate(cw, cl, cd) },
            });
            if a != b {
                w += cw;
                l += cl;
                d += cd;
            }
        }
        totals.push(FighterTotal {
            fighter: fighter.clone(),
            wins: w,
            losses: l,
            draws: d,
            win_rate: rate(w, l, d),
        });
    }

    Ok(MatrixReport {
        schema_version: 1,
        fighters: config.fighters.clone(),
        stage_id: config.stage_id.clone(),
        p1_difficulty: config.p1_difficulty.as_str().to_string(),
        p2_difficulty: config.p2_difficulty.as_str().to_string(),
        seed_start: config.seed_start,
        seed_end: config.seed_end,
        tick_limit: config.tick_limit,
        matches_run,
        incomplete_matches,
        degenerate_matchups: degenerate_matchups(&cells),
        cells,
        totals,
    })
}

/// Row-vs-column win percentages, printed to stderr so stdout stays pure JSON.
pub fn format_table(report: &MatrixReport) -> String {
    let mut out = format!("{:<9}", "win %");
    for f in &report.fighters {
        out.push_str(&format!("{f:>9}"));
    }
    out.push_str("  overall\n");
    for (row, total) in report.cells.chunks(report.fighters.len()).zip(&report.totals) {
        out.push_str(&format!("{:<9}", total.fighter));
        for c in row {
            if c.fighter == c.opponent {
                out.push_str(&format!("{:>9}", "-"));
            } else {
                out.push_str(&format!("{:>9.0}", c.win_rate * 100.0));
            }
        }
        out.push_str(&format!("{:>9.1}\n", total.win_rate * 100.0));
    }
    out.push_str(&format!(
        "{} matches, {} incomplete, 0 invariant violations, {} degenerate matchups\n",
        report.matches_run,
        report.incomplete_matches,
        report.degenerate_matchups.len()
    ));
    for d in &report.degenerate_matchups {
        out.push_str(&format!(
            "DEGENERATE: {} won all {} matches against {}\n",
            d.winner, d.matches, d.loser
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fight_core::{ContentPaths, SHIPPED_FIGHTER_IDS};

    fn config(fighters: &[&str]) -> MatrixConfig {
        MatrixConfig {
            fighters: fighters.iter().map(|f| f.to_string()).collect(),
            stage_id: "stage1".to_string(),
            seed_start: 1,
            seed_end: 1,
            p1_difficulty: Difficulty::Hard,
            p2_difficulty: Difficulty::Hard,
            tick_limit: RosterMatchConfig::DEFAULT_TICK_LIMIT,
        }
    }

    #[test]
    fn matrix_smoke_new_fighters_finish_and_records_balance() {
        let config = config(&["solis", "vance", "vesper", "kuroi"]);
        let root = ContentPaths::repo_root();
        let report = run(&config, &root).expect("matrix run");
        assert_eq!(report.matches_run, 16);
        assert_eq!(report.incomplete_matches, 0);
        assert_eq!((report.cells.len(), report.totals.len()), (16, 4));

        for cell in &report.cells {
            let mirror = cell.fighter == cell.opponent;
            // One seed: a pair plays once from each side.
            if !mirror {
                assert_eq!(cell.wins + cell.losses + cell.draws, 2, "{cell:?}");
            }
            let reverse = report
                .cells
                .iter()
                .find(|c| c.fighter == cell.opponent && c.opponent == cell.fighter)
                .expect("reverse cell");
            assert_eq!(
                (cell.wins, cell.losses, cell.draws),
                (reverse.losses, reverse.wins, reverse.draws)
            );
            assert_eq!(cell.win_rate + reverse.win_rate, 1.0, "{cell:?}");
        }
        for total in &report.totals {
            assert_eq!(total.wins + total.losses + total.draws, 6, "{total:?}");
        }

        assert_eq!(run(&config, &root).expect("second run"), report);

        let table = format_table(&report);
        assert_eq!(
            table.lines().count(),
            6 + report.degenerate_matchups.len(),
            "{table}"
        );
        assert!(table.contains("16 matches, 0 incomplete"), "{table}");
    }

    /// Plays `a` vs `b` on seeds 1..=20 from both sides (40 matches), stopping as soon as both have
    /// taken something. Stopping early cannot change the verdict: a rate that has left 0% and 100%
    /// never returns to either.
    fn is_degenerate(a: &str, b: &str) -> bool {
        const SEEDS: u64 = 20;
        let root = ContentPaths::repo_root();
        let (mut a_scored, mut b_scored) = (false, false);
        for seed in 1..=SEEDS {
            let report = run(
                &MatrixConfig {
                    seed_start: seed,
                    seed_end: seed,
                    ..config(&[a, b])
                },
                &root,
            )
            .expect("matrix run");
            assert_eq!(report.incomplete_matches, 0, "{a} vs {b} seed {seed}");
            let cell = &report.cells[1];
            assert_eq!((cell.fighter.as_str(), cell.opponent.as_str()), (a, b));
            a_scored |= cell.wins + cell.draws > 0;
            b_scored |= cell.losses + cell.draws > 0;
            if a_scored && b_scored {
                return false;
            }
        }
        true
    }

    #[test]
    fn no_shipped_matchup_is_all_or_nothing() {
        let degenerate: Vec<String> = std::thread::scope(|scope| {
            let mut pairs = Vec::new();
            for (i, a) in SHIPPED_FIGHTER_IDS.into_iter().enumerate() {
                for b in &SHIPPED_FIGHTER_IDS[i + 1..] {
                    pairs.push((a, *b, scope.spawn(move || is_degenerate(a, b))));
                }
            }
            pairs
                .into_iter()
                .filter_map(|(a, b, h)| h.join().unwrap().then(|| format!("{a} vs {b}")))
                .collect()
        });
        assert!(degenerate.is_empty(), "0%/100% matchups: {degenerate:?}");
    }

    #[test]
    fn degenerate_matchups_flag_only_non_mirror_shutouts() {
        let cell = |fighter: &str, opponent: &str, wins, losses, draws| MatrixCell {
            fighter: fighter.into(),
            opponent: opponent.into(),
            wins,
            losses,
            draws,
            win_rate: rate(wins, losses, draws),
        };
        let cells = [
            cell("a", "a", 4, 0, 0),
            cell("a", "b", 4, 0, 0),
            cell("b", "a", 0, 4, 0),
            cell("a", "c", 3, 0, 1),
            cell("b", "c", 3, 1, 0),
            cell("c", "d", 0, 0, 0),
        ];
        assert_eq!(
            degenerate_matchups(&cells),
            [DegenerateMatchup {
                winner: "a".into(),
                loser: "b".into(),
                matches: 4
            }]
        );
    }

    #[test]
    fn tick_limit_is_reported_as_incomplete() {
        let config = MatrixConfig {
            tick_limit: 10,
            ..config(&["solis", "kuroi"])
        };
        let report = run(&config, &ContentPaths::repo_root()).expect("matrix run");
        assert_eq!((report.matches_run, report.incomplete_matches), (4, 4));
    }

    #[test]
    fn unknown_fighter_is_an_error() {
        let result = run(&config(&["solis", "nobody"]), &ContentPaths::repo_root());
        assert!(matches!(result, Err(RosterMatchError::LoadFailed(_))));
    }
}
