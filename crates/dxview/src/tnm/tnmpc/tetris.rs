//! The falling blocks.

use super::*;

// ------------------------------------------------------------------------------------------------ Tetris

/// The mod's pieces (TetrisWindow.DefaultShapes, run through uscript.rs: each AddPosition(piece, x, y)).
pub(super) struct ShapeHost(pub(super) Vec<Vec<(i32, i32)>>);

/// The pieces with their widths and heights in cells.
pub(super) fn load_shapes(classes: &mut unreal_pkg::classes::ClassDb) -> Vec<(Vec<(i32, i32)>, i32, i32)> {
    let mut shapes = ShapeHost(Vec::new());
    if let Some(src) = classes.script_text("TetrisWindow") {
        let mut s = crate::uscript::Script::default();
        s.add_source(&src);
        s.call(&mut shapes, "defaultshapes", &[]);
    }
    shapes
        .0
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(|p| {
            let w = p.iter().map(|q| q.0 + 1).max().unwrap_or(1);
            let h = p.iter().map(|q| q.1 + 1).max().unwrap_or(1);
            (p, w, h)
        })
        .collect()
}

impl crate::uscript::Host for ShapeHost {
    fn call(&mut self, name: &str, args: &[crate::uscript::V]) -> Option<crate::uscript::V> {
        if name == "addposition" && args.len() >= 3 {
            let (p, x, y) = (args[0].int().clamp(0, 9) as usize, args[1].int() as i32, args[2].int() as i32);
            if self.0.len() <= p {
                self.0.resize(p + 1, Vec::new());
            }
            if self.0[p].len() < 10 {
                self.0[p].push((x, y));
            }
            return Some(crate::uscript::V::None);
        }
        None
    }
    fn get(&mut self, _name: &str) -> crate::uscript::V {
        crate::uscript::V::None
    }
    fn get_index(&mut self, _name: &str, _index: i64, _field: Option<&str>) -> crate::uscript::V {
        crate::uscript::V::None
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct PBlock {
    pub(super) loc: (i32, i32),
    pub(super) rel: (i32, i32),
    pub(super) col: Rgb,
    pub(super) id: usize,
}

impl PBlock {
    pub(super) fn pos(&self) -> (i32, i32) {
        (self.loc.0 + self.rel.0, self.loc.1 + self.rel.1)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Cell {
    pub(super) occupied: bool,
    pub(super) col: Rgb,
    pub(super) id: usize,
}

/// TetrisWindow: a 10 x 18 well; Left / Right or A / D move, Up / W turns, Down / S drops faster, Ctrl drops the
/// piece; T or Start starts (and pauses). Every cleared line scores (lines left x 10 x level, achTetris); a level
/// every LinesPerLevel lines, faster, with new shades.
pub struct Tetris {
    pub(super) started: bool,
    pub(super) shapes: Vec<(Vec<(i32, i32)>, i32, i32)>,
    pub(super) last_played: Vec<i32>,
    pub(super) colors: Vec<Rgb>,
    pub(super) base_colors: Vec<Rgb>,
    pub(super) cells: [Cell; 180],
    pub(super) player: Vec<PBlock>,
    pub(super) pending: Vec<PBlock>,
    pub(super) pending_shape: Option<usize>,
    pub(super) level: i32,
    pub(super) lines_left: i32,
    pub(super) speed: f32,
    pub(super) time_left: f32,
    pub(super) key_time: f32,
    pub(super) rotate_up: bool,
    pub(super) lines_per_level: i32,
    pub(super) speed_base: f32,
    pub(super) speed_level: f32,
    pub(super) speed_key: f32,
    pub(super) score: i32,
    pub(super) current: i32,
    pub(super) fast_piece: i32,
    pub(super) block_tex: String,
    pub(super) block_size: (i32, i32),
    pub(super) board_pos: (i32, i32),
    pub(super) sb: (f32, f32, f32, f32),
    pub(super) fonts: (Option<Arc<UiFont>>, Option<Arc<UiFont>>),
    pub(super) strs: [String; 3],
    pub(super) rng: Rng,
    pub(super) sounds: [String; 3],
    pub(super) client: (i32, i32),
}

impl Tetris {
    pub(super) fn new(assets: &mut RuntimeAssets, seed: u64) -> Tetris {
        let d = assets.classes.defaults("TetrisWindow");
        let shapes = load_shapes(&mut assets.classes);
        let mut colors = Vec::new();
        for i in 0..20 {
            match color_at(&d, "ColorList", i) {
                Some(c) => colors.push(c),
                None => break,
            }
        }
        let n_colors = num(&d, "ColorListLength", colors.len() as f32) as usize;
        colors.truncate(n_colors.max(1).min(colors.len().max(1)));
        if colors.is_empty() {
            colors.push([255, 255, 255]);
        }
        let n = shapes.len();
        Tetris {
            started: false,
            last_played: vec![0; n],
            shapes,
            base_colors: colors.clone(),
            colors,
            cells: [Cell::default(); 180],
            player: Vec::new(),
            pending: Vec::new(),
            pending_shape: None,
            level: 1,
            lines_left: num(&d, "LinesPerLevel", 10.0) as i32,
            speed: 0.0,
            time_left: 1.0,
            key_time: 0.0,
            rotate_up: true,
            lines_per_level: num(&d, "LinesPerLevel", 10.0) as i32,
            speed_base: num(&d, "SpeedBase", 1.0),
            speed_level: num(&d, "SpeedLevelIncrease", 0.5),
            speed_key: num(&d, "SpeedKeyMultiplier", 10.0),
            score: 0,
            current: 0,
            fast_piece: -1,
            block_tex: path(&d, "BlockTexture"),
            block_size: pair(&d, "BlockSize", (24, 24)),
            board_pos: pair(&d, "BoardPos", (11, 0)),
            sb: (num(&d, "scoreboardX", 16.0), num(&d, "scoreboardY", 0.0), num(&d, "scoreboardW", 160.0), num(&d, "scoreboardSpacer", 4.0)),
            fonts: (font(assets, &path(&d, "scoreboardHeaderFont")), font(assets, &path(&d, "scoreboardFont"))),
            strs: [text(&d, "scoreboardHeaderStr"), text(&d, "scoreboardLevelStr"), text(&d, "scoreboardScoreStr")],
            rng: Rng(seed | 1),
            sounds: ["TNMGUI.Tetris_Rotate".into(), "TNMGUI.Tetris_Land".into(), "TNMGUI.Tetris_RemoveLine".into()],
            client: (num(&d, "ClientWidth", 287.0) as i32, num(&d, "ClientHeight", 480.0) as i32),
        }
    }

    pub fn title_suffix(&self) -> String {
        format!(" - {}/{}", self.score, crate::tnmgames::high("Tetris"))
    }

    pub(super) fn idx(row: i32, col: i32) -> usize {
        (row * 10 + col).clamp(0, 179) as usize
    }
    pub(super) fn occupied(&self, row: i32, col: i32) -> bool {
        (0..18).contains(&row) && (0..10).contains(&col) && self.cells[Self::idx(row, col)].occupied
    }

    /// GameOver.
    pub(super) fn game_over(&mut self) {
        self.cells = [Cell::default(); 180];
        self.player.clear();
        self.pending.clear();
        self.speed = 0.0;
        self.started = false;
        self.score = 0;
        self.level = 1;
        self.pending_shape = None;
        self.last_played.iter_mut().for_each(|v| *v = 0);
    }

    pub(super) fn piece(&self, shape: usize, x0: i32) -> Vec<PBlock> {
        let Some((pos, w, h)) = self.shapes.get(shape) else { return Vec::new() };
        let col = self.colors.get(shape).copied().unwrap_or([255, 255, 255]);
        pos.iter().map(|&rel| PBlock { rel, loc: (x0 - w / 2, -h), col, id: shape }).collect()
    }

    pub(super) fn tick(&mut self, dt: f32, keys: &ButtonInput<KeyCode>) {
        if !self.started || self.shapes.is_empty() {
            return;
        }
        crate::tnmgames::played("TETRIS", dt);
        let speed_down = keys.pressed(KeyCode::ArrowDown) || keys.pressed(KeyCode::KeyS);
        let mut rotate = keys.pressed(KeyCode::ArrowUp) || keys.pressed(KeyCode::KeyW);
        self.rotate_up = self.rotate_up || !rotate;
        rotate = rotate && self.rotate_up;
        let left = keys.pressed(KeyCode::ArrowLeft) || keys.pressed(KeyCode::KeyA);
        let right = keys.pressed(KeyCode::ArrowRight) || keys.pressed(KeyCode::KeyD);
        let drop = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        if drop && self.fast_piece == -1 {
            self.fast_piece = self.current;
        } else if !drop {
            self.fast_piece = -1;
        }
        self.key_time -= dt;
        if self.key_time <= 0.0 {
            if rotate {
                self.rotate_up = false;
            }
            let entered = self.player.first().is_some_and(|b| b.loc.1 >= 0);
            if rotate && !self.player.is_empty() {
                let off = self.player.iter().map(|b| b.rel.1).max().unwrap_or(0).max(0);
                let ok = self.player.iter().all(|b| {
                    let r = (off - b.rel.1, b.rel.0);
                    let (x, y) = (b.loc.0 + r.0, b.loc.1 + r.1);
                    (0..10).contains(&x) && (!entered || ((0..18).contains(&y) && !self.occupied(y, x)))
                });
                if ok {
                    for b in self.player.iter_mut() {
                        b.rel = (off - b.rel.1, b.rel.0);
                    }
                    sound(&self.sounds[0]);
                }
            }
            let minx = self.player.iter().map(|b| b.pos().0).min().unwrap_or(10).min(10);
            let mut move_left = left && minx > 0;
            let maxx = self.player.iter().map(|b| b.pos().0).max().unwrap_or(0).max(0);
            let mut move_right = right && maxx < 9;
            if entered {
                for b in &self.player {
                    let (x, y) = b.pos();
                    if move_left && self.occupied(y, x - 1) {
                        move_left = false;
                    }
                    if move_right && self.occupied(y, x + 1) {
                        move_right = false;
                    }
                }
            }
            for b in self.player.iter_mut() {
                if move_left {
                    b.loc.0 -= 1;
                }
                if move_right {
                    b.loc.0 += 1;
                }
            }
            self.key_time = 0.08;
        }
        let mut mult = self.speed_base + self.speed;
        if speed_down && mult < self.speed_key {
            mult = self.speed_key;
        }
        self.time_left -= dt * mult;
        let fast = drop && self.fast_piece == self.current && ((dt * 100.0) % 3.0 > 0.0);
        if self.time_left > 0.0 && !fast {
            return;
        }
        let mut landed = self.player.is_empty();
        for b in &self.player {
            let (x, y) = b.pos();
            if !landed && y + 1 >= 0 && (y == 17 || self.occupied(y + 1, x)) {
                landed = true;
            }
        }
        let mut sound_land = false;
        let mut sound_line = false;
        if landed {
            for b in self.player.clone() {
                let (x, y) = b.pos();
                if y < 0 {
                    self.game_over();
                    return;
                }
                self.cells[Self::idx(y, x)] = Cell { occupied: true, col: b.col, id: b.id };
            }
            // The next piece: the waiting one (a shape not seen for twice the number of shapes comes next).
            let shape = self.pending_shape.unwrap_or_else(|| self.rng.rand(self.shapes.len() as i32) as usize);
            self.player = self.piece(shape, 5);
            self.last_played.iter_mut().for_each(|v| *v += 1);
            let n = self.shapes.len() as i32;
            let mut next = self.last_played.iter().position(|&v| v > n * 2);
            if next.is_none() {
                next = Some(self.rng.rand(n) as usize);
            }
            let next = next.unwrap();
            self.last_played[next] = 0;
            self.pending_shape = Some(next);
            self.pending = self.piece(next, 0);
            sound_land = true;
            self.current += 1;
        } else {
            for b in self.player.iter_mut() {
                b.loc.1 += 1;
            }
        }
        // Full lines, from the bottom up (a line is checked again after the rows above fall into it).
        let mut cleared = 0;
        let mut i = 1;
        while i <= 18 {
            let row = 18 - i;
            if (0..10).all(|c| self.cells[Self::idx(row, c)].occupied) {
                self.score += self.lines_left * 10 * self.level;
                crate::tnmgames::offer("Tetris", self.score as i64);
                crate::tnmach::unlock("achTetris");
                cleared += 1;
                sound_line = true;
                for r in (0..=row).rev() {
                    for c in 0..10 {
                        self.cells[Self::idx(r, c)] = if r == 0 { Cell::default() } else { self.cells[Self::idx(r - 1, c)] };
                    }
                }
                continue;
            }
            i += 1;
        }
        if cleared >= self.lines_left {
            let over = cleared - self.lines_left;
            self.lines_left = self.lines_per_level - over;
            self.speed += self.speed_level;
            self.level += 1;
            for (k, c) in self.colors.iter_mut().enumerate() {
                let base = self.base_colors[k];
                for ch in 0..3 {
                    if base[ch] != 0 {
                        c[ch] = (92.0 + self.rng.rand(164) as f32 * (base[ch] as f32 / 255.0)) as u8;
                    }
                }
            }
            for cell in self.cells.iter_mut() {
                cell.col = self.colors.get(cell.id).copied().unwrap_or(cell.col);
            }
            for b in self.player.iter_mut() {
                b.col = self.colors.get(b.id).copied().unwrap_or(b.col);
            }
        } else {
            self.lines_left -= cleared;
        }
        self.time_left = 1.0;
        if sound_line {
            sound(&self.sounds[2]);
        } else if sound_land {
            sound(&self.sounds[1]);
        }
    }

    pub(super) fn draw<W: KitWid>(&mut self, u: &mut Ui<W>, x: i32, y: i32) {
        let (bw, bh) = self.block_size;
        let tex = self.block_tex.clone();
        let cell_at = |px: i32, py: i32| (x + px, y + py);
        let draw_block = |u: &mut Ui<W>, (px, py): (i32, i32), col: Rgb, style: Style| {
            stretch(u, &tex, (px as f32, py as f32, bw as f32, bh as f32), Some((0, 0, 32, 32)), style, col);
        };
        let to_coord = |p: (i32, i32)| ((p.0 + 1) * bw + self.board_pos.0, (p.1 + 1) * bh + self.board_pos.1);
        u.c.fill(x, y, self.client.0, self.client.1, Style::Normal, [0, 0, 0]);
        // The grey frame.
        for i in 0..=10 {
            draw_block(u, cell_at(11 + i * 24, 24), [48, 48, 48], Style::Normal);
            draw_block(u, cell_at(11 + i * 24, 480), [48, 48, 48], Style::Normal);
        }
        for i in 0..19 {
            draw_block(u, cell_at(11, 24 + i * 24), [48, 48, 48], Style::Normal);
            draw_block(u, cell_at(275, 24 + i * 24), [48, 48, 48], Style::Normal);
        }
        draw_block(u, cell_at(275, 24 + 19 * 24), [48, 48, 48], Style::Normal);
        for r in 0..18 {
            for c in 0..10 {
                let cell = self.cells[Self::idx(r, c)];
                if cell.occupied {
                    let (px, py) = to_coord((c, r));
                    draw_block(u, cell_at(px, py), cell.col, Style::Normal);
                }
            }
        }
        // The ghost: where the piece would land.
        if !self.player.is_empty() {
            let mut drop = 0;
            'down: for j in 1..20 {
                for b in &self.player {
                    let (bx, by) = b.pos();
                    if by + j >= 0 && (by >= 17 || by + j > 17 || self.occupied(by + j, bx)) {
                        break 'down;
                    }
                }
                drop = j;
            }
            for b in &self.player {
                let (bx, by) = b.pos();
                if b.loc.0 >= 0 && b.loc.0 < 10 && b.loc.1 + drop >= 0 && b.loc.1 + drop < 18 {
                    let col = [b.col[0].max(96 * 2) / 2, b.col[1].max(96 * 2) / 2, b.col[2].max(96 * 2) / 2];
                    let col = [col[0].max(96), col[1].max(96), col[2].max(96)];
                    let (px, py) = to_coord((bx, by + drop));
                    draw_block(u, cell_at(px, py), col, Style::Masked);
                }
            }
            for b in &self.player {
                if b.loc.0 >= 0 && b.loc.0 < 10 && b.loc.1 >= 0 && b.loc.1 < 18 {
                    let (px, py) = to_coord(b.pos());
                    draw_block(u, cell_at(px, py), b.col, Style::Translucent);
                }
            }
        }
        // The scoreboard, then the next piece under it.
        let (sx, sy0, sw, sp) = self.sb;
        let sx = x + self.client.0 + sx as i32;
        let mut sy = y as f32 + sy0;
        if let Some(f) = self.fonts.0.clone() {
            u.text(&f, sx, sy as i32, sw as i32, f.height, HAlign::Left, VAlign::Top, [0, 0, 255], &self.strs[0]);
            sy += f.height as f32 * 1.25 + sp;
        }
        if let Some(f) = self.fonts.1.clone() {
            for line in [fmt1(&self.strs[1], self.level), fmt1(&self.strs[2], self.score)] {
                u.text(&f, sx, sy as i32, sw as i32, f.height, HAlign::Left, VAlign::Top, [255, 255, 255], &line);
                sy += f.height as f32 + sp;
            }
        }
        for b in self.pending.clone() {
            let (px, py) = to_coord(b.pos());
            draw_block(u, (sx + 16 + px, y + sy0 as i32 + 112 + py), b.col, Style::Normal);
        }
    }

}
