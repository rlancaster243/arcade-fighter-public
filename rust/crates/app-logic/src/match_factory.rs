use std::path::Path;

use fight_core::{
    CollisionMatchContext, CollisionResolver, ContentPaths, FighterDef, FighterLoader,
    FighterStepper, GameSnapshot, InputFrame, MatchDirecting, MatchDirector,
    MatchMoveMetadataResolver, MotionParser, MoveCommand, MoveCommandTable, RosterCommandTable,
    Simulation, SimulationBootstrap, StageBoundsLoader,
};
use thiserror::Error;

use crate::menus::{FighterDefinitionMap, MoveMetadataTable};

#[derive(Debug, Error)]
pub enum CommandLoadError {
    #[error("{0}")]
    Failed(String),
}

pub struct FighterCommandLoader;

impl FighterCommandLoader {
    pub fn load(id: &str, repo_root: &Path) -> Result<Vec<MoveCommand>, CommandLoadError> {
        RosterCommandTable::commands(&[id], repo_root)
            .map_err(|e| CommandLoadError::Failed(e.to_string()))
    }
}

#[derive(Debug, Clone)]
pub struct RosterMatchDirector {
    pub resolver: MatchMoveMetadataResolver,
}

impl RosterMatchDirector {
    pub fn new(metadata_table: &MoveMetadataTable) -> Self {
        Self {
            resolver: metadata_table.resolver.clone(),
        }
    }
}

impl MatchDirecting for RosterMatchDirector {
    fn apply_rules(&mut self, snapshot: &mut GameSnapshot) {
        let mut director = MatchDirector::new(self.resolver.clone());
        director.apply_rules(snapshot);
    }
}

pub struct MatchSimulationFactory;

impl MatchSimulationFactory {
    pub const BUILTIN_FALLBACK_CONTENT_ID: &'static str = "builtin_fallback";

    pub fn builtin_fallback_fighter() -> FighterDef {
        FighterDef::fallback(Self::BUILTIN_FALLBACK_CONTENT_ID)
    }

    pub fn make(
        p1_pick_id: &str,
        p1: &FighterDef,
        p2_pick_id: &str,
        p2: &FighterDef,
        stage_id: &str,
        repo_root: &Path,
    ) -> Result<(Simulation, MoveMetadataTable), String> {
        let (play_left_px, play_right_px) =
            StageBoundsLoader::play_bounds(stage_id, repo_root).map_err(|e| e.to_string())?;
        let defs = FighterDefinitionMap::roster_ordered(p1_pick_id, p1, p2_pick_id, p2);
        let def_map = FighterDefinitionMap::keyed_by_roster_pick(p1_pick_id, p1, p2_pick_id, p2);
        let metadata_table = MoveMetadataTable::from_fighter_defs(&defs);
        let context = CollisionMatchContext::new(defs, play_left_px, play_right_px);

        let mut all_commands = Self::commands(&p1.id, p1_pick_id, repo_root)?;
        all_commands.extend(Self::commands(&p2.id, p2_pick_id, repo_root)?);

        let simulation = Simulation::new(
            Box::new(MotionParser::new(MoveCommandTable::new(all_commands))),
            Box::new(FighterStepper::new(def_map)),
            Box::new(CollisionResolver::new(context)),
            Box::new(RosterMatchDirector::new(&metadata_table)),
        );
        Ok((simulation, metadata_table))
    }

    fn commands(
        content_id: &str,
        pick_id: &str,
        repo_root: &Path,
    ) -> Result<Vec<MoveCommand>, String> {
        if content_id == Self::BUILTIN_FALLBACK_CONTENT_ID {
            return Ok(Vec::new());
        }
        let rows = FighterCommandLoader::load(content_id, repo_root).map_err(|e| e.to_string())?;
        Ok(rows
            .into_iter()
            .map(|mut c| {
                c.fighter_id = pick_id.to_string();
                c
            })
            .collect())
    }

    pub fn match_snapshot(
        seed: u64,
        p1: &FighterDef,
        p2: &FighterDef,
        fighter_ids: Vec<String>,
    ) -> GameSnapshot {
        let mut snap = SimulationBootstrap::greybox_match(seed);
        snap.fighter_ids = fighter_ids;
        snap.fighter_start_health = vec![p1.health, p2.health];
        snap.fighters[0].health = p1.health;
        snap.fighters[1].health = p2.health;
        snap
    }

    pub fn load_fighter(id: &str, repo_root: &Path) -> FighterDef {
        let dir = ContentPaths::fighter_directory(id, repo_root);
        if let Ok(def) = FighterLoader::load_fighter(&dir) {
            return def;
        }
        let greybox = ContentPaths::fighter_directory("greybox", repo_root);
        FighterLoader::load_fighter(&greybox).unwrap_or_else(|_| Self::builtin_fallback_fighter())
    }
}

pub struct PlayableScriptRunner;

impl PlayableScriptRunner {
    pub fn tick_hashes(
        p1: &FighterDef,
        p2: &FighterDef,
        stage_id: &str,
        seed: u64,
        frames: &[[InputFrame; 2]],
        repo_root: &Path,
    ) -> Result<Vec<u64>, String> {
        let (mut sim, _) =
            MatchSimulationFactory::make(&p1.id, p1, &p2.id, p2, stage_id, repo_root)?;
        let mut snap = MatchSimulationFactory::match_snapshot(
            seed,
            p1,
            p2,
            vec![p1.id.clone(), p2.id.clone()],
        );
        let mut hashes = Vec::with_capacity(frames.len() + 1);
        for tick in frames {
            hashes.push(snap.state_hash());
            sim.step(tick, &mut snap);
        }
        hashes.push(snap.state_hash());
        Ok(hashes)
    }
}
