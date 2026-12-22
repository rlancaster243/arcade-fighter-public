use crate::collision::CollisionResolver;
use crate::contracts::{
    CollisionResolving, FighterState, FighterStepping, Fixed, GameSnapshot, InputFrame,
    MatchDirecting, MatchRules, MotionParsing, SeededRNG, Vec2,
};
use crate::fighter::FighterStepper;
use crate::input::MotionParser;
use crate::match_rules::MatchDirector;

/// Fixed 60 Hz simulation orchestrator (one `step` per tick).
pub struct Simulation {
    pub motion: Box<dyn MotionParsing>,
    pub fighter_step: Box<dyn FighterStepping>,
    pub collision: Box<dyn CollisionResolving>,
    pub match_direct: Box<dyn MatchDirecting>,
}

impl Default for Simulation {
    fn default() -> Self {
        Self::new(
            Box::new(MotionParser::default()),
            Box::new(FighterStepper::default()),
            Box::new(CollisionResolver::default()),
            Box::new(MatchDirector::default()),
        )
    }
}

impl Simulation {
    pub fn new(
        motion: Box<dyn MotionParsing>,
        fighter_step: Box<dyn FighterStepping>,
        collision: Box<dyn CollisionResolving>,
        match_direct: Box<dyn MatchDirecting>,
    ) -> Self {
        Self {
            motion,
            fighter_step,
            collision,
            match_direct,
        }
    }

    pub fn step(&mut self, inputs: &[InputFrame], snapshot: &mut GameSnapshot) {
        snapshot.events.clear();
        self.motion.apply(inputs, snapshot);
        self.fighter_step.step_fighters(snapshot);
        self.collision.resolve_movement(snapshot);
        self.collision.resolve_hits(snapshot);
        self.match_direct.apply_rules(snapshot);
    }
}

pub struct SimulationBootstrap;

impl SimulationBootstrap {
    pub fn greybox_match(seed: u64) -> GameSnapshot {
        let p1 = FighterState {
            position: Vec2::new(Fixed::from_pixels(-80), Fixed::ZERO),
            facing_right: true,
            health: 1000,
            ..Default::default()
        };
        let p2 = FighterState {
            position: Vec2::new(Fixed::from_pixels(80), Fixed::ZERO),
            facing_right: false,
            health: 1000,
            ..Default::default()
        };
        GameSnapshot {
            tick: 0,
            rng: SeededRNG::new(seed),
            fighters: vec![p1, p2],
            projectiles: Vec::new(),
            rules: MatchRules::default(),
            events: Vec::new(),
            fighter_ids: vec!["greybox".to_string(), "greybox".to_string()],
            fighter_start_health: vec![1000, 1000],
        }
    }
}
