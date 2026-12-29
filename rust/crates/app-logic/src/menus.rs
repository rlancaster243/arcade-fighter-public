use std::collections::BTreeMap;
use std::path::Path;

use fight_core::{
    Difficulty, FighterDef, GameEvent, GameSnapshot, MatchMoveMetadata, MatchMoveMetadataResolver,
    MoveInputKind, MoveMetadataKey, PlayerSlot, StageBoundsLoader, SHIPPED_FIGHTER_IDS,
};
use serde::{Deserialize, Serialize};

use crate::match_factory::MatchSimulationFactory;

pub struct FighterRoster;

impl FighterRoster {
    pub const ENTRIES: [&'static str; 8] = SHIPPED_FIGHTER_IDS;
    pub const NON_SELECTABLE_CONTENT_IDS: [&'static str; 1] = ["greybox"];

    pub const fn count() -> usize {
        Self::ENTRIES.len()
    }

    pub fn id(index: isize) -> &'static str {
        let len = Self::ENTRIES.len() as isize;
        let wrapped = ((index % len) + len) % len;
        Self::ENTRIES[wrapped as usize]
    }

    pub fn index_of(id: &str) -> usize {
        Self::ENTRIES.iter().position(|&e| e == id).unwrap_or(0)
    }
}

pub struct StageRoster;

impl StageRoster {
    pub const ENTRIES: [&'static str; 4] = StageBoundsLoader::SHIPPED_STAGE_IDS;

    pub const fn count() -> usize {
        Self::ENTRIES.len()
    }

    pub fn id(index: isize) -> &'static str {
        let len = Self::ENTRIES.len() as isize;
        let wrapped = ((index % len) + len) % len;
        Self::ENTRIES[wrapped as usize]
    }

    pub fn index_of(id: &str) -> usize {
        Self::ENTRIES.iter().position(|&e| e == id).unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FighterPick {
    pub roster_index: usize,
    pub id: String,
}

impl FighterPick {
    pub fn from_index(index: isize) -> Self {
        let id = FighterRoster::id(index);
        Self {
            roster_index: FighterRoster::index_of(id),
            id: id.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MatchMode {
    Arcade,
    Versus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ArcadeRunState {
    pub opponent_index: usize,
    pub victories: usize,
}

impl ArcadeRunState {
    pub const LADDER_LENGTH: usize = 3;

    pub const fn new() -> Self {
        Self {
            opponent_index: 0,
            victories: 0,
        }
    }

    pub const fn is_complete(&self) -> bool {
        self.opponent_index >= Self::LADDER_LENGTH
    }

    pub const fn difficulty_for_opponent(index: usize) -> Difficulty {
        match index {
            0 => Difficulty::Easy,
            1 => Difficulty::Normal,
            _ => Difficulty::Hard,
        }
    }
}

impl Default for ArcadeRunState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MatchSetup {
    pub mode: MatchMode,
    pub p1: FighterPick,
    pub p2: FighterPick,
    pub stage_index: usize,
    pub arcade_run: Option<ArcadeRunState>,
    pub difficulty: Difficulty,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MatchResultSummary {
    pub setup: MatchSetup,
    pub winner: Option<PlayerSlot>,
    pub p1_rounds_won: i32,
    pub p2_rounds_won: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CharacterSelectContext {
    Arcade {
        player_fighter: FighterPick,
    },
    Versus {
        selecting: PlayerSlot,
        p1: Option<FighterPick>,
        p2: Option<FighterPick>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StageSelectContext {
    Arcade {
        p1: FighterPick,
        cpu: FighterPick,
    },
    Versus {
        p1: FighterPick,
        p2: FighterPick,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SettingsPane {
    #[default]
    Display,
    Audio,
    Controls,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MenuScreen {
    Title,
    MainMenu,
    ArcadeLadder,
    VersusSetup,
    CharacterSelect(CharacterSelectContext),
    StageSelect(StageSelectContext),
    InMatch(MatchSetup),
    MatchPaused(MatchSetup),
    Result(MatchResultSummary),
    Settings(SettingsPane),
    RematchPrompt(MatchSetup),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AppPreferences {
    pub fullscreen: bool,
    pub window_scale: i32,
    pub sfx_volume_percent: i32,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            fullscreen: false,
            window_scale: 3,
            sfx_volume_percent: 80,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuCommand {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Pause,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MenuShellState {
    pub screen: MenuScreen,
    pub preferences: AppPreferences,
    pub cursor: usize,
    pub settings_pane: SettingsPane,
    pub character_cursor: usize,
    #[serde(default)]
    pub stage_cursor: usize,
    pub requested_quit: bool,
    pub alert_message: Option<String>,
}

impl Default for MenuShellState {
    fn default() -> Self {
        Self {
            screen: MenuScreen::Title,
            preferences: AppPreferences::default(),
            cursor: 0,
            settings_pane: SettingsPane::Display,
            character_cursor: 0,
            stage_cursor: 0,
            requested_quit: false,
            alert_message: None,
        }
    }
}

pub struct MenuReducer;

impl MenuReducer {
    pub fn reduce(state: &mut MenuShellState, command: MenuCommand) {
        match state.screen.clone() {
            MenuScreen::Title => {
                if matches!(command, MenuCommand::Confirm) {
                    state.screen = MenuScreen::MainMenu;
                    state.cursor = 0;
                }
            }
            MenuScreen::MainMenu => match command {
                MenuCommand::Up => state.cursor = (state.cursor + 3) % 4,
                MenuCommand::Down => state.cursor = (state.cursor + 1) % 4,
                MenuCommand::Confirm => match state.cursor {
                    0 => {
                        state.character_cursor = 0;
                        state.screen = MenuScreen::CharacterSelect(CharacterSelectContext::Arcade {
                            player_fighter: FighterPick::from_index(0),
                        });
                    }
                    1 => {
                        state.character_cursor = 0;
                        state.screen = MenuScreen::CharacterSelect(CharacterSelectContext::Versus {
                            selecting: PlayerSlot::P1,
                            p1: None,
                            p2: None,
                        });
                    }
                    2 => {
                        state.cursor = 0;
                        state.screen = MenuScreen::Settings(state.settings_pane);
                    }
                    _ => state.requested_quit = true,
                },
                MenuCommand::Back => state.screen = MenuScreen::Title,
                _ => {}
            },
            MenuScreen::CharacterSelect(ctx) => match command {
                MenuCommand::Left => {
                    state.character_cursor =
                        (state.character_cursor + FighterRoster::count() - 1) % FighterRoster::count();
                }
                MenuCommand::Right => {
                    state.character_cursor = (state.character_cursor + 1) % FighterRoster::count();
                }
                MenuCommand::Back => {
                    state.screen = MenuScreen::MainMenu;
                    state.cursor = 0;
                }
                MenuCommand::Confirm => {
                    let pick = FighterPick::from_index(state.character_cursor as isize);
                    match ctx {
                        CharacterSelectContext::Arcade { .. } => {
                            let opp = FighterPick::from_index((pick.roster_index + 1) as isize);
                            state.screen = MenuScreen::StageSelect(StageSelectContext::Arcade {
                                p1: pick,
                                cpu: opp,
                            });
                            state.cursor = 0;
                        }
                        CharacterSelectContext::Versus {
                            selecting: PlayerSlot::P1,
                            ..
                        } => {
                            state.screen =
                                MenuScreen::CharacterSelect(CharacterSelectContext::Versus {
                                    selecting: PlayerSlot::P2,
                                    p1: Some(pick),
                                    p2: None,
                                });
                        }
                        CharacterSelectContext::Versus {
                            selecting: PlayerSlot::P2,
                            p1,
                            ..
                        } => {
                            let p1_pick = p1.unwrap_or_else(|| FighterPick::from_index(0));
                            state.screen = MenuScreen::StageSelect(StageSelectContext::Versus {
                                p1: p1_pick,
                                p2: pick,
                            });
                            state.cursor = 0;
                        }
                    }
                }
                _ => {}
            },
            MenuScreen::StageSelect(ctx) => match command {
                MenuCommand::Left => {
                    state.stage_cursor =
                        (state.stage_cursor + StageRoster::count() - 1) % StageRoster::count();
                }
                MenuCommand::Right => {
                    state.stage_cursor = (state.stage_cursor + 1) % StageRoster::count();
                }
                MenuCommand::Up => {
                    let count = StageRoster::count();
                    let step = 2.min(count);
                    state.stage_cursor = (state.stage_cursor + count - step) % count;
                }
                MenuCommand::Down => {
                    let count = StageRoster::count();
                    let step = 2.min(count);
                    state.stage_cursor = (state.stage_cursor + step) % count;
                }
                MenuCommand::Confirm => {
                    let stage_index = state.stage_cursor % StageRoster::count();
                    match ctx {
                        StageSelectContext::Arcade { p1, cpu } => {
                            let run = ArcadeRunState::new();
                            state.screen = MenuScreen::InMatch(MatchSetup {
                                mode: MatchMode::Arcade,
                                p1,
                                p2: cpu,
                                stage_index,
                                arcade_run: Some(run),
                                difficulty: ArcadeRunState::difficulty_for_opponent(0),
                            });
                            state.cursor = 0;
                        }
                        StageSelectContext::Versus { p1, p2 } => {
                            state.screen = MenuScreen::InMatch(MatchSetup {
                                mode: MatchMode::Versus,
                                p1,
                                p2,
                                stage_index,
                                arcade_run: None,
                                difficulty: Difficulty::Normal,
                            });
                            state.cursor = 0;
                        }
                    }
                }
                MenuCommand::Back => match ctx {
                    StageSelectContext::Arcade { p1, .. } => {
                        state.character_cursor = p1.roster_index;
                        state.screen =
                            MenuScreen::CharacterSelect(CharacterSelectContext::Arcade {
                                player_fighter: p1,
                            });
                        state.cursor = 0;
                    }
                    StageSelectContext::Versus { p1, p2 } => {
                        state.character_cursor = p2.roster_index;
                        state.screen =
                            MenuScreen::CharacterSelect(CharacterSelectContext::Versus {
                                selecting: PlayerSlot::P2,
                                p1: Some(p1),
                                p2: Some(p2),
                            });
                        state.cursor = 0;
                    }
                },
                _ => {}
            },
            MenuScreen::InMatch(setup) => {
                if matches!(command, MenuCommand::Pause | MenuCommand::Back) {
                    state.screen = MenuScreen::MatchPaused(setup);
                    state.cursor = 0;
                }
            }
            MenuScreen::MatchPaused(setup) => match command {
                MenuCommand::Pause | MenuCommand::Back => {
                    state.screen = MenuScreen::InMatch(setup);
                }
                MenuCommand::Confirm if state.cursor == 0 => {
                    state.screen = MenuScreen::InMatch(setup);
                }
                MenuCommand::Confirm => {
                    state.screen = MenuScreen::MainMenu;
                    state.cursor = 0;
                }
                MenuCommand::Up | MenuCommand::Down => {
                    state.cursor = (state.cursor + 1) % 2;
                }
                _ => {}
            },
            MenuScreen::Result(summary) => match command {
                MenuCommand::Up => state.cursor = (state.cursor + 2) % 3,
                MenuCommand::Down => state.cursor = (state.cursor + 1) % 3,
                MenuCommand::Confirm => match state.cursor {
                    0 => {
                        state.screen = MenuScreen::InMatch(summary.setup);
                        state.cursor = 0;
                    }
                    1 => {
                        state.screen =
                            MenuScreen::CharacterSelect(CharacterSelectContext::Arcade {
                                player_fighter: summary.setup.p1,
                            });
                        state.cursor = 0;
                    }
                    _ => {
                        state.screen = MenuScreen::MainMenu;
                        state.cursor = 0;
                    }
                },
                MenuCommand::Back => {
                    state.screen = MenuScreen::MainMenu;
                    state.cursor = 0;
                }
                _ => {}
            },
            MenuScreen::Settings(_) => {
                if matches!(command, MenuCommand::Back) {
                    state.screen = MenuScreen::MainMenu;
                    state.cursor = 0;
                }
            }
            MenuScreen::VersusSetup => match command {
                MenuCommand::Left | MenuCommand::Up => {
                    state.stage_cursor =
                        (state.stage_cursor + StageRoster::count() - 1) % StageRoster::count();
                }
                MenuCommand::Right | MenuCommand::Down => {
                    state.stage_cursor = (state.stage_cursor + 1) % StageRoster::count();
                }
                MenuCommand::Confirm => {
                    state.character_cursor = 0;
                    state.screen = MenuScreen::CharacterSelect(CharacterSelectContext::Versus {
                        selecting: PlayerSlot::P1,
                        p1: None,
                        p2: None,
                    });
                }
                MenuCommand::Back => {
                    state.screen = MenuScreen::MainMenu;
                    state.cursor = 0;
                }
                _ => {}
            },
            MenuScreen::ArcadeLadder | MenuScreen::RematchPrompt(_) => {
                if matches!(command, MenuCommand::Back) {
                    state.screen = MenuScreen::MainMenu;
                    state.cursor = 0;
                }
            }
        }
    }

    pub fn back_to_stage_select(state: &mut MenuShellState) {
        if let MenuScreen::InMatch(setup) = state.screen.clone() {
            let ctx = match setup.mode {
                MatchMode::Arcade => StageSelectContext::Arcade {
                    p1: setup.p1,
                    cpu: setup.p2,
                },
                MatchMode::Versus => StageSelectContext::Versus {
                    p1: setup.p1,
                    p2: setup.p2,
                },
            };
            state.screen = MenuScreen::StageSelect(ctx);
            state.cursor = 0;
        }
    }

    pub fn abort_failed_match_start(state: &mut MenuShellState, message: impl Into<String>) {
        state.alert_message = Some(message.into());
        state.screen = MenuScreen::MainMenu;
        state.cursor = 0;
    }

    pub fn finish_match(state: &MenuShellState, snapshot: &GameSnapshot) -> MenuShellState {
        let MenuScreen::InMatch(setup) = &state.screen else {
            return state.clone();
        };
        let mut next = state.clone();
        next.screen = MenuScreen::Result(MatchResultSummary {
            setup: setup.clone(),
            winner: snapshot.rules.winner,
            p1_rounds_won: snapshot.rules.p1_rounds_won,
            p2_rounds_won: snapshot.rules.p2_rounds_won,
        });
        next.cursor = 0;
        next
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveMetadataTable {
    pub resolver: MatchMoveMetadataResolver,
    input_kind_by_fighter_move: BTreeMap<String, MoveInputKind>,
    input_kind_by_move_id: BTreeMap<String, MoveInputKind>,
}

impl MoveMetadataTable {
    pub fn from_fighter_defs(fighter_defs: &[FighterDef]) -> Self {
        let resolver = MatchMoveMetadataResolver::from_fighter_defs(fighter_defs);
        let mut input_kind_by_fighter_move = BTreeMap::new();
        let mut input_kind_by_move_id = BTreeMap::new();
        for def in fighter_defs {
            for m in &def.moves {
                let key = MoveMetadataKey::compose(&def.id, &m.id);
                input_kind_by_fighter_move.insert(key, m.input_kind);
                input_kind_by_move_id.entry(m.id.clone()).or_insert(m.input_kind);
            }
        }
        Self {
            resolver,
            input_kind_by_fighter_move,
            input_kind_by_move_id,
        }
    }

    pub fn metadata(&self, fighter_id: &str, move_id: &str) -> Option<MatchMoveMetadata> {
        let snap = GameSnapshot {
            fighter_ids: vec![fighter_id.to_string(), fighter_id.to_string()],
            ..Default::default()
        };
        let meta = self.resolver.metadata(PlayerSlot::P1, move_id, &snap);
        if meta.hitstop == 0 && meta.meter_gain == 0 && !meta.is_super {
            None
        } else {
            Some(meta)
        }
    }

    pub fn move_input_kind(&self, fighter_id: &str, move_id: &str) -> Option<MoveInputKind> {
        let key = MoveMetadataKey::compose(fighter_id, move_id);
        self.input_kind_by_fighter_move
            .get(&key)
            .or_else(|| self.input_kind_by_move_id.get(move_id))
            .copied()
    }

    pub fn move_input_kind_for_event(
        &self,
        event: &GameEvent,
        snapshot: &GameSnapshot,
    ) -> Option<MoveInputKind> {
        if let Some(fighter_id) = snapshot.fighter_ids.get(event.attacker.index()) {
            self.move_input_kind(fighter_id, &event.move_id)
        } else {
            self.input_kind_by_move_id.get(&event.move_id).copied()
        }
    }
}

pub struct FighterDefinitionMap;

impl FighterDefinitionMap {
    pub fn roster_ordered(
        p1_pick_id: &str,
        p1: &FighterDef,
        p2_pick_id: &str,
        p2: &FighterDef,
    ) -> Vec<FighterDef> {
        let mut d1 = p1.clone();
        d1.id = p1_pick_id.to_string();
        let mut d2 = p2.clone();
        d2.id = p2_pick_id.to_string();
        vec![d1, d2]
    }

    pub fn keyed_by_roster_pick(
        p1_pick_id: &str,
        p1: &FighterDef,
        p2_pick_id: &str,
        p2: &FighterDef,
    ) -> BTreeMap<String, FighterDef> {
        let mut map = BTreeMap::new();
        let mut d1 = p1.clone();
        d1.id = p1_pick_id.to_string();
        let mut d2 = p2.clone();
        d2.id = p2_pick_id.to_string();
        map.insert(p1_pick_id.to_string(), d1);
        map.insert(p2_pick_id.to_string(), d2);
        map
    }
}

pub struct MatchBootstrap;

impl MatchBootstrap {
    pub fn snapshot(setup: &MatchSetup, seed: u64, repo_root: &Path) -> GameSnapshot {
        let p1 = MatchSimulationFactory::load_fighter(&setup.p1.id, repo_root);
        let p2 = MatchSimulationFactory::load_fighter(&setup.p2.id, repo_root);
        MatchSimulationFactory::match_snapshot(
            seed,
            &p1,
            &p2,
            vec![setup.p1.id.clone(), setup.p2.id.clone()],
        )
    }
}
