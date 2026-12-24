//! The packet puzzle.

use super::*;

#[derive(Clone)]
pub(super) struct Piece {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) horiz: bool,
    pub(super) vert: bool,
    pub(super) tex: String,
    pub(super) size: (i32, i32),
    pub(super) key: bool,
}

/// The layout calls (AIPuzzleGrid.InitPieces: AddPiece(type, x, y) for the puzzle number).
pub(super) struct LayoutHost {
    pub(super) number: i64,
    pub(super) kinds: Vec<String>,
    pub(super) out: Vec<(usize, i32, i32)>,
}

impl crate::uscript::Host for LayoutHost {
    fn call(&mut self, name: &str, args: &[crate::uscript::V]) -> Option<crate::uscript::V> {
        if name == "addpiece" && args.len() >= 3 {
            self.out.push((args[0].int().max(0) as usize, args[1].int() as i32, args[2].int() as i32));
            return Some(crate::uscript::V::None);
        }
        None
    }
    fn get(&mut self, name: &str) -> crate::uscript::V {
        if name == "puzzlenumber" {
            return crate::uscript::V::Int(self.number);
        }
        match self.kinds.iter().position(|k| k.eq_ignore_ascii_case(name)) {
            Some(i) => crate::uscript::V::Int(i as i64),
            None => crate::uscript::V::None,
        }
    }
    fn get_index(&mut self, _name: &str, _index: i64, _field: Option<&str>) -> crate::uscript::V {
        crate::uscript::V::None
    }
}

/// The names of an enum in script text, in order.
pub(super) fn enum_names(src: &str, name: &str) -> Vec<String> {
    let lower = src.to_ascii_lowercase();
    let Some(at) = lower.find(&format!("enum {}", name.to_ascii_lowercase())) else { return Vec::new() };
    let Some(open) = src[at..].find('{') else { return Vec::new() };
    let Some(close) = src[at + open..].find('}') else { return Vec::new() };
    src[at + open + 1..at + open + close]
        .split(',')
        .map(|w| w.split("//").next().unwrap_or("").trim().to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

/// AIPuzzleWindow (the Applications list opens its debug version, with Switch): slide the packets, each only along
/// its own axis, until the key packet reaches the exit on the right.
pub struct Packets {
    pub(super) number: i64,
    pub(super) count: i64,
    pub(super) pieces: Vec<Piece>,
    pub(super) bg: Vec<String>,
    pub(super) bg_cols: usize,
    pub(super) drag: Option<(usize, (i32, i32), (i32, i32), bool)>,
    pub(super) done: bool,
    pub(super) win_t: f32,
    pub(super) win_len: f32,
    pub(super) wait_t: f32,
    pub(super) wait_len: f32,
    pub(super) col: (Rgb, Rgb),
    pub(super) finished: bool,
    pub(super) client: (i32, i32),
    pub(super) defs: Vec<(String, Piece)>,
    pub(super) kinds: Vec<String>,
    pub(super) src: String,
    /// A story console (tnmAIPuzzle): its own layout, no Switch, and once solved two seconds of static and the
    /// screen folding shut (tnmNetworkTerminalAIPuzzle.ShowStatic) before it's done.
    pub story: bool,
    pub(super) static_t: f32,
    pub hacked: bool,
}

impl Packets {
    /// A story console's puzzle: this layout (tnmAIPuzzle.LayoutSelected).
    pub fn story(assets: &mut RuntimeAssets, layout: i64, seed: u64) -> Packets {
        let mut p = Packets::new(assets, seed);
        p.story = true;
        p.number = layout.clamp(0, (p.count - 1).max(0));
        p.reset();
        p
    }

    /// How many layouts the script has.
    pub fn layouts(&self) -> i64 {
        self.count
    }

    /// AIPuzzleWindow.PuzzleHacked: CheckForVictory(true) - the console counts as solved.
    pub fn hack_solve(&mut self) {
        if !self.done {
            self.hacked = true;
            self.done = true;
            self.win_t = 0.0;
        }
    }

    pub(super) fn new(assets: &mut RuntimeAssets, seed: u64) -> Packets {
        let wd = assets.classes.defaults("AIPuzzleWindow");
        let gd = assets.classes.defaults("AIPuzzleGrid");
        let kd = assets.classes.defaults("AIPuzzlePieceKey");
        let src = assets.classes.script_text("AIPuzzleGrid").unwrap_or_default();
        let kinds = enum_names(&src, "PieceType");
        let mut defs = Vec::new();
        for k in &kinds {
            let class = format!("AIPuzzlePiece{}", k.trim_start_matches(['p', 'P']));
            let d = assets.classes.defaults(&class);
            defs.push((
                class.clone(),
                Piece {
                    x: 0,
                    y: 0,
                    w: num(&d, "gridW", 1.0) as i32,
                    h: num(&d, "gridH", 1.0) as i32,
                    horiz: flag(&d, "bMoveHorizontal"),
                    vert: flag(&d, "bMoveVertical"),
                    tex: path(&d, "displayTexture"),
                    size: (num(&d, "textureWidth", 52.0) as i32, num(&d, "textureHeight", 50.0) as i32),
                    key: k.eq_ignore_ascii_case("pKey"),
                },
            ));
        }
        let bg: Vec<String> = (0..8)
            .map_while(|i| match gd.iter().find(|p| p.name.eq_ignore_ascii_case("backgroundTextures") && p.index == i).map(|p| &p.value) {
                Some(Value::Path(p)) => Some(p.clone()),
                _ => None,
            })
            .collect();
        // How many layouts the script has: the highest `case n:` of InitPieces' switch, plus one.
        let count = src
            .to_ascii_lowercase()
            .split("case ")
            .skip(1)
            .filter_map(|c| c.split(':').next().and_then(|n| n.trim().parse::<i64>().ok()))
            .max()
            .map_or(13, |m| m + 1);
        let mut p = Packets {
            number: (seed % count.max(1) as u64) as i64,
            count,
            pieces: Vec::new(),
            bg,
            bg_cols: num(&gd, "backgroundTextureCols", 2.0) as usize,
            drag: None,
            done: false,
            win_t: 0.0,
            win_len: num(&kd, "winTime", 1.0),
            wait_t: 0.0,
            wait_len: num(&kd, "wintimewait", 0.6),
            col: (color_at(&kd, "col", 0).unwrap_or([255, 255, 255]), color_at(&kd, "colwin", 0).unwrap_or([255, 0, 255])),
            finished: false,
            client: (num(&wd, "ClientWidth", 468.0) as i32, num(&wd, "ClientHeight", 394.0) as i32),
            defs,
            kinds,
            src,
            story: false,
            static_t: 0.0,
            hacked: false,
        };
        p.reset();
        p
    }

    /// ResetPuzzle / InitPieces.
    pub(super) fn reset(&mut self) {
        let mut host = LayoutHost { number: self.number, kinds: self.kinds.clone(), out: Vec::new() };
        let mut script = crate::uscript::Script::default();
        script.add_source(&self.src);
        script.call(&mut host, "initpieces", &[]);
        self.pieces = host
            .out
            .into_iter()
            .filter_map(|(k, x, y)| {
                let mut p = self.defs.get(k)?.1.clone();
                p.x = x;
                p.y = y;
                Some(p)
            })
            .take(32)
            .collect();
        self.drag = None;
        self.done = false;
        self.finished = false;
        self.win_t = 0.0;
        self.wait_t = self.wait_len;
    }

    pub(super) fn switch(&mut self) {
        self.number = (self.number + 1) % self.count.max(1);
        self.reset();
    }

    /// GridCoordinates.
    pub(super) fn coords(x: i32, y: i32) -> (i32, i32) {
        (12 + x * 66, 12 + y * 64)
    }

    /// FindGridSquare (70-unit cells).
    pub(super) fn cell(p: (i32, i32)) -> (i32, i32) {
        let f = |v: i32| (1..6).find(|i| v < 70 * i).unwrap_or(6) - 1;
        (f(p.0), f(p.1))
    }

    /// AttemptMove: one cell at a time, inside the 6 x 6 grid, onto free cells only.
    pub(super) fn attempt(&mut self, i: usize, x: i32, y: i32) -> bool {
        let p = &self.pieces[i];
        if self.done || x < 0 || x + p.w > 6 || y < 0 || y + p.h > 6 || (x - p.x).abs() + (y - p.y).abs() > 1 {
            return false;
        }
        let mut cells = [0u8; 36];
        for (j, q) in self.pieces.iter().enumerate() {
            if j != i {
                for c in 0..q.h {
                    for r in 0..q.w {
                        if let Some(v) = cells.get_mut(((q.y + c) * 6 + q.x + r) as usize) {
                            *v += 1;
                        }
                    }
                }
            }
        }
        for c in 0..p.h {
            for r in 0..p.w {
                if cells.get(((y + c) * 6 + x + r) as usize).is_none_or(|v| *v > 0) {
                    return false;
                }
            }
        }
        let p = &mut self.pieces[i];
        p.x = x;
        p.y = y;
        true
    }

    pub(super) fn tick(&mut self, dt: f32, ptr: Pointer) -> bool {
        crate::tnmgames::played("RUSHHOUR", dt);
        if self.done {
            // The key packet fades to its win colour, a pause, then the win.
            if self.win_t < 1.0 {
                self.win_t = (self.win_t + dt / self.win_len.max(0.01)).min(1.0);
            } else if self.wait_t > 0.0 {
                self.wait_t -= dt;
            } else if !self.finished {
                self.finished = true;
                sound("TNMGUI.AIPuzzle_WinGame");
                crate::tnmach::unlock("achAIPuzzle");
                if !self.story {
                    return true;
                }
            } else if self.story {
                // ShowStatic: 2 s of static, then 0.5 s of it folding shut.
                self.static_t += dt;
                return self.static_t >= 2.5;
            }
            return false;
        }
        let Some(m) = ptr.pos else { return false };
        if ptr.pressed && self.drag.is_none() {
            let hit = self.pieces.iter().position(|p| {
                let (px, py) = Self::coords(p.x, p.y);
                m.0 >= px && m.1 >= py && m.0 < px + p.size.0 && m.1 < py + p.size.1
            });
            if let Some(i) = hit {
                let c = Self::cell(m);
                let p = &self.pieces[i];
                self.drag = Some((i, (c.0 - p.x, c.1 - p.y), (p.x, p.y), false));
                sound("TNMGUI.AIPuzzle_GrabPacket");
            }
        }
        if let Some((i, off, og, mut moved)) = self.drag {
            if !ptr.down {
                self.drag = None;
                if moved {
                    sound("TNMGUI.AIPuzzle_PlacePacket");
                    if self.pieces[i].key && self.pieces[i].x == 4 {
                        self.done = true;
                        self.win_t = 0.0;
                    }
                }
                return false;
            }
            let c = Self::cell(m);
            let (horiz, vert) = (self.pieces[i].horiz, self.pieces[i].vert);
            if horiz {
                let nx = (c.0 - off.0).max(0);
                let (px, py) = (self.pieces[i].x, self.pieces[i].y);
                let step = px + (nx - px).signum();
                if nx != px && self.attempt(i, step, py) {
                    moved = true;
                }
            }
            if vert {
                let ny = (c.1 - off.1).max(0);
                let (px, py) = (self.pieces[i].x, self.pieces[i].y);
                let step = py + (ny - py).signum();
                if ny != py && self.attempt(i, px, step) {
                    moved = true;
                }
            }
            if (self.pieces[i].x, self.pieces[i].y) == og {
                moved = false;
            }
            self.drag = Some((i, off, og, moved));
        }
        false
    }

    pub(super) fn draw<W: KitWid>(&mut self, u: &mut Ui<W>, x: i32, y: i32) {
        if self.story && self.finished {
            // tnmStaticWindow over the whole client, shrinking to a line in its last half second.
            let (w, h) = self.client;
            let k = ((2.5 - self.static_t) / 0.5).clamp(0.0, 1.0);
            let sh = if self.static_t < 2.0 { h } else { (h as f32 * k) as i32 };
            let top = y + (h - sh) / 2;
            let mut s = (self.static_t * 1000.0) as u32 | 1;
            for by in (0..sh).step_by(4) {
                for bx in (0..w).step_by(4) {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    let v = (s & 0xff) as u8;
                    u.c.fill(x + bx, top + by, 4, 4, Style::Normal, [v, v, v]);
                }
            }
            return;
        }
        let mut tx = x;
        let mut ty = y;
        let mut row_h = 0;
        for (k, b) in self.bg.clone().iter().enumerate() {
            if k > 0 && k % self.bg_cols.max(1) == 0 {
                tx = x;
                ty += row_h;
                row_h = 0;
            }
            if let Some(t) = u.hud.tex(u.assets, b) {
                u.c.texture(tx, ty, t.w as i32, t.h as i32, 0, 0, &t, Style::Normal, [255, 255, 255]);
                tx += t.w as i32;
                row_h = row_h.max(t.h as i32);
            }
        }
        for p in self.pieces.clone() {
            let (px, py) = Self::coords(p.x, p.y);
            let col = if p.key && self.done {
                let k = self.win_t;
                let (a, b) = self.col;
                [0, 1, 2].map(|i| (a[i] as f32 * (1.0 - k) + b[i] as f32 * k) as u8)
            } else if p.key {
                self.col.0
            } else {
                [255, 255, 255]
            };
            stretch(u, &p.tex, ((x + px) as f32, (y + py) as f32, p.size.0 as f32, p.size.1 as f32), None, Style::Masked, col);
        }
    }
}
