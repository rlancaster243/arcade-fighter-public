//! Bevy's default feature set omits JPEG. Keep conversion local to Meshy
//! requests so other asset sources and the host's glTF loader are unaffected.
use super::*;
use bevy::{
    asset::{AssetLoader, LoadContext, io::Reader},
    gltf::{
        DefaultGltfImageSampler, GltfLoader,
        extensions::GltfExtensionHandlers,
        gltf::{Glb, json},
    },
    image::{CompressedImageFormats, ImageLoader, ImageType},
};
use std::{
    io::{self, Write},
    process::{Command, Stdio},
};

fn native_jpeg() -> bool {
    ImageLoader::SUPPORTED_FILE_EXTENSIONS.contains(&"jpg")
}

#[derive(Asset, TypePath)]
pub(super) struct Converted(Handle<Gltf>);

#[derive(Component)]
pub(super) enum Model {
    Native(Handle<Gltf>),
    Converted(Handle<Converted>),
}

impl Model {
    pub fn load(server: &AssetServer, path: String) -> Self {
        if native_jpeg() {
            Self::Native(server.load(path))
        } else {
            Self::Converted(server.load(path))
        }
    }

    pub fn get<'a>(
        &self,
        converted: &Assets<Converted>,
        models: &'a Assets<Gltf>,
    ) -> Option<&'a Gltf> {
        models.get(match self {
            Self::Native(h) => h,
            Self::Converted(h) => &converted.get(h)?.0,
        })
    }
}

#[derive(Component)]
pub(super) enum PendingScene {
    Native(WorldAssetRoot),
    Converted(Model),
}

pub(super) fn scene(server: &AssetServer, path: String) -> PendingScene {
    if native_jpeg() {
        PendingScene::Native(WorldAssetRoot(
            server.load(GltfAssetLabel::Scene(0).from_asset(path)),
        ))
    } else {
        PendingScene::Converted(Model::load(server, path))
    }
}

pub(super) fn ready(
    mut commands: Commands,
    waiting: Query<(Entity, &PendingScene)>,
    converted: Res<Assets<Converted>>,
    models: Res<Assets<Gltf>>,
) {
    for (id, pending) in &waiting {
        let scene = match pending {
            PendingScene::Native(root) => &root.0,
            PendingScene::Converted(model) => {
                let Some(scene) = model
                    .get(&converted, &models)
                    .and_then(|m| m.scenes.first())
                else {
                    continue;
                };
                scene
            }
        };
        commands
            .entity(id)
            .remove::<PendingScene>()
            .insert(WorldAssetRoot(scene.clone()));
    }
}

pub(super) fn register(app: &mut App) {
    let Some(sampler) = app.world().get_resource::<DefaultGltfImageSampler>() else {
        return;
    };
    let loader = GltfLoader {
        supported_compressed_formats: CompressedImageFormats::NONE,
        custom_vertex_attributes: default(),
        default_sampler: sampler.get_internal(),
        default_convert_coordinates: default(),
        extensions: app.world().resource::<GltfExtensionHandlers>().0.clone(),
        default_skinned_mesh_bounds_policy: default(),
        default_mesh_compression: bevy::mesh::MeshCompressionArgs::none(),
    };
    app.init_asset::<Converted>();
    if !native_jpeg() {
        app.register_asset_loader(ModelLoader(loader))
            .register_asset_loader(JpegLoader);
    }
}

fn png(jpeg: &[u8]) -> io::Result<Vec<u8>> {
    // Pipe one MJPEG frame, with no file paths or shell interpolation.
    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-threads",
            "1",
            "-f",
            "mjpeg",
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-threads",
            "1",
            "-f",
            "image2pipe",
            "-c:v",
            "png",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let output = std::thread::scope(|scope| {
        scope.spawn(move || input.write_all(jpeg));
        child.wait_with_output()
    })?;
    if !output.status.success() || output.stdout.is_empty() {
        return Err(io::Error::other("JPEG decoding failed"));
    }
    Ok(output.stdout)
}

#[derive(TypePath)]
struct JpegLoader;
impl AssetLoader for JpegLoader {
    type Asset = Image;
    type Settings = ();
    type Error = io::Error;
    fn extensions(&self) -> &[&str] {
        &["jpg", "jpeg"]
    }
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> io::Result<Image> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Image::from_buffer(
            &png(&bytes)?,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            true,
            default(),
            default(),
        )
        .map_err(io::Error::other)
    }
}

#[derive(TypePath)]
struct ModelLoader(GltfLoader);
impl AssetLoader for ModelLoader {
    type Asset = Converted;
    type Settings = ();
    type Error = io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        ctx: &mut LoadContext<'_>,
    ) -> io::Result<Converted> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let mut glb = Glb::from_slice(&bytes).map_err(io::Error::other)?;
        let mut doc: json::Value = json::deserialize::from_slice(&glb.json)?;
        let animation = ctx
            .path()
            .path()
            .file_stem()
            .is_some_and(|s| s.to_string_lossy().contains("_anims_"));
        let mut untextured = animation;
        if let Some(bin) = glb.bin.as_mut() {
            for i in 0..doc["images"].as_array().map_or(0, Vec::len) {
                if untextured || doc["images"][i]["mimeType"] != "image/jpeg" {
                    continue;
                }
                let Some(index) = doc["images"][i]["bufferView"].as_u64() else {
                    continue;
                };
                let view = &mut doc["bufferViews"][index as usize];
                let offset = view["byteOffset"].as_u64().unwrap_or_default() as usize;
                let len = view["byteLength"].as_u64().unwrap_or_default() as usize;
                let jpeg = bin
                    .get(offset..offset.saturating_add(len))
                    .ok_or_else(|| io::Error::other("Invalid texture range"))?;
                let Ok(image) = png(jpeg) else {
                    untextured = true;
                    break;
                };
                let data = bin.to_mut();
                data.resize(data.len().next_multiple_of(4), 0);
                view["byteOffset"] = data.len().into();
                view["byteLength"] = image.len().into();
                data.extend(image);
                doc["buffers"][0]["byteLength"] = data.len().into();
                doc["images"][i]["mimeType"] = "image/png".into();
            }
        }
        // Animation-only bundles need no texture decoding. Without FFmpeg
        // keep the geometry and skeleton usable with plain materials.
        if untextured {
            for key in ["images", "textures", "materials"] {
                doc[key] = json::Value::Array(vec![]);
            }
            for mesh in doc["meshes"].as_array_mut().into_iter().flatten() {
                for primitive in mesh["primitives"].as_array_mut().into_iter().flatten() {
                    if let Some(obj) = primitive.as_object_mut() {
                        obj.remove("material");
                    }
                }
            }
        }
        glb.json = json::serialize::to_vec(&doc)?.into();
        let converted = glb.to_vec().map_err(io::Error::other)?;
        let model = GltfLoader::load_gltf(&self.0, &converted, ctx, &default())
            .await
            .map_err(io::Error::other)?;
        Ok(Converted(ctx.add_labeled_asset("Model", model)))
    }
}
