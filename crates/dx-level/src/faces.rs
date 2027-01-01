//! Turning the BSP's faces into things to draw: each node is one convex face; faces sharing a picture and a way of being
//! drawn go into one batch. On the way ladders, floors and walls are noted for climbing, footsteps and ricochets.

use super::*;
use crate::zones::Zones;

type BatchKey = (Option<usize>, SurfaceClass, bool, [i32; 2], Option<[i32; 4]>, bool, bool, u8);

/// What the faces are read against.
pub(crate) struct FaceCx<'a> {
    pub pkg: &'a Package,
    pub model: &'a objects::Model,
    pub zones: &'a Zones,
    pub tjunctions: tjunc::TJunctions<'a>,
    pub emit_on: bool,
}

/// What comes of them.
pub(crate) struct Faces {
    pub stats: LevelStats,
    pub textures: Vec<TextureImage>,
    /// Material object ref -> (texture index, masked).
    pub tex_cache: HashMap<i32, Option<(usize, bool)>>,
    pub detail_paths: Vec<(usize, String, f32)>,
    /// The game's texel size of each level texture (UVs use it; an HD texture has more pixels).
    pub logical: HashMap<usize, (f32, f32)>,
    batch_index: HashMap<BatchKey, usize>,
    pub batches: Vec<Batch>,
    pub bmin: [f32; 3],
    pub bmax: [f32; 3],
    pub zone_sky: Vec<bool>,
    pub sky_area: f32,
    pub ladders: Vec<LadderFace>,
    ladder_mat: HashMap<i32, bool>,
    pub floors: Vec<FloorFace>,
    pub walls: Vec<WallFace>,
    pub floor_groups: Vec<String>,
    floor_mat: HashMap<i32, u16>,
    /// The surfaces drawn lit outside the sky room: the atlas patches that dynamic lights can reach (lmlights.rs).
    pub lit_surfs: std::collections::HashSet<usize>,
    /// Emissive Surfaces: the faces that glow (emissive.rs), and each glowing texture's average colour.
    pub glow_faces: Vec<emissive::GlowFace>,
    glow_color: HashMap<usize, Option<[f32; 3]>>,
    /// Lit Windows.
    pub lit_windows: windows::Lit,
    panes: HashMap<usize, Option<windows::Pane>>,
    windows_on: bool,
}

impl Faces {
    pub fn new(model: &objects::Model) -> Faces {
        Faces {
            stats: LevelStats { nodes: model.nodes.len(), ..Default::default() },
            textures: Vec::new(),
            tex_cache: HashMap::new(),
            detail_paths: Vec::new(),
            logical: HashMap::new(),
            batch_index: HashMap::new(),
            batches: Vec::new(),
            bmin: [f32::MAX; 3],
            bmax: [f32::MIN; 3],
            zone_sky: vec![false; model.zone_actors.len().max(1)],
            sky_area: 0.0,
            ladders: Vec::new(),
            ladder_mat: HashMap::new(),
            floors: Vec::new(),
            walls: Vec::new(),
            floor_groups: Vec::new(),
            floor_mat: HashMap::new(),
            lit_surfs: std::collections::HashSet::new(),
            glow_faces: Vec::new(),
            glow_color: HashMap::new(),
            lit_windows: Default::default(),
            panes: HashMap::new(),
            windows_on: windows::on(),
        }
    }

    /// One node's face.
    pub fn add(&mut self, cx: &FaceCx, lib: &mut TexLib, baked: &lighting::Baked, node: &objects::BspNode) {
        if node.num_vertices < 3 {
            return;
        }
        let Some(surf) = cx.model.surfaces.get(node.surf as usize) else { return };
        self.note_ladder(cx, node, surf);
        self.note_floor(cx, node, surf);
        let pkg = cx.pkg;
        // Zone portals are normally invisible, but water surfaces sit on zone borders and carry the
        // portal bit as well as the translucent bit, so keep portal faces that are translucent.
        // Some maps' water sheets are portals without PF_Translucent (Battery Park): drawn solid. A portal face
        // with a WetTexture / water material is water either way.
        let water_mat = surf.poly_flags & pf::PORTAL != 0 && surf.material != 0 && pkg.object_path(surf.material).to_ascii_lowercase().contains("water");
        let water_portal = surf.poly_flags & pf::PORTAL != 0 && (surf.poly_flags & pf::TRANSLUCENT != 0 || water_mat);
        if surf.poly_flags & pf::INVISIBLE != 0 || (surf.poly_flags & pf::PORTAL != 0 && !water_portal) {
            self.stats.skipped_invisible += 1;
            return;
        }
        if surf.poly_flags & pf::FAKE_BACKDROP != 0 {
            self.note_sky(cx, node);
        }
        if surf.poly_flags & pf::FAKE_BACKDROP != 0 && std::env::var("DXL_SHOW_BACKDROP").is_err() {
            self.stats.skipped_backdrop += 1;
            return;
        }
        let is_sky = in_sky_room(cx, node);
        if !is_sky && surf.poly_flags & 0x0040_0000 == 0 {
            self.lit_surfs.insert(node.surf as usize);
        }

        let (tex_idx, tex_masked) = self.texture(cx, lib, node, surf);
        let (class, water_opaque) = self.class_of(node, surf, tex_idx, tex_masked);
        self.note_glow(cx, node, surf, tex_idx, class, is_sky);
        self.draw(cx, baked, node, surf, tex_idx, class, water_opaque, is_sky);
    }

    /// Detail textures: loaded beside the level's own; each surface texture knows its detail's index and how many of
    /// its own widths one detail tile spans (the detail repeats every its own USize texels of the surface).
    pub fn load_details(&mut self, lib: &mut TexLib) -> Vec<Option<(usize, f32)>> {
        let Faces { textures, detail_paths, .. } = self;
        let mut texture_detail: Vec<Option<(usize, f32)>> = Vec::new();
        {
            let mut loaded: HashMap<String, Option<(usize, f32)>> = HashMap::new();
            for (idx, d, base_w) in std::mem::take(detail_paths) {
                let got = *loaded.entry(d.to_ascii_lowercase()).or_insert_with(|| {
                    let (t, mips) = lib.load_gpu(&d, false)?;
                    let di = textures.len();
                    let (dw, _) = TexLib::logical_size(&t);
                    textures.push(TextureImage { name: d.clone(), width: t.width(), height: t.height(), mips: mips.mips, bc1: mips.bc1, bc3: mips.bc3 });
                    Some((di, dw as f32))
                });
                if let Some((di, dw)) = got {
                    if texture_detail.len() <= idx {
                        texture_detail.resize(idx + 1, None);
                    }
                    texture_detail[idx] = Some((di, base_w / dw.max(1.0)));
                }
            }
        }
        if std::env::var_os("DXL_DETAILLOG").is_some() {
            eprintln!("DETAIL {} surface textures with a detail texture", texture_detail.iter().flatten().count());
        }
        texture_detail
    }

    fn note_ladder(&mut self, cx: &FaceCx, node: &objects::BspNode, surf: &objects::BspSurface) {
        let (pkg, model) = (cx.pkg, cx.model);
        let Faces { ladders, ladder_mat, .. } = self;
        // Ladders: any face whose texture sits in a group called "Ladder" (CoreTexMetal.Ladder.ladder_a ...).
        let is_ladder = *ladder_mat.entry(surf.material).or_insert_with(|| {
            surf.material != 0 && pkg.object_path(surf.material).split('.').rev().nth(1).is_some_and(|g| g.eq_ignore_ascii_case("Ladder"))
        });
        if is_ladder {
            let pts: Vec<[f64; 3]> = (0..node.num_vertices as usize)
                .filter_map(|k| model.vertices.get(node.vert_pool as usize + k).and_then(|v| model.points.get(v.vertex as usize)))
                .map(|q| [q[0] as f64, q[1] as f64, q[2] as f64])
                .collect();
            let n = [node.plane[0] as f64, node.plane[1] as f64, node.plane[2] as f64];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
            if pts.len() >= 3 && (n[2] / l).abs() < 0.7 {
                let n = [n[0] / l, n[1] / l, n[2] / l];
                let dist = pts[0][0] * n[0] + pts[0][1] * n[1] + pts[0][2] * n[2];
                ladders.push(LadderFace { normal: n, dist, points: pts });
            }
        }
    }

    fn note_floor(&mut self, cx: &FaceCx, node: &objects::BspNode, surf: &objects::BspSurface) {
        let (pkg, model) = (cx.pkg, cx.model);
        let Faces { floors, walls, floor_groups, floor_mat, .. } = self;
        // Floors (for footstep sounds): solid faces pointing up, tagged with their texture's group.
        {
            let n = [node.plane[0] as f64, node.plane[1] as f64, node.plane[2] as f64];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
            if n[2] / l <= 0.5 && surf.poly_flags & (pf::NOT_SOLID | pf::PORTAL) == 0 && surf.material != 0 {
                let pts: Vec<[f64; 3]> = (0..node.num_vertices as usize)
                    .filter_map(|k| model.vertices.get(node.vert_pool as usize + k).and_then(|v| model.points.get(v.vertex as usize)))
                    .map(|q| [q[0] as f64, q[1] as f64, q[2] as f64])
                    .collect();
                if pts.len() >= 3 {
                    let group = *floor_mat.entry(surf.material).or_insert_with(|| {
                        let g = pkg.object_path(surf.material).split('.').rev().nth(1).unwrap_or("").to_string();
                        match floor_groups.iter().position(|x| *x == g) {
                            Some(i) => i as u16,
                            None => {
                                floor_groups.push(g);
                                (floor_groups.len() - 1) as u16
                            }
                        }
                    });
                    let nn = [n[0] / l, n[1] / l, n[2] / l];
                    let dist = pts[0][0] * nn[0] + pts[0][1] * nn[1] + pts[0][2] * nn[2];
                    let mut min = [f64::MAX; 3];
                    let mut max = [f64::MIN; 3];
                    for p in &pts {
                        for a in 0..3 {
                            min[a] = min[a].min(p[a]);
                            max[a] = max[a].max(p[a]);
                        }
                    }
                    walls.push(WallFace { normal: nn, dist, group, min, max });
                }
            }
            if n[2] / l > 0.5 && surf.poly_flags & (pf::NOT_SOLID | pf::PORTAL) == 0 {
                let pts: Vec<[f64; 3]> = (0..node.num_vertices as usize)
                    .filter_map(|k| model.vertices.get(node.vert_pool as usize + k).and_then(|v| model.points.get(v.vertex as usize)))
                    .map(|q| [q[0] as f64, q[1] as f64, q[2] as f64])
                    .collect();
                if pts.len() >= 3 {
                    let group = *floor_mat.entry(surf.material).or_insert_with(|| {
                        let g = if surf.material == 0 { String::new() } else { pkg.object_path(surf.material).split('.').rev().nth(1).unwrap_or("").to_string() };
                        match floor_groups.iter().position(|x| *x == g) {
                            Some(i) => i as u16,
                            None => {
                                floor_groups.push(g);
                                (floor_groups.len() - 1) as u16
                            }
                        }
                    });
                    let nn = [n[0] / l, n[1] / l, n[2] / l];
                    let dist = pts[0][0] * nn[0] + pts[0][1] * nn[1] + pts[0][2] * nn[2];
                    let min = [pts.iter().map(|p| p[0]).fold(f64::MAX, f64::min), pts.iter().map(|p| p[1]).fold(f64::MAX, f64::min)];
                    let max = [pts.iter().map(|p| p[0]).fold(f64::MIN, f64::max), pts.iter().map(|p| p[1]).fold(f64::MIN, f64::max)];
                    floors.push(FloorFace { normal: nn, dist, points: pts, group, min, max });
                }
            }
        }
    }

    /// How much sky the map shows (fan area of the face): a whole sky overhead outdoors, a few window panes indoors.
    fn note_sky(&mut self, cx: &FaceCx, node: &objects::BspNode) {
        let model = cx.model;
        let (sky_area, zone_sky, sky_zones) = (&mut self.sky_area, &mut self.zone_sky, &cx.zones.sky_zones);
        let pts: Vec<glam::Vec3> = (0..node.num_vertices as usize)
            .filter_map(|k| model.vertices.get(node.vert_pool as usize + k).and_then(|v| model.points.get(v.vertex as usize)))
            .map(|q| glam::Vec3::new(q[0], q[1], q[2]))
            .collect();
        for k in 1..pts.len().saturating_sub(1) {
            *sky_area += 0.5 * (pts[k] - pts[0]).cross(pts[k + 1] - pts[0]).length();
        }
        for z in node.zone {
            if z > 0 && !sky_zones.contains(&(z as usize)) {
                if let Some(f) = zone_sky.get_mut(z as usize) {
                    *f = true;
                }
            }
        }
    }

    /// The face's picture (index, masked), loaded the first time a material is met.
    fn texture(&mut self, cx: &FaceCx, lib: &mut TexLib, node: &objects::BspNode, surf: &objects::BspSurface) -> (Option<usize>, bool) {
        let pkg = cx.pkg;
        let Faces { textures, tex_cache, detail_paths, logical, stats, .. } = self;
        let cached = *tex_cache
            .entry(surf.material)
            .or_insert_with(|| {
                let path = pkg.object_path(surf.material);
                let Some((t, mips)) = lib.load_gpu(&path, surf.poly_flags & pf::MASKED != 0) else {
                    // Procedural textures (water, fire, wet) have no pixel data in the package: the original
                    // engine animates them at runtime. A WetTexture (the water surfaces) is its SourceTexture
                    // rippled; the viewer's water shader does the rippling, so take the source picture.
                    if let Some(img) = lib.load_wet(&path) {
                        let idx = textures.len();
                        textures.push(img);
                        return Some((idx, false));
                    }
                    if let Some(img) = lib.load_scripted(&path) {
                        let idx = textures.len();
                        textures.push(img);
                        return Some((idx, false));
                    }
                    // A FireTexture on the BSP (the training's hologram tubes, BobPage.BP_FX_03): a warmed-up frame
                    // stands in, and dxview animates it by name (as on meshes).
                    if let Some(mut f) = lib.load_fire(&path) {
                        for _ in 0..40 {
                            f.step();
                        }
                        let mut data = Vec::new();
                        f.rgba(&mut data);
                        let idx = textures.len();
                        textures.push(TextureImage { name: path.clone(), width: f.width as u32, height: f.height as u32, mips: vec![data], bc1: false, bc3: false });
                        return Some((idx, false));
                    }
                    if path.to_ascii_lowercase().contains("water") {
                        let idx = textures.len();
                        textures.push(synth_water(&path));
                        return Some((idx, false));
                    }
                    return None;
                };
                let idx = textures.len();
                let (lw, lh) = TexLib::logical_size(&t);
                logical.insert(idx, (lw as f32, lh as f32));
                if let Some(d) = lib.detail_of(&t, &path) {
                    detail_paths.push((idx, d, lw as f32));
                }
                textures.push(TextureImage { name: path.clone(), width: t.width(), height: t.height(), mips: mips.mips, bc1: mips.bc1, bc3: mips.bc3 });
                Some((idx, t.masked))
            });
        // A PF_Masked face on a texture first loaded for an unmasked one (or not flagged bMasked): load it again
        // masked, in place, so its holes show (chain-link vent grates drew solid).
        let cached = match cached {
            Some((i, false)) if surf.poly_flags & pf::MASKED != 0 => {
                let path = pkg.object_path(surf.material);
                match lib.load_gpu(&path, true) {
                    Some((_, mips)) if mips.width == textures[i].width && mips.height == textures[i].height => {
                        textures[i] = TextureImage { name: path, width: mips.width, height: mips.height, mips: mips.mips, bc1: mips.bc1, bc3: mips.bc3 };
                        tex_cache.insert(surf.material, Some((i, true)));
                        Some((i, true))
                    }
                    _ => cached,
                }
            }
            c => c,
        };
        match cached {
            Some((i, m)) => (Some(i), m),
            None => {
                stats.missing_textures += 1;
                stats.missing_names.insert(pkg.object_path(surf.material));
                if std::env::var_os("DXL_MISSINGLOG").is_some() {
                    eprintln!("MISSING texture {} (surface {}, flags {:#x})", pkg.object_path(surf.material), node.surf, surf.poly_flags);
                }
                (None, false)
            }
        }
    }

    /// How the face is drawn, and whether it's water that was solid in the original.
    fn class_of(&self, node: &objects::BspNode, surf: &objects::BspSurface, tex_idx: Option<usize>, tex_masked: bool) -> (SurfaceClass, bool) {
        let textures = &self.textures;
        // Water sheets lie flat: a water-textured wall (the intro's clone tank is a cylinder of translucent
        // bluewater_a) is an ordinary translucent face, not a water surface to swell and reflect.
        let flat = {
            let n = [node.plane[0] as f64, node.plane[1] as f64, node.plane[2] as f64];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
            (n[2] / l).abs() > 0.7
        };
        let is_water = flat && tex_idx.map(|i| textures[i].name.to_ascii_lowercase().contains("water")).unwrap_or(false);
        let water_opaque = is_water && surf.poly_flags & pf::PORTAL != 0 && surf.poly_flags & pf::TRANSLUCENT == 0;
        let class = if is_water && (surf.poly_flags & pf::TRANSLUCENT != 0 || water_opaque) {
            SurfaceClass::Water
        } else if surf.poly_flags & (pf::TRANSLUCENT | pf::MODULATED) != 0 {
            SurfaceClass::Translucent
        } else if surf.poly_flags & pf::MASKED != 0 || tex_masked {
            SurfaceClass::Masked
        } else {
            SurfaceClass::Opaque
        };
        (class, water_opaque)
    }

    #[allow(clippy::too_many_arguments)]
    fn note_glow(&mut self, cx: &FaceCx, node: &objects::BspNode, surf: &objects::BspSurface, tex_idx: Option<usize>, class: SurfaceClass, is_sky: bool) {
        let (model, emit_on) = (cx.model, cx.emit_on);
        let Faces { textures, glow_faces, glow_color, .. } = self;
        // A glowing face (drawn full bright, or a texture named as glowing), solid or masked, not in the sky room.
        if emit_on && !is_sky && matches!(class, SurfaceClass::Opaque | SurfaceClass::Masked) {
            if let Some(ti) = tex_idx {
                let unlit = surf.poly_flags & pf::UNLIT != 0;
                if emissive::glows(&textures[ti].name, unlit) {
                    let col = *glow_color.entry(ti).or_insert_with(|| emissive::average_color(&textures[ti]));
                    let points: Vec<[f32; 3]> = (0..node.num_vertices as usize)
                        .filter_map(|k| model.vertices.get(node.vert_pool as usize + k).and_then(|v| model.points.get(v.vertex as usize)).copied())
                        .collect();
                    // The surface's own normal (a node's plane can face the other way for a poly sharing it).
                    let nv = model.vectors.get(surf.v_normal as usize).copied().unwrap_or([node.plane[0], node.plane[1], node.plane[2]]);
                    let l = (nv[0].powi(2) + nv[1].powi(2) + nv[2].powi(2)).sqrt().max(1e-9);
                    if let (Some(color), true) = (col, points.len() >= 3) {
                        glow_faces.push(emissive::GlowFace {
                            surf: node.surf as usize,
                            points,
                            normal: [nv[0] / l, nv[1] / l, nv[2] / l],
                            color,
                            two_sided: surf.poly_flags & pf::TWO_SIDED != 0,
                        });
                    }
                }
            }
        }
    }

    /// Puts the face into its batch: corners, picture and lightmap coordinates, triangles.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        cx: &FaceCx,
        baked: &lighting::Baked,
        node: &objects::BspNode,
        surf: &objects::BspSurface,
        tex_idx: Option<usize>,
        class: SurfaceClass,
        water_opaque: bool,
        is_sky: bool,
    ) {
        let (model, tjunctions) = (cx.model, &cx.tjunctions);
        let (zone_pan, sky_zones, sky_room_list) = (&cx.zones.pan, &cx.zones.sky_zones, &cx.zones.sky_rooms);
        let room_of_zone = |z: usize| cx.zones.room_of(z);
        let pane = match tex_idx {
            Some(i) if self.windows_on && !is_sky => *self.panes.entry(i).or_insert_with(|| windows::pane(&self.textures[i].name)),
            _ => None,
        };
        let Faces { textures, logical, batches, batch_index, bmin, bmax, stats, lit_windows, .. } = self;
        let (tw, th) = tex_idx
            .map(|i| logical.get(&i).copied().unwrap_or((textures[i].width as f32, textures[i].height as f32)))
            .unwrap_or((256.0, 256.0));
        // Auto-panning (e.g. drifting clouds): Unreal pans 64 texels per second times the zone's speed.
        let zone_speed = zone_pan.get(node.zone[1].max(0) as usize).copied().unwrap_or([1.0, 1.0]);
        let uv_scroll = [
            if surf.poly_flags & 0x200 != 0 { -64.0 * zone_speed[0] / tw } else { 0.0 },
            if surf.poly_flags & 0x400 != 0 { -64.0 * zone_speed[1] / th } else { 0.0 },
        ];
        let scroll_key = [(uv_scroll[0] * 10000.0) as i32, (uv_scroll[1] * 10000.0) as i32];
        let mirror = (surf.poly_flags & 0x0800_0000 != 0 && !is_sky).then(|| {
            let v = [node.plane[0], node.plane[2], node.plane[1]];
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
            [v[0] / l, v[1] / l, v[2] / l, node.plane[3] / l * METERS_PER_UNIT]
        });
        let mirror_key = mirror.map(|m| [(m[0] * 1000.0) as i32, (m[1] * 1000.0) as i32, (m[2] * 1000.0) as i32, (m[3] * 100.0) as i32]);
        let one_sided = matches!(class, SurfaceClass::Translucent | SurfaceClass::Modulated) && surf.poly_flags & 0x100 == 0;
        let sky_room = if is_sky && sky_room_list.len() > 1 {
            let zi = |v: i32| (v > 0).then_some(v as usize).filter(|z| sky_zones.contains(z));
            zi(node.zone[1]).or(zi(node.zone[0])).map_or(0, room_of_zone)
        } else {
            0
        };
        let bi = *batch_index.entry((tex_idx, class, is_sky, scroll_key, mirror_key, water_opaque, one_sided, sky_room)).or_insert_with(|| {
            batches.push(Batch {
                texture: tex_idx,
                class,
                sky: is_sky,
                sky_room,
                uv_scroll,
                mirror,
                water_opaque,
                one_sided,
                positions: Vec::new(),
                normals: Vec::new(),
                uvs: Vec::new(),
                uvs1: Vec::new(),
                colors: Vec::new(),
                light_ids: Vec::new(),
                indices: Vec::new(),
            });
            batches.len() - 1
        });
        let b = &mut batches[bi];

        let (Some(base), Some(tu), Some(tv)) = (
            model.points.get(surf.p_base as usize).copied(),
            model.vectors.get(surf.v_texture_u as usize).copied(),
            model.vectors.get(surf.v_texture_v as usize).copied(),
        ) else {
            return;
        };
        let n = {
            let v = ue_to_bevy([node.plane[0], node.plane[1], node.plane[2]]);
            // ue_to_bevy scales by meters; renormalize to a unit vector.
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
            [v[0] / l, v[1] / l, v[2] / l]
        };

        let first = b.positions.len() as u32;
        let mut ok = true;
        // The outline as point indices, with neighbours' vertices on its edges put in (tjunc.rs); such a face gets
        // its centre as one more vertex and is drawn as a fan around it.
        let outline: Vec<u32> = (0..node.num_vertices as usize)
            .map_while(|k| model.vertices.get(node.vert_pool as usize + k).map(|v| v.vertex.max(0) as u32))
            .collect();
        let split = if is_sky || outline.len() < node.num_vertices as usize { None } else { tjunctions.split(&outline) };
        if split.is_some() {
            stats.tjunction_faces += 1;
        }
        let centre: Option<[f32; 3]> = split.as_ref().map(|_| {
            let mut c = [0f32; 3];
            for &i in &outline {
                let p = model.points.get(i as usize).copied().unwrap_or_default();
                for a in 0..3 {
                    c[a] += p[a] / outline.len() as f32;
                }
            }
            c
        });
        let loop_pts: Vec<Option<[f32; 3]>> = split
            .as_deref()
            .unwrap_or(&outline)
            .iter()
            .map(|&i| model.points.get(i as usize).copied())
            .chain(centre.map(Some))
            .collect();
        for p in &loop_pts {
            let Some(p) = *p else { ok = false; break };
            let d = [p[0] - base[0], p[1] - base[1], p[2] - base[2]];
            let u = (d[0] * tu[0] + d[1] * tu[1] + d[2] * tu[2] + surf.pan_u as f32) / tw;
            let vv = (d[0] * tv[0] + d[1] * tv[1] + d[2] * tv[2] + surf.pan_v as f32) / th;
            let bp = ue_to_bevy(p);
            if !is_sky {
                for a in 0..3 {
                    bmin[a] = bmin[a].min(bp[a]);
                    bmax[a] = bmax[a].max(bp[a]);
                }
            }
            b.positions.push(bp);
            b.normals.push(n);
            b.uvs.push([u, vv]);
            b.uvs1.push(baked.uv1(&model, node.surf as usize, p));
            b.light_ids.push(baked.light_ids(node.surf as usize));
        }
        if !ok {
            b.positions.truncate(first as usize);
            b.normals.truncate(first as usize);
            b.uvs.truncate(first as usize);
            b.uvs1.truncate(first as usize);
            b.light_ids.truncate(first as usize);
            return;
        }
        // Lit Windows: the wall's number rides in the light ids' alpha (1 + n; the shader divides it back out).
        if let Some(pane) = pane {
            let nv = model.vectors.get(surf.v_normal as usize).copied().unwrap_or([node.plane[0], node.plane[1], node.plane[2]]);
            let l = (nv[0] * nv[0] + nv[1] * nv[1] + nv[2] * nv[2]).sqrt().max(1e-9);
            let nu = [nv[0] / l, nv[1] / l, nv[2] / l];
            let seed = windows::seed(nu, base);
            for id in &mut b.light_ids[first as usize..] {
                id[3] = 1.0 + seed as f32;
            }
            // (The node's own corners: the fan's centre isn't one.)
            let corners: Vec<([f32; 3], [f32; 2])> = loop_pts[..loop_pts.len() - centre.is_some() as usize].iter().enumerate().filter_map(|(k, p)| p.map(|p| (p, b.uvs[first as usize + k]))).collect();
            lit_windows.face(&pane, seed, nu, &corners);
        }
        // Bevy front faces are counter-clockwise around the normal; Unreal's polys mostly run the other way.
        let flip = {
            // Newell's normal over the whole polygon (BSP splits leave collinear vertices).
            let cnt = loop_pts.len() as u32 - centre.is_some() as u32;
            let mut w = [0.0f32; 3];
            for k in 0..cnt {
                let a = b.positions[(first + k) as usize];
                let c = b.positions[(first + (k + 1) % cnt) as usize];
                w[0] += (a[1] - c[1]) * (a[2] + c[2]);
                w[1] += (a[2] - c[2]) * (a[0] + c[0]);
                w[2] += (a[0] - c[0]) * (a[1] + c[1]);
            }
            w[0] * n[0] + w[1] * n[1] + w[2] * n[2] < 0.0
        };
        if centre.is_some() {
            // Fan around the centre (the last vertex).
            let ring = loop_pts.len() as u32 - 1;
            let c = first + ring;
            for k in 0..ring {
                let (x, y) = (first + k, first + (k + 1) % ring);
                b.indices.extend_from_slice(&if flip { [c, y, x] } else { [c, x, y] });
                stats.triangles += 1;
            }
        } else {
            for k in 1..node.num_vertices as u32 - 1 {
                b.indices.extend_from_slice(&if flip { [first, first + k + 1, first + k] } else { [first, first + k, first + k + 1] });
                stats.triangles += 1;
            }
        }
    }
}

/// Faces in the sky zone belong to the sky room (by the node's zones when the map has them; by distance
/// from the SkyZoneInfo otherwise - that guess put walls of compact maps like the training course in
/// the sky room).
fn in_sky_room(cx: &FaceCx, node: &objects::BspNode) -> bool {
    if !cx.zones.sky_zones.is_empty() {
        let z = node.zone;
        let zi = |v: i32| (v > 0).then_some(v as usize);
        match (zi(z[1]), zi(z[0])) {
            (Some(f), _) => cx.zones.sky_zones.contains(&f),
            (None, Some(b)) => cx.zones.sky_zones.contains(&b),
            _ => false,
        }
    } else { match cx.zones.sky_loc {
        Some(c) => {
            let mut cen = [0f32; 3];
            let nv = node.num_vertices as usize;
            for k in 0..nv {
                if let Some(q) = cx.model.vertices.get(node.vert_pool as usize + k).and_then(|v| cx.model.points.get(v.vertex as usize)) {
                    for a in 0..3 {
                        cen[a] += q[a] / nv as f32;
                    }
                }
            }
            let d = ((cen[0] - c[0]).powi(2) + (cen[1] - c[1]).powi(2) + (cen[2] - c[2]).powi(2)).sqrt();
            d < 5000.0
        }
        None => false,
    } }
}
