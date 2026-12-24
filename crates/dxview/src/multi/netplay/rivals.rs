//! The other players as the HUD and radar see them.

use super::*;

// --- Name tags and the player list --------------------------------------------------------------------------------

/// Other players' bodies here that a name tag goes over: (name, head position).
pub fn tag_targets() -> Vec<(String, DVec3, bool, Option<[u8; 3]>)> {
    with(|n| {
        let coop = n.rules.coop;
        n.remotes
            .iter()
            .filter(|r| r.at.is_some() && r.body.is_some() && !r.st.dead && (!r.st.camo || crate::cover::on()))
            .map(|r| (r.look.name.clone(), d3(r.st.pos) + DVec3::Z * 50.0, coop, r.look.tag))
            .collect()
    })
    .unwrap_or_default()
}

/// Another player as this one perceives him (cover.rs: light and sound as cover in a Modern versus match).
pub struct Rival {
    pub id: u8,
    pub name: String,
    pub pos: DVec3,
    pub vel: DVec3,
    pub crouch: bool,
    pub swim: bool,
    pub shots: u8,
    pub weapon: String,
    pub quiet: bool,
    pub light: f32,
    pub camo: bool,
    /// Down (downed.rs).
    pub down: bool,
    /// On the other side (not a teammate, not co-op).
    pub rival: bool,
    /// In a guard's uniform (uniforms.rs).
    pub uniform: bool,
    /// Augmentations running.
    pub augs: Vec<String>,
}

/// Every other living player on this map with a body.
pub fn rivals() -> Vec<Rival> {
    let me = crate::deathmatch::my_id();
    with(|n| {
        let coop = n.rules.coop;
        n.remotes
            .iter()
            .filter(|r| r.at.is_some() && !r.st.dead)
            .map(|r| Rival {
                id: r.id,
                name: r.look.name.clone(),
                pos: d3(r.st.pos),
                vel: d3(r.st.vel),
                crouch: r.st.crouch,
                swim: r.st.swim,
                shots: r.st.shots,
                weapon: r.st.weapon.clone(),
                quiet: r.look.quiet,
                light: r.st.light,
                camo: r.st.camo,
                down: r.st.down,
                rival: !coop && !crate::deathmatch::allied(me, r.id),
                uniform: r.look.uniform.is_some(),
                augs: r.st.augs.clone(),
            })
            .collect()
    })
    .unwrap_or_default()
}

/// The uniform another player wears (uniforms.rs: the guard's class).
pub fn uniform_of(id: u8) -> Option<String> {
    with(|n| n.remotes.iter().find(|r| r.id == id).and_then(|r| r.look.uniform.clone())).flatten()
}

/// The mods showing on a player's weapon (attach.rs bits; 0 for anyone else).
pub fn remote_wmods(id: u8) -> u8 {
    with(|n| n.remotes.iter().find(|r| r.id == id).map(|r| r.st.wmods)).flatten().unwrap_or(0)
}

/// A player's name and calling card by id (this player's own for `my_id`).
pub fn card_of(id: u8) -> Option<(String, String)> {
    if id == crate::deathmatch::my_id() {
        let l = my_look();
        return Some((l.name, l.card));
    }
    with(|n| n.remotes.iter().find(|r| r.id == id).map(|r| (r.look.name.clone(), r.look.card.clone()))).flatten()
}
