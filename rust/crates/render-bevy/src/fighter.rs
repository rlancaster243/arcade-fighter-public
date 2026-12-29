use super::*;
use assets_meshy::{FighterAssetEntry, facing_yaw_rad, meshy_asset_uri, sample_clip_time_secs};
use bevy::image::ImageLoaderSettings;
use render_api::{FighterRenderState, FighterSkinId};

#[derive(Component)]
pub(super) struct Fighter {
    pub(super) slot: u8,
    pub(super) id: String,
    skin: FighterSkinId,
    textures: Option<[Handle<Image>; 3]>,
    tint: Option<Color>,
}

impl Fighter {
    #[cfg(test)]
    pub(super) fn for_test(slot: u8) -> Self {
        Self {
            slot,
            id: String::new(),
            skin: FighterSkinId::Primary,
            textures: None,
            tint: None,
        }
    }

    fn state<'a>(&self, s: &'a RenderSnapshot) -> Option<&'a FighterRenderState> {
        s.fighters.iter().find(|f| f.slot == self.slot)
    }
}

/// Clip bundles still waiting to be bound to the rig.
#[derive(Component)]
pub(super) struct Bundles(pub(super) Vec<(String, Handle<Gltf>)>);

/// Every clip bundle of a fighter, kept for when its scene respawns.
#[derive(Component)]
pub(super) struct ClipBundles(Vec<(String, Handle<Gltf>)>);

/// Queues a fighter's clips again when its scene has respawned with a fresh, unbound player. That
/// happens whenever the body's GLB, which also holds clips, finishes loading a second time; without
/// this the fighter would stand in its bind pose for the rest of the match.
pub(super) fn rebind(
    mut commands: Commands,
    rigs: Query<(Entity, &ClipBundles, Option<&Bundles>)>,
    children: Query<&Children>,
    players: Query<Has<Playback>, With<AnimationPlayer>>,
) {
    for (entity, clips, waiting) in &rigs {
        // A new player needs all of the clips, including any the old one had already taken.
        if waiting.is_some_and(|w| w.0.len() == clips.0.len()) {
            continue;
        }
        let mut bound = children
            .iter_descendants(entity)
            .filter_map(|id| players.get(id).ok());
        if bound.next() == Some(false) {
            commands.entity(entity).insert(Bundles(clips.0.clone()));
        }
    }
}

fn textures(
    server: &AssetServer,
    root: &MeshyAssetRootResource,
    e: &FighterAssetEntry,
) -> Option<[Handle<Image>; 3]> {
    let t = e.p2_textures.as_ref()?;
    let uri = |path: &str| meshy_asset_uri(root.0.as_deref(), path);
    let srgb = |path: String| {
        server
            .load_builder()
            .with_settings(|s: &mut ImageLoaderSettings| {
                s.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
            })
            .load(path)
    };
    let linear = |path: String| {
        server
            .load_builder()
            .with_settings(|s: &mut ImageLoaderSettings| {
                s.is_srgb = false;
                s.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
            })
            .load(path)
    };
    Some([
        srgb(uri(&t.basecolor)?),
        linear(uri(&t.metallic_roughness)?),
        linear(uri(&t.normal)?),
    ])
}

pub(super) fn placement(f: &FighterRenderState, entry: Option<&FighterAssetEntry>) -> Transform {
    let yaw = entry.map_or(
        if f.facing_right { 1. } else { -1. } * std::f32::consts::FRAC_PI_2,
        |e| facing_yaw_rad(e, f.facing_right),
    );
    Transform::from_translation(
        Vec3::new(f.sim_x_raw as f32, -(f.sim_y_raw as f32), 0.0) / (256.0 * PIXELS_PER_METER)
            + Vec3::Y * entry.map_or(0., |e| e.feet_offset_y),
    )
    .with_rotation(Quat::from_rotation_y(yaw))
    .with_scale(Vec3::splat(entry.map_or(1., |e| e.scale)))
}

pub(super) fn sync(
    mut commands: Commands,
    latest: Res<LatestRenderSnapshot>,
    manifest: Res<MeshyManifestResource>,
    root: Res<MeshyAssetRootResource>,
    server: Option<Res<AssetServer>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fighters: Query<(Entity, &Fighter, &mut Transform)>,
) {
    let Some(s) = &latest.0 else { return };
    let mut occupied = [false; 2];
    for (entity, rig, mut transform) in &mut fighters {
        if let Some(f) = rig
            .state(s)
            .filter(|f| f.fighter_id == rig.id && f.skin == rig.skin)
        {
            *transform = placement(f, manifest.0.fighter(&rig.id));
            occupied[rig.slot as usize] = true;
        } else {
            commands.entity(entity).despawn();
        }
    }
    for f in &s.fighters {
        if f.slot > 1 || std::mem::replace(&mut occupied[f.slot as usize], true) {
            continue;
        }
        let entry = manifest.0.fighter(&f.fighter_id);
        let alt = f.skin == FighterSkinId::Alternate;
        let tint = entry
            .and_then(|e| e.alt_material_tint)
            .map(rgba)
            .filter(|_| alt);
        let mut rig = Fighter {
            slot: f.slot,
            id: f.fighter_id.clone(),
            skin: f.skin,
            textures: None,
            tint,
        };
        let mut entity = commands.spawn((placement(f, entry), Visibility::default()));
        let uri = |path: &str| meshy_asset_uri(root.0.as_deref(), path);
        if let (Some(server), Some(e), Some(path)) = (
            server.as_deref(),
            entry,
            entry.and_then(|e| uri(&e.glb_path)),
        ) {
            if alt {
                rig.textures = textures(server, &root, e);
            }
            let bundles: Vec<_> = e
                .anim_glb_paths
                .iter()
                .filter_map(|anim_path| {
                    let asset_uri = uri(anim_path)?;
                    let handle = if anim_path == &e.glb_path {
                        server
                            .load_builder()
                            .with_settings(meshy::primary_glb_settings)
                            .load(asset_uri)
                    } else {
                        server
                            .load_builder()
                            .with_settings(meshy::secondary_anim_glb_settings)
                            .load(asset_uri)
                    };
                    Some((anim_path.clone(), handle))
                })
                .collect();
            entity.insert((
                meshy::scene(server, path),
                ClipBundles(bundles.clone()),
                Bundles(bundles),
            ));
        } else {
            let color = tint
                .or_else(|| entry.map(|e| rgba(e.placeholder.color_rgba)))
                .unwrap_or(Color::WHITE);
            rig.tint = None;
            mannequin::spawn(
                &mut entity,
                &mut meshes,
                &mut materials,
                f.slot,
                entry.map_or(1.75, |e| e.model_height_m),
                color,
            );
        }
        entity.insert(rig);
    }
}

pub(super) struct Clip {
    source: String,
    pub(super) name: String,
    handle: Handle<AnimationClip>,
    pub(super) node: AnimationNodeIndex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LegChain {
    pub(super) up_leg: Entity,
    pub(super) leg: Entity,
    pub(super) foot: Entity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RigLegs {
    pub(super) left: LegChain,
    pub(super) right: LegChain,
}

#[derive(Component)]
pub(super) struct Playback {
    pub(super) slot: u8,
    pub(super) clips: Vec<Clip>,
    /// `(hips_entity, rest_up_coord, z_is_up)`: Meshy Hips are Y-up in local space;
    /// Tripo3D Mixamo Hips live under a rotated Root node so local +Z is world +Y.
    hips: Option<(Entity, f32, bool)>,
    pub(super) legs: Option<RigLegs>,
    pub(super) using_fallback: bool,
}

#[cfg(test)]
impl ClipBundles {
    pub(super) fn for_test() -> Self {
        Self(vec![("clips.glb".into(), Handle::default())])
    }
}

#[cfg(test)]
impl Playback {
    pub(super) fn for_test(
        slot: u8,
        clips: impl IntoIterator<Item = (&'static str, Handle<AnimationClip>, AnimationNodeIndex)>,
    ) -> Self {
        let clips = clips
            .into_iter()
            .map(|(name, handle, node)| Clip {
                source: String::new(),
                name: name.into(),
                handle,
                node,
            })
            .collect();
        Self {
            slot,
            clips,
            hips: None,
            legs: None,
            using_fallback: false,
        }
    }
}

#[derive(Component)]
pub(super) struct StripMotion {
    pub(super) slot: u8,
    pub(super) rest_y: f32,
    pub(super) strip_xz: bool,
    pub(super) jump_clip: bool,
    pub(super) z_up: bool,
}

pub(super) fn bind(
    mut commands: Commands,
    manifest: Res<MeshyManifestResource>,
    gltfs: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut rigs: Query<(Entity, &Fighter, &mut Bundles)>,
    children: Query<&Children>,
    bones: Query<(&Name, &Transform)>,
    mut players: Query<(Option<&mut Playback>, Option<&AnimationGraphHandle>), With<AnimationPlayer>>,
) {
    for (entity, rig, mut bundles) in &mut rigs {
        let Some(player) = children
            .iter_descendants(entity)
            .find(|id| players.contains(*id))
        else {
            continue;
        };
        let Some(entry) = manifest.0.fighter(&rig.id) else {
            continue;
        };
        // Bind each animation bundle as soon as it loads so fighters animate immediately
        // from anim_bundle1 (idle/walk/jump/light/heavy) instead of freezing in bind pose
        // while secondary bundles finish downloading.
        let mut ready = Vec::new();
        let mut pending = Vec::new();
        for item in bundles.0.drain(..) {
            if gltfs.contains(&item.1) {
                ready.push(item);
            } else {
                pending.push(item);
            }
        }
        bundles.0 = pending;
        if ready.is_empty() {
            continue;
        }

        let Ok((existing_playback, existing_graph)) = players.get_mut(player) else {
            continue;
        };

        if let (Some(mut playback), Some(graph_handle)) = (existing_playback, existing_graph) {
            if let Some(mut graph) = graphs.get_mut(&graph_handle.0) {
                let root = graph.root;
                for (path, handle) in &ready {
                    let Some(gltf) = gltfs.get(handle) else {
                        continue;
                    };
                    for (name, clip) in &gltf.named_animations {
                        let node = graph.add_clip(clip.clone(), 1., root);
                        playback.clips.push(Clip {
                            source: path.clone(),
                            name: name.to_string(),
                            handle: clip.clone(),
                            node,
                        });
                    }
                }
            }
        } else {
            // Capture the local bind pose before the animation graph writes to it.
            let hips = children.iter_descendants(entity).find_map(|id| {
                let (name, transform) = bones.get(id).ok()?;
                if name.as_str() != entry.root_motion.root_bone {
                    return None;
                }
                let z_up = transform.translation.z.abs() > transform.translation.y.abs();
                let rest_up = if z_up {
                    transform.translation.z
                } else {
                    transform.translation.y
                };
                Some((id, rest_up, z_up))
            });
            let mut left_up_leg = None;
            let mut left_leg = None;
            let mut left_foot = None;
            let mut right_up_leg = None;
            let mut right_leg = None;
            let mut right_foot = None;
            for id in children.iter_descendants(entity) {
                let Ok((name, _)) = bones.get(id) else {
                    continue;
                };
                let short = name
                    .as_str()
                    .strip_prefix("mixamorig:")
                    .unwrap_or(name.as_str());
                match short {
                    "LeftUpLeg" => left_up_leg = Some(id),
                    "LeftLeg" => left_leg = Some(id),
                    "LeftFoot" => left_foot = Some(id),
                    "RightUpLeg" => right_up_leg = Some(id),
                    "RightLeg" => right_leg = Some(id),
                    "RightFoot" => right_foot = Some(id),
                    _ => {}
                }
            }
            let legs = match (
                left_up_leg,
                left_leg,
                left_foot,
                right_up_leg,
                right_leg,
                right_foot,
            ) {
                (Some(lu), Some(ll), Some(lf), Some(ru), Some(rl), Some(rf)) => Some(RigLegs {
                    left: LegChain {
                        up_leg: lu,
                        leg: ll,
                        foot: lf,
                    },
                    right: LegChain {
                        up_leg: ru,
                        leg: rl,
                        foot: rf,
                    },
                }),
                _ => None,
            };
            let mut graph = AnimationGraph::new();
            let mut clips = Vec::new();
            for (path, handle) in &ready {
                let Some(gltf) = gltfs.get(handle) else {
                    continue;
                };
                for (name, clip) in &gltf.named_animations {
                    let node = graph.add_clip(clip.clone(), 1., graph.root);
                    clips.push(Clip {
                        source: path.clone(),
                        name: name.to_string(),
                        handle: clip.clone(),
                        node,
                    });
                }
            }
            commands.entity(player).insert((
                AnimationGraphHandle(graphs.add(graph)),
                Playback {
                    slot: rig.slot,
                    clips,
                    hips,
                    legs,
                    using_fallback: false,
                },
            ));
        }

        if bundles.0.is_empty() {
            commands.entity(entity).remove::<Bundles>();
        }
    }
}

pub(super) fn sample(
    mut commands: Commands,
    latest: Res<LatestRenderSnapshot>,
    manifest: Res<MeshyManifestResource>,
    clips: Res<Assets<AnimationClip>>,
    mut players: Query<(&mut Playback, &mut AnimationPlayer, Option<&motion::Motion>)>,
) {
    let Some(s) = &latest.0 else { return };
    for (mut playback, mut player, motion) in &mut players {
        let Some(f) = s.fighters.iter().find(|f| f.slot == playback.slot) else {
            continue;
        };
        let Some(mapping) = manifest
            .0
            .resolve_clip(&f.fighter_id, &f.pose_key, &f.pose_fallbacks)
        else {
            continue;
        };
        let playback = &mut *playback;
        let Some(clip) = playback
            .clips
            .iter()
            .filter(|c| c.name == mapping.clip_name)
            .max_by_key(|c| Some(&c.source) == mapping.source_glb.as_ref())
            .or_else(|| {
                // While secondary bundles (hit/special/ko) are still loading, fall back to a
                // loaded base pose (jump when airborne, otherwise idle) rather than bind pose.
                let fallback_name = if f.scene_y > 32 { "jump" } else { "idle" };
                playback.clips.iter().find(|c| c.name == fallback_name)
            })
        else {
            continue;
        };
        let Some(asset) = clips.get(&clip.handle) else {
            continue;
        };
        playback.using_fallback = clip.name != mapping.clip_name;
        // The timing tables describe the mapped clip, not a stand-in for one still loading.
        let synced = motion
            .filter(|_| clip.name == mapping.clip_name)
            .and_then(|m| {
                motion::calibrated_clip_fraction(&f.fighter_id, &clip.name, &f.motion, m.ticks)
            });
        let time = if let Some(fraction) = synced {
            fraction * asset.duration()
        } else {
            let tick = match motion {
                // A KO holds the authored final pose even as the round clock runs.
                _ if f.pose_key == "ko_0" => 0,
                Some(m) if f.motion.phase.is_final() => m.ticks as i32,
                _ => f.pose_tick,
            };
            sample_clip_time_secs(tick, mapping, asset.duration())
        };
        if !player.is_playing_animation(clip.node) {
            player.stop_all();
            if let Some((hips, rest_y, z_up)) = playback.hips {
                let strip_xz = mapping.strip_hips_xz
                    && manifest
                        .0
                        .fighter(&f.fighter_id)
                        .is_some_and(|e| e.root_motion.strip_hips_xz);
                commands.entity(hips).insert(StripMotion {
                    slot: playback.slot,
                    rest_y,
                    strip_xz,
                    jump_clip: clip.name == "Regular_Jump" || clip.name == "jump",
                    z_up,
                });
            }
        }
        player.play(clip.node).pause().set_seek_time(time);
    }
}

pub(super) fn strip_motion(
    latest: Res<LatestRenderSnapshot>,
    mut hips: Query<(&StripMotion, &mut Transform)>,
) {
    let Some(s) = &latest.0 else { return };
    for (motion, mut t) in &mut hips {
        if motion.strip_xz {
            if motion.z_up {
                t.translation.x = 0.;
                t.translation.y = 0.;
            } else {
                t.translation.x = 0.;
                t.translation.z = 0.;
            }
        }
        let Some(f) = s.fighters.iter().find(|f| f.slot == motion.slot) else {
            continue;
        };
        // Placement already supplies elevation. Landing can reuse the jump clip's tail.
        if f.scene_y > 32 || (motion.jump_clip && !f.pose_key.starts_with("land")) {
            if motion.z_up {
                t.translation.z = motion.rest_y;
            } else {
                t.translation.y = motion.rest_y;
            }
        }
    }
}

/// Peak emissive strength of a hit flash. The flash is modulated by the
/// fighter's own base-color texture (see [`apply_hit_flash`]), so this is the
/// extra brightness on fully lit texels; dark texels receive proportionally
/// less. The old flat `5.0` white emissive clipped the whole fighter to a
/// solid white silhouette.
pub(super) const HIT_FLASH_EMISSIVE: f32 = 0.8;

/// Peak flat white emissive used only when a fighter part has no base-color
/// texture to modulate the flash (e.g. greybox mannequins).
pub(super) const HIT_FLASH_EMISSIVE_UNTEXTURED: f32 = 0.25;

/// Applies a hit-flash blend (`0.0..=1.0`) to a fighter material.
///
/// With a base-color texture the flash reuses it as the emissive map, so the
/// added light follows the fighter's own colors and shading detail instead of
/// flooding every texel with the same white. Without one it falls back to a
/// small flat tint. `base`/`base_emissive_texture` are the authored values.
pub(super) fn apply_hit_flash(
    mat: &mut StandardMaterial,
    base: LinearRgba,
    base_emissive_texture: Option<&Handle<Image>>,
    flash: f32,
) {
    let flash = flash.clamp(0., 1.);
    if flash <= 0. {
        mat.emissive = base;
        mat.emissive_texture = base_emissive_texture.cloned();
        return;
    }
    if let Some(texture) = mat.base_color_texture.clone() {
        mat.emissive_texture = Some(texture);
        mat.emissive = base + LinearRgba::rgb(HIT_FLASH_EMISSIVE, HIT_FLASH_EMISSIVE, HIT_FLASH_EMISSIVE) * flash;
    } else {
        mat.emissive_texture = base_emissive_texture.cloned();
        let k = HIT_FLASH_EMISSIVE_UNTEXTURED * flash;
        mat.emissive = base + LinearRgba::rgb(k, k, k);
    }
}

#[derive(Component)]
pub(super) struct InstanceMaterial {
    base: Color,
    emissive: LinearRgba,
    emissive_texture: Option<Handle<Image>>,
    swapped: bool,
    flash: f32,
}

pub(super) fn materials(
    mut commands: Commands,
    latest: Res<LatestRenderSnapshot>,
    rigs: Query<(Entity, &Fighter)>,
    children: Query<&Children>,
    mut parts: Query<(
        &mut MeshMaterial3d<StandardMaterial>,
        Option<&mut InstanceMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    images: Option<Res<Assets<Image>>>,
) {
    let Some(s) = &latest.0 else { return };
    for (root, rig) in &rigs {
        let Some(f) = rig.state(s) else { continue };
        let flash = f.hit_flash_blend.clamp(0., 1.);
        let textures = rig.textures.as_ref().filter(|set| {
            images
                .as_ref()
                .is_some_and(|images| set.iter().all(|h| images.contains(h)))
        });
        for id in children.iter_descendants(root) {
            let Ok((mut handle, instance)) = parts.get_mut(id) else {
                continue;
            };
            // glTF primitives can share a material across both fighters.
            let mut initial;
            let state = if let Some(instance) = instance {
                instance.into_inner()
            } else {
                let Some(source) = materials.get(&handle.0).cloned() else {
                    continue;
                };
                initial = InstanceMaterial {
                    base: source.base_color,
                    emissive: source.emissive,
                    emissive_texture: source.emissive_texture.clone(),
                    swapped: false,
                    flash: -1.,
                };
                handle.0 = materials.add(source);
                &mut initial
            };
            if state.flash == flash && state.swapped == textures.is_some() {
                continue;
            }
            let Some(mut mat) = materials.get_mut(&handle.0) else {
                continue;
            };
            if let Some([base, mr, normal]) = textures {
                mat.base_color = state.base;
                mat.base_color_texture = Some(base.clone());
                mat.metallic_roughness_texture = Some(mr.clone());
                mat.normal_map_texture = Some(normal.clone());
                state.swapped = true;
            } else if let Some(tint) = rig.tint {
                mat.base_color = tint;
            }
            apply_hit_flash(
                &mut mat,
                state.emissive,
                state.emissive_texture.as_ref(),
                flash,
            );
            let first = state.flash < 0.;
            state.flash = flash;
            if first {
                commands.entity(id).insert(InstanceMaterial { emissive_texture: state.emissive_texture.clone(), ..*state });
            }
        }
    }
}

use bevy::asset::{LoadState, RecursiveDependencyLoadState};

struct PreloadedEntry {
    _scene: WorldAssetRoot,
    _clips: Vec<Handle<Gltf>>,
    _textures: Option<[Handle<Image>; 3]>,
}

#[derive(Resource, Default)]
pub(crate) struct PreloadedFighterAssets {
    entries: std::collections::HashMap<(String, FighterSkinId), PreloadedEntry>,
}

#[derive(Resource, Default)]
pub(crate) struct LastRetryNonce(pub(crate) u64);

pub(crate) fn preload(
    mut commands: Commands,
    server: Res<AssetServer>,
    root: Res<MeshyAssetRootResource>,
    manifest: Res<MeshyManifestResource>,
    req: Res<FighterPreloadRequest>,
    retry: Res<FighterLoadRetry>,
    mut last_retry: ResMut<LastRetryNonce>,
    mut cache: ResMut<PreloadedFighterAssets>,
    existing: Query<Entity, With<Fighter>>,
) {
    let retrying = retry.0 != last_retry.0;
    if retrying {
        last_retry.0 = retry.0;
        cache.entries.clear();
        for e in &existing {
            commands.entity(e).despawn();
        }
    }
    cache.entries.retain(|k, _| req.targets.contains(k));
    if root.0.is_some() {
        let mut reloaded = std::collections::HashSet::new();
        for (id, skin) in &req.targets {
            let key = (id.clone(), *skin);
            if cache.entries.contains_key(&key) {
                continue;
            }
            let Some(entry) = manifest.0.fighter(id) else {
                continue;
            };
            let Some(scene_uri) = meshy_asset_uri(root.0.as_deref(), &entry.glb_path) else {
                continue;
            };
            if retrying {
                if reloaded.insert(scene_uri.clone()) {
                    server.reload(scene_uri.clone());
                }
                for anim_path in &entry.anim_glb_paths {
                    let Some(uri) = meshy_asset_uri(root.0.as_deref(), anim_path) else {
                        continue;
                    };
                    if reloaded.insert(uri.clone()) {
                        server.reload(uri);
                    }
                }
                if *skin == FighterSkinId::Alternate {
                    if let Some(t) = entry.p2_textures.as_ref() {
                        for tex_path in [&t.basecolor, &t.metallic_roughness, &t.normal] {
                            let Some(uri) = meshy_asset_uri(root.0.as_deref(), tex_path) else {
                                continue;
                            };
                            if reloaded.insert(uri.clone()) {
                                server.reload(uri);
                            }
                        }
                    }
                }
            }
            let _scene = meshy::scene(&server, scene_uri);
            let _clips = entry
                .anim_glb_paths
                .iter()
                .filter_map(|p| {
                    let uri = meshy_asset_uri(root.0.as_deref(), p)?;
                    let handle = if p == &entry.glb_path {
                        server
                            .load_builder()
                            .with_settings(meshy::primary_glb_settings)
                            .load(uri)
                    } else {
                        server
                            .load_builder()
                            .with_settings(meshy::secondary_anim_glb_settings)
                            .load(uri)
                    };
                    Some(handle)
                })
                .collect();
            let _textures = if *skin == FighterSkinId::Alternate {
                textures(&server, &root, entry)
            } else {
                None
            };
            cache.entries.insert(
                key,
                PreloadedEntry {
                    _scene,
                    _clips,
                    _textures,
                },
            );
        }
    }
}

pub(crate) fn readiness(
    server: Option<Res<AssetServer>>,
    snap: Res<LatestRenderSnapshot>,
    root: Res<MeshyAssetRootResource>,
    manifest: Res<MeshyManifestResource>,
    fighters: Query<(
        &Fighter,
        Option<&WorldAssetRoot>,
        Option<&ClipBundles>,
        Option<&Bundles>,
    )>,
    mut out: ResMut<FighterReadiness>,
) {
    if snap.0.as_ref().is_none_or(|s| s.fighters.is_empty()) {
        out.phase = FighterReadinessPhase::Idle;
        out.loaded_assets = 0;
        out.total_assets = 0;
        out.failure_reason = None;
        return;
    }
    if root.0.is_none() || server.is_none() {
        out.phase = FighterReadinessPhase::Ready;
        out.loaded_assets = 0;
        out.total_assets = 0;
        out.failure_reason = None;
        return;
    }
    let server = server.unwrap();
    let snap = snap.0.as_ref().unwrap();
    let prev_loaded = out.loaded_assets;
    let prev_phase = out.phase;

    let mut total: usize = 0;
    let mut loaded: usize = 0;
    let mut all_bound = true;
    let mut failed = false;
    let mut failure_reason: Option<String> = None;

    for f in &snap.fighters {
        if manifest.0.fighter(&f.fighter_id).is_none() {
            continue;
        }
        let found = fighters
            .iter()
            .find(|(e, _, _, _)| e.slot == f.slot && e.id == f.fighter_id && e.skin == f.skin);
        let Some((e, scene_root, clip_bundles, bundles)) = found else {
            total += 1;
            all_bound = false;
            continue;
        };

        if let Some(r) = scene_root {
            total += 1;
            match server.get_recursive_dependency_load_state(&r.0) {
                Some(RecursiveDependencyLoadState::Loaded) => loaded += 1,
                Some(RecursiveDependencyLoadState::Failed(err)) => {
                    failed = true;
                    if failure_reason.is_none() {
                        failure_reason = Some(format!("{err}"));
                    }
                }
                _ => {}
            }
        }
        if let Some(clips) = clip_bundles {
            for h in &clips.0 {
                total += 1;
                match server.get_load_state(h.1.id()) {
                    Some(LoadState::Loaded) => loaded += 1,
                    Some(LoadState::Failed(err)) => {
                        failed = true;
                        if failure_reason.is_none() {
                            failure_reason = Some(format!("{err}"));
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(tex) = &e.textures {
            for h in tex {
                total += 1;
                match server.get_load_state(h.id()) {
                    Some(LoadState::Loaded) => loaded += 1,
                    Some(LoadState::Failed(err)) => {
                        failed = true;
                        if failure_reason.is_none() {
                            failure_reason = Some(format!("{err}"));
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(b) = bundles {
            if !b.0.is_empty() {
                all_bound = false;
            }
        }
    }

    let next_phase = if failed {
        FighterReadinessPhase::Failed
    } else if all_bound && loaded >= total {
        FighterReadinessPhase::Ready
    } else {
        FighterReadinessPhase::Loading
    };

    out.phase = next_phase;
    out.loaded_assets = loaded;
    out.total_assets = total;
    out.failure_reason = if failed { failure_reason } else { None };
    if loaded > prev_loaded
        || (next_phase == FighterReadinessPhase::Ready && prev_phase != FighterReadinessPhase::Ready)
    {
        out.progress_counter = out.progress_counter.wrapping_add(1);
    }
}
