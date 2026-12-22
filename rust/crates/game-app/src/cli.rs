use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
use assets_meshy::{ASSETS_DIR_ENV_VAR, DEFAULT_MESHY_ASSETS_DIR};
use bevy::prelude::Resource;
#[cfg(not(target_arch = "wasm32"))]
use fight_core::ContentPaths;

/// Runtime launch configuration parsed from CLI flags and environment variables (native)
/// or URL query parameters (web / wasm32).
#[derive(Resource, Debug, Clone)]
pub struct AppConfig {
    pub assets_dir: Option<PathBuf>,
    pub content_dir: PathBuf,
    pub repo_root: PathBuf,
    pub quick_match: bool,
}

#[cfg(target_arch = "wasm32")]
fn query_flag_enabled(search: &str) -> bool {
    let trimmed = search.trim_start_matches('?');
    for pair in trimmed.split('&') {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or("");
        let val = parts.next().unwrap_or("");
        if matches!(key, "quick" | "quick_match" | "quick-match")
            && matches!(val, "" | "1" | "true" | "yes")
        {
            return true;
        }
    }
    false
}

impl AppConfig {
    pub fn parse_from_env_and_args() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let quick_match = web_sys::window()
                .and_then(|w| w.location().search().ok())
                .is_some_and(|s| query_flag_enabled(&s));

            Self {
                assets_dir: Some(PathBuf::from("assets/meshy")),
                content_dir: PathBuf::from("assets/content"),
                repo_root: PathBuf::from("."),
                quick_match,
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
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
                        assets_dir =
                            Some(PathBuf::from(arg.trim_start_matches("--assets-dir=")));
                    }
                    _ if arg.starts_with("--content-dir=") => {
                        content_dir =
                            Some(PathBuf::from(arg.trim_start_matches("--content-dir=")));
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
}
