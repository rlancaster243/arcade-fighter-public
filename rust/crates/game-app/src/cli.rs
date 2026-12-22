use std::path::PathBuf;

use assets_meshy::{ASSETS_DIR_ENV_VAR, DEFAULT_MESHY_ASSETS_DIR};
use bevy::prelude::Resource;
use fight_core::ContentPaths;

/// Runtime launch configuration parsed from CLI flags and environment variables.
#[derive(Resource, Debug, Clone)]
pub struct AppConfig {
    pub assets_dir: Option<PathBuf>,
    pub content_dir: PathBuf,
    pub repo_root: PathBuf,
    pub quick_match: bool,
}

impl AppConfig {
    pub fn parse_from_env_and_args() -> Self {
        let mut assets_dir: Option<PathBuf> = None;
        let mut content_dir: Option<PathBuf> = None;
        let mut quick_match = false;

        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--assets-dir" => {
                    if let Some(val) = args.next() {
                        assets_dir = Some(PathBuf::from(val));
                    }
                }
                "--content-dir" => {
                    if let Some(val) = args.next() {
                        content_dir = Some(PathBuf::from(val));
                    }
                }
                "--quick-match" => {
                    quick_match = true;
                }
                _ if arg.starts_with("--assets-dir=") => {
                    assets_dir = Some(PathBuf::from(arg.trim_start_matches("--assets-dir=")));
                }
                _ if arg.starts_with("--content-dir=") => {
                    content_dir = Some(PathBuf::from(arg.trim_start_matches("--content-dir=")));
                }
                _ => {}
            }
        }

        let assets_dir = assets_dir
            .or_else(|| std::env::var_os(ASSETS_DIR_ENV_VAR).map(PathBuf::from))
            .or_else(|| {
                let p = PathBuf::from(DEFAULT_MESHY_ASSETS_DIR);
                p.exists().then_some(p)
            });

        let default_root = ContentPaths::repo_root();
        let (repo_root, content_dir) = match content_dir {
            Some(cdir) => {
                let root = cdir
                    .parent()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| default_root.clone());
                (root, cdir)
            }
            None => {
                let cdir = default_root.join("Content");
                (default_root, cdir)
            }
        };

        Self {
            assets_dir,
            content_dir,
            repo_root,
            quick_match,
        }
    }
}
