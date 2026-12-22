use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=ARCADE_FIGHTER_ASSETS_DIR");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR set by cargo"));
    let generated_rs = out_dir.join("embedded_meshy_manifest.rs");

    let candidate_dir = env::var_os("ARCADE_FIGHTER_ASSETS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let tripo = PathBuf::from("/workspace/arcade-fighter-assets/tripo3d/models");
            if tripo.join("manifest.json").is_file() {
                tripo
            } else {
                PathBuf::from("/workspace/arcade-fighter-assets/meshy")
            }
        });
    let manifest_path = candidate_dir.join("manifest.json");

    if manifest_path.is_file() {
        println!("cargo:rerun-if-changed={}", manifest_path.display());
        let dst = out_dir.join("embedded_meshy_manifest.json");
        fs::copy(&manifest_path, &dst).expect("copy meshy manifest.json into OUT_DIR");
        fs::write(
            &generated_rs,
            r#"pub const EMBEDDED_MESHY_MANIFEST: Option<&str> = Some(include_str!(concat!(env!("OUT_DIR"), "/embedded_meshy_manifest.json")));
"#,
        )
        .expect("write embedded_meshy_manifest.rs");
    } else {
        fs::write(
            &generated_rs,
            "pub const EMBEDDED_MESHY_MANIFEST: Option<&str> = None;\n",
        )
        .expect("write embedded_meshy_manifest.rs");
    }
}
