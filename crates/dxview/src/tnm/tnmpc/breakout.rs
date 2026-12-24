//! Breakout, with the mod's own levels.

use super::*;

// ------------------------------------------------------------------------------------------------ Breakout

#[derive(Clone, Default)]
pub(super) struct LevelBlock {
    pub(super) used: bool,
    pub(super) unbreakable: bool,
    pub(super) col: Rgb,
    pub(super) strength: i32,
}

#[derive(Clone, Default)]
pub(super) struct BLevel {
    pub(super) blocks: Vec<LevelBlock>,
    pub(super) name: String,
    pub(super) passcode: String,
}

/// The board's levels as the mod's BreakoutBoardTNM.InitLevels writes them (read through uscript.rs).
#[derive(Default)]
pub(super) struct Levels {
    pub(super) levels: Vec<BLevel>,
    pub(super) order: Vec<usize>,
    pub(super) count: usize,
}

pub(super) struct LevelHost<'a>(pub(super) &'a mut Levels);

impl crate::uscript::Host for LevelHost<'_> {
    fn call(&mut self, name: &str, _args: &[crate::uscript::V]) -> Option<crate::uscript::V> {
        match name {
            "cr" => Some(crate::uscript::V::Str("\n".into())),
            _ => None,
        }
    }
    fn get(&mut self, _name: &str) -> crate::uscript::V {
        crate::uscript::V::None
    }
    fn get_index(&mut self, _name: &str, _index: i64, _field: Option<&str>) -> crate::uscript::V {
        crate::uscript::V::None
    }
    fn set(&mut self, path: &str, v: &crate::uscript::V) {
        // level_count, level_order[i], levels[l].name / passcode / blocks[b].busd / bunbreakable / str / col.r|g|b
        let idx = |s: &str| -> Option<(String, usize)> {
            let (n, rest) = s.split_once('[')?;
            Some((n.to_string(), rest.trim_end_matches(']').parse().ok()?))
        };
        let parts: Vec<&str> = path.split('.').collect();
        let l = &mut *self.0;
        match parts.as_slice() {
            ["level_count"] => l.count = v.int().max(0) as usize,
            [p] => {
                if let Some((n, i)) = idx(p) {
                    if n == "level_order" && i < 100 {
                        if l.order.len() <= i {
                            l.order.resize(i + 1, 0);
                        }
                        l.order[i] = v.int().max(0) as usize;
                    }
                }
            }
            [lv, rest @ ..] => {
                let Some((n, li)) = idx(lv) else { return };
                if n != "levels" || li >= 100 {
                    return;
                }
                if l.levels.len() <= li {
                    l.levels.resize(li + 1, BLevel::default());
                }
                let level = &mut l.levels[li];
                match rest {
                    ["name"] => level.name = v.str(),
                    ["passcode"] => level.passcode = v.str(),
                    [b, field @ ..] => {
                        let Some((bn, bi)) = idx(b) else { return };
                        if bn != "blocks" || bi >= 280 {
                            return;
                        }
                        if level.blocks.len() < 280 {
                            level.blocks.resize(280, LevelBlock::default());
                        }
                        let blk = &mut level.blocks[bi];
                        match field {
                            ["bused"] => blk.used = v.truthy(),
                            ["bunbreakable"] => blk.unbreakable = v.truthy(),
                            ["str"] => blk.strength = v.int() as i32,
                            ["col", c] => {
                                let x = v.int().clamp(0, 255) as u8;
                                match *c {
                                    "r" => blk.col[0] = x,
                                    "g" => blk.col[1] = x,
                                    "b" => blk.col[2] = x,
                                    _ => {}
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// BreakoutBoardTNM's levels, run once from the player's TNMGUI.u (InitLevels calls InitLevel1..n itself when
/// the script has them; else each InitLevelN is run).
pub(super) fn load_levels(classes: &mut unreal_pkg::classes::ClassDb) -> Levels {
    let mut out = Levels::default();
    let Some(src) = classes.script_text("BreakoutBoardTNM") else { return out };
    let mut script = crate::uscript::Script::default();
    script.add_source(&src);
    let mut host = LevelHost(&mut out);
    script.call(&mut host, "initlevels", &[]);
    let lower = src.to_ascii_lowercase();
    let calls_itself = lower.contains("initlevel1()") && lower.matches("initlevel1()").count() > 1;
    if !calls_itself {
        for i in 1..=100 {
            if !lower.contains(&format!("function initlevel{i}()")) {
                break;
            }
            script.call(&mut host, &format!("initlevel{i}"), &[]);
        }
    }
    if out.order.is_empty() {
        out.order = (0..out.levels.len()).collect();
    }
    if out.count == 0 {
        out.count = out.order.len().min(out.levels.len());
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Ball,
    Block,
    Paddle,
    Powerup,
    Wall(WallSide),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum WallSide {
    Top,
    Bottom,
    Left,
    Right,
}

/// Per-kind defaults (BreakoutObject subclasses).
#[derive(Clone)]
pub(super) struct ObjDef {
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) vs: f32,
    pub(super) tex: String,
    pub(super) col: Rgb,
    pub(super) style: Style,
    pub(super) remove_amt: f32,
    pub(super) moving: bool,
    pub(super) stat: bool,
    pub(super) collidable: bool,
    pub(super) visible: bool,
    pub(super) override_draw: bool,
}

pub(super) fn obj_def(assets: &mut RuntimeAssets, class: &str) -> ObjDef {
    let d = assets.classes.defaults(class);
    ObjDef {
        w: num(&d, "W", 8.0),
        h: num(&d, "H", 8.0),
        vs: num(&d, "VS", 0.0),
        tex: path(&d, "drawTexture"),
        col: color_at(&d, "drawColor", 0).unwrap_or([255, 255, 255]),
        style: match find(&d, "drawStyle") {
            Some(Value::Byte(2)) => Style::Masked,
            Some(Value::Byte(3)) => Style::Translucent,
            _ => Style::Normal,
        },
        remove_amt: num(&d, "removeTimerAmt", 0.0),
        moving: flag(&d, "bMoving"),
        stat: flag(&d, "bStatic"),
        collidable: flag(&d, "bCollidable"),
        visible: flag(&d, "bVisible"),
        override_draw: flag(&d, "bOverrideTextureDraw"),
    }
}

#[derive(Clone)]
pub(super) struct Obj {
    pub(super) kind: Kind,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) px: f32,
    pub(super) py: f32,
    pub(super) vx: f32,
    pub(super) vy: f32,
    pub(super) vs: f32,
    pub(super) tex: String,
    pub(super) col: Rgb,
    pub(super) style: Style,
    pub(super) visible: bool,
    pub(super) stat: bool,
    pub(super) moving: bool,
    pub(super) collidable: bool,
    pub(super) override_draw: bool,
    pub(super) remove: bool,
    pub(super) remove_timer: f32,
    pub(super) remove_amt: f32,
    // ball
    pub(super) slow: bool,
    pub(super) fast: bool,
    pub(super) killer: bool,
    pub(super) superkiller: bool,
    pub(super) t_slow: f32,
    pub(super) t_fast: f32,
    pub(super) t_killer: f32,
    pub(super) t_super: f32,
    // block
    pub(super) str_max: i32,
    pub(super) str_cur: i32,
    pub(super) full_col: Rgb,
    pub(super) old: (f32, f32, f32, f32),
    pub(super) score_mult: f32,
    pub(super) broken: bool,
    pub(super) unbreakable: bool,
    // paddle
    pub(super) ball: Option<usize>,
    pub(super) ball_off: (f32, f32),
    pub(super) has_ball: bool,
    pub(super) base_w: f32,
    pub(super) invert: bool,
    pub(super) magnet: bool,
    pub(super) t_invert: f32,
    // powerup
    pub(super) power: &'static str,
    pub(super) letter: &'static str,
    pub(super) letter_col: Rgb,
}

impl Obj {
    pub(super) fn new(kind: Kind, d: &ObjDef) -> Obj {
        Obj {
            kind,
            x: 0.0,
            y: 0.0,
            w: d.w,
            h: d.h,
            px: 0.0,
            py: 0.0,
            vx: 0.0,
            vy: 0.0,
            vs: d.vs,
            tex: d.tex.clone(),
            col: d.col,
            style: d.style,
            visible: d.visible,
            stat: d.stat,
            moving: d.moving,
            collidable: d.collidable,
            override_draw: d.override_draw,
            remove: false,
            remove_timer: 0.0,
            remove_amt: d.remove_amt,
            slow: false,
            fast: false,
            killer: false,
            superkiller: false,
            t_slow: 0.0,
            t_fast: 0.0,
            t_killer: 0.0,
            t_super: 0.0,
            str_max: 1,
            str_cur: 1,
            full_col: d.col,
            old: (0.0, 0.0, 0.0, 0.0),
            score_mult: 1.0,
            broken: false,
            unbreakable: false,
            ball: None,
            ball_off: (0.0, 0.0),
            has_ball: false,
            base_w: d.w,
            invert: false,
            magnet: false,
            t_invert: 0.0,
            power: "",
            letter: "",
            letter_col: [255, 255, 255],
        }
    }
    /// IsColliding (the # operator truncates).
    pub(super) fn colliding(&self, b: &Obj) -> bool {
        if let Kind::Wall(s) = self.kind {
            return match s {
                WallSide::Top => b.y <= self.y,
                WallSide::Bottom => b.y + b.h >= self.y,
                WallSide::Left => b.x <= self.x,
                WallSide::Right => b.x + b.w >= self.x,
            };
        }
        let t = |v: f32| v.trunc();
        let (x, y, w, h) = (t(self.x), t(self.y), t(self.w), t(self.h));
        let (bx, by, bw, bh) = (t(b.x), t(b.y), t(b.w), t(b.h));
        let ox = (x >= bx && x <= bx + bw) || (bx >= x && bx <= x + w) || (x + w >= bx && x + w <= bx + bw) || (bx + bw >= x && bx + bw <= x + w);
        let oy = (y >= by && y <= by + bh) || (by >= y && by <= y + h) || (y + h >= by && y + h <= by + bh) || (by + bh >= y && by + bh <= y + h);
        ox && oy
    }
    /// CollisionSide: where B came from.
    pub(super) fn side(&self, b: &Obj) -> &'static str {
        let t = |v: f32| v.trunc();
        if !self.colliding(b) {
            "NONE"
        } else if t(b.x) + t(b.w) >= t(self.x) && t(b.px) + t(b.w) < t(self.x) {
            "LEFT"
        } else if t(b.x) <= t(self.x) + t(self.w) && t(b.px) > t(self.x) + t(self.w) {
            "RIGHT"
        } else if t(b.y) + t(b.h) >= t(self.y) && t(b.py) + t(b.h) < t(self.y) {
            "TOP"
        } else if t(b.y) <= t(self.y) + t(self.h) && t(b.py) > t(self.y) + t(self.h) {
            "BOTTOM"
        } else {
            ""
        }
    }
    pub(super) fn ball_mult(&self, balls: i32) -> f32 {
        let mut m = 1.0;
        if self.fast {
            m *= 2.0;
        }
        if self.slow {
            m *= 0.75;
        }
        if self.killer {
            m *= 0.5;
        }
        if self.superkiller {
            m *= 0.25;
        }
        if balls > 1 {
            m *= 0.75;
        }
        m
    }
    pub(super) fn paddle_mult(&self) -> f32 {
        let mut m = 1.0;
        if self.magnet {
            m *= 0.75;
        }
        if self.invert {
            m *= 1.5;
        }
        if self.w <= self.base_w * 0.5 {
            m *= 1.5;
        }
        if self.w <= self.base_w * 0.75 {
            m *= 1.5;
        }
        if self.w >= self.base_w * 1.5 {
            m *= 0.75;
        }
        if self.w >= self.base_w * 2.0 {
            m *= 0.75;
        }
        m
    }
}

pub(super) struct Defs {
    pub(super) ball: ObjDef,
    pub(super) block: ObjDef,
    pub(super) paddle: ObjDef,
    pub(super) powerup: ObjDef,
    pub(super) wall: ObjDef,
    pub(super) ball_speed: f32,
    pub(super) broken_tex: String,
    pub(super) unbreak_tex: String,
    pub(super) powerup_chance: f32,
    pub(super) letter_font: Option<Arc<UiFont>>,
    pub(super) sounds: [String; 9],
}

/// BreakoutBoard (BreakoutBoardTNM): Space launches, Left / Right or A / D move, P pauses (or, stopped, asks for a
/// passcode), Enter starts / tries the passcode, End drops the ball. Breaking every breakable block moves on to the
/// next level (a life back every second level, achBreakout); powerups fall out of broken blocks.
pub struct Breakout {
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) levels: Levels,
    pub(super) defs: Defs,
    pub(super) objs: Vec<Obj>,
    pub(super) paddle: usize,
    pub(super) running: bool,
    pub(super) paused: bool,
    pub(super) game_over: bool,
    pub(super) passcode: bool,
    pub(super) passcode_str: String,
    pub(super) block_count: i32,
    pub(super) ball_count: i32,
    pub(super) lives: i32,
    pub(super) score: i32,
    pub(super) level: usize,
    pub(super) lives_start: i32,
    pub(super) level_start: usize,
    pub(super) block_start: (f32, f32),
    pub(super) block_space: (f32, f32),
    pub(super) pending_ball: Option<f32>,
    pub(super) created: bool,
    pub(super) rng: Rng,
    // The scoreboard.
    pub(super) sb: (f32, f32, f32, f32),
    pub(super) sb_fonts: (Option<Arc<UiFont>>, Option<Arc<UiFont>>, Option<Arc<UiFont>>),
    pub(super) overlay_font: Option<Arc<UiFont>>,
    pub(super) strs: [String; 10],
    pub(super) bg: Vec<String>,
    pub(super) bg_cols: usize,
    pub(super) bg_rows: usize,
}

impl Breakout {
    /// The board (BreakoutWindow: 495 - 16 wide, 480 high) and the scoreboard to its right.
    pub const BOARD: (f32, f32) = (479.0, 480.0);

    pub(super) fn new(assets: &mut RuntimeAssets, seed: u64) -> Breakout {
        let d = assets.classes.defaults("BreakoutBoardTNM");
        let bd = assets.classes.defaults("BreakoutBlock");
        let wd = assets.classes.defaults("BreakoutWindow");
        let bg: Vec<String> = (0..16)
            .map_while(|i| match wd.iter().find(|p| p.name.eq_ignore_ascii_case("clientTextures") && p.index == i).map(|p| &p.value) {
                Some(Value::Path(p)) => Some(p.clone()),
                _ => None,
            })
            .collect();
        let snd = |n: &str| format!("TNMGUI.{n}");
        let mut b = Breakout {
            w: Self::BOARD.0,
            h: Self::BOARD.1,
            levels: load_levels(&mut assets.classes),
            defs: Defs {
                ball: obj_def(assets, "BreakoutBall"),
                block: obj_def(assets, "BreakoutBlock"),
                paddle: obj_def(assets, "BreakoutPaddle"),
                powerup: obj_def(assets, "BreakoutPowerup"),
                wall: obj_def(assets, "BreakoutWall"),
                ball_speed: num(&assets.classes.defaults("BreakoutBall"), "speedInit", 3.0),
                broken_tex: path(&bd, "BrokenTexture"),
                unbreak_tex: path(&bd, "UnbreakableTexture"),
                powerup_chance: num(&bd, "powerupChance", 0.1),
                letter_font: {
                    let lf = path(&assets.classes.defaults("BreakoutPowerup"), "letterFont");
                    font(assets, &lf)
                },
                sounds: [
                    snd("BreakoutBallHit"),
                    snd("BreakoutBallFell"),
                    snd("BreakoutUnbreakable"),
                    snd("BreakoutBlockBreak"),
                    snd("BreakoutPowerUpGood"),
                    snd("BreakoutPowerUpBad"),
                    snd("BreakoutGrowPaddle"),
                    snd("BreakoutShrinkPaddle"),
                    snd("BreakoutExtraLife"),
                ],
            },
            objs: Vec::new(),
            paddle: 0,
            running: false,
            paused: false,
            game_over: false,
            passcode: false,
            passcode_str: String::new(),
            block_count: 0,
            ball_count: 0,
            lives: 0,
            score: 0,
            level: 0,
            lives_start: num(&d, "lives_start", 2.0) as i32,
            level_start: num(&d, "level_start", 0.0) as usize,
            block_start: (num(&d, "blockStartX", 0.0), num(&d, "blockStartY", 0.0)),
            block_space: (num(&d, "blockSpaceX", 0.0), num(&d, "blockSpaceY", 0.0)),
            pending_ball: None,
            created: false,
            rng: Rng(seed | 1),
            sb: (num(&d, "scoreboardX", 16.0), num(&d, "scoreboardY", 0.0), num(&d, "scoreboardW", 160.0), num(&d, "scoreboardSpacer", 4.0)),
            sb_fonts: (
                font(assets, &path(&d, "scoreboardHeaderFont")),
                font(assets, &path(&d, "scoreboardFont")),
                font(assets, &path(&d, "scoreboardPasscodeFont")).or_else(|| font(assets, "TNMGUI.PasscodeFont")),
            ),
            overlay_font: font(assets, &path(&d, "gameOverlayFont")),
            strs: [
                text(&d, "scoreboardLivesStr"),
                text(&d, "scoreboardLevelStr"),
                text(&d, "scoreboardScoreStr"),
                text(&d, "scoreboardPasscodeStr"),
                text(&d, "strPaused1"),
                text(&d, "strPaused2"),
                text(&d, "strGameOver1"),
                text(&d, "strGameOver2"),
                text(&d, "strPasscode"),
                text(&d, "strRestart"),
            ],
            bg,
            bg_cols: num(&wd, "textureCols", 2.0) as usize,
            bg_rows: num(&wd, "textureRows", 2.0) as usize,
        };
        b.init_game();
        b
    }

    pub(super) fn snd(&self, i: usize) {
        sound(&self.defs.sounds[i]);
    }

    pub(super) fn init_game(&mut self) {
        self.objs.clear();
        self.level = self.level_start;
        self.lives = self.lives_start;
        self.created = false;
    }

    pub(super) fn level_idx(&self, l: usize) -> Option<usize> {
        if self.levels.count == 0 {
            return None;
        }
        self.levels.order.get(l % self.levels.count).copied()
    }

    /// CreateLevel.
    pub(super) fn create_level(&mut self, l: usize) {
        self.objs.retain(|o| o.kind != Kind::Block);
        self.fix_paddle();
        self.block_count = 0;
        let Some(li) = self.level_idx(l) else { return };
        let Some(level) = self.levels.levels.get(li).cloned() else { return };
        for row in 0..20 {
            for col in 0..14 {
                let Some(lb) = level.blocks.get(row * 14 + col) else { continue };
                if !lb.used {
                    continue;
                }
                let mut o = Obj::new(Kind::Block, &self.defs.block);
                o.col = lb.col;
                o.str_max = lb.strength.max(1);
                o.x = self.block_start.0 + (o.w + self.block_space.0) * col as f32;
                o.y = self.block_start.1 + (o.h + self.block_space.1) * row as f32;
                o.unbreakable = lb.unbreakable;
                if !lb.unbreakable {
                    self.block_count += 1;
                }
                // Init.
                o.str_cur = o.str_max;
                o.full_col = o.col;
                o.remove_amt = 7.5;
                if o.unbreakable {
                    o.tex = self.defs.unbreak_tex.clone();
                }
                self.objs.push(o);
            }
        }
    }

    pub(super) fn fix_paddle(&mut self) {
        if let Some(i) = self.objs.iter().position(|o| o.kind == Kind::Paddle) {
            self.paddle = i;
        }
    }

    /// CreatePaddleBall.
    pub(super) fn create_paddle_ball(&mut self) {
        self.fix_paddle();
        let (px, py, pw) = {
            let p = &self.objs[self.paddle];
            (p.x, p.y, p.w)
        };
        let mut ball = Obj::new(Kind::Ball, &self.defs.ball);
        ball.x = px + pw / 2.0 - ball.w / 2.0;
        ball.y = py - ball.h - 1.0;
        self.objs.push(ball);
        let bi = self.objs.len() - 1;
        self.get_ball(bi);
        self.ball_count += 1;
    }

    /// BreakoutPaddle.GetBall.
    pub(super) fn get_ball(&mut self, bi: usize) {
        let p = self.paddle;
        let vs = self.objs[p].vs;
        let (px, py) = (self.objs[p].x, self.objs[p].y);
        let b = &mut self.objs[bi];
        b.vx = 0.0;
        b.vy = 0.0;
        b.collidable = false;
        b.vs = vs;
        let off = (b.x - px, b.y - py);
        let p = &mut self.objs[self.paddle];
        p.ball = Some(bi);
        p.ball_off = off;
        p.has_ball = true;
    }

    /// CreateGame.
    pub(super) fn create_game(&mut self) {
        self.objs.clear();
        let mut p = Obj::new(Kind::Paddle, &self.defs.paddle);
        p.x = self.w / 2.0 - p.w / 2.0;
        p.y = self.h - p.h - 3.0;
        p.base_w = p.w;
        self.objs.push(p);
        self.paddle = 0;
        for (s, x, y, w, h) in [
            (WallSide::Top, 0.0, 0.0, self.w, 1.0),
            (WallSide::Bottom, 0.0, self.h - 1.0, self.w, 1.0),
            (WallSide::Left, 0.0, 0.0, 1.0, self.h - 1.0),
            (WallSide::Right, self.w - 1.0, 0.0, 1.0, self.h - 1.0),
        ] {
            let mut o = Obj::new(Kind::Wall(s), &self.defs.wall);
            o.x = x;
            o.y = y;
            o.w = w;
            o.h = h;
            self.objs.push(o);
        }
        self.ball_count = 0;
        self.create_paddle_ball();
        self.create_level(self.level);
        self.ball_count = 1;
        self.created = true;
    }

    pub(super) fn block_destroyed(&mut self, mult: f32) {
        self.fix_paddle();
        let pm = self.objs.get(self.paddle).map_or(1.0, |p| p.paddle_mult());
        self.score += (10.0 * (mult * pm).clamp(0.1, 4.0)) as i32;
        crate::tnmgames::offer("Breakout", self.score as i64);
        self.block_count -= 1;
        if self.block_count == 0 {
            if self.level % 2 == 1 {
                self.lives += 1;
            }
            crate::tnmach::unlock("achBreakout");
            self.next_level();
        }
    }

    pub(super) fn next_level(&mut self) {
        self.block_count = 0;
        self.objs.retain(|o| o.kind != Kind::Ball);
        self.fix_paddle();
        self.level += 1;
        let l = self.level;
        self.create_level(l);
        self.ball_count = 0;
        self.create_paddle_ball();
        self.paddle_ball_fell();
        self.ball_count = 1;
    }

    pub(super) fn paddle_ball_fell(&mut self) {
        self.fix_paddle();
        if let Some(p) = self.objs.get_mut(self.paddle) {
            p.w = p.base_w;
            p.invert = false;
            p.magnet = false;
        }
    }

    pub(super) fn ball_fell(&mut self) {
        self.ball_count -= 1;
        if self.ball_count == 0 {
            self.lives -= 1;
            if self.lives < 0 {
                self.running = false;
                self.game_over = true;
                return;
            }
            self.paddle_ball_fell();
            self.snd(1);
            self.pending_ball = Some(1.0);
        }
    }

    pub(super) fn kill(&mut self, i: usize) {
        if self.objs[i].remove {
            return;
        }
        let o = &mut self.objs[i];
        o.remove_timer = o.remove_amt;
        o.remove = true;
        if o.kind == Kind::Block {
            // PostKill.
            o.style = Style::Translucent;
            o.col = o.full_col;
            o.stat = false;
            o.collidable = false;
            o.old = (o.x, o.y, o.w, o.h);
            let unbreak = o.unbreakable;
            let mult = o.score_mult;
            let (x, y, w, h) = (o.x, o.y, o.w, o.h);
            self.snd(3);
            if !unbreak {
                self.block_destroyed(mult);
            }
            if self.rng.frand() < self.defs.powerup_chance {
                self.make_powerup(x + w / 2.0, y + h / 2.0);
            }
        }
    }

    /// BreakoutBlock.MakePowerup: one of eleven kinds, its letter and colours.
    pub(super) fn make_powerup(&mut self, cx: f32, cy: f32) {
        let mut p = Obj::new(Kind::Powerup, &self.defs.powerup);
        p.x = cx - p.w / 2.0;
        p.y = cy - p.h / 2.0;
        let (power, letter, lc, dc): (&'static str, &'static str, Rgb, Rgb) = match self.rng.rand(11) {
            0 => ("SHRINK", "S", [0, 0, 128], [255, 0, 255]),
            1 => ("GROW", "G", [0, 255, 0], [255, 255, 0]),
            2 => ("INVERT", " I", [255, 0, 0], [255, 255, 255]),
            3 => ("FAST", "F", [255, 128, 0], [64, 255, 64]),
            4 => ("SLOW", "S", [255, 255, 255], [0, 255, 0]),
            5 => ("KILLER", "K", [255, 255, 255], [128, 0, 0]),
            6 => ("SUPERKILLER", "K", [255, 0, 0], [64, 64, 64]),
            7 => ("SPLIT", "+", [255, 0, 255], [64, 64, 64]),
            8 => ("MAGNET", "M", [255, 255, 255], [0, 0, 128]),
            9 => ("SKIP", "L", [255, 255, 0], [255, 255, 255]),
            _ => ("1UP", "E", [0, 255, 0], [0, 128, 0]),
        };
        p.power = power;
        p.letter = letter;
        p.letter_col = lc;
        p.col = dc;
        self.objs.push(p);
    }

    /// BreakoutPaddle.PowerUp.
    pub(super) fn power_up(&mut self, power: &str) {
        self.fix_paddle();
        let bw = self.w;
        match power {
            "SPLIT" | "FAST" | "SLOW" | "KILLER" | "SUPERKILLER" => self.power_balls(power),
            "INVERT" => {
                let p = &mut self.objs[self.paddle];
                p.invert = true;
                p.t_invert = 10.0;
            }
            "GROW" => {
                let p = &mut self.objs[self.paddle];
                if p.w < p.base_w * 2.0 {
                    if p.w < p.base_w {
                        p.x = (p.x - (p.base_w - p.w) / 2.0).max(1.0);
                        p.w = p.base_w;
                    } else {
                        p.x = (p.x - p.base_w / 4.0).max(1.0);
                        p.w += p.base_w / 2.0;
                    }
                    if p.x + p.w > bw - 2.0 {
                        p.x = bw - 2.0 - p.w;
                    }
                }
            }
            "SHRINK" => {
                let p = &mut self.objs[self.paddle];
                if p.w > p.base_w / 2.0 {
                    if p.w > p.base_w {
                        p.x += (p.w - p.base_w) / 2.0;
                        p.w = p.base_w;
                    } else {
                        p.x += p.w / 8.0;
                        p.w -= p.w / 4.0;
                    }
                }
            }
            "MAGNET" => self.objs[self.paddle].magnet = true,
            "SKIP" => self.next_level(),
            "1UP" => self.lives += 1,
            _ => {}
        }
        match power {
            "SPLIT" | "SLOW" | "KILLER" | "SUPERKILLER" | "MAGNET" | "SKIP" => self.snd(4),
            "INVERT" | "FAST" => self.snd(5),
            "GROW" => self.snd(6),
            "SHRINK" => self.snd(7),
            "1UP" => self.snd(8),
            _ => {}
        }
    }

    /// PowerUpBalls (a split only splits the first ball).
    pub(super) fn power_balls(&mut self, pwr: &str) {
        let speed = self.defs.ball_speed;
        for i in 0..self.objs.len() {
            if self.objs[i].kind != Kind::Ball {
                continue;
            }
            match pwr {
                "SPLIT" => {
                    let (x, y) = (self.objs[i].x, self.objs[i].y);
                    for _ in 0..2 {
                        let mut b = Obj::new(Kind::Ball, &self.defs.ball);
                        b.x = x;
                        b.y = y;
                        b.vs = speed;
                        b.vx = self.rng.frand();
                        if self.rng.frand() < 0.5 {
                            b.vx = -b.vx;
                        }
                        b.vy = (1.0 - b.vx * b.vx).max(0.0).sqrt();
                        if self.rng.frand() < 0.5 {
                            b.vy = -b.vy;
                        }
                        self.objs.push(b);
                    }
                    self.ball_count += 2;
                    return;
                }
                "FAST" => {
                    let b = &mut self.objs[i];
                    if b.slow {
                        b.slow = false;
                        b.vs = speed;
                    } else {
                        b.fast = true;
                        b.t_fast = 10.0;
                        b.vs *= 1.5;
                    }
                }
                "SLOW" => {
                    let b = &mut self.objs[i];
                    if b.fast {
                        b.fast = false;
                        b.vs = speed;
                    } else {
                        b.slow = true;
                        b.t_slow = 30.0;
                        b.vs /= 1.5;
                    }
                }
                "KILLER" => {
                    let b = &mut self.objs[i];
                    b.superkiller = false;
                    b.killer = true;
                    b.t_killer = 10.0;
                    b.col = [255, 0, 0];
                }
                "SUPERKILLER" => {
                    let b = &mut self.objs[i];
                    b.killer = false;
                    b.superkiller = true;
                    b.t_super = 6.0;
                    b.col = [255, 0, 0];
                }
                _ => {}
            }
        }
    }

    /// The paddle's SetBallVelocityNormal: the further from the middle, the flatter.
    pub(super) fn paddle_bounce(p: &Obj, b: &mut Obj) {
        let dst = p.x + p.w / 2.0 - b.x - b.w / 2.0;
        let mut t = (dst.abs() / (p.w / 2.0)).clamp(0.15, 0.75);
        if dst > 0.0 {
            t = -t;
        }
        b.vx = t;
        b.vy = -(1.0 - t * t).sqrt();
    }

    /// The block's SetBallVelocityNormal by the side the ball came in from.
    pub(super) fn block_bounce(k: &Obj, b: &mut Obj) {
        let side = k.side(b);
        let t = match side {
            "TOP" | "BOTTOM" => {
                let dst = k.x + k.w / 2.0 - b.x - b.w / 2.0;
                let t = (dst.abs() / (k.w / 2.0)).clamp(0.15, 0.75);
                if b.vx < 0.0 { -t } else { t }
            }
            "LEFT" | "RIGHT" => {
                let dst = k.y + k.h / 2.0 - b.y - b.h / 2.0;
                let t = (dst.abs() / (k.h / 2.0)).clamp(0.35, 0.9);
                if b.vy < 0.0 { -t } else { t }
            }
            _ => return,
        };
        let s = (1.0 - t * t).max(0.0).sqrt();
        match side {
            "TOP" => {
                b.vx = t;
                b.vy = -s;
            }
            "BOTTOM" => {
                b.vx = t;
                b.vy = s;
            }
            "LEFT" => {
                b.vx = -s;
                b.vy = t;
            }
            _ => {
                b.vx = s;
                b.vy = t;
            }
        }
    }

    /// One object's Collide against another.
    pub(super) fn collide(&mut self, a: usize, b: usize, keys: &ButtonInput<KeyCode>) {
        let ka = self.objs[a].kind;
        let kb = self.objs[b].kind;
        match ka {
            Kind::Ball => {
                if matches!(kb, Kind::Wall(_) | Kind::Paddle) {
                    self.snd(0);
                }
                if let Kind::Wall(s) = kb {
                    match s {
                        WallSide::Bottom => {
                            self.ball_fell();
                            self.kill(a);
                        }
                        WallSide::Top => self.objs[a].vy = -self.objs[a].vy,
                        _ => self.objs[a].vx = -self.objs[a].vx,
                    }
                }
            }
            Kind::Block => {
                if kb != Kind::Ball {
                    return;
                }
                let balls = self.ball_count;
                let ball = self.objs[b].clone();
                {
                    let k = &mut self.objs[a];
                    k.score_mult = ball.ball_mult(balls);
                    if k.unbreakable {
                        k.score_mult = 2.0;
                    } else {
                        k.score_mult *= 1.0 + 0.5 * (k.str_max - 1) as f32;
                    }
                }
                let unbreak = self.objs[a].unbreakable;
                if ((ball.killer || keys.pressed(KeyCode::KeyZ)) && !unbreak) || ball.superkiller {
                    self.kill(a);
                    return;
                }
                let k = self.objs[a].clone();
                Self::block_bounce(&k, &mut self.objs[b]);
                if unbreak {
                    self.snd(2);
                    return;
                }
                self.objs[a].str_cur -= 1;
                if self.objs[a].str_cur == 0 {
                    self.kill(a);
                    return;
                }
                let broken_tex = self.defs.broken_tex.clone();
                let k = &mut self.objs[a];
                if !k.broken {
                    k.tex = broken_tex;
                    k.broken = true;
                }
                let f = (128.0 + 127.0 * k.str_cur as f32 / k.str_max as f32) / 255.0;
                k.col = k.full_col.map(|c| (c as f32 * f) as u8);
                self.snd(0);
            }
            Kind::Paddle => {
                if kb != Kind::Ball {
                    return;
                }
                let py = self.objs[a].y;
                let bh = self.objs[b].h;
                self.objs[b].y = self.objs[b].y.min(py - bh - 2.0);
                if self.objs[a].magnet && !self.objs[a].has_ball {
                    self.paddle = a;
                    self.get_ball(b);
                } else {
                    let p = self.objs[a].clone();
                    Self::paddle_bounce(&p, &mut self.objs[b]);
                }
            }
            Kind::Powerup => {
                if kb == Kind::Paddle {
                    let power = self.objs[a].power;
                    self.power_up(power);
                    self.kill(a);
                } else if matches!(kb, Kind::Wall(_)) {
                    self.kill(a);
                }
            }
            Kind::Wall(_) => {}
        }
    }

    /// UpdateChild: move, then collide with everything it now touches (and step back).
    pub(super) fn update_child(&mut self, i: usize, nx: f32, ny: f32, keys: &ButtonInput<KeyCode>) {
        {
            let o = &mut self.objs[i];
            o.px = o.x;
            o.py = o.y;
            o.x = nx;
            o.y = ny;
            if !o.collidable {
                return;
            }
        }
        let mut j = 0;
        while j < self.objs.len() && i < self.objs.len() {
            if j != i {
                let (a, b) = (&self.objs[i], &self.objs[j]);
                let skip = b.kind == Kind::Powerup
                    || (a.kind == Kind::Powerup && b.kind == Kind::Block)
                    || (a.kind == Kind::Ball && b.kind == Kind::Ball);
                if !skip && b.collidable && a.colliding(b) {
                    self.collide(i, j, keys);
                    if i < self.objs.len() && j < self.objs.len() {
                        self.collide(j, i, keys);
                    }
                    if i < self.objs.len() {
                        let o = &mut self.objs[i];
                        o.x = o.px;
                        o.y = o.py;
                    }
                }
            }
            j += 1;
        }
    }

    pub(super) fn tick(&mut self, dt: f32, keys: &ButtonInput<KeyCode>) {
        if !self.created && self.running {
            self.create_game();
        }
        if !self.running {
            return;
        }
        crate::tnmgames::played("BREAKOUT", dt);
        if let Some(t) = self.pending_ball.as_mut() {
            *t -= dt;
            if *t <= 0.0 {
                self.pending_ball = None;
                self.create_paddle_ball();
            }
        }
        let d = dt * 100.0;
        let mut i = 0;
        while i < self.objs.len() {
            if self.objs[i].remove && self.objs[i].remove_timer <= 0.0 {
                self.objs.remove(i);
                for o in self.objs.iter_mut() {
                    if let Some(b) = o.ball {
                        o.ball = if b == i { None } else if b > i { Some(b - 1) } else { Some(b) };
                    }
                }
                self.fix_paddle();
                continue;
            }
            self.update_obj(i, d, keys);
            i += 1;
        }
    }

    /// BreakoutObject.Update and each kind's PostUpdate.
    pub(super) fn update_obj(&mut self, i: usize, d: f32, keys: &ButtonInput<KeyCode>) {
        if self.objs[i].remove {
            self.objs[i].remove_timer -= d;
        }
        if self.objs[i].stat {
            return;
        }
        let (dx, dy) = {
            let o = &self.objs[i];
            if o.moving { (o.vx * o.vs * d, o.vy * o.vs * d) } else { (0.0, 0.0) }
        };
        let (nx, ny) = (self.objs[i].x + dx, self.objs[i].y + dy);
        self.update_child(i, nx, ny, keys);
        if i >= self.objs.len() {
            return;
        }
        let secs = d / 100.0;
        let speed = self.defs.ball_speed;
        match self.objs[i].kind {
            Kind::Ball => {
                let b = &mut self.objs[i];
                if b.fast {
                    b.t_fast -= secs;
                    if b.t_fast <= 0.0 {
                        b.fast = false;
                        b.vs = speed;
                    }
                }
                if b.slow {
                    b.t_slow -= secs;
                    if b.t_slow <= 0.0 {
                        b.slow = false;
                        b.vs = speed;
                    }
                }
                if b.killer {
                    b.t_killer -= secs;
                    if b.t_killer <= 0.0 {
                        b.killer = false;
                        b.col = [255, 255, 255];
                    }
                }
                if b.superkiller {
                    b.t_super -= secs;
                    if b.t_super <= 0.0 {
                        b.superkiller = false;
                        b.col = [255, 255, 255];
                    }
                }
            }
            Kind::Block => {
                let b = &mut self.objs[i];
                if b.remove && b.remove_amt > 0.0 {
                    let k = (b.remove_amt - b.remove_timer) / b.remove_amt;
                    b.x = b.old.0 + b.old.2 / 4.0 * k;
                    b.y = b.old.1 + b.old.3 / 4.0 * k;
                    b.w = b.old.2 * (1.0 - 0.5 * k);
                    b.h = b.old.3 * (1.0 - 0.5 * k);
                }
            }
            Kind::Paddle => {
                let left = keys.pressed(KeyCode::ArrowLeft) || keys.pressed(KeyCode::KeyA);
                let right = keys.pressed(KeyCode::ArrowRight) || keys.pressed(KeyCode::KeyD);
                let space = keys.pressed(KeyCode::Space);
                let p = &mut self.objs[i];
                p.vx = (right as i32 - left as i32) as f32;
                if p.invert {
                    p.t_invert -= secs;
                    p.vx = -p.vx;
                    if p.t_invert <= 0.0 {
                        p.invert = false;
                    }
                }
                if p.has_ball {
                    if let Some(bi) = p.ball {
                        let (px, py, off) = (p.x, p.y, p.ball_off);
                        if bi < self.objs.len() {
                            self.objs[bi].x = off.0 + px;
                            self.objs[bi].y = off.1 + py;
                            if space {
                                let p = self.objs[i].clone();
                                Self::paddle_bounce(&p, &mut self.objs[bi]);
                                self.objs[bi].collidable = true;
                                self.objs[bi].vs = speed;
                                self.objs[i].has_ball = false;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// VirtualKeyPressed / KeyPressed.
    pub(super) fn keys(&mut self, keys: &ButtonInput<KeyCode>, typed: &[char]) {
        if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
            if !self.running && !self.paused && !self.passcode {
                self.running = true;
                if self.game_over || !self.created {
                    self.game_over = false;
                    self.init_game();
                    self.create_game();
                }
            } else if !self.running && self.passcode {
                if !self.passcode_str.is_empty() {
                    let code = self.passcode_str.clone();
                    let hit = (0..self.levels.count).find(|&i| self.levels.order.get(i).and_then(|&li| self.levels.levels.get(li)).is_some_and(|l| l.passcode == code));
                    if let Some(l) = hit {
                        self.init_game();
                        self.level = l;
                        self.create_game();
                        self.running = true;
                        self.passcode = false;
                    } else {
                        self.passcode_str.clear();
                    }
                } else {
                    self.passcode = false;
                }
            }
        }
        if keys.just_pressed(KeyCode::KeyP) && !self.passcode {
            if self.running != self.paused {
                self.running = !self.running;
                self.paused = !self.paused;
            } else if !self.running {
                self.game_over = false;
                self.passcode = true;
                self.passcode_str.clear();
            }
        } else if self.passcode && !self.running {
            if keys.just_pressed(KeyCode::Backspace) {
                self.passcode_str.pop();
            }
            for &c in typed {
                let c = if c == '-' || c == ' ' { '_' } else { c };
                if c.is_ascii_alphanumeric() || c == '_' {
                    self.passcode_str.push(c.to_ascii_uppercase());
                }
            }
        }
        if keys.just_pressed(KeyCode::End) && self.running {
            let balls: Vec<usize> = (0..self.objs.len()).filter(|&i| self.objs[i].kind == Kind::Ball).collect();
            for b in balls {
                self.ball_fell();
                self.kill(b);
            }
        }
    }

    pub(super) fn draw<W: KitWid>(&mut self, u: &mut Ui<W>, x: i32, y: i32) {
        let (ox, oy) = (x as f32, y as f32);
        // BreakoutWindow's client pictures, cols x rows, each at its own size.
        let mut ty = y;
        for r in 0..self.bg_rows.max(1) {
            let mut tx = x;
            let mut row_h = 0;
            for c in 0..self.bg_cols.max(1) {
                let Some(p) = self.bg.get(r * self.bg_cols.max(1) + c).cloned() else { continue };
                if let Some(t) = u.hud.tex(u.assets, &p) {
                    let w = (t.w as i32).min(x + self.w as i32 - tx);
                    let h = (t.h as i32).min(y + self.h as i32 - ty);
                    if w > 0 && h > 0 {
                        u.c.texture(tx, ty, w, h, 0, 0, &t, Style::Normal, [255, 255, 255]);
                    }
                    tx += t.w as i32;
                    row_h = row_h.max(t.h as i32);
                }
            }
            ty += row_h;
        }
        for o in &self.objs {
            if !o.visible {
                continue;
            }
            let mut col = o.col;
            if let Kind::Wall(_) = o.kind {
                col = if self.running { [255, 255, 255] } else { [64, 64, 64] };
            }
            let style = o.style;
            let r = (ox + o.x.trunc(), oy + o.y.trunc(), o.w.trunc(), o.h.trunc());
            match o.kind {
                Kind::Ball if o.override_draw => stretch(u, &o.tex, r, None, style, col),
                Kind::Paddle if o.override_draw => stretch(u, &o.tex, (r.0 - 1.0, r.1, r.2 + 2.0, r.3), None, style, col),
                _ => stretch(u, &o.tex, r, None, style, col),
            }
            if o.kind == Kind::Powerup {
                if let Some(f) = self.defs.letter_font.clone() {
                    u.text(&f, (ox + o.w / 3.0 + o.x) as i32, (oy + o.h / 5.0 + o.y) as i32, o.w as i32, o.h as i32, HAlign::Left, VAlign::Top, o.letter_col, o.letter);
                }
            }
        }
        if !self.running {
            // A blue wash over the board and the message.
            u.c.fill(x, y, self.w as i32, self.h as i32, Style::Translucent, [0, 0, 96]);
            let s = &self.strs;
            let msg = if self.paused {
                format!("{}\n{}", s[4], s[5])
            } else if self.game_over {
                format!("{}\n{}", s[6], s[7])
            } else if self.passcode {
                format!("{}\n{}", s[8], self.passcode_str)
            } else {
                s[9].clone()
            };
            if let Some(f) = self.overlay_font.clone() {
                u.wrapped(&f, x, y, self.w as i32, self.h as i32, HAlign::Center, VAlign::Center, [255, 255, 255], &msg);
            }
            return;
        }
        // The scoreboard right of the board.
        let (sx, sy0, sw, sp) = self.sb;
        let sx = (ox + self.w + sx) as i32;
        let mut sy = oy + sy0;
        let name = self.level_idx(self.level).and_then(|i| self.levels.levels.get(i)).map(|l| (l.name.clone(), l.passcode.clone())).unwrap_or_default();
        if let Some(f) = self.sb_fonts.0.clone() {
            let lines = name.0.lines().count().max(1) as f32;
            u.wrapped(&f, sx, sy as i32, sw as i32, (f.height as f32 * lines) as i32 + 2, HAlign::Left, VAlign::Top, [255, 0, 0], &name.0);
            sy += f.height as f32 * lines * 1.25 + sp;
        }
        if let Some(f) = self.sb_fonts.1.clone() {
            for line in [fmt1(&self.strs[0], self.lives), fmt1(&self.strs[1], self.level + 1), fmt1(&self.strs[2], self.score)] {
                u.text(&f, sx, sy as i32, sw as i32, f.height, HAlign::Left, VAlign::Top, [255, 255, 255], &line);
                sy += f.height as f32 + sp;
            }
            sy += f.height as f32 + sp;
            if !name.1.is_empty() {
                u.text(&f, sx, sy as i32, sw as i32, f.height, HAlign::Left, VAlign::Top, [255, 255, 0], &self.strs[3]);
                sy += f.height as f32 + sp;
                let pf = self.sb_fonts.2.clone().unwrap_or(f);
                u.text(&pf, sx, sy as i32, sw as i32, pf.height, HAlign::Left, VAlign::Top, [255, 255, 0], &format!("  {}", name.1));
            }
        }
    }
}
