//! Multiplayer characters and their saves.

use super::*;

// ---------------------------------------------------------------------------------------------------------------
// The joiner's own character (save.rs keeps it in Save/Multiplayer/<id>.ron).

pub(super) struct Character {
    pub(super) id: String,
    pub(super) carry: Option<crate::save::SaveGame>,
}

pub(super) static CHARACTER: Mutex<Option<Character>> = Mutex::new(None);

pub(super) static SAVE_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The character a joiner plays: a new one (from the character creator) or one saved before (`carry`: what he
/// had then). Set before joining.
pub fn choose_character(mut ng: crate::travel::NewGame, carry: Option<crate::save::SaveGame>) {
    if ng.char_id.is_empty() {
        ng.char_id = crate::save::new_char_id(&ng.name);
    }
    let id = ng.char_id.clone();
    crate::travel::set_session(ng);
    *CHARACTER.lock().unwrap_or_else(|e| e.into_inner()) = Some(Character { id, carry });
}

/// A saved multiplayer character, ready to play (None if the file is gone).
pub fn load_character(id: &str) -> Option<()> {
    let s = crate::save::read_mp(id)?;
    let g = &s.global;
    let ng = crate::travel::NewGame {
        name: g.name.clone(),
        skin: g.skin,
        difficulty: g.difficulty,
        skills: g.skills.clone(),
        points_avail: g.points.0,
        points_total: g.points.1,
        female: g.female,
        retro_morpheus: g.retro_morpheus,
        male_interactions: g.male_interactions,
        char_id: id.to_string(),
    };
    choose_character(ng, Some(s));
    Some(())
}

/// The loader's new game on the host's map: the joiner's character's carried things, once.
pub fn take_character_carry() -> Option<crate::save::SaveGame> {
    if !is_client() {
        return None;
    }
    CHARACTER.lock().ok()?.as_mut()?.carry.take()
}

/// Joiner: write the character now (before a map change).
pub fn save_character_soon() {
    SAVE_NOW.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Joiner: the character is written every 30 s in the host's game, before each map change and when asked.
pub fn char_save_system(world: &mut World, mut t: Local<f32>) {
    // (Deathmatch characters keep their own files: dmchar.rs.)
    if !is_client() || !in_game() || crate::deathmatch::versus() {
        *t = 0.0;
        return;
    }
    let dt = world.resource::<Time>().delta_secs();
    *t += dt;
    let now = SAVE_NOW.swap(false, std::sync::atomic::Ordering::Relaxed);
    if !(now || *t >= 30.0) || crate::loader::busy() || crate::save::restoring() || crate::menus::intro_map() {
        return;
    }
    // Not while down: the character's save is what he comes back with after a level restart.
    if world.get_resource::<PlayerHealth>().is_some_and(|p| p.dead) {
        return;
    }
    *t = 0.0;
    let id = CHARACTER.lock().ok().and_then(|c| c.as_ref().map(|c| c.id.clone()));
    if let Some(id) = id {
        crate::save::write_mp(world, &id);
    }
}
