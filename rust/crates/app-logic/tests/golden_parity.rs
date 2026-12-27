use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::Path;
use std::process::Command;

use app_logic::MatchSimulationFactory;
use fight_core::{
    AIController, Button, CPUAIController, ContentPaths, Difficulty, DifficultyProfile, Direction,
    FighterLoader, Fixed, InputFrame, MatchRules, PlayerSlot, ReplayRunner, RosterMatchConfig,
    RosterMatchDriver, RosterSimReport,
};
use serde::{Deserialize, Serialize};

// Field order matches expected-hashes.json, so regenerating it only changes the hashes.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExpectedHashesCatalog {
    schema_version: i32,
    catalog_fighters: Vec<String>,
    scenarios: Vec<Scenario>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Scenario {
    id: String,
    kind: String,
    stage_id: String,
    fighters: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replay_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    match_seed: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tick_limit: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    p1_difficulty: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    p2_difficulty: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    script_seed: Option<u64>,
    tick_hashes: Vec<u64>,
}

struct KitScript {
    frames: Vec<[InputFrame; 2]>,
    meter_p1: i32,
    meter_p2: i32,
    p1_x_px: Option<i32>,
    p2_x_px: Option<i32>,
}

fn screen_dir(logical: Direction, facing_right: bool) -> Direction {
    if facing_right {
        return logical;
    }
    match logical {
        Direction::Neutral => Direction::Neutral,
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
        Direction::Up => Direction::Up,
        Direction::Down => Direction::Down,
        Direction::DownLeft => Direction::DownRight,
        Direction::DownRight => Direction::DownLeft,
        Direction::UpLeft => Direction::UpRight,
        Direction::UpRight => Direction::UpLeft,
    }
}

fn seq(dirs: &[Direction], button: Button, facing_right: bool) -> Vec<InputFrame> {
    dirs.iter()
        .enumerate()
        .map(|(i, &d)| {
            let mut f = InputFrame::new(screen_dir(d, facing_right), 0);
            if i == dirs.len() - 1 {
                f.set(button, true);
            }
            f
        })
        .collect()
}

fn qcf(button: Button, facing_right: bool) -> Vec<InputFrame> {
    seq(&[Direction::Down, Direction::DownRight, Direction::Right], button, facing_right)
}

fn qcb(button: Button, facing_right: bool) -> Vec<InputFrame> {
    seq(&[Direction::Down, Direction::DownLeft, Direction::Left], button, facing_right)
}

fn dp(button: Button, facing_right: bool) -> Vec<InputFrame> {
    seq(&[Direction::Right, Direction::Down, Direction::DownRight], button, facing_right)
}

fn super236(button: Button, facing_right: bool) -> Vec<InputFrame> {
    seq(
        &[
            Direction::Down,
            Direction::DownRight,
            Direction::Right,
            Direction::Down,
            Direction::DownRight,
            Direction::Right,
        ],
        button,
        facing_right,
    )
}

fn toss() -> InputFrame {
    let mut f = InputFrame::default();
    f.set(Button::LightPunch, true);
    f.set(Button::LightKick, true);
    f
}

fn walk_forward(facing_right: bool) -> InputFrame {
    InputFrame::new(screen_dir(Direction::Right, facing_right), 0)
}

struct PairBuilder {
    p1: Vec<InputFrame>,
    p2: Vec<InputFrame>,
}

impl PairBuilder {
    fn new() -> Self {
        Self {
            p1: Vec::new(),
            p2: Vec::new(),
        }
    }

    fn hold(&mut self, p1: InputFrame, p2: InputFrame, ticks: usize) {
        for _ in 0..ticks {
            self.p1.push(p1);
            self.p2.push(p2);
        }
    }

    fn hold_neutral(&mut self, ticks: usize) {
        self.hold(InputFrame::default(), InputFrame::default(), ticks);
    }

    fn p1_only(&mut self, frames: Vec<InputFrame>) {
        for f in frames {
            self.p1.push(f);
            self.p2.push(InputFrame::default());
        }
    }

    fn p1_motion(&mut self, frames: Vec<InputFrame>, p2_button: Option<Button>) {
        let len = frames.len();
        for (i, f) in frames.into_iter().enumerate() {
            self.p1.push(f);
            if let Some(btn) = p2_button {
                if i == len - 1 {
                    let mut other = InputFrame::default();
                    other.set(btn, true);
                    self.p2.push(other);
                    continue;
                }
            }
            self.p2.push(InputFrame::default());
        }
    }

    fn build(self) -> Vec<[InputFrame; 2]> {
        assert_eq!(self.p1.len(), self.p2.len());
        self.p1.into_iter().zip(self.p2).map(|(a, b)| [a, b]).collect()
    }
}

fn kit_script(scenario_id: &str) -> Option<KitScript> {
    match scenario_id {
        "script-kestrel-kit" => {
            let mut b = PairBuilder::new();
            b.hold(walk_forward(true), InputFrame::default(), 8);
            b.hold(toss(), InputFrame::default(), 1);
            b.hold_neutral(100);
            b.p1_only(super236(Button::LightPunch, true));
            b.hold_neutral(100);
            b.p1_only(qcf(Button::LightKick, true));
            b.hold_neutral(100);
            b.p1_only(qcf(Button::HeavyKick, true));
            b.hold_neutral(100);
            b.p1_only(dp(Button::LightPunch, true));
            b.hold_neutral(100);
            b.p1_only(dp(Button::HeavyPunch, true));
            b.hold_neutral(100);
            Some(KitScript {
                frames: b.build(),
                meter_p1: 1000,
                meter_p2: 0,
                p1_x_px: Some(-30),
                p2_x_px: Some(30),
            })
        }
        "script-bruno-kit" => {
            let mut b = PairBuilder::new();
            b.p1_only(qcf(Button::LightKick, true));
            b.hold_neutral(70);
            b.hold(walk_forward(true), InputFrame::default(), 10);
            b.hold(toss(), InputFrame::default(), 1);
            b.hold_neutral(60);
            b.p1_only(super236(Button::HeavyPunch, true));
            b.hold_neutral(70);
            b.p1_only(qcb(Button::LightPunch, true));
            b.hold_neutral(60);
            Some(KitScript {
                frames: b.build(),
                meter_p1: 1000,
                meter_p2: 0,
                p1_x_px: Some(-20),
                p2_x_px: Some(20),
            })
        }
        "script-ilse-kit" => {
            let mut b = PairBuilder::new();
            b.hold(walk_forward(true), InputFrame::default(), 8);
            b.hold(toss(), InputFrame::default(), 1);
            b.hold_neutral(60);
            b.p1_only(qcf(Button::LightPunch, true));
            b.hold_neutral(100);
            b.p1_only(qcf(Button::HeavyPunch, true));
            b.hold_neutral(100);
            b.p1_only(qcb(Button::LightKick, true));
            b.hold_neutral(100);
            b.p1_only(qcb(Button::HeavyKick, true));
            b.hold_neutral(100);
            b.p1_only(super236(Button::LightPunch, true));
            b.hold_neutral(100);
            Some(KitScript {
                frames: b.build(),
                meter_p1: 1000,
                meter_p2: 0,
                p1_x_px: Some(-24),
                p2_x_px: Some(24),
            })
        }
        "script-rook-kit" => {
            let mut b = PairBuilder::new();
            b.hold(walk_forward(true), InputFrame::default(), 4);
            b.hold(toss(), InputFrame::default(), 1);
            b.hold_neutral(40);
            b.p1_only(qcf(Button::LightPunch, true));
            b.hold_neutral(100);
            b.p1_motion(qcf(Button::HeavyPunch, true), Some(Button::LightPunch));
            b.hold_neutral(100);
            b.p1_motion(qcb(Button::LightPunch, true), Some(Button::LightPunch));
            b.hold_neutral(100);
            b.p1_only(super236(Button::LightKick, true));
            b.hold_neutral(80);
            Some(KitScript {
                frames: b.build(),
                meter_p1: 1000,
                meter_p2: 0,
                p1_x_px: Some(-18),
                p2_x_px: Some(18),
            })
        }
        _ => None,
    }
}

fn legacy_script_frames() -> Vec<[InputFrame; 2]> {
    let p1_forward = InputFrame::new(Direction::Right, 0);
    let p1_lp = InputFrame::new(Direction::Neutral, 1 << (Button::LightPunch as u8));
    let p1_hp = InputFrame::new(Direction::Neutral, 1 << (Button::HeavyPunch as u8));
    let p2_back = InputFrame::new(Direction::Left, 0);
    let p2_lk = InputFrame::new(Direction::Neutral, 1 << (Button::LightKick as u8));
    let neutral = InputFrame::default();
    vec![
        [p1_forward, neutral],
        [p1_lp, neutral],
        [neutral, p2_back],
        [p1_hp, p2_lk],
        [neutral, neutral],
    ]
}

fn run_scenario(scenario: &Scenario, repo_root: &Path) -> Vec<u64> {
    let p1 = FighterLoader::load_fighter(&ContentPaths::fighter_directory(
        &scenario.fighters[0],
        repo_root,
    ))
    .expect("load p1");
    let p2 = FighterLoader::load_fighter(&ContentPaths::fighter_directory(
        &scenario.fighters[1],
        repo_root,
    ))
    .expect("load p2");

    match scenario.kind.as_str() {
        "replay" => {
            let replay_file = scenario.replay_file.as_deref().expect("replayFile");
            let fixture = ReplayRunner::load(&ContentPaths::replays_directory(repo_root).join(replay_file))
                .expect("load replay");
            let (mut sim, _) = MatchSimulationFactory::make(
                &p1.id,
                &p1,
                &p2.id,
                &p2,
                &scenario.stage_id,
                repo_root,
            )
            .expect("make sim");
            let mut snap = MatchSimulationFactory::match_snapshot(
                fixture.seed,
                &p1,
                &p2,
                vec![p1.id.clone(), p2.id.clone()],
            );
            let limit = fixture.inputs.len().min(600);
            let mut hashes = Vec::with_capacity(limit + 1);
            for i in 0..limit {
                hashes.push(snap.state_hash());
                let frames = fixture.input_frames(i);
                sim.step(&frames, &mut snap);
            }
            hashes.push(snap.state_hash());
            hashes
        }
        "cpu" => {
            let seed = scenario.match_seed.expect("matchSeed");
            let tick_limit = scenario.tick_limit.expect("tickLimit");
            let p1_diff = Difficulty::parse(scenario.p1_difficulty.as_deref().unwrap()).unwrap();
            let p2_diff = Difficulty::parse(scenario.p2_difficulty.as_deref().unwrap()).unwrap();
            let ai1 = CPUAIController::new(DifficultyProfile::seeded(p1_diff, seed ^ 0x1111));
            let ai2 = CPUAIController::new(DifficultyProfile::seeded(p2_diff, seed ^ 0x2222));
            let (mut sim, _) = MatchSimulationFactory::make(
                &p1.id,
                &p1,
                &p2.id,
                &p2,
                &scenario.stage_id,
                repo_root,
            )
            .expect("make sim");
            let mut snap = MatchSimulationFactory::match_snapshot(
                seed,
                &p1,
                &p2,
                vec![p1.id.clone(), p2.id.clone()],
            );
            let limit = if tick_limit > 0 {
                tick_limit
            } else {
                MatchRules::ROUND_TICK_LIMIT
            };
            let mut hashes = Vec::with_capacity((limit + 1) as usize);
            let mut ticks = 0;
            while ticks < limit && !snap.rules.match_over {
                hashes.push(snap.state_hash());
                let mut rng = snap.rng;
                let frames = [
                    ai1.inputs(PlayerSlot::P1, &snap, &mut rng),
                    ai2.inputs(PlayerSlot::P2, &snap, &mut rng),
                ];
                snap.rng = rng;
                sim.step(&frames, &mut snap);
                ticks += 1;
            }
            hashes.push(snap.state_hash());
            hashes
        }
        "script" => {
            let seed = scenario.script_seed.expect("scriptSeed");
            let script = kit_script(&scenario.id);
            let frames = script
                .as_ref()
                .map(|s| s.frames.clone())
                .unwrap_or_else(legacy_script_frames);
            let (mut sim, _) = MatchSimulationFactory::make(
                &p1.id,
                &p1,
                &p2.id,
                &p2,
                &scenario.stage_id,
                repo_root,
            )
            .expect("make sim");
            let mut snap = MatchSimulationFactory::match_snapshot(
                seed,
                &p1,
                &p2,
                vec![p1.id.clone(), p2.id.clone()],
            );
            if let Some(s) = &script {
                snap.fighters[0].meter = s.meter_p1;
                snap.fighters[1].meter = s.meter_p2;
                if let Some(x) = s.p1_x_px {
                    snap.fighters[0].position.x = Fixed::from_pixels(x);
                }
                if let Some(x) = s.p2_x_px {
                    snap.fighters[1].position.x = Fixed::from_pixels(x);
                }
            }
            let mut hashes = Vec::with_capacity(frames.len() + 1);
            for tick in &frames {
                hashes.push(snap.state_hash());
                sim.step(tick, &mut snap);
            }
            hashes.push(snap.state_hash());
            hashes
        }
        other => panic!("unknown scenario kind: {other}"),
    }
}

const EXPECTED_HASHES: &str = "rust/crates/fight-core/tests/contracts/expected-hashes.json";

fn load_catalog(repo_root: &Path) -> ExpectedHashesCatalog {
    let data = fs::read(repo_root.join(EXPECTED_HASHES)).expect("read expected-hashes.json");
    serde_json::from_slice(&data).expect("decode expected-hashes.json")
}

/// Rewrites the golden file after a deliberate rules or frame-data change:
/// `cargo test -p app-logic --test golden_parity regenerate -- --ignored`
#[test]
#[ignore = "rewrites expected-hashes.json"]
fn regenerate_golden_hashes() {
    let repo_root = ContentPaths::repo_root();
    let mut catalog = load_catalog(&repo_root);
    for scenario in &mut catalog.scenarios {
        let hashes = run_scenario(scenario, &repo_root);
        assert_eq!(hashes, run_scenario(scenario, &repo_root), "{} is random", scenario.id);
        scenario.tick_hashes = hashes;
    }
    let mut json = serde_json::to_string_pretty(&catalog).expect("encode");
    json.push('\n');
    fs::write(repo_root.join(EXPECTED_HASHES), json).expect("write expected-hashes.json");
}

#[test]
fn golden_catalog_reports_all_divergent_scenarios() {
    let root = ContentPaths::repo_root();
    let mut differences = Vec::new();
    for scenario in load_catalog(&root).scenarios {
        let actual = run_scenario(&scenario, &root);
        let expected = &scenario.tick_hashes;
        // Include tick zero and report a missing or extra tail at its first sample.
        if let Some(tick) =
            (0..actual.len().max(expected.len())).find(|&i| actual.get(i) != expected.get(i))
        {
            let hash = |samples: &[u64]| {
                samples.get(tick).map_or_else(|| "missing".into(), |h| format!("{h:#018x}"))
            };
            differences.push(format!(
                "scenario {} diverged at tick {tick}: got {}, expected {}",
                scenario.id,
                hash(&actual),
                hash(expected)
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn golden_expected_hashes_all_2557_ticks_match_exact() {
    let repo_root = ContentPaths::repo_root();
    let catalog = load_catalog(&repo_root);
    assert_eq!(catalog.schema_version, 2);
    assert_eq!(catalog.scenarios.len(), 10);

    let mut total_verified = 0usize;
    for scenario in &catalog.scenarios {
        let actual = run_scenario(scenario, &repo_root);
        assert_eq!(
            actual.len(),
            scenario.tick_hashes.len(),
            "scenario {} length mismatch",
            scenario.id
        );
        for (tick, (&got, &want)) in actual.iter().zip(scenario.tick_hashes.iter()).enumerate() {
            assert_eq!(
                got, want,
                "scenario {} diverged at tick {tick}: got {got:#018x}, expected {want:#018x}",
                scenario.id
            );
        }
        total_verified += actual.len();
    }
    assert_eq!(total_verified, 2557);
}

#[test]
fn balance_sim_all_16_reports_decode_and_roster_driver_is_deterministic() {
    let repo_root = ContentPaths::repo_root();
    let sim_dir = repo_root.join("docs/balance/sim");
    let mut json_files: Vec<_> = fs::read_dir(&sim_dir)
        .expect("read docs/balance/sim")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    json_files.sort();
    assert_eq!(json_files.len(), 16, "expected 16 balance sim JSON reports");

    let mut total_historical_matches = 0usize;
    for path in json_files {
        let data = fs::read(&path).expect("read balance report");
        let historical: RosterSimReport =
            serde_json::from_slice(&data).expect("decode balance report");
        total_historical_matches += historical.matches.len();

        // Note: docs/balance/sim/*.json were recorded at commit bd7d88c (before commits f74caa6,
        // dceb234, 411a2da, and 6f2b9d0 added single-hit gating + strikeSpent to StateHash), so
        // their historical finalStateHash values predate current main's rules. Here we verify that
        // every matchup config in docs/balance/sim/ runs deterministically under current main rules.
        let sample_end = (historical.seed_start + 2).min(historical.seed_end);
        let config = RosterMatchConfig {
            p1_fighter_id: historical.p1_fighter_id.clone(),
            p2_fighter_id: historical.p2_fighter_id.clone(),
            stage_id: historical.stage_id.clone(),
            seed_start: historical.seed_start,
            seed_end: sample_end,
            p1_difficulty: Difficulty::parse(&historical.p1_difficulty).unwrap(),
            p2_difficulty: Difficulty::parse(&historical.p2_difficulty).unwrap(),
            tick_limit: historical.tick_limit,
        };
        let run_a = RosterMatchDriver::run(&config, &repo_root).expect("run roster batch A");
        let run_b = RosterMatchDriver::run(&config, &repo_root).expect("run roster batch B");
        assert_eq!(run_a, run_b, "non-deterministic roster run for {}", path.display());
        assert!(
            run_a.matches.iter().all(|m| m.match_completed),
            "expected all sampled matches to complete for {}",
            path.display()
        );
    }
    assert_eq!(total_historical_matches, 2000);
}

#[test]
fn non_render_crates_never_depend_on_bevy() {
    let repo_root = ContentPaths::repo_root();
    let manifest_path = repo_root.join("rust/Cargo.toml");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--manifest-path",
            manifest_path.to_str().unwrap(),
        ])
        .output()
        .expect("run cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let meta: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("parse cargo metadata");
    let nodes = meta["resolve"]["nodes"].as_array().expect("resolve.nodes");

    let mut deps_by_id: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut id_by_name: BTreeMap<String, String> = BTreeMap::new();
    for pkg in meta["packages"].as_array().expect("packages") {
        let name = pkg["name"].as_str().unwrap().to_string();
        let id = pkg["id"].as_str().unwrap().to_string();
        id_by_name.entry(name).or_insert(id);
    }
    for node in nodes {
        let id = node["id"].as_str().unwrap().to_string();
        let deps: Vec<String> = node["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        deps_by_id.insert(id, deps);
    }

    for protected in ["fight-core", "app-logic", "fight-sim", "render-api", "assets-meshy"] {
        let root_id = id_by_name
            .get(protected)
            .unwrap_or_else(|| panic!("missing workspace crate {protected}"));
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(root_id.clone());
        while let Some(cur) = queue.pop_front() {
            if !visited.insert(cur.clone()) {
                continue;
            }
            assert!(
                !cur.contains("bevy"),
                "crate {protected} transitively depends on Bevy package: {cur}"
            );
            if let Some(children) = deps_by_id.get(&cur) {
                for c in children {
                    queue.push_back(c.clone());
                }
            }
        }
    }
}
