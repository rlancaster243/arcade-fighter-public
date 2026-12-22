use super::*;
use bevy::asset::RenderAssetUsages;
use bevy::gltf::GltfLoaderSettings;

pub(super) fn primary_glb_settings(s: &mut GltfLoaderSettings) {
    s.load_meshes = RenderAssetUsages::RENDER_WORLD;
    s.load_materials = RenderAssetUsages::RENDER_WORLD;
    s.load_cameras = false;
    s.load_lights = false;
}

pub(super) fn secondary_anim_glb_settings(s: &mut GltfLoaderSettings) {
    s.load_meshes = RenderAssetUsages::empty();
    s.load_materials = RenderAssetUsages::empty();
    s.load_cameras = false;
    s.load_lights = false;
    s.load_animations = true;
}

pub(super) fn scene(server: &AssetServer, path: String) -> WorldAssetRoot {
    WorldAssetRoot(
        server
            .load_builder()
            .with_settings(primary_glb_settings)
            .load(GltfAssetLabel::Scene(0).from_asset(path)),
    )
}
