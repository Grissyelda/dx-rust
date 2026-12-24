//! Counters for The Nameless Mod's games.

use super::*;

/// RadishHUD.ConfigurationChanged / HUDRadishDisplay: the lives radish at (10, 50), the two health radishes under it,
/// the radish icon under those and the oxygen icon with the head under water, all 64 x 64 and translucent; the
/// counters ("x" + lives, or the game-over line; "x" + radishes; breath %) at x 74 in FontMenuExtraLarge.
pub(super) fn draw_radish(hud: &mut ClassicHud, assets: &mut RuntimeAssets, c: &mut Canvas, snap: &Snapshot) {
    let Some((lives, health, radishes, breath)) = crate::radish::hud_state(snap.breath) else { return };
    let icon = |hud: &mut ClassicHud, assets: &mut RuntimeAssets, c: &mut Canvas, path: &str, x: i32, y: i32| {
        if let Some(t) = hud.tex(assets, path) {
            c.texture(x, y, 64, 64, 0, 0, &t, Style::Translucent, [255, 255, 255]);
        }
    };
    let h1 = 64;
    icon(hud, assets, c, "TNM.UserInterface.RadishLives", 10, 50);
    if health >= 1 {
        icon(hud, assets, c, "TNM.UserInterface.RadishHealth", 10, 60 + h1);
    }
    if health >= 2 {
        icon(hud, assets, c, "TNM.UserInterface.RadishHealth", 10 + 64, 60 + h1);
    }
    icon(hud, assets, c, "TNM.UserInterface.RadishIcon", 10, 60 + 2 * h1);
    if breath.is_some() {
        icon(hud, assets, c, "DeusExUI.Icons.DamageIconOxygen", 16, 66 + 3 * h1);
    }
    let Some(f) = hud.font(assets, "FontMenuExtraLarge") else { return };
    let lives_text = if lives < 0 {
        hud.str_default(assets, "RadishHUD", "strGameOver").unwrap_or_else(|| "Game Over".into())
    } else {
        format!("x{lives}")
    };
    let line = |c: &mut Canvas, y: i32, h: i32, t: &str| {
        c.text(&f, 74 + 2, y + 2, 128, h, HAlign::Left, VAlign::Center, [0, 0, 0], t);
        c.text(&f, 74, y, 128, h, HAlign::Left, VAlign::Center, [255, 255, 255], t);
    };
    line(c, 25, 128, &lives_text);
    line(c, 192, 64, &format!("x{radishes}"));
    if let Some(b) = breath {
        line(c, 256, 64, &format!("{b}%"));
    }
}

/// mm:ss as the challenge timer shows it.
pub(super) fn mmss(t: f32) -> String {
    let t = t.max(0.0) as i32;
    format!("{:02}:{:02}", t / 60, t % 60)
}

/// TNMTimerDisplay: the run's time (red past 90% of the limit), the limit (red once reached) and par (red once
/// passed), flashing once the run is over.
pub(super) fn draw_challenge_timer(hud: &mut ClassicHud, assets: &mut RuntimeAssets, c: &mut Canvas) {
    let Some((time, limit, par, done)) = crate::tnmbonus::timer() else { return };
    let big = hud.font(assets, "FontComputer8x20_B");
    let small = hud.font(assets, "Extension.TechSmall").or_else(|| hud.font(assets, "FontMenuSmall"));
    let normal = [255, 255, 255];
    let off = done && (crate::tnmbonus::clock() % 1.0) >= 0.75;
    let col = |red: bool| if off { [0, 0, 0] } else if red { [255, 0, 0] } else { normal };
    let w = c.w;
    let title = hud.str_default(assets, "TNMTimer", "strTimer").unwrap_or_default();
    if let Some(f) = &small {
        c.text(f, 2, 2, w - 2, f.height, HAlign::Left, VAlign::Top, normal, &title);
        c.text(f, 2, 38, w - 2, f.height, HAlign::Left, VAlign::Top, normal, "Limit");
        c.text(f, 2, 74, w - 2, f.height, HAlign::Left, VAlign::Top, normal, "Par");
    }
    if let Some(f) = &big {
        for (y, t, red) in [(8, time, time >= limit * 0.9), (44, limit, time >= limit), (80, par, time >= par)] {
            let s = mmss(t);
            let tw = f.width(&s);
            c.text(f, (w - tw) / 2, y, tw + 2, f.height, HAlign::Left, VAlign::Top, col(red), &s);
        }
    }
}

/// The invader warning's clock.
pub(super) fn hud_now() -> f64 {
    crate::tnminvasion::now()
}

/// HUDInvaderEnter.ShowWarning: InvaderEnter[n] in red FontMenuExtraLarge, centred.
pub(super) fn draw_invader(hud: &mut ClassicHud, assets: &mut RuntimeAssets, c: &mut Canvas) {
    // An invader arriving (Invader.PostPostBeginPlay: InvaderEnter[0] with its name), or a challenge run's line.
    let invader = crate::tnminvasion::banner(hud_now());
    let Some(n) = crate::tnmbonus::banner().or(invader.as_ref().map(|_| 0)) else { return };
    let who = invader.unwrap_or_default();
    let Some(f) = hud.font(assets, "FontMenuExtraLarge") else { return };
    let t = hud
        .defaults(assets, "HUDInvaderEnter")
        .iter()
        .find(|x| x.index == n as u32 && x.name.eq_ignore_ascii_case("InvaderEnter"))
        .and_then(|x| match &x.value {
            Value::Str(s) => Some(s.replacen("%s", &who, 1)),
            _ => None,
        })
        .unwrap_or_default();
    let tw = f.width(&t);
    c.text(&f, (c.w - tw) / 2, 0, tw + 2, f.height, HAlign::Left, VAlign::Top, [255, 0, 0], &t);
}

/// HUDRadishWeapon.ShowWarning: in red FontMenuExtraLarge, centred: "<weapon>!" over strWeaponObtained with the
/// rounds left, or strWeaponExpired alone once they're "0".
pub(super) fn draw_radish_weapon(hud: &mut ClassicHud, assets: &mut RuntimeAssets, c: &mut Canvas) {
    let Some((name, amount)) = crate::radish::weapon_shown() else { return };
    let Some(f) = hud.font(assets, "FontMenuExtraLarge") else { return };
    let line = |c: &mut Canvas, y: i32, t: &str| {
        let tw = f.width(t);
        c.text(&f, (c.w - tw) / 2, y, tw + 2, f.height, HAlign::Left, VAlign::Top, [255, 0, 0], t);
    };
    if amount == "0" {
        let t = hud.str_default(assets, "HUDRadishWeapon", "strWeaponExpired").unwrap_or_default();
        line(c, 0, &t);
    } else {
        line(c, 0, &format!("{name}!"));
        let fmt = hud.str_default(assets, "HUDRadishWeapon", "strWeaponObtained").unwrap_or_default();
        line(c, f.height, &fmt.replacen("%s", &amount, 1).replacen("%d", &amount, 1));
    }
}
