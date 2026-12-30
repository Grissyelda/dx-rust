//! A software canvas with the original UI's drawing rules (Extension GC: DrawTexture, DrawPattern, DrawBorders,
//! DrawText with a bitmap Font), so HUD windows can be ported line by line from their DrawWindow code.
//!
//! Coordinates are DX UI units; every unit is drawn as an s x s block of physical pixels (whole-number scaling
//! keeps the art crisp). Pixels are stored premultiplied, so the result composites over the 3D view with
//! premultiplied-alpha blending: DSTY_Translucent draws add colour and leave alpha alone (UE1's additive
//! blend), DSTY_Masked / DSTY_Normal draw opaque.

use std::sync::Arc;
use unreal_pkg::objects::Font;

/// An RGBA8 texture (straight alpha; masked textures have alpha 0 on palette index 0).
#[derive(Debug, Clone)]
pub struct UiTex {
    pub w: u32,
    pub h: u32,
    pub px: Vec<[u8; 4]>,
    /// HD Interface: the picture enlarged for the scale last drawn at.
    pub hd: HdCell,
}

impl UiTex {
    /// Ours (inventory item rotation): turned a quarter clockwise.
    pub fn turned(&self) -> UiTex {
        let (w, h) = (self.w as usize, self.h as usize);
        let mut px = vec![[0u8; 4]; w * h];
        for y in 0..h {
            for x in 0..w {
                // (x, y) -> (h - 1 - y, x) in an h-wide picture.
                px[x * h + (h - 1 - y)] = self.px[y * w + x];
            }
        }
        UiTex { w: self.h, h: self.w, px, hd: Default::default() }
    }

    pub fn from_rgba(w: u32, h: u32, bytes: &[u8]) -> UiTex {
        UiTex {
            w,
            h,
            px: bytes
                .chunks_exact(4)
                .map(|c| [c[0], c[1], c[2], c[3]])
                .collect(),
            hd: Default::default(),
        }
    }
    pub(crate) fn at(&self, u: i32, v: i32) -> [u8; 4] {
        let x = u.rem_euclid(self.w as i32) as u32;
        let y = v.rem_euclid(self.h as i32) as u32;
        self.px[(y * self.w + x) as usize]
    }
}

/// A bitmap font: one page texture (masked) and glyph rectangles by character code.
#[derive(Debug, Clone)]
pub struct UiFont {
    pub pages: Vec<Arc<UiTex>>,
    pub font: Font,
    pub height: i32,
    /// Subtitle Size: the letters drawn this many times as big (`zoomed`).
    pub zoom: f32,
    /// HD Interface: the big font of the same typeface its letters are redrawn from, and the letters made so far.
    pub master: Option<Arc<UiFont>>,
    pub letters: HdLetters,
}

impl UiFont {
    pub fn new(font: Font, pages: Vec<Arc<UiTex>>) -> UiFont {
        let height = font
            .pages
            .iter()
            .flat_map(|p| p.1.iter())
            .map(|g| g.h)
            .max()
            .unwrap_or(8);
        UiFont {
            pages,
            font,
            height,
            zoom: 1.0,
            master: None,
            letters: Default::default(),
        }
    }

    /// This font's letters `k` times as big (accessibility: subtitles).
    pub fn zoomed(&self, k: f32) -> UiFont {
        UiFont { zoom: k, height: (self.height as f32 * k).ceil() as i32, letters: Default::default(), ..self.clone() }
    }

    /// HD Interface: redraw this font's letters from `master` (FontMenuExtraLarge: the menu typeface at 20 pixels).
    pub fn with_master(mut self, master: Option<Arc<UiFont>>) -> UiFont {
        self.master = master;
        self
    }

    /// Whether a DeusExUI font is the menu typeface at a small size, so the big one can stand in for it.
    pub fn in_menu_face(name: &str) -> bool {
        let n = name.rsplit('.').next().unwrap_or(name).to_ascii_lowercase();
        n != "fontmenuextralarge" && (n.starts_with("fontmenu") || n.starts_with("fontfixedwidth") || matches!(n.as_str(), "fonttiny" | "techsmall" | "techmedium" | "fonttitlelarge"))
    }
    /// Width of a string in UI units (glyph cells already carry their spacing).
    pub fn width(&self, s: &str) -> i32 {
        s.chars().map(|c| self.char_width(c)).sum()
    }

    /// Width of a run of characters (an edit field's text) without building a string.
    pub fn chars_width(&self, t: &[char]) -> i32 {
        t.iter().map(|&c| self.char_width(c)).sum()
    }

    /// Width of one character (0 for one the font lacks).
    pub fn char_width(&self, c: char) -> i32 {
        self.font.glyph(c).map_or(0, |g| if self.zoom == 1.0 { g.1.w } else { (g.1.w as f32 * self.zoom).round() as i32 })
    }

    /// The caret position for a click `rel` UI units into `text`: before the first character whose middle is past it.
    pub fn caret_at(&self, text: &[char], rel: i32) -> usize {
        let mut x = 0;
        for (i, &c) in text.iter().enumerate() {
            let w = self.char_width(c);
            // The old test, rel < (width to i inclusive + width to i) / 2, is the character's middle.
            if rel < (2 * x + w) / 2 {
                return i;
            }
            x += w;
        }
        text.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Opaque.
    Normal,
    /// Opaque where the texel isn't the mask colour.
    Masked,
    /// Additive.
    Translucent,
    /// DSTY_Modulated: what's below times twice the texel (mid grey leaves it, black darkens it to nothing).
    Modulated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum VAlign {
    Top,
    Center,
    Bottom,
}

pub type Rgb = [u8; 3];

/// One line of a box blur (window 2r+1, clamped at the ends) by a running sum.
fn box_line(line: &[[f32; 4]], rad: usize, mut put: impl FnMut(usize, [f32; 4])) {
    let n = line.len();
    let mut acc = [0f32; 4];
    let (mut a, mut b) = (0usize, 0usize); // window [a, b)
    for i in 0..n {
        let (lo, hi) = (i.saturating_sub(rad), (i + rad + 1).min(n));
        while b < hi {
            for k in 0..4 {
                acc[k] += line[b][k];
            }
            b += 1;
        }
        while a < lo {
            for k in 0..4 {
                acc[k] -= line[a][k];
            }
            a += 1;
        }
        let m = (b - a) as f32;
        put(i, acc.map(|v| (v / m).max(0.0)));
    }
}

/// A line written on a canvas: where (x, y, w, h in its units) and what.
pub type Said = ((i32, i32, i32, i32), String);

/// Whether canvases note their text (Read Aloud, narrate.rs; this file is the launcher's too, which never does).
static NOTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn noting() -> bool {
    NOTING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Sets it; returns what it was.
#[allow(dead_code)]
pub fn set_noting(on: bool) -> bool {
    NOTING.swap(on, std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone)]
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub s: i32,
    /// Premultiplied linear-in-byte-space pixels, (w*s) x (h*s).
    pub px: Vec<[f32; 4]>,
    clip: (i32, i32, i32, i32),
    /// HD Interface: art enlarged smoothly and letters redrawn at the canvas's own resolution (scale 2 and up).
    hd: bool,
    /// The text written on it and where, while Read Aloud is on (narrate.rs).
    pub said: Vec<Said>,
}

impl Canvas {
    pub fn new(w: i32, h: i32, s: i32) -> Canvas {
        let s = s.max(1);
        Canvas {
            w,
            h,
            s,
            px: vec![[0.0; 4]; (w * s * h * s).max(0) as usize],
            clip: (0, 0, w, h),
            hd: hd_on() && s > 1,
            said: Vec::new(),
        }
    }

    /// Makes this canvas what `Canvas::new(w, h, s)` would, keeping its allocation (Lean Updates: a menu window
    /// redrawn into the canvas it had).
    pub fn reset(&mut self, w: i32, h: i32, s: i32) {
        let s = s.max(1);
        self.w = w;
        self.h = h;
        self.s = s;
        self.px.clear();
        self.px.resize((w * s * h * s).max(0) as usize, [0.0; 4]);
        self.clip = (0, 0, w, h);
        self.hd = hd_on() && s > 1;
        self.said.clear();
    }

    /// A picture of device pixels, `w` across (colour and coverage: hud3d.rs), laid over what's there, its corner at (x, y).
    #[allow(dead_code)]
    pub fn lay(&mut self, x: i32, y: i32, w: usize, px: &[[f32; 4]]) {
        let (row, s) = ((self.w * self.s) as usize, self.s);
        let (x0, y0) = ((x * s).max(0) as usize, (y * s).max(0) as usize);
        for (j, line) in px.chunks_exact(w.max(1)).enumerate().take(((self.h * s) as usize).saturating_sub(y0)) {
            for (i, c) in line.iter().enumerate().take(row.saturating_sub(x0)) {
                let a = c[3];
                if a > 0.0 {
                    let q = &mut self.px[(y0 + j) * row + x0 + i];
                    for k in 0..3 {
                        q[k] = c[k] * a + q[k] * (1.0 - a);
                    }
                    q[3] = a + q[3] * (1.0 - a);
                }
            }
        }
    }

    /// Limit drawing to a rectangle (a child window's area); `None` resets to the whole canvas.
    pub fn set_clip(&mut self, r: Option<(i32, i32, i32, i32)>) {
        self.clip = match r {
            Some((x, y, w, h)) => (x.max(0), y.max(0), (x + w).min(self.w), (y + h).min(self.h)),
            None => (0, 0, self.w, self.h),
        };
    }

    #[inline(always)]
    fn put_unclipped(&mut self, x: i32, y: i32, rgb: [f32; 3], style: Style) {
        let s = self.s as usize;
        let row = self.w as usize * s;
        for sy in 0..s {
            let base = (y as usize * s + sy) * row + x as usize * s;
            for p in &mut self.px[base..base + s] {
                blend(p, rgb, style);
            }
        }
    }

    /// GC.DrawTexture: the texture region starting at (u, v), unscaled (wrapping), into the destination box.
    /// (Clipped once per call and walked row by row: this is most of every UI screen's drawing time.)
    #[allow(clippy::too_many_arguments)]
    pub fn texture(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        u: i32,
        v: i32,
        tex: &UiTex,
        style: Style,
        col: Rgb,
    ) {
        let (tw, th) = (tex.w as i32, tex.h as i32);
        if tw <= 0 || th <= 0 {
            return;
        }
        let (x0, y0, x1, y1) = self.clip;
        let (dx_lo, dx_hi) = ((x0 - x).max(0), (x1 - x).min(w));
        let (dy_lo, dy_hi) = ((y0 - y).max(0), (y1 - y).min(h));
        if dx_lo >= dx_hi || dy_lo >= dy_hi {
            return;
        }
        let k = [col[0] as f32 / 255.0 / 255.0, col[1] as f32 / 255.0 / 255.0, col[2] as f32 / 255.0 / 255.0];
        let masked = style == Style::Masked;
        let big = self.hd.then(|| tex.hd.get(self.s));
        if let Some(src) = big.as_ref().and_then(|b| b.form(tex, masked)) {
            let s = self.s;
            let (bw, bh) = ((tw * s) as usize, (th * s) as usize);
            let k = [col[0] as f32 / 255.0, col[1] as f32 / 255.0, col[2] as f32 / 255.0];
            let row = (self.w * s) as usize;
            for py in dy_lo * s..dy_hi * s {
                let ty = (v * s + py).rem_euclid(bh as i32) as usize;
                let line = &src[ty * bw..(ty + 1) * bw];
                let mut tx = ((u + dx_lo) * s).rem_euclid(bw as i32) as usize;
                let at = (y * s + py) as usize * row + ((x + dx_lo) * s) as usize;
                for p in &mut self.px[at..at + ((dx_hi - dx_lo) * s) as usize] {
                    let t = line[tx];
                    tx += 1;
                    if tx == bw {
                        tx = 0;
                    }
                    let rgb = [t[0] * k[0], t[1] * k[1], t[2] * k[2]];
                    if masked {
                        cover(p, rgb, t[3]);
                    } else {
                        blend(p, rgb, style);
                    }
                }
            }
            return;
        }
        let tw_u = tw as usize;
        for dy in dy_lo..dy_hi {
            let ty = (v + dy).rem_euclid(th) as usize;
            let src = &tex.px[ty * tw_u..(ty + 1) * tw_u];
            let mut tx = (u + dx_lo).rem_euclid(tw) as usize;
            for dx in dx_lo..dx_hi {
                let t = src[tx];
                tx += 1;
                if tx == tw_u {
                    tx = 0;
                }
                if masked && t[3] == 0 {
                    continue;
                }
                let rgb = [t[0] as f32 * k[0], t[1] as f32 * k[1], t[2] as f32 * k[2]];
                self.put_unclipped(x + dx, y + dy, rgb, style);
            }
        }
    }

    /// GC.DrawStretchedTexture: the texture region (u, v, uw, vh) scaled into the destination box (nearest).
    #[allow(clippy::too_many_arguments)]
    pub fn texture_stretched(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        (u, v, uw, vh): (i32, i32, i32, i32),
        tex: &UiTex,
        style: Style,
        col: Rgb,
    ) {
        let (tw, th) = (tex.w as i32, tex.h as i32);
        if tw <= 0 || th <= 0 || w <= 0 || h <= 0 {
            return;
        }
        let (x0, y0, x1, y1) = self.clip;
        let (dx_lo, dx_hi) = ((x0 - x).max(0), (x1 - x).min(w));
        let (dy_lo, dy_hi) = ((y0 - y).max(0), (y1 - y).min(h));
        if dx_lo >= dx_hi || dy_lo >= dy_hi {
            return;
        }
        let k = [col[0] as f32 / 255.0 / 255.0, col[1] as f32 / 255.0 / 255.0, col[2] as f32 / 255.0 / 255.0];
        let masked = style == Style::Masked;
        let big = self.hd.then(|| tex.hd.get(self.s));
        if let Some(src) = big.as_ref().and_then(|b| b.form(tex, masked)) {
            let s = self.s;
            let (bw, bh) = ((tw * s) as usize, (th * s) as usize);
            let k = [col[0] as f32 / 255.0, col[1] as f32 / 255.0, col[2] as f32 / 255.0];
            let row = (self.w * s) as usize;
            // Texels of the enlarged picture per canvas pixel.
            let (rx, ry) = (uw as f32 / w as f32, vh as f32 / h as f32);
            for py in dy_lo * s..dy_hi * s {
                let fy = (v * s) as f32 + (py as f32 + 0.5) * ry - 0.5;
                let (iy, wy) = (fy.floor() as i32, fy - fy.floor());
                let (l0, l1) = ((iy.rem_euclid(bh as i32)) as usize * bw, ((iy + 1).min((v + vh) * s - 1).rem_euclid(bh as i32)) as usize * bw);
                for px in dx_lo * s..dx_hi * s {
                    let fx = (u * s) as f32 + (px as f32 + 0.5) * rx - 0.5;
                    let (ix, wx) = (fx.floor() as i32, fx - fx.floor());
                    let (a, b) = (ix.rem_euclid(bw as i32) as usize, (ix + 1).min((u + uw) * s - 1).rem_euclid(bw as i32) as usize);
                    let (p00, p10, p01, p11) = (src[l0 + a], src[l0 + b], src[l1 + a], src[l1 + b]);
                    let t: [f32; 4] = std::array::from_fn(|i| {
                        (p00[i] * (1.0 - wx) + p10[i] * wx) * (1.0 - wy) + (p01[i] * (1.0 - wx) + p11[i] * wx) * wy
                    });
                    let rgb = [t[0] * k[0], t[1] * k[1], t[2] * k[2]];
                    let p = &mut self.px[(y * s + py) as usize * row + (x * s + px) as usize];
                    if masked {
                        cover(p, rgb, t[3]);
                    } else {
                        blend(p, rgb, style);
                    }
                }
            }
            return;
        }
        for dy in dy_lo..dy_hi {
            let ty = (v + dy * vh / h).rem_euclid(th) as usize;
            for dx in dx_lo..dx_hi {
                let tx = (u + dx * uw / w).rem_euclid(tw) as usize;
                let t = tex.px[ty * tw as usize + tx];
                if masked && t[3] == 0 {
                    continue;
                }
                let rgb = [t[0] as f32 * k[0], t[1] as f32 * k[1], t[2] as f32 * k[2]];
                self.put_unclipped(x + dx, y + dy, rgb, style);
            }
        }
    }

    /// A soft drop shadow of a masked texture's shape drawn at (x, y): its silhouette offset by `off` UI units,
    /// blurred over `blur` UI units (two box passes at full resolution) and laid down as black at `opacity`.
    pub fn drop_shadow(&mut self, x: i32, y: i32, tex: &UiTex, off: (f32, f32), blur: f32, opacity: f32) {
        let s = self.s as f32;
        let (w, h) = ((self.w * self.s) as usize, (self.h * self.s) as usize);
        if w == 0 || h == 0 {
            return;
        }
        let mut m = vec![0.0f32; w * h];
        for py in 0..h {
            for px in 0..w {
                let u = ((px as f32 + 0.5) / s - x as f32 - off.0).floor() as i32;
                let v = ((py as f32 + 0.5) / s - y as f32 - off.1).floor() as i32;
                if u >= 0 && v >= 0 && (u as u32) < tex.w && (v as u32) < tex.h && tex.at(u, v)[3] > 0 {
                    m[py * w + px] = 1.0;
                }
            }
        }
        let r = ((blur * s) / 2.0).round().max(1.0) as i32;
        let mut tmp = vec![0.0f32; w * h];
        for _ in 0..2 {
            for py in 0..h {
                for px in 0..w {
                    let (mut acc, mut n) = (0.0, 0.0);
                    for k in -r..=r {
                        let q = px as i32 + k;
                        if q >= 0 && (q as usize) < w {
                            acc += m[py * w + q as usize];
                        }
                        n += 1.0;
                    }
                    tmp[py * w + px] = acc / n;
                }
            }
            for py in 0..h {
                for px in 0..w {
                    let (mut acc, mut n) = (0.0, 0.0);
                    for k in -r..=r {
                        let q = py as i32 + k;
                        if q >= 0 && (q as usize) < h {
                            acc += tmp[q as usize * w + px];
                        }
                        n += 1.0;
                    }
                    m[py * w + px] = acc / n;
                }
            }
        }
        for (p, a) in self.px.iter_mut().zip(&m) {
            let a = a * opacity;
            if a <= 0.0 {
                continue;
            }
            p[0] *= 1.0 - a;
            p[1] *= 1.0 - a;
            p[2] *= 1.0 - a;
            p[3] = a + p[3] * (1.0 - a);
        }
    }

    /// Draws a layer that's the same every frame for a key (a screen's background art for one theme and scale)
    /// once and copies it in afterwards. Only for the first thing drawn on a blank canvas.
    pub fn cached(&mut self, key: impl std::hash::Hash, draw: impl FnOnce(&mut Canvas)) {
        use std::hash::{Hash, Hasher};
        /// (Kept as bytes: a 3x screen is 2.7 million pixels.)
        type Kept = (u64, Vec<[u8; 4]>, Vec<Said>);
        static LAYERS: std::sync::Mutex<Vec<Kept>> = std::sync::Mutex::new(Vec::new());
        let mut h = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut h);
        (self.w, self.h, self.s, self.hd, hd_epoch(), noting()).hash(&mut h);
        let k = h.finish();
        if let Ok(g) = LAYERS.lock() {
            if let Some((_, px, said)) = g.iter().find(|(kk, px, _)| *kk == k && px.len() == self.px.len()) {
                self.said.extend_from_slice(said);
                for (d, s) in self.px.iter_mut().zip(px) {
                    *d = s.map(|v| v as f32 / 255.0);
                }
                return;
            }
        }
        let before = self.said.len();
        draw(self);
        if let Ok(mut g) = LAYERS.lock() {
            g.retain(|(kk, _, _)| *kk != k);
            if g.len() >= 12 {
                g.remove(0);
            }
            g.push((k, self.px.iter().map(rgba8).collect(), self.said[before.min(self.said.len())..].to_vec()));
        }
    }

    /// Ours: what's drawn at (sx, sy) copied over (dx, dy), alpha and all: a piece of a screen's art put where the
    /// art has none (a value well for a row we added).
    pub fn copy(&mut self, sx: i32, sy: i32, w: i32, h: i32, dx: i32, dy: i32) {
        if sx < 0 || sy < 0 || dx < 0 || dy < 0 || w <= 0 || h <= 0 || sx.max(dx) + w > self.w || sy.max(dy) + h > self.h {
            return;
        }
        let s = self.s as usize;
        let stride = self.w as usize * s;
        let (n, rows) = (w as usize * s, h as usize * s);
        let (from, to) = (sy as usize * s * stride + sx as usize * s, dy as usize * s * stride + dx as usize * s);
        for r in 0..rows {
            // (Last row first when it moves down, so overlapping pieces copy right.)
            let r = if to > from { rows - 1 - r } else { r } * stride;
            self.px.copy_within(from + r..from + r + n, to + r);
        }
    }

    /// Ours: darkens what's behind a box (premultiplied black "over" at `a`): DSTY_Modulated black windows.
    pub fn shade(&mut self, x: i32, y: i32, w: i32, h: i32, a: f32) {
        let (x0, y0, x1, y1) = self.clip;
        let s = self.s;
        let (xa, xb) = ((x.max(x0)) * s, ((x + w).min(x1)) * s);
        let (ya, yb) = ((y.max(y0)) * s, ((y + h).min(y1)) * s);
        let stride = (self.w * s) as usize;
        for py in ya.max(0)..yb {
            for px in xa.max(0)..xb {
                let p = &mut self.px[py as usize * stride + px as usize];
                p[0] *= 1.0 - a;
                p[1] *= 1.0 - a;
                p[2] *= 1.0 - a;
                p[3] = a + p[3] * (1.0 - a);
            }
        }
    }

    /// GC.DrawPattern with Texture'Solid': a flat box.
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, style: Style, col: Rgb) {
        let rgb = [
            col[0] as f32 / 255.0,
            col[1] as f32 / 255.0,
            col[2] as f32 / 255.0,
        ];
        let (x0, y0, x1, y1) = self.clip;
        for py in (y.max(y0))..((y + h).min(y1)) {
            for px in (x.max(x0))..((x + w).min(x1)) {
                self.put_unclipped(px, py, rgb, style);
            }
        }
    }

    /// Ours: blurs what's drawn in a box (two passes of a separable box blur, `r` UI units), then darkens it by
    /// `dim` (spoiler achievements hide their picture and text this way).
    pub fn blur(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, dim: f32) {
        let s = self.s;
        let (x0, y0) = ((x.max(0)) * s, (y.max(0)) * s);
        let (x1, y1) = (((x + w).min(self.w)) * s, ((y + h).min(self.h)) * s);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let row = (self.w * s) as usize;
        let rad = (r * s).max(1) as usize;
        let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut line: Vec<[f32; 4]> = Vec::with_capacity(bw.max(bh));
        for _pass in 0..2 {
            // Rows.
            for py in 0..bh {
                let base = (y0 as usize + py) * row + x0 as usize;
                line.clear();
                line.extend_from_slice(&self.px[base..base + bw]);
                let out = &mut self.px[base..base + bw];
                box_line(&line, rad, |i, v| out[i] = v);
            }
            // Columns.
            for px in 0..bw {
                line.clear();
                for py in 0..bh {
                    line.push(self.px[(y0 as usize + py) * row + x0 as usize + px]);
                }
                let pxs = &mut self.px;
                box_line(&line, rad, |i, v| pxs[(y0 as usize + i) * row + x0 as usize + px] = v);
            }
        }
        if dim > 0.0 {
            for py in 0..bh {
                let base = (y0 as usize + py) * row + x0 as usize;
                for p in &mut self.px[base..base + bw] {
                    for k in 0..3 {
                        p[k] *= 1.0 - dim;
                    }
                }
            }
        }
    }

    /// GC.DrawBorders: corners (TL, TR, BL, BR) at their sizes, edges (Left, Right, Top, Bottom) tiled between,
    /// centre tiled inside.
    pub fn borders(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        t: &[Option<Arc<UiTex>>; 9],
        style: Style,
        col: Rgb,
    ) {
        let dim = |i: usize| t[i].as_ref().map_or((0, 0), |t| (t.w as i32, t.h as i32));
        let (tlw, tlh) = dim(0);
        let (trw, trh) = dim(1);
        let (blw, blh) = dim(2);
        let (brw, brh) = dim(3);
        let (lw, _) = dim(4);
        let (rw, _) = dim(5);
        let (_, th) = dim(6);
        let (_, bh) = dim(7);
        let draw = |c: &mut Canvas, i: usize, dx: i32, dy: i32, dw: i32, dh: i32| {
            if let Some(tex) = &t[i] {
                if dw > 0 && dh > 0 {
                    c.texture(dx, dy, dw, dh, 0, 0, tex, style, col);
                }
            }
        };
        draw(self, 8, x + lw, y + th, w - lw - rw, h - th - bh);
        draw(self, 6, x + tlw, y, w - tlw - trw, th);
        draw(self, 7, x + blw, y + h - bh, w - blw - brw, bh);
        draw(self, 4, x, y + tlh, lw, h - tlh - blh);
        draw(self, 5, x + w - rw, y + trh, rw, h - trh - brh);
        draw(self, 0, x, y, tlw, tlh);
        draw(self, 1, x + w - trw, y, trw, trh);
        draw(self, 2, x, y + h - blh, blw, blh);
        draw(self, 3, x + w - brw, y + h - brh, brw, brh);
    }

    /// GC.DrawText (no word wrap): the string aligned in its box, glyphs drawn masked in the text colour.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        font: &UiFont,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        ha: HAlign,
        va: VAlign,
        col: Rgb,
        s: &str,
    ) {
        self.text_styled(font, x, y, w, h, ha, va, col, s, Style::Masked);
    }

    /// Read Aloud: `s` is written here (text drawn letter by letter elsewhere says so itself).
    pub fn note(&mut self, x: i32, y: i32, w: i32, h: i32, s: &str) {
        if noting() && !s.trim().is_empty() {
            let (mx, my, k) = (x + w / 2, y + h / 2, self.clip);
            if my >= k.1 && my < k.3 && mx >= k.0 && x < k.2 {
                self.said.push(((x, y, w, h), s.to_string()));
            }
        }
    }

    /// DrawText with a draw style (Canvas.Style 3 = translucent text, as the console's LOADING message).
    #[allow(clippy::too_many_arguments)]
    pub fn text_styled(
        &mut self,
        font: &UiFont,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        ha: HAlign,
        va: VAlign,
        col: Rgb,
        s: &str,
        style: Style,
    ) {
        let tw = font.width(s);
        let mut cx = match ha {
            HAlign::Left => x,
            HAlign::Center => x + (w - tw) / 2,
            HAlign::Right => x + w - tw,
        };
        let cy = match va {
            VAlign::Top => y,
            VAlign::Center => y + (h - font.height) / 2,
            VAlign::Bottom => y + h - font.height,
        };
        self.note(cx, cy, tw, font.height, s);
        if self.hd {
            self.hd_text(font, cx, cy, col, s, style);
            return;
        }
        for c in s.chars() {
            let Some((page, g)) = font.font.glyph(c) else {
                continue;
            };
            if let Some(tex) = font.pages.get(page) {
                let tex = tex.clone();
                if font.zoom == 1.0 {
                    self.texture(cx, cy, g.w, g.h, g.u, g.v, &tex, style, col);
                } else {
                    self.texture_stretched(cx, cy, font.char_width(c), (g.h as f32 * font.zoom).round() as i32, (g.u, g.v, g.w, g.h), &tex, style, col);
                }
            }
            cx += font.char_width(c);
        }
    }

    /// The pixels as RGBA8 bytes (premultiplied).
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.px.len() * 4];
        for (o, p) in out.chunks_exact_mut(4).zip(&self.px) {
            o.copy_from_slice(&rgba8(p));
        }
        out
    }

    /// `to_rgba8` written into `out` in place; true when any byte of it changed (Lean Updates: no frame-sized
    /// buffer allocated and compared).
    pub fn to_rgba8_into(&self, out: &mut Vec<u8>) -> bool {
        let n = self.px.len() * 4;
        let mut changed = out.len() != n;
        out.resize(n, 0);
        for (o, p) in out.chunks_exact_mut(4).zip(&self.px) {
            let b = rgba8(p);
            if *o != b {
                o.copy_from_slice(&b);
                changed = true;
            }
        }
        changed
    }
}

// ------------------------------------------------------------------------------------------------- HD Interface
// Ours (setting HDInterface): the original's art and lettering at the screen's own resolution instead of as blocks of
// pixels. Nothing new is shipped: pictures are enlarged with their edges followed, and the small menu fonts are redrawn
// from the player's own copy of the same typeface at its largest size, each letter where and as wide as it was.

static HD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_hd(on: bool) {
    HD.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn hd_on() -> bool {
    HD.load(std::sync::atomic::Ordering::Relaxed)
}

/// `rgb` (already times its coverage) over what's there.
#[inline(always)]
fn cover(p: &mut [f32; 4], rgb: [f32; 3], a: f32) {
    if a <= 0.0 {
        return;
    }
    let k = 1.0 - a;
    *p = [rgb[0] + p[0] * k, rgb[1] + p[1] * k, rgb[2] + p[2] * k, a + p[3] * k];
}

/// A picture enlarged s times.
/// (Each of its two forms is made when it's first drawn: nearly all art is only ever drawn one way.)
pub struct HdTex {
    s: i32,
    /// Its colours whatever the mask says (0..1, alpha 1): additive, opaque and modulated drawing.
    flat: Form,
    /// Masked: premultiplied, with a smooth edge.
    cut: Form,
}

/// Counts the pictures that have become ready: whoever keeps a drawing (a keyed window, `cached`) draws it again when
/// this moves on.
static EPOCH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn hd_epoch() -> u32 {
    EPOCH.load(std::sync::atomic::Ordering::Relaxed)
}

/// The launcher, which draws a picture and then waits: its art is enlarged on the spot, however big.
static AT_ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(cfg!(test));

#[allow(dead_code)]
pub fn enlarge_at_once() {
    AT_ONCE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Pictures up to this many pixels are enlarged on the spot (well under a millisecond).
const SMALL: usize = 2048;

type Job = Box<dyn FnOnce() + Send>;

/// Enlarges on threads of its own: a screen's whole art takes a quarter of a second, which was a stutter each time a
/// menu, an InfoLink or a computer opened for the first time.
fn in_background(job: Job) {
    static JOBS: std::sync::OnceLock<std::sync::mpsc::Sender<Job>> = std::sync::OnceLock::new();
    static LEFT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let jobs = JOBS.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let rx = Arc::new(std::sync::Mutex::new(rx));
        for _ in 0..(std::thread::available_parallelism().map_or(3, |n| n.get()) / 3).clamp(1, 4) {
            let rx = rx.clone();
            let _ = std::thread::Builder::new().name("HD art".into()).spawn(move || loop {
                let next = rx.lock().ok().and_then(|r| r.recv().ok());
                let Some(job) = next else { return };
                job();
                // (Once the last one waiting is done, so a screen changes over in one go.)
                if LEFT.fetch_sub(1, std::sync::atomic::Ordering::AcqRel) == 1 {
                    EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            });
        }
        tx
    });
    LEFT.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    let _ = jobs.send(job);
}

/// One form of an enlarged picture.
#[derive(Default)]
struct Form {
    px: std::sync::OnceLock<Vec<[f32; 4]>>,
    asked: std::sync::atomic::AtomicBool,
}

impl HdTex {
    /// The enlarged picture, or None while it's being made (draw the plain one meanwhile).
    fn form(self: &Arc<Self>, t: &UiTex, masked: bool) -> Option<&[[f32; 4]]> {
        let masked = masked && t.px.iter().any(|p| p[3] < 128);
        let form = if masked { &self.cut } else { &self.flat };
        if let Some(px) = form.px.get() {
            return Some(px);
        }
        if t.px.len() <= SMALL || AT_ONCE.load(std::sync::atomic::Ordering::Relaxed) {
            return Some(form.px.get_or_init(|| enlarge(&t.px, t.w, t.h, self.s, masked)));
        }
        if !form.asked.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let (me, px, w, h) = (self.clone(), t.px.clone(), t.w, t.h);
            in_background(Box::new(move || {
                let form = if masked { &me.cut } else { &me.flat };
                let _ = form.px.set(enlarge(&px, w, h, me.s, masked));
            }));
        }
        None
    }
}

#[derive(Default)]
pub struct HdCell(std::sync::Mutex<Option<Arc<HdTex>>>);

impl Clone for HdCell {
    fn clone(&self) -> Self {
        HdCell::default()
    }
}

impl std::fmt::Debug for HdCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HdCell")
    }
}

impl HdCell {
    fn get(&self, s: i32) -> Arc<HdTex> {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(h) = g.as_ref().filter(|h| h.s == s) {
            return h.clone();
        }
        let h = Arc::new(HdTex { s, flat: Default::default(), cut: Default::default() });
        *g = Some(h.clone());
        h
    }
}

/// Catmull-Rom weights at fraction t.
#[inline(always)]
fn cubic(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2]
}

/// Scale2x, with near-equal colours counted as equal: diagonals and corners of line art stay sharp steps half as big.
fn scale2x(src: &[[f32; 4]], w: usize, h: usize) -> Vec<[f32; 4]> {
    let same = |a: &[f32; 4], b: &[f32; 4]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs() + 2.0 * (a[3] - b[3]).abs() < 0.09;
    let mut out = vec![[0.0; 4]; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let at = |dx: i32, dy: i32| &src[(y as i32 + dy).clamp(0, h as i32 - 1) as usize * w + (x as i32 + dx).clamp(0, w as i32 - 1) as usize];
            let (e, b, d, f, hh) = (at(0, 0), at(0, -1), at(-1, 0), at(1, 0), at(0, 1));
            let mut q = [*e; 4];
            if !same(b, hh) && !same(d, f) {
                if same(d, b) {
                    q[0] = *d;
                }
                if same(b, f) {
                    q[1] = *f;
                }
                if same(d, hh) {
                    q[2] = *d;
                }
                if same(hh, f) {
                    q[3] = *f;
                }
            }
            let o = y * 2 * w * 2 + x * 2;
            out[o] = q[0];
            out[o + 1] = q[1];
            out[o + w * 2] = q[2];
            out[o + w * 2 + 1] = q[3];
        }
    }
    out
}

/// A picture s times as big: sharp edges followed (Scale2x twice, then averaged down to size, so diagonals come out
/// smooth), soft shading interpolated (bicubic); each pixel mixes the two by how hard the edges round it are.
fn enlarge(px: &[[u8; 4]], w: u32, h: u32, s: i32, masked: bool) -> Vec<[f32; 4]> {
    let (w, h, k) = (w as usize, h as usize, s as usize);
    let src: Vec<[f32; 4]> = px
        .iter()
        .map(|p| if masked && p[3] < 128 { [0.0; 4] } else { [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, 1.0] })
        .collect();
    let src = &src[..];
    let four = scale2x(&scale2x(src, w, h), w * 2, h * 2);
    let (fw, fh) = (w * 4, h * 4);
    // How hard the edges are round each texel (largest step to a neighbour).
    let mut hard = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let c = src[y * w + x];
            let mut m = 0f32;
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let n = src[ny as usize * w + nx as usize];
                m = m.max((c[0] - n[0]).abs().max((c[1] - n[1]).abs()).max((c[2] - n[2]).abs()).max((c[3] - n[3]).abs()));
            }
            hard[y * w + x] = ((m - 0.10) / 0.20).clamp(0.0, 1.0);
        }
    }
    let mut out = vec![[0f32; 4]; w * k * h * k];
    let r = 4.0 / k as f32;
    let line_of = |py: usize, row: &mut [[f32; 4]]| {
        let (y0, y1) = (py as f32 * r, (py + 1) as f32 * r);
        let sy = (py as f32 + 0.5) / k as f32 - 0.5;
        let (iy, wy) = (sy.floor() as i32, cubic(sy - sy.floor()));
        for px in 0..w * k {
            let hd = hard[(py / k) * w + px / k];
            let mut e = [0f32; 4];
            if hd > 0.0 {
                // The 4x picture averaged over this pixel.
                let (x0, x1) = (px as f32 * r, (px + 1) as f32 * r);
                let mut area = 0.0;
                let mut fy = y0.floor();
                while fy < y1 {
                    let hy = (fy + 1.0).min(y1) - fy.max(y0);
                    let line = (fy as usize).min(fh - 1) * fw;
                    let mut fx = x0.floor();
                    while fx < x1 {
                        let a = hy * ((fx + 1.0).min(x1) - fx.max(x0));
                        let q = four[line + (fx as usize).min(fw - 1)];
                        for i in 0..4 {
                            e[i] += q[i] * a;
                        }
                        area += a;
                        fx += 1.0;
                    }
                    fy += 1.0;
                }
                e = e.map(|v| v / area);
            }
            let mut b = [0f32; 4];
            if hd < 1.0 {
                let sx = (px as f32 + 0.5) / k as f32 - 0.5;
                let (ix, wx) = (sx.floor() as i32, cubic(sx - sx.floor()));
                for (j, wj) in wy.iter().enumerate() {
                    let line = (iy + j as i32 - 1).clamp(0, h as i32 - 1) as usize * w;
                    for (i, wi) in wx.iter().enumerate() {
                        let q = src[line + (ix + i as i32 - 1).clamp(0, w as i32 - 1) as usize];
                        for c in 0..4 {
                            b[c] += q[c] * wi * wj;
                        }
                    }
                }
            }
            row[px] = std::array::from_fn(|i| (e[i] * hd + b[i] * (1.0 - hd)).clamp(0.0, 1.0));
        }
    };
    for (py, row) in out.chunks_mut((w * k).max(1)).enumerate() {
        line_of(py, row);
    }
    out
}

/// One letter's coverage at a canvas scale, and its shadow's (the _DS fonts have one drawn in).
struct Letter {
    /// Cell size in canvas pixels, with `PAD` more on every side.
    w: usize,
    h: usize,
    ink: Vec<f32>,
    shadow: bool,
}

const PAD: i32 = 2;

#[derive(Default)]
pub struct HdLetters(std::sync::Mutex<std::collections::HashMap<(char, i32), Option<Arc<Letter>>>>);

impl Clone for HdLetters {
    fn clone(&self) -> Self {
        HdLetters::default()
    }
}

impl std::fmt::Debug for HdLetters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HdLetters")
    }
}

/// A bitmap letter's ink: how much of each pixel the stroke covers, and the box round it.
struct Ink {
    w: i32,
    h: i32,
    c: Vec<f32>,
    /// (x0, y0, x1, y1), edges.
    b: (f32, f32, f32, f32),
    /// Opaque dark pixels: a drawn-in shadow.
    dark: bool,
}

fn ink(font: &UiFont, ch: char) -> Option<Ink> {
    let (page, g) = font.font.glyph(ch)?;
    let t = font.pages.get(page)?;
    let mut c = vec![0f32; (g.w * g.h) as usize];
    let mut dark = false;
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, -1, -1);
    for y in 0..g.h {
        for x in 0..g.w {
            let p = t.at(g.u + x, g.v + y);
            if p[3] == 0 {
                continue;
            }
            let l = p[0].max(p[1]).max(p[2]) as f32 / 255.0;
            dark |= l < 0.25;
            c[(y * g.w + x) as usize] = l;
            if l > 0.35 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x1 >= 0).then(|| {
        // A soft edge pixel counts for the part of it that's covered.
        let (w, get) = (g.w, |x: i32, y: i32| c[(y * g.w + x) as usize]);
        let col = |x: i32| (y0..=y1).map(|y| get(x, y)).fold(0.0, f32::max);
        let line = |y: i32| (x0..=x1).map(|x| get(x, y)).fold(0.0, f32::max);
        let b = (x0 as f32 + 1.0 - col(x0), y0 as f32 + 1.0 - line(y0), x1 as f32 + col(x1), y1 as f32 + line(y1));
        Ink { w, h: g.h, b, dark, c }
    })
}

impl Ink {
    /// Bicubic coverage at a point (pixel edges at whole numbers).
    fn at(&self, x: f32, y: f32) -> f32 {
        let (sx, sy) = (x - 0.5, y - 0.5);
        let (ix, iy) = (sx.floor() as i32, sy.floor() as i32);
        let (wx, wy) = (cubic(sx - sx.floor()), cubic(sy - sy.floor()));
        let mut v = 0.0;
        for (j, wj) in wy.iter().enumerate() {
            let yy = iy + j as i32 - 1;
            if yy < 0 || yy >= self.h {
                continue;
            }
            for (i, wi) in wx.iter().enumerate() {
                let xx = ix + i as i32 - 1;
                if xx >= 0 && xx < self.w {
                    v += self.c[(yy * self.w + xx) as usize] * wi * wj;
                }
            }
        }
        v
    }

    fn area(&self) -> f32 {
        self.c.iter().sum()
    }
}

/// A letter of `font` at `s` canvas pixels a unit: from the master typeface (its ink fitted to this letter's box, its
/// strokes thinned or thickened until the letter weighs the same), else the letter's own pixels smoothed.
fn letter(font: &UiFont, ch: char, scale: i32) -> Option<Letter> {
    let s = scale as f32 * font.zoom;
    let own = ink(font, ch)?;
    let from = font.master.as_ref().and_then(|m| ink(m, ch));
    let src = from.as_ref().unwrap_or(&own);
    let (ob, sb) = (own.b, src.b);
    let (mut kx, ky) = ((sb.2 - sb.0) / (ob.2 - ob.0), (sb.3 - sb.1) / (ob.3 - ob.1));
    // The small r is a stem and a dot. The large one squashed into that had half a stem, and its curled end hanging
    // beside it: its proportions are kept and its arm is cut short instead (a little past the dot, into the gap).
    let mut end = f32::MAX;
    if ch == 'r' && kx > ky * 1.15 {
        kx = ky;
        end = ob.2 + 0.4;
    }
    // Source pixels per canvas pixel: how sharp the edge can be made.
    let step = (kx.max(ky) / s).max(0.02);
    let (w, h) = ((own.w as f32 * s).ceil() as usize + PAD as usize * 2, (own.h as f32 * s).ceil() as usize + PAD as usize * 2);
    const SUB: usize = 3;
    let sharp = (1.0 / step).clamp(1.0, 8.0);
    // Where the strokes are, SUB x SUB points a pixel: looked up once (the slow part), however often it's weighed.
    let mut at = Vec::with_capacity(w * h * SUB * SUB);
    for py in 0..h {
        for px in 0..w {
            for j in 0..SUB {
                for i in 0..SUB {
                    let x = (px as f32 + (i as f32 + 0.5) / SUB as f32 - PAD as f32) / s;
                    let y = (py as f32 + (j as f32 + 0.5) / SUB as f32 - PAD as f32) / s;
                    let q = if x > end { 0.0 } else { src.at(sb.0 + (x - ob.0) * kx, sb.1 + (y - ob.1) * ky) };
                    at.push(q - 0.5);
                }
            }
        }
    }
    let draw = |bias: f32| -> Vec<f32> {
        at.chunks_exact(SUB * SUB)
            .map(|q| q.iter().map(|q| ((q + bias) * sharp + 0.5).clamp(0.0, 1.0)).sum::<f32>() / (SUB * SUB) as f32)
            .collect()
    };
    let mut got = draw(0.0);
    if from.is_some() {
        // The same weight as the small letter, within reason.
        let want = own.area() * (s * s);
        // (Never so far that an empty pixel counts as ink: drawn small, the soft edge reaches that far, and the whole
        // cell of a thickened letter then cast its shadow, a dark box round it.)
        let most = (0.5 - 0.5 / sharp).min(0.28);
        let (mut lo, mut hi) = (-most, most);
        for _ in 0..5 {
            let mid = (lo + hi) / 2.0;
            got = draw(mid);
            if got.iter().sum::<f32>() > want {
                hi = mid;
            } else {
                lo = mid;
            }
        }
    }
    Some(Letter { w, h, ink: got, shadow: own.dark })
}

impl Canvas {
    fn hd_text(&mut self, font: &UiFont, cx: i32, cy: i32, col: Rgb, text: &str, style: Style) {
        let s = self.s;
        let mut run: Vec<(i32, Arc<Letter>)> = Vec::with_capacity(text.len());
        let mut x = cx;
        {
            let mut g = font.letters.0.lock().unwrap_or_else(|e| e.into_inner());
            for ch in text.chars() {
                let w = font.char_width(ch);
                if w == 0 {
                    continue;
                }
                if let Some(l) = g.entry((ch, s)).or_insert_with(|| letter(font, ch, s).map(Arc::new)) {
                    run.push((x, l.clone()));
                }
                x += w;
            }
        }
        let (c0, c1, c2, c3) = (self.clip.0 * s, self.clip.1 * s, self.clip.2 * s, self.clip.3 * s);
        let row = (self.w * s) as usize;
        let rgb = [col[0] as f32 / 255.0, col[1] as f32 / 255.0, col[2] as f32 / 255.0];
        // Every letter's shadow first, so none falls on the letter before it.
        for pass in 0..2 {
            for (lx, l) in &run {
                if pass == 0 && !l.shadow {
                    continue;
                }
                let off = if pass == 0 { ((s as f32 * font.zoom * 0.8).round() as i32).max(1) } else { 0 };
                let (ax, ay) = (lx * s - PAD + off, cy * s - PAD + off);
                for py in (c1 - ay).max(0)..(c3 - ay).min(l.h as i32) {
                    let at = (ay + py) as usize * row;
                    let line = &l.ink[py as usize * l.w..(py as usize + 1) * l.w];
                    for px in (c0 - ax).max(0)..(c2 - ax).min(l.w as i32) {
                        let a = line[px as usize];
                        if a <= 0.003 {
                            continue;
                        }
                        let p = &mut self.px[at + (ax + px) as usize];
                        if pass == 0 {
                            cover(p, [0.0; 3], a * 0.9);
                        } else if style == Style::Translucent {
                            blend(p, rgb.map(|v| v * a), style);
                        } else {
                            cover(p, rgb.map(|v| v * a), a);
                        }
                    }
                }
            }
        }
    }
}

#[inline(always)]
fn rgba8(p: &[f32; 4]) -> [u8; 4] {
    // (`as u8` saturates: below 0 is 0, above 255 is 255.)
    [0, 1, 2, 3].map(|c| (p[c] * 255.0 + 0.5) as u8)
}

#[inline(always)]
fn blend(p: &mut [f32; 4], rgb: [f32; 3], style: Style) {
    match style {
        Style::Translucent => {
            p[0] = (p[0] + rgb[0]).min(1.0);
            p[1] = (p[1] + rgb[1]).min(1.0);
            p[2] = (p[2] + rgb[2]).min(1.0);
        }
        Style::Modulated => {
            p[0] = (p[0] * rgb[0] * 2.0).min(1.0);
            p[1] = (p[1] * rgb[1] * 2.0).min(1.0);
            p[2] = (p[2] * rgb[2] * 2.0).min(1.0);
        }
        Style::Normal | Style::Masked => *p = [rgb[0], rgb[1], rgb[2], 1.0],
    }
}

/// Word-wrap text to a width (TextWindow with SetWordWrap): '\n' and Unreal's "|n" break lines.
pub fn wrap(font: &UiFont, text: &str, width: i32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.replace("|n", "\n").split('\n') {
        let mut cur = String::new();
        for word in para.split(' ') {
            let cand = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && font.width(&cand) > width {
                out.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = cand;
            }
        }
        out.push(cur);
    }
    out
}

static BLIND: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Colour-Blind Mode: meters go from blue (full) through yellow to orange (nearly empty).
pub fn set_blind_palette(on: bool) {
    BLIND.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Window.GetColorScaled: green above 80%, through yellow (40%) to red (10%), black at 0.
pub fn color_scaled(percent: f32) -> Rgb {
    if BLIND.load(std::sync::atomic::Ordering::Relaxed) {
        let mix = |a: Rgb, b: Rgb, t: f32| std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8);
        const FULL: Rgb = [70, 160, 255];
        const HALF: Rgb = [255, 235, 90];
        const LOW: Rgb = [255, 110, 0];
        return if percent > 0.80 {
            FULL
        } else if percent > 0.40 {
            mix(HALF, FULL, (percent - 0.40) / 0.40)
        } else if percent > 0.10 {
            mix(LOW, HALF, (percent - 0.10) / 0.30)
        } else if percent > 0.0 {
            LOW
        } else {
            [0, 0, 0]
        };
    }
    if percent > 0.80 {
        [0, 255, 0]
    } else if percent > 0.40 {
        let m = (percent - 0.40) / 0.40;
        [(255.0 - 255.0 * m) as u8, 255, 0]
    } else if percent > 0.10 {
        let m = (percent - 0.10) / 0.30;
        [255, (255.0 * m) as u8, 0]
    } else if percent > 0.0 {
        [255, 0, 0]
    } else {
        [0, 0, 0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translucent_adds_and_masked_covers() {
        let tex = UiTex {
            w: 1,
            h: 1,
            px: vec![[255, 255, 255, 255]],
            hd: Default::default(),
        };
        let mut c = Canvas::new(2, 1, 2);
        c.texture(0, 0, 2, 1, 0, 0, &tex, Style::Translucent, [100, 0, 0]);
        c.texture(0, 0, 1, 1, 0, 0, &tex, Style::Translucent, [100, 0, 0]);
        let b = c.to_rgba8();
        assert_eq!(&b[0..4], &[200, 0, 0, 0]);
        assert_eq!(&b[4 * 2..4 * 2 + 4], &[100, 0, 0, 0]);
        c.texture(1, 0, 1, 1, 0, 0, &tex, Style::Masked, [10, 20, 30]);
        let b = c.to_rgba8();
        assert_eq!(&b[4 * 2..4 * 2 + 4], &[10, 20, 30, 255]);
        // Each UI unit is a 2 x 2 block.
        assert_eq!(c.px.len(), 2 * 2 * 1 * 2);
    }

    #[test]
    fn scaled_colors_match_the_script() {
        assert_eq!(color_scaled(1.0), [0, 255, 0]);
        assert_eq!(color_scaled(0.6), [127, 255, 0]);
        assert_eq!(color_scaled(0.25), [255, 127, 0]);
        assert_eq!(color_scaled(0.05), [255, 0, 0]);
        assert_eq!(color_scaled(0.0), [0, 0, 0]);
    }
}
