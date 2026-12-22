use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
use assets_meshy::{ASSETS_DIR_ENV_VAR, DEFAULT_MESHY_ASSETS_DIR, DEFAULT_TRIPO3D_ASSETS_DIR};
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
    pub initial_p1: Option<String>,
    pub initial_p2: Option<String>,
    pub initial_stage: Option<usize>,
}

fn parse_stage_arg(value: &str) -> Option<usize> {
    match value {
        "stage1" | "0" => Some(0),
        "stage2" | "1" => Some(1),
        "stage3" | "2" => Some(2),
        "stage4" | "3" => Some(3),
        _ => value.parse::<usize>().ok(),
    }
}

#[cfg(target_arch = "wasm32")]
fn query_param(search: &str, keys: &[&str]) -> Option<String> {
    let trimmed = search.trim_start_matches('?');
    for pair in trimmed.split('&') {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next().unwrap_or("");
        let val = parts.next().unwrap_or("");
        if keys.contains(&key) {
            return Some(val.to_string());
        }
    }
    None
}

#[cfg(target_arch = "wasm32")]
fn query_flag_enabled(search: &str) -> bool {
    query_param(search, &["quick", "quick_match", "quick-match"])
        .is_some_and(|val| matches!(val.as_str(), "" | "1" | "true" | "yes"))
}

impl AppConfig {
    pub fn parse_from_env_and_args() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let search = web_sys::window()
                .and_then(|w| w.location().search().ok())
                .unwrap_or_default();
            let quick_match = query_flag_enabled(&search);
            let initial_p1 = query_param(&search, &["p1"]).filter(|v| !v.is_empty());
            let initial_p2 = query_param(&search, &["p2"]).filter(|v| !v.is_empty());
            let initial_stage =
                query_param(&search, &["stage"]).and_then(|v| parse_stage_arg(&v));

            Self {
                assets_dir: Some(PathBuf::from("assets/tripo3d")),
                content_dir: PathBuf::from("assets/content"),
                repo_root: PathBuf::from("."),
                quick_match,
                initial_p1,
                initial_p2,
                initial_stage,
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut assets_dir: Option<PathBuf> = None;
            let mut content_dir: Option<PathBuf> = None;
            let mut quick_match = false;
            let mut initial_p1: Option<String> = None;
            let mut initial_p2: Option<String> = None;
            let mut initial_stage: Option<usize> = None;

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
                    "--p1" => {
                        initial_p1 = args.next();
                    }
                    "--p2" => {
                        initial_p2 = args.next();
                    }
                    "--stage" => {
                        initial_stage = args.next().and_then(|v| parse_stage_arg(&v));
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
                    let tripo = PathBuf::from(DEFAULT_TRIPO3D_ASSETS_DIR);
                    if tripo.join("manifest.json").is_file() {
                        return Some(tripo);
                    }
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
                initial_p1,
                initial_p2,
                initial_stage,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_stage_arg;

    #[test]
    fn parse_stage_arg_supports_all_four_stages_by_id_or_index() {
        assert_eq!(parse_stage_arg("stage1"), Some(0));
        assert_eq!(parse_stage_arg("0"), Some(0));
        assert_eq!(parse_stage_arg("stage2"), Some(1));
        assert_eq!(parse_stage_arg("1"), Some(1));
        assert_eq!(parse_stage_arg("stage3"), Some(2));
        assert_eq!(parse_stage_arg("2"), Some(2));
        assert_eq!(parse_stage_arg("stage4"), Some(3));
        assert_eq!(parse_stage_arg("3"), Some(3));
        assert_eq!(parse_stage_arg("nope"), None);
    }
}
