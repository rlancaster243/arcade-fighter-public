use super::*;

pub(super) fn scene(server: &AssetServer, path: String) -> WorldAssetRoot {
    WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(path)))
}
