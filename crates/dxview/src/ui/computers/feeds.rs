//! Camera feeds.

use super::*;

/// PanCamera.
pub(super) fn pan(t: &mut Term, wx: &mut Wx, k: u8, shift: bool) {
    let actor = t.actor;
    let Some(Screen::Security(s)) = t.screen.as_mut() else { return };
    let tag = wx.data.get(&actor).unwrap().views[s.sel].camera.clone();
    let Some(mut rot) = control::camera_desired(wx.sec, &tag) else { return };
    let mut m = 1.0 + s.tick as f32 * 0.5;
    if shift {
        m = (m * 2.0).max(5.0);
    }
    let fov = &mut s.fov[s.sel];
    let step = (m * 256.0 * (*fov / 90.0)) as f64;
    match k {
        0 => rot.0 += step,
        1 => rot.0 -= step,
        2 => rot.1 -= step,
        3 => rot.1 += step,
        4 => *fov -= m * 2.0,
        _ => *fov += m * 2.0,
    }
    control::set_camera_desired(wx.sec, &tag, rot);
    *fov = fov.clamp(5.0, 90.0);
}

// ------------------------------------------------------------------------------------------------ resource

pub(super) struct Feed {
    pub(super) img: Handle<Image>,
    pub(super) cams: [Entity; 2],
    pub(super) scale: i32,
}

pub(super) fn spawn_feed(commands: &mut Commands, images: &mut Assets<Image>, j: usize, s: i32) -> Feed {
    use bevy::render::render_resource::TextureFormat;
    let (w, h) = ((FEED_SIZE.0 * s) as u32, (FEED_SIZE.1 * s) as u32);
    let img = images.add(Image::new_target_texture(w, h, TextureFormat::Bgra8UnormSrgb, None));
    let proj = || {
        Projection::Perspective(PerspectiveProjection {
            fov: 2.0 * ((45f32.to_radians()).tan() / (FEED_SIZE.0 as f32 / FEED_SIZE.1 as f32)).atan(),
            // The camera's own mesh is all around the view point (and drawn double-sided): clip it.
            near: 24.0 * dx_level::METERS_PER_UNIT,
            far: 4000.0,
            ..default()
        })
    };
    let sky = commands
        .spawn((
            Camera3d::default(),
            Camera { order: -20 + 2 * j as isize, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
            RenderTarget::Image(img.clone().into()),
            proj(),
            Transform::default(),
            RenderLayers::layer(1),
            bevy::light::cluster::ClusterConfig::Single,
            Tonemapping::Linear,
            Exposure { ev100: -0.263 },
            Msaa::Off,
            FeedCam,
        ))
        .id();
    let world = commands
        .spawn((
            Camera3d::default(),
            Camera { order: -19 + 2 * j as isize, clear_color: ClearColorConfig::None, ..default() },
            RenderTarget::Image(img.clone().into()),
            proj(),
            Transform::default(),
            Tonemapping::Linear,
            Exposure { ev100: -0.263 },
            Msaa::Off,
            FeedCam,
        ))
        .id();
    Feed { img, cams: [sky, world], scale: s }
}

pub(super) fn despawn_feeds(st: &mut Computers, commands: &mut Commands) {
    for f in st.feeds.iter_mut() {
        if let Some(f) = f.take() {
            for c in f.cams {
                commands.entity(c).try_despawn();
            }
        }
    }
}

/// The security screen's camera feeds (render-to-texture cameras per view, NO SIGNAL noise) and the selection
/// border above them; with no security screen the feeds and their cameras go.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn draw_feeds(
    dc: &mut DrawCx,
    fr: &CompFrame,
    sec_sel: Option<(usize, [f32; 3])>,
    (pos, cw, ch, voff, client): ((i32, i32), i32, i32, i32, (i32, i32)),
    commands: &mut Commands,
    layer_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
    feed_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &mut ImageNode), (Without<MaterialNode<HudLayer>>, Without<Backdrop>)>,
    feed_cams: &mut Query<(&mut Transform, &mut Projection), With<FeedCam>>,
) {
    let CompFrame { s, d, sf, .. } = *fr;
    let DrawCx { t, data, nodes, feeds, noise_t, seed, hud, assets, images, layers, sec, dt, .. } = dc;
    let dt = *dt;
    match sec_sel {
        Some((sel, fov)) => {
            let mut oc = Canvas::new(cw, ch, s);
            let (bx, by) = (TITLE_LEFT_BOTTOM.0 + CAM_WINDOWS[sel].0, TITLE_H + voff + CAM_WINDOWS[sel].1 + 16);
            draw_selection(&mut oc, hud, assets, bx, by);
            place(&mut nodes.overlay, &oc, pos, d, sf, images, layers, layer_nodes);
            **noise_t -= dt;
            if **noise_t <= 0.0 {
                **noise_t = 0.05;
                if let Some(mut img) = images.get_mut(&nodes.noise) {
                    let n = (FEED_SIZE.0 * FEED_SIZE.1) as usize;
                    let mut data = Vec::with_capacity(n * 4);
                    for _ in 0..n {
                        **seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        let v = (**seed >> 56) as u8;
                        data.extend_from_slice(&[v, v, v, 255]);
                    }
                    img.data = Some(data);
                }
            }
            let views = data.get(&t.actor).unwrap().views.clone();
            for j in 0..3 {
                let tag = &views[j].camera;
                // (An overhaul may show nothing from a camera that is off.)
                let off = rule!("bCameraStatic") && control::camera(sec, tag) == Some(false);
                let view = control::camera_view(sec, tag).filter(|_| !off);
                let img = match view {
                    Some((cp, pitch, yaw)) => {
                        if feeds[j].as_ref().is_some_and(|f| f.scale != s) {
                            if let Some(f) = feeds[j].take() {
                                for c in f.cams {
                                    commands.entity(c).try_despawn();
                                }
                            }
                        }
                        let f = feeds[j].get_or_insert_with(|| spawn_feed(commands, images, j, d.ceil().max(1.0) as i32));
                        let to_rad = |u: f64| (u / 65536.0 * std::f64::consts::TAU) as f32;
                        let rot = Quat::from_rotation_y(-to_rad(yaw) - std::f32::consts::FRAC_PI_2) * Quat::from_rotation_x(to_rad(pitch));
                        let eye = Vec3::from(dx_level::ue_to_bevy([cp.x as f32, cp.y as f32, cp.z as f32]));
                        let vfov = 2.0 * ((fov[j].to_radians() / 2.0).tan() / (FEED_SIZE.0 as f32 / FEED_SIZE.1 as f32)).atan();
                        for (k, c) in f.cams.iter().enumerate() {
                            if let Ok((mut tf, mut pr)) = feed_cams.get_mut(*c) {
                                let want = Transform { rotation: rot, translation: if k == 0 { Vec3::ZERO } else { eye }, ..*tf };
                                tf.set_if_neq(want);
                                let same = matches!(&*pr, Projection::Perspective(pp) if pp.fov == vfov);
                                if !same {
                                    if let Projection::Perspective(pp) = &mut *pr {
                                        pp.fov = vfov;
                                    }
                                }
                            }
                        }
                        f.img.clone()
                    }
                    None => {
                        // NO SIGNAL: the slot's cameras (if any) would draw into an image nobody shows.
                        if let Some(f) = feeds[j].take() {
                            for c in f.cams {
                                commands.entity(c).try_despawn();
                            }
                        }
                        nodes.noise.clone()
                    }
                };
                if let Ok((mut n, mut v, mut im)) = feed_nodes.get_mut(nodes.feed_nodes[j]) {
                    v.set_if_neq(Visibility::Inherited);
                    if im.image != img {
                        im.image = img;
                    }
                    let (x, y) = (client.0 + CAM_WINDOWS[j].0 + 1, client.1 + CAM_WINDOWS[j].1 + 17);
                    n.left = Val::Px(x as f32 * d / sf);
                    n.top = Val::Px(y as f32 * d / sf);
                    n.width = Val::Px(FEED_SIZE.0 as f32 * d / sf);
                    n.height = Val::Px(FEED_SIZE.1 as f32 * d / sf);
                }
            }
        }
        None => {
            if let Ok((_, mut v, _)) = layer_nodes.get_mut(nodes.overlay.e) {
                v.set_if_neq(Visibility::Hidden);
            }
            for e in nodes.feed_nodes {
                if let Ok((_, mut v, _)) = feed_nodes.get_mut(e) {
                    v.set_if_neq(Visibility::Hidden);
                }
            }
            if feeds.iter().any(|f| f.is_some()) {
                for f in feeds.iter_mut() {
                    if let Some(f) = f.take() {
                        for c in f.cams {
                            commands.entity(c).try_despawn();
                        }
                    }
                }
            }
        }
    }
}
