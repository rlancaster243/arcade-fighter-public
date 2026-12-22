//! Production simulation stack shared by the integration tests.

use std::collections::BTreeMap;

use fight_core::{
    CollisionMatchContext, CollisionResolver, ContentPaths, FighterDef, FighterLoader,
    FighterStepper, GameSnapshot, MatchDirector, MatchMoveMetadataResolver, MatchRules,
    MotionParser, MoveCommandTable, RosterCommandTable, Simulation, SimulationBootstrap,
    StageBoundsLoader,
};

pub fn load(id: &str) -> FighterDef {
    FighterLoader::load_fighter(&ContentPaths::fighter_directory(id, &ContentPaths::repo_root()))
        .unwrap_or_else(|e| panic!("failed to load {id}: {e}"))
}

/// Production simulation stack for `p1` vs `p2` on stage1, both on full meter.
pub fn roster_match(p1: &FighterDef, p2: &FighterDef, seed: u64) -> (Simulation, GameSnapshot) {
    let root = ContentPaths::repo_root();
    let (left, right) = StageBoundsLoader::play_bounds("stage1", &root).expect("stage bounds");
    let commands = RosterCommandTable::commands(&[&p1.id, &p2.id], &root).expect("commands");
    let defs = vec![p1.clone(), p2.clone()];
    let by_id: BTreeMap<_, _> = defs.iter().map(|d| (d.id.clone(), d.clone())).collect();
    let sim = Simulation::new(
        Box::new(MotionParser::new(MoveCommandTable::new(commands))),
        Box::new(FighterStepper::new(by_id)),
        Box::new(CollisionResolver::new(CollisionMatchContext::new(
            defs.clone(),
            left,
            right,
        ))),
        Box::new(MatchDirector::new(
            MatchMoveMetadataResolver::from_fighter_defs(&defs),
        )),
    );
    let mut snap = SimulationBootstrap::greybox_match(seed);
    snap.fighter_ids = vec![p1.id.clone(), p2.id.clone()];
    snap.fighter_start_health = vec![p1.health, p2.health];
    for (f, def) in snap.fighters.iter_mut().zip([p1, p2]) {
        f.health = def.health;
        f.meter = MatchRules::METER_CAP;
    }
    (sim, snap)
}
