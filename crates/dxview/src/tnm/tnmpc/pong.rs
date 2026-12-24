//! Pong.

use super::*;

// ------------------------------------------------------------------------------------------------ Pong

/// PongWindow: the computer on the left, the player's paddle on the right (Up / W, Down / S), T or the Start button
/// starts (and restarts) a game; every point the player wins counts toward the record (achPong).
pub struct Pong {
    pub(super) started: bool,
    pub(super) board: (f32, f32, f32, f32),
    pub(super) ball_w: f32,
    pub(super) ball_h: f32,
    pub(super) paddle_w: f32,
    pub(super) paddle_h: f32,
    pub(super) ball: (f32, f32),
    pub(super) vel: (f32, f32),
    pub(super) speed: f32,
    pub(super) p1: (f32, f32),
    pub(super) p2: (f32, f32),
    pub(super) score: (i32, i32),
    pub(super) ai_dest: f32,
    pub(super) ai_search: bool,
    pub(super) ai_speed: f32,
    pub(super) draw_tex: String,
    pub(super) font: Option<Arc<UiFont>>,
    pub(super) rng: Rng,
    pub(super) client: (i32, i32),
}

impl Pong {
    pub(super) fn new(assets: &mut RuntimeAssets, seed: u64) -> Pong {
        let d = assets.classes.defaults("PongWindow");
        let mut p = Pong {
            started: false,
            board: (num(&d, "boardX", 16.0), num(&d, "boardY", 40.0), num(&d, "boardW", 600.0), num(&d, "boardH", 400.0)),
            ball_w: num(&d, "ballW", 8.0),
            ball_h: num(&d, "ballH", 8.0),
            paddle_w: num(&d, "paddleW", 8.0),
            paddle_h: num(&d, "paddleH", 48.0),
            ball: (0.0, 0.0),
            vel: (0.0, 0.0),
            speed: 1.5,
            p1: (0.0, 0.0),
            p2: (0.0, 0.0),
            score: (0, 0),
            ai_dest: 0.0,
            ai_search: true,
            ai_speed: num(&d, "AIspeed", 2.0),
            draw_tex: path(&d, "drawTexture"),
            font: font(assets, "TNMGUI.TestTrueTypeFont").or_else(|| font(assets, "FontMenuTitle")),
            rng: Rng(seed | 1),
            client: (num(&d, "ClientWidth", 640.0) as i32, num(&d, "ClientHeight", 480.0) as i32),
        };
        p.setup();
        p
    }
    /// SetupGame.
    pub(super) fn setup(&mut self) {
        let (_, _, bw, bh) = self.board;
        self.p1 = (0.0, bh / 2.0 - self.paddle_h / 2.0);
        self.p2 = (bw - self.paddle_w, self.p1.1);
        self.score = (0, 0);
        self.ai_dest = self.p1.1;
        self.reset_ball();
    }
    /// ResetBall.
    pub(super) fn reset_ball(&mut self) {
        let (_, _, bw, bh) = self.board;
        self.ball = (bw / 2.0 - self.ball_w, bh / 2.0 - self.ball_h);
        let mut vx = self.rng.frand() * 0.5 + 0.5;
        let mut vy = (1.0 - vx * vx).max(0.0).sqrt();
        if self.rng.frand() < 0.5 {
            vx = -vx;
        }
        if self.rng.frand() < 0.5 {
            vy = -vy;
        }
        self.vel = (vx, vy);
        self.speed = 1.5;
        self.ai_search = true;
    }
    pub(super) fn start(&mut self) {
        self.started = true;
        self.setup();
    }
    pub(super) fn tick(&mut self, dt: f32, keys: &ButtonInput<KeyCode>) {
        if !self.started {
            return;
        }
        crate::tnmgames::played("PONG", dt);
        let dt = dt * 150.0;
        let (_, _, bw, bh) = self.board;
        let (bx, by) = self.ball;
        let (vx, vy) = self.vel;
        // The computer works out where the ball will meet its side, bouncing off top and bottom.
        if self.ai_search {
            let mut fubar = 0;
            if vx < 0.0 {
                let mut t1 = (self.paddle_w - bx) / vx;
                self.ai_dest = by + vy * t1;
                let mut mult = 1.0;
                let mut pos = by;
                while (self.ai_dest < 0.0 || self.ai_dest > bh - self.paddle_h) && fubar < 10 {
                    let t2 = if mult * vy < 0.0 {
                        let t = -pos / vy * mult;
                        pos = 0.0;
                        t
                    } else {
                        let t = (bh - pos) / vy * mult;
                        pos = bh - self.ball_h;
                        t
                    };
                    t1 -= t2;
                    mult = -mult;
                    self.ai_dest = pos + vy * t1 * mult;
                    fubar += 1;
                }
                if self.ai_dest - self.paddle_h / 2.0 > 0.0 {
                    self.ai_dest -= self.paddle_h / 2.0;
                }
            }
            if fubar < 10 {
                self.ai_search = false;
            }
        } else if vx > 0.0 {
            self.ai_dest = by;
        }
        let mut sp = 0.0;
        if (self.p1.1 - self.ai_dest).abs() > 3.0 {
            sp = if self.p1.1 > self.ai_dest { -self.ai_speed } else { self.ai_speed };
        }
        let ny = self.p1.1 + sp * dt;
        if ny >= 0.0 && ny <= bh - self.paddle_h {
            self.p1.1 = ny;
        }
        let up = keys.pressed(KeyCode::ArrowUp) || keys.pressed(KeyCode::KeyW);
        let down = keys.pressed(KeyCode::ArrowDown) || keys.pressed(KeyCode::KeyS);
        let sp2 = if up { -3.0 } else if down { 3.0 } else { 0.0 };
        let ny = self.p2.1 + sp2 * dt;
        if ny >= 0.0 && ny <= bh - self.paddle_h {
            self.p2.1 = ny;
        }
        let mut update = true;
        let nx = bx + vx * dt * self.speed;
        let ny = by + vy * dt * self.speed;
        if ny < 0.0 || ny + self.ball_w > bh {
            self.vel.1 = -self.vel.1;
            if self.vel.0 >= 0.0 {
                // (the computer only watches its own side)
            } else {
                self.ai_search = true;
            }
            update = false;
        }
        if nx <= self.paddle_w && ny <= self.p1.1 + self.paddle_h && ny + self.ball_h >= self.p1.1 {
            self.ball.0 = self.paddle_w + 1.0;
            self.vel.0 = -self.vel.0;
            self.speed = (self.speed * 1.1).min(10.0);
            update = false;
        }
        if nx + self.ball_w >= self.p2.0 && ny <= self.p2.1 + self.paddle_h && ny + self.ball_h >= self.p2.1 {
            self.ball.0 = self.p2.0 - self.ball_w - 1.0;
            self.vel.0 = -self.vel.0;
            self.speed = (self.speed * 1.1).min(10.0);
            self.ai_search = true;
            update = false;
        }
        if update {
            self.ball = (nx, ny);
            if self.ball.0 <= 0.0 {
                self.score.1 += 1;
                crate::tnmgames::offer("Pong", self.score.1 as i64);
                crate::tnmach::unlock("achPong");
                self.reset_ball();
            } else if self.ball.0 + self.ball_w >= bw {
                self.score.0 += 1;
                self.reset_ball();
            }
        }
    }
    pub(super) fn draw<W: KitWid>(&mut self, u: &mut Ui<W>, x: i32, y: i32) {
        let (bx, by, bw, bh) = self.board;
        let (ox, oy) = (x as f32 + bx, y as f32 + by);
        let wt = 3.0;
        let white = [255, 255, 255];
        let t = self.draw_tex.clone();
        // The border lines.
        stretch(u, &t, (ox - wt * 2.0, oy - wt * 2.0, wt, bh + wt * 3.0), Some((0, 0, 8, 8)), Style::Normal, white);
        stretch(u, &t, (ox + bw + wt, oy - wt * 2.0, wt, bh + wt * 3.0), Some((0, 0, 8, 8)), Style::Normal, white);
        stretch(u, &t, (ox - wt * 2.0, oy - wt * 2.0, bw + wt * 3.0, wt), Some((0, 0, 8, 8)), Style::Normal, white);
        stretch(u, &t, (ox - wt * 2.0, oy + bh + wt, bw + wt * 4.0, wt), Some((0, 0, 8, 8)), Style::Normal, white);
        // Paddles and ball.
        stretch(u, &t, (ox + self.p1.0, oy + self.p1.1, self.paddle_w, self.paddle_h), Some((0, 0, 8, 8)), Style::Masked, white);
        stretch(u, &t, (ox + self.p2.0, oy + self.p2.1, self.paddle_w, self.paddle_h), Some((0, 0, 8, 8)), Style::Masked, white);
        stretch(u, &t, (ox + self.ball.0, oy + self.ball.1, self.ball_w, self.ball_h), Some((0, 0, 8, 8)), Style::Masked, white);
        if let Some(f) = self.font.clone() {
            let p1 = self.score.0.to_string();
            let p2 = self.score.1.to_string();
            u.text(&f, x + 40, y + 8, 80, f.height, HAlign::Left, VAlign::Top, white, &p1);
            let px = 595 - 16 * (p2.len() as i32 - 1);
            u.text(&f, x + px, y + 8, 80, f.height, HAlign::Left, VAlign::Top, white, &p2);
        }
    }
}
