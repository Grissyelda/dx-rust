//! Which games a terminal has, and Lights Out.

use super::*;

/// tnmComputerScreenGames: the game kinds (TNM2DGameType 1..14) and the screens they open.
pub(super) const TNM_GAME_ACTIONS: [&str; 14] =
    ["PONG", "TETRIS", "BREAKOUT", "LIGHTSOUT", "TEXTGAME", "REALIRC", "FAKEIRC", "DXIGAME", "DXEGAME", "ABIGAME", "HTML", "RUSHHOUR", "WHOIS", "IDLE"];

/// The games of ours (the rest of the mod's computer games aren't ported yet: their buttons stay greyed).
pub(super) fn tnm_game_ported(action: &str) -> bool {
    matches!(action, "LIGHTSOUT" | "PONG" | "TETRIS" | "BREAKOUT" | "RUSHHOUR" | "TEXTGAME" | "HTML" | "WHOIS" | "IDLE")
        || crate::tnmconsole::is_console(action)
}

/// tnmComputers: the games[] it offers (none unless bHasGames).
pub(super) fn tnm_games(lvl: &dx_level::Level, actor: usize) -> Vec<u8> {
    let Some(a) = lvl.actors.get(actor) else { return Vec::new() };
    if !crate::tnmmode::active() || !matches!(unreal_pkg::props::find(&a.props, "bHasGames"), Some(Value::Bool(true))) {
        return Vec::new();
    }
    let mut g: Vec<(u32, u8)> = a
        .props
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case("games"))
        .filter_map(|p| match p.value {
            Value::Byte(b) if b > 0 => Some((p.index, b)),
            _ => None,
        })
        .collect();
    g.sort();
    // The list stops at the first empty slot (games[i] != 0).
    let mut out = Vec::new();
    for (k, (i, b)) in g.into_iter().enumerate() {
        if i as usize != k || out.len() == 5 {
            break;
        }
        out.push(b);
    }
    out
}

/// LightsOutWindow.ToggleSurrounding: the light and its four neighbours flip.
pub(super) fn lights_toggle(on: &mut [bool; 36], i: usize) {
    let (row, col) = ((i / 6) as i32, (i % 6) as i32);
    for (r, c) in [(row, col), (row - 1, col), (row + 1, col), (row, col - 1), (row, col + 1)] {
        if (0..6).contains(&r) && (0..6).contains(&c) {
            on[(r * 6 + c) as usize] ^= true;
        }
    }
}

/// LightsOutWindow.Generate: 4-9 presses on cells that aren't next to another chosen one, from all dark - always
/// solvable.
pub(super) fn lights_generate(seed: &mut u64) -> [bool; 36] {
    let mut rnd = |n: u64| {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 33) % n
    };
    let mut choices = [0i8; 36];
    let mut left = 4 + rnd(6);
    let mut guard = 0;
    while left > 0 && guard < 10_000 {
        guard += 1;
        let (row, col) = (rnd(6) as i32, rnd(6) as i32);
        let i = (row * 6 + col) as usize;
        if choices[i] == 0 {
            choices[i] = 1;
            for (r, c) in [(row - 1, col), (row + 1, col), (row, col - 1), (row, col + 1)] {
                if (0..6).contains(&r) && (0..6).contains(&c) {
                    choices[(r * 6 + c) as usize] = -1;
                }
            }
            left -= 1;
        }
    }
    let mut on = [false; 36];
    for i in 0..36 {
        if choices[i] == 1 {
            lights_toggle(&mut on, i);
        }
    }
    on
}
