//! The Mods screen and the update notice.

use super::*;

/// The mod manager: the catalog with each mod's state.
pub(super) fn draw_mods(u: &mut Ui<W>, m: &mut crate::modscreen::ModsView, cx: i32, cy: i32) {
    header_button(u, W::Header(0), cx + 10, cy + 3, 199, "Mod");
    header_button(u, W::Header(1), cx + 210, cy + 3, 170, "State");
    let rows = m.rows();
    list(u, 0, (cx + 11, cy + 23, 369, 268), &[199, 170], &rows, m.sel, &mut m.scroll, false);
}

/// A message from the mod manager; `ask`: a Yes / No box offering to restart the game (the mods are chosen at
/// start-up).
pub(super) fn mods_msg(t: String, ask: bool) -> Act {
    if ask {
        Act::Msg("Mods".into(), t, true, MsgPurpose::ModRestart)
    } else {
        Act::Msg("Mods".into(), t, false, MsgPurpose::Info)
    }
}

/// What pressing the mod manager's main button (or a row twice) leads to.
pub(super) fn mods_main(m: &mut crate::modscreen::ModsView, acts: &mut Vec<Act>) {
    if let Some((t, ask)) = m.main_action() {
        acts.push(mods_msg(t, ask));
    }
    if m.take_play() {
        acts.push(Act::Push("MenuSelectDifficulty".into()));
    }
}

/// The mod manager: the main button's label for the selected mod, and the install running on its thread (its
/// row's progress, the message when it's done).
/// The updater's boxes (updates.rs).
pub(super) fn show_update(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets, s: crate::updates::Show) {
    use crate::updates::Show;
    if let Show::Wait(t) = &s {
        // The box is up: only its text changes. (Closed, it was cancelled.)
        if let Some(m) = st.stack.iter_mut().find_map(|w| if let Body::Msg(m) = &mut w.body { (m.purpose == MsgPurpose::Updating).then_some(m) } else { None }) {
            if m.text != *t {
                m.text = t.clone();
            }
            return;
        }
        let w = mp_wait_box(hud, assets, "Updates", t, MsgPurpose::Updating);
        st.push(w);
        return;
    }
    st.stack.retain(|w| !matches!(&w.body, Body::Msg(m) if m.purpose == MsgPurpose::Updating));
    let w = match s {
        Show::Info(t) => msg_box(hud, assets, "Updates", &t, false, MsgPurpose::Info),
        Show::Ask(t) => msg_box(hud, assets, "Updates", &t, true, MsgPurpose::Update),
        Show::Close | Show::Wait(_) => {
            st.stack.clear();
            return;
        }
    };
    st.push(w);
}

pub(super) fn mods_tick(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    let Some(Win { f, body: Body::Mods(m), .. }) = st.stack.last_mut() else { return };
    let (l0, l1, l2) = m.labels();
    for (act, label) in [(ACT_MOD_INSTALL, l0), (ACT_MOD_PAGE, l1), (ACT_MOD_REMOVE, l2)] {
        if let Some(a) = f.actions.iter_mut().find(|a| a.1 == act) {
            if a.2 != label {
                a.2 = label.to_string();
            }
        }
    }
    if let Some((t, ask)) = m.poll() {
        let purpose = if m.offers_to_run() {
            MsgPurpose::ModRun
        } else if ask {
            MsgPurpose::ModRestart
        } else {
            MsgPurpose::Info
        };
        let w = msg_box(hud, assets, "Mods", &t, ask, purpose);
        st.push(w);
    }
}
