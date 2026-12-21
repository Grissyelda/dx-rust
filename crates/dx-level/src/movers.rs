//! Movers (doors, lifts, hatches): their brush geometry, collision and keyframes, from `Mover`/`DeusExMover`.
//!
//! A mover's `Brush` is its own small BSP `Model` in brush-local space. World placement follows Unreal's
//! brush transform: world = Location + PostScale * Rotation * MainScale * (local - PrePivot). The scales (mirrored
//! doors are common: MainScale -1 on one axis) are worked into the brush itself on loading (`scale_brush`), so
//! everything after sees Location + Rotation * (local - PrePivot).
//! Keyframes are offsets from `BasePos`/`BaseRot`.

use crate::actors::{ActorInfo, MeshPart};
use crate::collision::BspCollision;
use crate::SurfaceClass;
use unreal_pkg::objects::{self, pf};
use unreal_pkg::props::{find, Value};
use unreal_pkg::Package;

#[derive(Debug, Clone)]
pub struct MoverInfo {
    /// Index into `Level::actors`.
    pub actor: usize,
    pub name: String,
    pub tag: String,
    pub event: String,
    /// Geometry relative to the mover's Location (i.e. already minus PrePivot), Unreal space.
    pub parts: Vec<MeshPart>,
    /// Collision in raw brush-local space (add PrePivot after un-rotating a world point).
    pub collision: BspCollision,
    /// How far any part of the brush reaches from the mover's Location (whatever its rotation): traces that pass
    /// farther away than this (plus their extent) can't touch it.
    pub reach: f64,
    pub pre_pivot: [f32; 3],
    pub base_pos: [f32; 3],
    pub base_rot: [i32; 3],
    pub key_pos: [[f32; 3]; 8],
    pub key_rot: [[i32; 3]; 8],
    pub num_keys: u8,
    /// Starting keyframe and current placement (as saved in the map).
    pub key_num: u8,
    pub location: [f32; 3],
    pub rotation: [i32; 3],
    pub move_time: f32,
    pub stay_open_time: f32,
    pub delay_time: f32,
    /// UnrealScript state name: TriggerToggle, TriggerOpenTimed, BumpOpenTimed, StandOpenTimed, ...
    pub initial_state: String,
    /// 0 = MV_MoveByTime (linear), 1 = MV_GlideByTime (ease in/out).
    pub glide: u8,
    pub locked: bool,
    pub frobbable: bool,
    pub one_way: bool,
    pub trigger_once: bool,
    pub is_door: bool,
    /// Mover.MoverEncroachType: 0 stop, 1 return, 2 crush, 3 ignore (what happens when it runs into a pawn).
    pub encroach: u8,
}

fn fv(p: &[unreal_pkg::props::Property], n: &str, d: f32) -> f32 {
    match find(p, n) {
        Some(Value::Float(v)) => *v,
        _ => d,
    }
}
fn bv(p: &[unreal_pkg::props::Property], n: &str) -> bool {
    matches!(find(p, n), Some(Value::Bool(true)))
}
fn byv(p: &[unreal_pkg::props::Property], n: &str, d: u8) -> u8 {
    match find(p, n) {
        Some(Value::Byte(v)) => *v,
        _ => d,
    }
}
fn vecv(p: &[unreal_pkg::props::Property], n: &str, idx: u32) -> Option<[f32; 3]> {
    p.iter().find(|x| x.index == idx && x.name.eq_ignore_ascii_case(n)).and_then(|x| match &x.value {
        Value::Vector(v) => Some(*v),
        _ => None,
    })
}
fn rotv(p: &[unreal_pkg::props::Property], n: &str, idx: u32) -> Option<[i32; 3]> {
    p.iter().find(|x| x.index == idx && x.name.eq_ignore_ascii_case(n)).and_then(|x| match &x.value {
        Value::Rotator(v) => Some(*v),
        _ => None,
    })
}
fn namev(p: &[unreal_pkg::props::Property], n: &str) -> String {
    match find(p, n) {
        Some(Value::Name(s)) => s.clone(),
        _ => String::new(),
    }
}

/// A brush's scale as a matrix on its own space (about the PrePivot), and the one its normals and texture axes take
/// (the inverse transpose).
struct BrushScale {
    m: glam::DMat3,
    n: glam::DMat3,
}

/// MainScale / PostScale (FScale: three floats, then the sheer, which no map uses on a mover). None = both 1.
/// PostScale works on the world's axes, after the rotation: it is brought into the brush's space at the saved
/// Rotation, which is exact for a mover that slides.
fn brush_scale(p: &[unreal_pkg::props::Property]) -> Option<BrushScale> {
    let read = |n: &str| match find(p, n) {
        Some(Value::Struct(_, b)) if b.len() >= 12 => {
            let f = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as f64;
            glam::DVec3::new(f(0), f(4), f(8))
        }
        _ => glam::DVec3::ONE,
    };
    let (main, post) = (read("MainScale"), read("PostScale"));
    // (Editor rounding leaves 0.99995 here and there.)
    let one = |v: glam::DVec3| (v - glam::DVec3::ONE).abs().max_element() < 1e-3;
    if one(main) && one(post) || !(main * post).is_finite() || (main * post).abs().min_element() < 1e-3 {
        return None;
    }
    let ax = crate::actors::rotator_axes(rotv(p, "Rotation", 0).unwrap_or([0; 3]));
    let col = |a: [f32; 3]| glam::DVec3::new(a[0] as f64, a[1] as f64, a[2] as f64);
    let r = glam::DMat3::from_cols(col(ax[0]), col(ax[1]), col(ax[2]));
    let m = r.transpose() * glam::DMat3::from_diagonal(post) * r * glam::DMat3::from_diagonal(main);
    Some(BrushScale { m, n: m.inverse().transpose() })
}

impl BrushScale {
    fn point(&self, q: [f32; 3], pre: [f32; 3]) -> [f32; 3] {
        let v = self.m * glam::DVec3::new((q[0] - pre[0]) as f64, (q[1] - pre[1]) as f64, (q[2] - pre[2]) as f64);
        [v.x as f32 + pre[0], v.y as f32 + pre[1], v.z as f32 + pre[2]]
    }
    /// A texture axis: keeps the texture where it was on the face.
    fn axis(&self, v: [f32; 3]) -> [f32; 3] {
        (self.n * glam::DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64)).as_vec3().to_array()
    }
    fn normal(&self, v: [f32; 3]) -> [f32; 3] {
        (self.n * glam::DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64)).normalize_or_zero().as_vec3().to_array()
    }
}

/// Work a scale into a brush's BSP: points, planes, texture axes and the collision hulls' boxes. The tree's sides stay
/// as they are (a plane's front maps to the new plane's front, mirrored or not); the winding is put right where the
/// faces are made (it follows the normal).
fn scale_model(model: &mut objects::Model, pre: [f32; 3], s: &BrushScale) {
    for q in &mut model.points {
        *q = s.point(*q, pre);
    }
    for v in &mut model.vectors {
        *v = s.axis(*v);
    }
    let mut hulls = std::collections::BTreeSet::new();
    for n in &mut model.nodes {
        let old = [n.plane[0], n.plane[1], n.plane[2]];
        let on = s.point([old[0] * n.plane[3], old[1] * n.plane[3], old[2] * n.plane[3]], pre);
        let new = s.normal(old);
        n.plane = [new[0], new[1], new[2], new[0] * on[0] + new[1] * on[1] + new[2] * on[2]];
        if n.collision_bound >= 0 {
            hulls.insert(n.collision_bound as usize);
        }
    }
    for h in hulls {
        let Some(count) = model.leaf_hulls.get(h..).and_then(|l| l.iter().position(|&v| v < 0)) else { continue };
        let Some(bb) = model.leaf_hulls.get_mut(h + count + 1..h + count + 7) else { continue };
        let f: Vec<f32> = bb.iter().map(|v| f32::from_bits(*v as u32)).collect();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for c in 0..8 {
            let q = s.point([f[(c & 1) * 3], f[1 + (c >> 1 & 1) * 3], f[2 + (c >> 2 & 1) * 3]], pre);
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        for k in 0..3 {
            bb[k] = lo[k].to_bits() as i32;
            bb[k + 3] = hi[k].to_bits() as i32;
        }
    }
}

fn scale_poly(poly: &mut objects::Poly, pre: [f32; 3], s: &BrushScale) {
    poly.base = s.point(poly.base, pre);
    for v in &mut poly.vertices {
        *v = s.point(*v, pre);
    }
    poly.normal = s.normal(poly.normal);
    poly.texture_u = s.axis(poly.texture_u);
    poly.texture_v = s.axis(poly.texture_v);
}

/// Build every mover. `tex` resolves a material object ref (and whether the face is drawn PF_Masked) to (texture
/// index, masked, width, height).
pub fn build(pkg: &Package, actors: &[ActorInfo], tex: &mut dyn FnMut(i32, bool) -> Option<(usize, bool, f32, f32)>) -> Vec<MoverInfo> {
    let mut out = Vec::new();
    for (ai, a) in actors.iter().enumerate() {
        let p = &a.props;
        if find(p, "KeyPos").is_none() && find(p, "MoveTime").is_none() {
            continue; // not a mover
        }
        let brush = p.iter().find(|x| x.name == "Brush").and_then(|x| match &x.value {
            Value::Path(s) => Some(s.clone()),
            _ => None,
        });
        let Some(brush) = brush else { continue };
        // Path is "<map>.<ModelName>": find the export by its last component.
        let mname = brush.rsplit('.').next().unwrap_or("").to_string();
        let Some(me) = pkg.exports.iter().find(|e| e.name == mname && pkg.class_name(e.class_index) == "Model") else { continue };
        let Ok(mut model) = objects::read_model(pkg, me) else { continue };
        let pre = match find(p, "PrePivot") {
            Some(Value::Vector(v)) => *v,
            _ => [0.0; 3],
        };
        let scale = brush_scale(p);
        if let Some(m) = &scale {
            scale_model(&mut model, pre, m);
        }

        // Geometry (same face/UV rules as the level BSP), grouped by texture and blend class.
        let mut parts: Vec<MeshPart> = Vec::new();
        for node in &model.nodes {
            if node.num_vertices < 3 {
                continue;
            }
            let Some(surf) = model.surfaces.get(node.surf as usize) else { continue };
            if surf.poly_flags & (pf::INVISIBLE | pf::PORTAL) != 0 {
                continue;
            }
            let t = tex(surf.material, surf.poly_flags & pf::MASKED != 0);
            let (tidx, masked, tw, th) = match t {
                Some((i, m, w, h)) => (Some(i), m, w, h),
                None => (None, false, 256.0, 256.0),
            };
            let class = if surf.poly_flags & pf::MODULATED != 0 {
                SurfaceClass::Modulated
            } else if surf.poly_flags & pf::TRANSLUCENT != 0 {
                SurfaceClass::Translucent
            } else if surf.poly_flags & pf::MASKED != 0 || masked {
                SurfaceClass::Masked
            } else {
                SurfaceClass::Opaque
            };
            let unlit = surf.poly_flags & 0x0040_0000 != 0;
            let two_sided = surf.poly_flags & 0x100 != 0;
            let pi = match parts.iter().position(|q| q.texture == tidx && q.class == class && q.unlit == unlit && q.two_sided == two_sided) {
                Some(i) => i,
                None => {
                    parts.push(MeshPart { texture: tidx, class, unlit, env: false, two_sided, positions: vec![], normals: vec![], uvs: vec![], indices: vec![], vert_ids: vec![], slots: vec![] });
                    parts.len() - 1
                }
            };
            let (Some(base), Some(tu), Some(tv)) = (
                model.points.get(surf.p_base as usize).copied(),
                model.vectors.get(surf.v_texture_u as usize).copied(),
                model.vectors.get(surf.v_texture_v as usize).copied(),
            ) else {
                continue;
            };
            let n = {
                let v = [node.plane[0], node.plane[1], node.plane[2]];
                let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
                [v[0] / l, v[1] / l, v[2] / l]
            };
            let part = &mut parts[pi];
            let first = part.positions.len() as u32;
            let mut ok = true;
            for k in 0..node.num_vertices as usize {
                let Some(pt) = model.vertices.get(node.vert_pool as usize + k).and_then(|v| model.points.get(v.vertex as usize)).copied() else {
                    ok = false;
                    break;
                };
                let d = [pt[0] - base[0], pt[1] - base[1], pt[2] - base[2]];
                let u = (d[0] * tu[0] + d[1] * tu[1] + d[2] * tu[2] + surf.pan_u as f32) / tw;
                let v = (d[0] * tv[0] + d[1] * tv[1] + d[2] * tv[2] + surf.pan_v as f32) / th;
                part.positions.push([pt[0] - pre[0], pt[1] - pre[1], pt[2] - pre[2]]);
                part.normals.push(n);
                part.uvs.push([u, v]);
            }
            if !ok {
                part.positions.truncate(first as usize);
                part.normals.truncate(first as usize);
                part.uvs.truncate(first as usize);
                continue;
            }
            // Bevy front faces are counter-clockwise around the normal; Unreal's polys mostly run the other way.
        let flip = {
            // Newell's normal over the whole polygon (BSP splits leave collinear vertices).
            let cnt = node.num_vertices as u32;
            let mut w = [0.0f32; 3];
            for k in 0..cnt {
                let a = part.positions[(first + k) as usize];
                let c = part.positions[(first + (k + 1) % cnt) as usize];
                w[0] += (a[1] - c[1]) * (a[2] + c[2]);
                w[1] += (a[2] - c[2]) * (a[0] + c[0]);
                w[2] += (a[0] - c[0]) * (a[1] + c[1]);
            }
            w[0] * n[0] + w[1] * n[1] + w[2] * n[2] < 0.0
        };
        for k in 1..node.num_vertices as u32 - 1 {
                part.indices.extend_from_slice(&if flip { [first, first + k + 1, first + k] } else { [first, first + k, first + k + 1] });
            }
        }

        // Faces the brush's BSP left out: non-solid ones (PF_NotSolid / PF_Semisolid, like a vent's grate) never get
        // nodes, but the brush's Polys still have them and the engine draws them - add those from the Polys.
        let in_bsp: std::collections::HashSet<(i32, u32)> = model
            .nodes
            .iter()
            .filter_map(|n| model.surfaces.get(n.surf as usize))
            .map(|sf| (sf.material, sf.poly_flags & !(0x0080_0000 | 0x0000_8000)))
            .collect();
        let mut polys = if model.polys > 0 {
            pkg.exports.get(model.polys as usize - 1).and_then(|e| objects::read_polys(pkg, e).ok()).unwrap_or_default()
        } else {
            Vec::new()
        };
        if let Some(m) = &scale {
            for poly in &mut polys {
                scale_poly(poly, pre, m);
            }
        }
        for poly in &polys {
            let pflags = poly.poly_flags;
            if poly.vertices.len() < 3 || pflags & (pf::INVISIBLE | pf::PORTAL) != 0 {
                continue;
            }
            if pflags & (pf::NOT_SOLID | 0x20) == 0 || in_bsp.contains(&(poly.texture, pflags & !(0x0080_0000 | 0x0000_8000))) {
                continue;
            }
            let (tidx, masked, tw, th) = match tex(poly.texture, pflags & pf::MASKED != 0) {
                Some((i, m, w, h)) => (Some(i), m, w, h),
                None => (None, false, 256.0, 256.0),
            };
            let class = if pflags & pf::MODULATED != 0 {
                SurfaceClass::Modulated
            } else if pflags & pf::TRANSLUCENT != 0 {
                SurfaceClass::Translucent
            } else if pflags & pf::MASKED != 0 || masked {
                SurfaceClass::Masked
            } else {
                SurfaceClass::Opaque
            };
            let unlit = pflags & 0x0040_0000 != 0;
            let two_sided = pflags & 0x100 != 0;
            let pi = match parts.iter().position(|q| q.texture == tidx && q.class == class && q.unlit == unlit && q.two_sided == two_sided) {
                Some(i) => i,
                None => {
                    parts.push(MeshPart { texture: tidx, class, unlit, env: false, two_sided, positions: vec![], normals: vec![], uvs: vec![], indices: vec![], vert_ids: vec![], slots: vec![] });
                    parts.len() - 1
                }
            };
            let part = &mut parts[pi];
            let first = part.positions.len() as u32;
            let (base, tu, tv, n) = (poly.base, poly.texture_u, poly.texture_v, poly.normal);
            for pt in &poly.vertices {
                let d = [pt[0] - base[0], pt[1] - base[1], pt[2] - base[2]];
                let u = (d[0] * tu[0] + d[1] * tu[1] + d[2] * tu[2] + poly.pan_u as f32) / tw;
                let v = (d[0] * tv[0] + d[1] * tv[1] + d[2] * tv[2] + poly.pan_v as f32) / th;
                part.positions.push([pt[0] - pre[0], pt[1] - pre[1], pt[2] - pre[2]]);
                part.normals.push(n);
                part.uvs.push([u, v]);
            }
            let cnt = poly.vertices.len() as u32;
            let mut w = [0.0f32; 3];
            for k in 0..cnt {
                let a = part.positions[(first + k) as usize];
                let c = part.positions[(first + (k + 1) % cnt) as usize];
                w[0] += (a[1] - c[1]) * (a[2] + c[2]);
                w[1] += (a[2] - c[2]) * (a[0] + c[0]);
                w[2] += (a[0] - c[0]) * (a[1] + c[1]);
            }
            let flip = w[0] * n[0] + w[1] * n[1] + w[2] * n[2] < 0.0;
            for k in 1..cnt - 1 {
                part.indices.extend_from_slice(&if flip { [first, first + k + 1, first + k] } else { [first, first + k, first + k + 1] });
            }
        }

        // A window pane coplanar with a solid face of the same door: the brush has the hole (its inner faces face
        // into it) and the pane, but its BSP kept a solid face over the pane too (the UNATCO HQ doors). The solid
        // face would hide the glass: drop solid triangles lying on a translucent pane.
        drop_covered_by_panes(&mut parts);

        let mut key_pos = [[0.0f32; 3]; 8];
        let mut key_rot = [[0i32; 3]; 8];
        for i in 0..8u32 {
            key_pos[i as usize] = vecv(p, "KeyPos", i).unwrap_or([0.0; 3]);
            key_rot[i as usize] = rotv(p, "KeyRot", i).unwrap_or([0; 3]);
        }
        let location = a.location();
        let reach = model
            .points
            .iter()
            .map(|q| {
                let d = [q[0] - pre[0], q[1] - pre[1], q[2] - pre[2]];
                ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) as f64).sqrt()
            })
            .fold(0.0f64, f64::max)
            + 2.0;
        let reach = if model.points.is_empty() { f64::INFINITY } else { reach };
        out.push(MoverInfo {
            actor: ai,
            name: a.name.clone(),
            tag: namev(p, "Tag"),
            event: namev(p, "Event"),
            parts,
            collision: BspCollision::new(&model),
            reach,
            pre_pivot: pre,
            base_pos: vecv(p, "BasePos", 0).unwrap_or(location),
            base_rot: rotv(p, "BaseRot", 0).unwrap_or([0; 3]),
            key_pos,
            key_rot,
            num_keys: byv(p, "NumKeys", 2),
            key_num: byv(p, "KeyNum", 0),
            location,
            rotation: rotv(p, "Rotation", 0).unwrap_or([0; 3]),
            move_time: fv(p, "MoveTime", 1.0),
            stay_open_time: fv(p, "StayOpenTime", 4.0),
            delay_time: fv(p, "DelayTime", 0.0),
            initial_state: namev(p, "InitialState"),
            glide: byv(p, "MoverGlideType", 1),
            locked: bv(p, "bLocked"),
            frobbable: bv(p, "bFrobbable"),
            one_way: bv(p, "bOneWay"),
            trigger_once: bv(p, "bTriggerOnceOnly"),
            is_door: bv(p, "bIsDoor"),
            encroach: byv(p, "MoverEncroachType", 0),
        });
    }
    out
}

/// See the call in `load_movers`.
fn drop_covered_by_panes(parts: &mut [MeshPart]) {
    let panes: Vec<([[f32; 3]; 3], [f32; 3])> = parts
        .iter()
        // (Masked panes too: vent grates' brushes keep a solid face on each grate pane - the vents drew shut.)
        .filter(|p| matches!(p.class, SurfaceClass::Translucent | SurfaceClass::Masked))
        .flat_map(|p| {
            p.indices.chunks_exact(3).map(move |t| {
                let v = [p.positions[t[0] as usize], p.positions[t[1] as usize], p.positions[t[2] as usize]];
                (v, p.normals[t[0] as usize])
            })
        })
        .collect();
    if panes.is_empty() {
        return;
    }
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let inside = |q: [f32; 3], t: &[[f32; 3]; 3], n: [f32; 3]| {
        (0..3).all(|k| dot(cross(sub(t[(k + 1) % 3], t[k]), sub(q, t[k])), n) >= -0.05)
            || (0..3).all(|k| dot(cross(sub(t[(k + 1) % 3], t[k]), sub(q, t[k])), n) <= 0.05)
    };
    for p in parts.iter_mut().filter(|p| p.class == SurfaceClass::Opaque) {
        let before = p.indices.len();
        let kept: Vec<u32> = p
            .indices
            .chunks_exact(3)
            .filter(|t| {
                let v = [p.positions[t[0] as usize], p.positions[t[1] as usize], p.positions[t[2] as usize]];
                let c = [(v[0][0] + v[1][0] + v[2][0]) / 3.0, (v[0][1] + v[1][1] + v[2][1]) / 3.0, (v[0][2] + v[1][2] + v[2][2]) / 3.0];
                let n = p.normals[t[0] as usize];
                !panes.iter().any(|(pt, pn)| {
                    dot(n, *pn).abs() > 0.99 && dot(sub(c, pt[0]), *pn).abs() < 0.5 && inside(c, pt, *pn)
                })
            })
            .flatten()
            .copied()
            .collect();
        if kept.len() != before {
            p.indices = kept;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scaled(main: [f32; 3], post: [f32; 3], yaw: i32) -> BrushScale {
        let prop = |n: &str, v: Value| unreal_pkg::props::Property { name: n.into(), index: 0, value: v };
        let st = |f: [f32; 3]| Value::Struct("Scale".into(), f.iter().flat_map(|v| v.to_le_bytes()).chain([0, 0, 0, 0, 5]).collect());
        brush_scale(&[prop("MainScale", st(main)), prop("PostScale", st(post)), prop("Rotation", Value::Rotator([0, yaw, 0]))]).unwrap()
    }

    /// The Nameless Mod's elevator door (CEDoor19: Location y 1152, PrePivot y -8, mirrored in y): its face at the
    /// brush's own y 0 hangs at 1144, level with the other door, not at 1160 in front of the wall.
    #[test]
    fn mirrored_door_hangs_in_its_frame() {
        let pre = [4.0, -8.0, 0.0];
        let s = scaled([1.0, -1.0, 1.0], [1.0; 3], 0);
        let q = s.point([0.0, 0.0, 0.0], pre);
        assert_eq!(q[1] - pre[1] + 1152.0, 1144.0);
        assert_eq!(q[0] - pre[0] + 720.0, 716.0);
        // Its outside stays outside.
        assert_eq!(s.normal([0.0, 1.0, 0.0]), [0.0, -1.0, 0.0]);
    }

    /// PostScale stretches along the world's axes: a brush turned a quarter grows along its other one.
    #[test]
    fn post_scale_is_in_world_axes() {
        let s = scaled([1.0; 3], [2.0, 1.0, 1.0], 16384);
        let q = s.point([1.0, 1.0, 0.0], [0.0; 3]);
        assert!((q[0] - 1.0).abs() < 1e-4 && (q[1] - 2.0).abs() < 1e-4, "{q:?}");
    }
}
