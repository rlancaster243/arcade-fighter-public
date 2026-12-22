mod matrix;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process;

use fight_core::{
    AIMatchDriver, ContentPaths, Difficulty, FightSimBatchConfig, MatchRules, RosterMatchConfig,
    RosterMatchDriver, SHIPPED_FIGHTER_IDS,
};
use matrix::MatrixConfig;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SimOptions {
    Greybox {
        seed: u64,
        batch: i32,
        ticks: i32,
        p1: Difficulty,
        p2: Difficulty,
        json_out: Option<PathBuf>,
        quiet: bool,
    },
    Roster {
        config: RosterMatchConfig,
        json_out: Option<PathBuf>,
        quiet: bool,
    },
    Matrix {
        config: MatrixConfig,
        json_out: Option<PathBuf>,
        quiet: bool,
    },
}

fn parse_u64(s: &str) -> Option<u64> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u64>().ok()
    }
}

pub fn parse_arguments(args: &[String]) -> Option<SimOptions> {
    let mut seed: u64 = 0xC0FFEE;
    let mut batch: i32 = 1;
    let mut ticks: i32 = MatchRules::ROUND_TICK_LIMIT;
    let mut p1 = Difficulty::Normal;
    let mut p2 = Difficulty::Normal;
    let mut p1_fighter: Option<String> = None;
    let mut p2_fighter: Option<String> = None;
    let mut stage = "stage1".to_string();
    let mut seed_start: u64 = 1;
    let mut seed_end: u64 = 1;
    let mut tick_limit: i32 = RosterMatchConfig::DEFAULT_TICK_LIMIT;
    let mut json_out: Option<PathBuf> = None;
    let mut quiet = false;
    let mut roster_matrix = false;
    let mut fighters: Option<Vec<String>> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--seed" => {
                i += 1;
                seed = parse_u64(args.get(i)?)?;
            }
            "--batch" => {
                i += 1;
                batch = args.get(i)?.parse().ok()?;
            }
            "--ticks" => {
                i += 1;
                ticks = args.get(i)?.parse().ok()?;
            }
            "--p1" => {
                i += 1;
                p1 = Difficulty::parse(args.get(i)?)?;
            }
            "--p2" => {
                i += 1;
                p2 = Difficulty::parse(args.get(i)?)?;
            }
            "--p1-fighter" => {
                i += 1;
                p1_fighter = Some(args.get(i)?.clone());
            }
            "--p2-fighter" => {
                i += 1;
                p2_fighter = Some(args.get(i)?.clone());
            }
            "--stage" => {
                i += 1;
                stage = args.get(i)?.clone();
            }
            "--seed-start" => {
                i += 1;
                seed_start = parse_u64(args.get(i)?)?;
            }
            "--seed-end" => {
                i += 1;
                seed_end = parse_u64(args.get(i)?)?;
            }
            "--tick-limit" => {
                i += 1;
                tick_limit = args.get(i)?.parse().ok()?;
            }
            "--json-out" => {
                i += 1;
                json_out = Some(PathBuf::from(args.get(i)?));
            }
            "--roster-matrix" => {
                roster_matrix = true;
            }
            "--fighters" => {
                i += 1;
                fighters = Some(args.get(i)?.split(',').map(str::to_string).collect());
            }
            "--quiet" => {
                quiet = true;
            }
            "--help" | "-h" => return None,
            _ => return None,
        }
        i += 1;
    }

    if roster_matrix {
        if p1_fighter.is_some() || p2_fighter.is_some() {
            return None;
        }
        return Some(SimOptions::Matrix {
            config: MatrixConfig {
                fighters: fighters
                    .unwrap_or_else(|| SHIPPED_FIGHTER_IDS.map(str::to_string).to_vec()),
                stage_id: stage,
                seed_start,
                seed_end,
                p1_difficulty: p1,
                p2_difficulty: p2,
                tick_limit,
            },
            json_out,
            quiet,
        });
    }
    if fighters.is_some() {
        return None;
    }

    if p1_fighter.is_some() || p2_fighter.is_some() {
        let p1_id = p1_fighter?;
        let p2_id = p2_fighter?;
        return Some(SimOptions::Roster {
            config: RosterMatchConfig {
                p1_fighter_id: p1_id,
                p2_fighter_id: p2_id,
                stage_id: stage,
                seed_start,
                seed_end,
                p1_difficulty: p1,
                p2_difficulty: p2,
                tick_limit,
            },
            json_out,
            quiet,
        });
    }

    Some(SimOptions::Greybox {
        seed,
        batch,
        ticks,
        p1,
        p2,
        json_out,
        quiet,
    })
}

/// Recursively sorts JSON object keys so reports match Swift's `.sortedKeys` output.
pub fn to_sorted_json_pretty<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    let val = serde_json::to_value(value)?;
    let sorted = sort_value(val);
    serde_json::to_string_pretty(&sorted)
}

fn sort_value(val: serde_json::Value) -> serde_json::Value {
    match val {
        serde_json::Value::Object(map) => {
            let mut btree = BTreeMap::new();
            for (k, v) in map {
                btree.insert(k, sort_value(v));
            }
            let mut out = serde_json::Map::new();
            for (k, v) in btree {
                out.insert(k, v);
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.into_iter().map(sort_value).collect())
        }
        other => other,
    }
}

fn print_usage() {
    eprintln!(
        "fight-sim — headless seeded CPU-vs-CPU batch harness (sorted-key JSON report).\n\n         Greybox batch:\n           fight-sim [--seed N|0xN] [--batch N] [--ticks N] [--p1 easy|normal|hard] [--p2 easy|normal|hard] [--json-out path] [--quiet]\n\n         Shipped roster:\n           fight-sim --p1-fighter kestrel --p2-fighter bruno --seed-start 1 --seed-end 100 --p1 hard --p2 hard --stage stage1 [--tick-limit N] [--json-out path] [--quiet]\n\n         Full roster matrix (every pair, both sides, win-rate table on stderr):\n           fight-sim --roster-matrix [--fighters a,b,c] --seed-start 1 --seed-end 20 --p1 hard --p2 hard [--stage stage1] [--tick-limit N] [--json-out path] [--quiet]"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(opts) = parse_arguments(&args) else {
        if !args.is_empty() {
            eprintln!("Invalid arguments.");
        }
        print_usage();
        process::exit(if args.is_empty() { 0 } else { 2 });
    };

    let (json, json_out, quiet) = match opts {
        SimOptions::Greybox {
            seed,
            batch,
            ticks,
            p1,
            p2,
            json_out,
            quiet,
        } => {
            let report = AIMatchDriver::run_batch(FightSimBatchConfig {
                batch_seed: seed,
                match_count: batch,
                ticks_per_match: ticks,
                p1_difficulty: p1,
                p2_difficulty: p2,
            });
            let json = to_sorted_json_pretty(&report).expect("serialize report");
            (json, json_out, quiet)
        }
        SimOptions::Roster {
            config,
            json_out,
            quiet,
        } => {
            let root = ContentPaths::repo_root();
            let report = match RosterMatchDriver::run(&config, &root) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("FightSim error: {e}");
                    process::exit(1);
                }
            };
            let json = to_sorted_json_pretty(&report).expect("serialize report");
            (json, json_out, quiet)
        }
        SimOptions::Matrix {
            config,
            json_out,
            quiet,
        } => {
            let report = match matrix::run(&config, &ContentPaths::repo_root()) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("FightSim error: {e}");
                    process::exit(1);
                }
            };
            eprint!("{}", matrix::format_table(&report));
            let json = to_sorted_json_pretty(&report).expect("serialize report");
            (json, json_out, quiet)
        }
    };

    if let Some(path) = json_out {
        if let Err(e) = fs::write(&path, format!("{json}\n")) {
            eprintln!("FightSim error writing {}: {e}", path.display());
            process::exit(1);
        }
    }
    if !quiet {
        println!("{json}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_greybox_and_roster_flags() {
        let g = parse_arguments(&[
            "--seed".into(),
            "0xC0FFEE".into(),
            "--batch".into(),
            "2".into(),
            "--ticks".into(),
            "60".into(),
            "--p1".into(),
            "hard".into(),
            "--p2".into(),
            "easy".into(),
        ])
        .unwrap();
        assert!(matches!(
            g,
            SimOptions::Greybox {
                seed: 0xC0FFEE,
                batch: 2,
                ticks: 60,
                p1: Difficulty::Hard,
                p2: Difficulty::Easy,
                ..
            }
        ));

        let r = parse_arguments(&[
            "--p1-fighter".into(),
            "kestrel".into(),
            "--p2-fighter".into(),
            "bruno".into(),
            "--seed-start".into(),
            "1".into(),
            "--seed-end".into(),
            "5".into(),
            "--stage".into(),
            "stage1".into(),
            "--tick-limit".into(),
            "1000".into(),
        ])
        .unwrap();
        assert!(matches!(r, SimOptions::Roster { .. }));
    }

    #[test]
    fn sorted_json_orders_keys_lexicographically() {
        let report = AIMatchDriver::run_batch(FightSimBatchConfig {
            batch_seed: 1,
            match_count: 1,
            ticks_per_match: 10,
            p1_difficulty: Difficulty::Normal,
            p2_difficulty: Difficulty::Normal,
        });
        let json = to_sorted_json_pretty(&report).unwrap();
        let config_pos = json.find("\"config\"").unwrap();
        let draws_pos = json.find("\"draws\"").unwrap();
        let schema_pos = json.find("\"schemaVersion\"").unwrap();
        assert!(config_pos < draws_pos && draws_pos < schema_pos);
    }

    fn parse(line: &str) -> Option<SimOptions> {
        let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        parse_arguments(&args)
    }

    #[test]
    fn roster_matrix_defaults_to_all_shipped_fighters() {
        let Some(SimOptions::Matrix {
            config,
            json_out,
            quiet,
        }) = parse("--roster-matrix")
        else {
            panic!("expected matrix options");
        };
        assert_eq!(config.fighters, SHIPPED_FIGHTER_IDS);
        assert_eq!(config.stage_id, "stage1");
        assert_eq!(config.tick_limit, RosterMatchConfig::DEFAULT_TICK_LIMIT);
        assert_eq!(json_out, None);
        assert!(!quiet);
    }

    #[test]
    fn roster_matrix_parses_every_option() {
        assert_eq!(
            parse(
                "--roster-matrix --fighters solis,kuroi --seed-start 3 --seed-end 9 --p1 hard \
                 --p2 easy --stage stage2 --tick-limit 500 --json-out out.json --quiet"
            ),
            Some(SimOptions::Matrix {
                config: MatrixConfig {
                    fighters: vec!["solis".into(), "kuroi".into()],
                    stage_id: "stage2".into(),
                    seed_start: 3,
                    seed_end: 9,
                    p1_difficulty: Difficulty::Hard,
                    p2_difficulty: Difficulty::Easy,
                    tick_limit: 500,
                },
                json_out: Some(PathBuf::from("out.json")),
                quiet: true,
            })
        );
    }

    #[test]
    fn rejects_invalid_matrix_flag_combinations() {
        for line in [
            "--fighters solis,kuroi",
            "--roster-matrix --fighters",
            "--roster-matrix --p1-fighter solis",
            "--roster-matrix --p2-fighter solis",
            "--p1-fighter solis --p2-fighter kuroi --fighters solis",
        ] {
            assert_eq!(parse(line), None, "{line}");
        }
    }
}
