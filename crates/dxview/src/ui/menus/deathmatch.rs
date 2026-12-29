//! The deathmatch character and loadout screens.

use super::*;

/// MenuScreenHostRoom: the choices, the room's box on the right (lobby code, direct code + Copy Code, the router
/// note), and the players panel under them (ready, ping, Kick).
/// The deathmatch character creator: the character being edited, its name field, the list's selection.
pub(super) struct DmEdit {
    pub(super) c: crate::dmchar::DmChar,
    pub(super) name: Edit,
    pub(super) sel: Option<usize>,
    pub(super) scroll: i32,
    /// The saved characters (Character row cycles through them and a new one).
    pub(super) others: Vec<crate::dmchar::DmChar>,
    /// The weapon rows (classes with Augmentique skins).
    pub(super) weapons: Vec<String>,
}

/// The creator's fixed rows before the weapons.
pub(super) const DM_ROWS: usize = 7;

impl DmEdit {
    pub(super) fn new(c: crate::dmchar::DmChar) -> DmEdit {
        let mut name = Edit::new(20);
        name.text = c.name.chars().collect();
        name.cur = name.text.len();
        name.anchor = 0;
        DmEdit { c, name, sel: Some(1), scroll: 0, others: crate::dmchar::list(), weapons: crate::dmchar::skin_weapons() }
    }
    pub(super) fn rows(&self) -> Vec<Vec<String>> {
        let c = &self.c;
        let mut v = vec![
            vec!["Character".into(), if c.id.is_empty() { "New character".into() } else { "Saved".into() }],
            vec!["Body".into(), if c.female { "Female (Lay D Denton)".into() } else { "Male".into() }],
            vec!["Face".into(), format!("{} of 5", c.skin.min(4) + 1)],
            vec!["Outfit".into(), if crate::augmentique::active() { crate::dmchar::outfit_name(c) } else { "Default (more with Augmentique)".into() }],
            vec!["Record".into(), format!("{} kills, {} deaths, {} wins, {} credits", c.total_kills, c.deaths, c.wins, c.credits)],
            vec!["Name-Tag Colour".into(), crate::cards::tag_label(c)],
            vec!["Calling Card".into(), crate::cards::card_label(c)],
        ];
        for w in &self.weapons {
            let skins = crate::dmchar::skins_for(c, w);
            let cur = crate::dmchar::chosen_skin(c, w);
            let name = skins.iter().find(|s| s.0 == cur).map_or_else(|| cur.clone(), |s| s.1.clone());
            let locked = skins.iter().filter(|s| s.2 > 0).count();
            let val = if locked > 0 { format!("{name} ({locked} locked)") } else { name };
            v.push(vec![format!("{} skin", crate::dmchar::weapon_name(w)), val]);
        }
        v
    }
    /// Change the selected row (Enter / click / Right: next; Left: back). A message for a box.
    pub(super) fn step(&mut self, dir: i32) -> Option<String> {
        let r = self.sel?;
        self.c.name = self.name.get().trim().to_string();
        match r {
            0 => {
                // Saved characters, then a new one.
                let n = self.others.len() as i32 + 1;
                let cur = self.others.iter().position(|o| o.id == self.c.id).map_or(n - 1, |i| i as i32);
                let next = (cur + dir).rem_euclid(n) as usize;
                let c = self.others.get(next).cloned().unwrap_or_else(|| crate::dmchar::DmChar { name: "Agent".into(), outfit: "default".into(), ..Default::default() });
                *self = DmEdit { sel: Some(0), ..DmEdit::new(c) };
            }
            1 => {
                if !self.c.female && !crate::dmchar::female_possible() {
                    return Some("The female body is Lay D Denton's: add that mod on the launcher's Mods page.".into());
                }
                self.c.female = !self.c.female;
                if !crate::augmentique::outfits_for(self.c.female).iter().any(|o| o.1 == self.c.outfit) {
                    self.c.outfit = "default".into();
                }
            }
            2 => self.c.skin = ((self.c.skin as i32 + dir).rem_euclid(5)) as u8,
            3 => crate::dmchar::cycle_outfit(&mut self.c, dir),
            4 => {}
            5 => crate::cards::cycle_tag(&mut self.c, dir),
            6 => crate::cards::cycle_card(&mut self.c, dir),
            i => {
                if let Some(w) = self.weapons.get(i - DM_ROWS).cloned() {
                    crate::dmchar::cycle_skin(&mut self.c, &w, dir);
                }
            }
        }
        None
    }
    pub(super) fn move_sel(&mut self, d: i32) {
        let n = (DM_ROWS + self.weapons.len()) as i32;
        let next = (self.sel.map_or(-1, |s| s as i32) + d).clamp(0, n - 1);
        self.sel = Some(next as usize);
        let (y, h) = (next * ROW_H, 268 - 22);
        if y < self.scroll {
            self.scroll = y;
        }
        if y + ROW_H > self.scroll + h {
            self.scroll = y + ROW_H - h;
        }
    }
    pub(super) fn help(&self) -> String {
        let c = &self.c;
        match self.sel {
            Some(0) => "Your saved deathmatch characters (click to switch), or a new one. Kills and skins belong to each character.".into(),
            Some(1) => if crate::dmchar::female_possible() { "Male, or Lay D Denton's female JC.".into() } else { "Male. The female body needs the Lay D Denton mod.".into() },
            Some(2) => "Your face: the five new-game faces.".into(),
            Some(3) => "Every Augmentique outfit for this body. The other players see you in it.".into(),
            Some(4) => format!("{} matches played, {} takedowns, {} teammates healed. Kills with each weapon earn its skins.", c.matches, c.takedowns, c.heals),
            Some(5) => "Your name tag's colour for everyone else (Team Deathmatch shows the team's). More colours come with your record.".into(),
            Some(6) => "Your calling card: the player you take down sees it, and everyone does when you win a match. More cards come with your record; a locked one shows what it needs (until it's earned you show the Operative card).".into(),
            Some(i) if i >= DM_ROWS => {
                let Some(w) = self.weapons.get(i - DM_ROWS) else { return String::new() };
                let kills = crate::dmchar::kills_with(c, w);
                let list: Vec<String> = crate::dmchar::skins_for(c, w)
                    .into_iter()
                    .skip(1)
                    .map(|(_, n, need)| if need == 0 { n } else { format!("{n} ({need} more)") })
                    .collect();
                format!("{} kills with the {}. Skins: {}. Others see your skin on your weapon.", kills, crate::dmchar::weapon_name(w), list.join(", "))
            }
            _ => "Name your deathmatch character above.".into(),
        }
    }
}

/// The Modern loadout editor: one of the character's loadouts on the points budget (imsim_core::loadout).
pub(super) struct LoadEdit {
    pub(super) c: crate::dmchar::DmChar,
    /// Which saved loadout (== c.loadouts.len(): a new one).
    pub(super) idx: usize,
    pub(super) b: imsim_core::loadout::Build,
    pub(super) name: Edit,
    pub(super) sel: Option<usize>,
    pub(super) scroll: i32,
}

/// What a loadout row is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LRow {
    Which,
    Class,
    Points,
    Credits,
    Weapon(usize),
    Item(usize),
    Skill(usize),
    Aug(usize),
    Mod(usize, usize),
}

pub(super) const LO_SKILLS: [&str; 11] = [
    "SkillWeaponPistol", "SkillWeaponRifle", "SkillWeaponHeavy", "SkillWeaponLowTech", "SkillDemolition", "SkillComputer",
    "SkillTech", "SkillLockpicking", "SkillMedicine", "SkillEnviro", "SkillSwimming",
];

pub(super) const LO_MODS: [&str; 8] = [
    "WeaponModAccuracy", "WeaponModClip", "WeaponModRange", "WeaponModRecoil", "WeaponModReload", "WeaponModScope",
    "WeaponModSilencer", "WeaponModLaser",
];

pub(super) fn lo_prices() -> &'static imsim_core::loadout::Prices {
    &crate::deathmatch::data().loadouts.prices
}

/// A price table's keys, cheapest first.
pub(super) fn lo_sorted(m: &std::collections::HashMap<String, u32>) -> Vec<String> {
    let mut v: Vec<(&String, &u32)> = m.iter().collect();
    v.sort_by(|a, b| a.1.cmp(b.1).then(a.0.cmp(b.0)));
    v.into_iter().map(|x| x.0.clone()).collect()
}

impl LoadEdit {
    pub(super) fn new(c: crate::dmchar::DmChar) -> LoadEdit {
        let idx = c.loadout.min(c.loadouts.len());
        let (b, name) = match c.loadouts.get(idx) {
            Some(l) => (l.build.clone(), l.name.clone()),
            None => {
                let t = &crate::deathmatch::data().loadouts.classes;
                (t.first().map(|t| t.build.clone()).unwrap_or_default(), t.first().map_or_else(|| "Loadout".to_string(), |t| t.name.clone()))
            }
        };
        let mut e = Edit::new(20);
        e.text = name.chars().collect();
        e.cur = e.text.len();
        e.anchor = 0;
        LoadEdit { c, idx, b, name: e, sel: Some(1), scroll: 0 }
    }
    pub(super) fn layout(&self) -> Vec<LRow> {
        let p = lo_prices();
        let mut v = vec![LRow::Which, LRow::Class, LRow::Points, LRow::Credits];
        v.extend((0..p.max_weapons).map(LRow::Weapon));
        v.extend((0..lo_sorted(&p.items).len()).map(LRow::Item));
        v.extend((0..LO_SKILLS.len()).map(LRow::Skill));
        v.extend((0..p.max_augs).map(LRow::Aug));
        for w in 0..self.b.weapons.len() {
            v.extend((0..p.max_mods_per_weapon).map(|k| LRow::Mod(w, k)));
        }
        v
    }
    pub(super) fn lock_note(&self, id: &str) -> String {
        if crate::dmchar::unlocked(&self.c, &self.b.class, id) {
            String::new()
        } else {
            format!(" (locked: {} credits)", crate::dmchar::unlock_cost(id).unwrap_or(0))
        }
    }
    pub(super) fn mods_of(&self, w: usize) -> Vec<String> {
        let Some(wc) = self.b.weapons.get(w) else { return Vec::new() };
        self.b.mods.iter().filter(|m| &m.0 == wc).map(|m| m.1.clone()).collect()
    }
    pub(super) fn rows(&self) -> Vec<Vec<String>> {
        let p = lo_prices();
        let items = lo_sorted(&p.items);
        let cap = crate::deathmatch::rules().is_some_and(|r| r.full_loadouts);
        self.layout()
            .into_iter()
            .map(|r| match r {
                LRow::Which => vec!["Loadout".into(), if self.idx < self.c.loadouts.len() { format!("{} of {}", self.idx + 1, self.c.loadouts.len()) } else { "New loadout".into() }],
                LRow::Class => vec!["Class".into(), crate::deathmatch::class_template(&self.b.class).map_or_else(|| "Custom".into(), |t| format!("{} ({})", t.name, t.perk))],
                LRow::Points => {
                    let used = p.cost(&self.b);
                    let probs = crate::dmchar::problems(&self.c, &self.b);
                    let state = if probs.is_empty() { "OK" } else { "won't be used: see help" };
                    vec!["Points".into(), if cap { format!("{used} (no cap in this room) - {state}") } else { format!("{used} of {} - {state}", p.budget) }]
                }
                LRow::Credits => vec!["Credits".into(), format!("{} to spend ({} earned)", self.c.credits, self.c.credits_total)],
                LRow::Weapon(i) => {
                    let w = self.b.weapons.get(i);
                    vec![format!("Weapon {}", i + 1), w.map_or_else(|| "None".into(), |w| format!("{} [{}]{}", crate::dmchar::label(w), p.weapons.get(w).copied().unwrap_or(0), self.lock_note(w)))]
                }
                LRow::Item(i) => {
                    let it = &items[i];
                    let n = self.b.items.iter().find(|x| &x.0 == it).map_or(0, |x| x.1);
                    vec![crate::dmchar::label(it), format!("{n} [{} each]{}", p.items.get(it).copied().unwrap_or(0), self.lock_note(it))]
                }
                LRow::Skill(i) => {
                    let sk = LO_SKILLS[i];
                    let l = self.b.skills.iter().find(|x| x.0 == sk).map_or(0, |x| x.1);
                    let name = ["Trained", "Advanced", "Master"][l.min(2) as usize];
                    let cost: u32 = p.skill_steps.iter().take(l as usize).sum();
                    vec![crate::dmchar::label(sk), if l == 0 { name.to_string() } else { format!("{name} [{cost}]") }]
                }
                LRow::Aug(i) => {
                    let a = self.b.augs.get(i);
                    vec![format!("Augmentation {}", i + 1), a.map_or_else(|| "None".into(), |a| format!("{} [{}]{}", crate::dmchar::label(a), p.augs.get(a).copied().unwrap_or(0), self.lock_note(a)))]
                }
                LRow::Mod(w, k) => {
                    let wc = self.b.weapons.get(w).cloned().unwrap_or_default();
                    let m = self.mods_of(w).get(k).cloned();
                    vec![
                        format!("{} mod {}", crate::dmchar::label(&wc), k + 1),
                        m.map_or_else(|| "None".into(), |m| format!("{} [{}]{}", crate::dmchar::label(&m), p.mods.get(&m).copied().unwrap_or(0), self.lock_note(&format!("mod:{wc}:{m}")))),
                    ]
                }
            })
            .collect()
    }
    /// Change the selected row (Enter / click / Right: next; Left: back).
    pub(super) fn step(&mut self, dir: i32) -> Option<String> {
        let row = *self.layout().get(self.sel?)?;
        let p = lo_prices();
        let cyc = |list: &[String], cur: Option<&String>, dir: i32| -> Option<String> {
            // None, then the list.
            let n = list.len() as i32 + 1;
            let i = cur.and_then(|c| list.iter().position(|x| x == c)).map_or(0, |i| i as i32 + 1);
            let j = (i + dir).rem_euclid(n);
            (j > 0).then(|| list[(j - 1) as usize].clone())
        };
        match row {
            LRow::Which => {
                let n = self.c.loadouts.len() + 1;
                let next = (self.idx as i32 + dir).rem_euclid(n as i32) as usize;
                let mut c = self.c.clone();
                c.loadout = next;
                let sel = self.sel;
                *self = LoadEdit::new(c);
                self.idx = next;
                self.sel = sel;
            }
            LRow::Class => {
                let t = &crate::deathmatch::data().loadouts.classes;
                if t.is_empty() {
                    return None;
                }
                let i = t.iter().position(|x| x.id == self.b.class).map_or(-1, |i| i as i32);
                let j = (i + dir).rem_euclid(t.len() as i32) as usize;
                self.b = t[j].build.clone();
                let name: Vec<char> = t[j].name.chars().collect();
                if self.name.get().trim().is_empty() || t.iter().any(|x| x.name == self.name.get().trim()) {
                    self.name.text = name;
                    self.name.cur = self.name.text.len();
                }
            }
            LRow::Points | LRow::Credits => {}
            LRow::Weapon(i) => {
                let all: Vec<String> = lo_sorted(&p.weapons).into_iter().filter(|w| !self.b.weapons.iter().enumerate().any(|(k, x)| k != i && x == w)).collect();
                let next = cyc(&all, self.b.weapons.get(i), dir);
                let old = self.b.weapons.get(i).cloned();
                match next {
                    Some(w) if i < self.b.weapons.len() => self.b.weapons[i] = w,
                    Some(w) => self.b.weapons.push(w),
                    None if i < self.b.weapons.len() => {
                        self.b.weapons.remove(i);
                    }
                    None => {}
                }
                // Mods on a weapon no longer carried go with it.
                if let Some(o) = old {
                    if !self.b.weapons.contains(&o) {
                        self.b.mods.retain(|m| m.0 != o);
                    }
                }
            }
            LRow::Item(i) => {
                let it = lo_sorted(&p.items)[i].clone();
                let max = p.item_max.get(&it).copied().unwrap_or(1) as i32;
                let n = self.b.items.iter().find(|x| x.0 == it).map_or(0, |x| x.1) as i32;
                let m = (n + dir).rem_euclid(max + 1) as u32;
                self.b.items.retain(|x| x.0 != it);
                if m > 0 {
                    self.b.items.push((it, m));
                }
            }
            LRow::Skill(i) => {
                let sk = LO_SKILLS[i].to_string();
                let max = p.skill_steps.len() as i32;
                let l = self.b.skills.iter().find(|x| x.0 == sk).map_or(0, |x| x.1) as i32;
                let m = (l + dir).rem_euclid(max + 1) as u8;
                self.b.skills.retain(|x| x.0 != sk);
                if m > 0 {
                    self.b.skills.push((sk, m));
                }
            }
            LRow::Aug(i) => {
                let all: Vec<String> = lo_sorted(&p.augs).into_iter().filter(|a| !self.b.augs.iter().enumerate().any(|(k, x)| k != i && x == a)).collect();
                match cyc(&all, self.b.augs.get(i), dir) {
                    Some(a) if i < self.b.augs.len() => self.b.augs[i] = a,
                    Some(a) => self.b.augs.push(a),
                    None if i < self.b.augs.len() => {
                        self.b.augs.remove(i);
                    }
                    None => {}
                }
            }
            LRow::Mod(w, k) => {
                let Some(wc) = self.b.weapons.get(w).cloned() else { return None };
                let fits: Vec<String> = LO_MODS.iter().filter(|m| crate::dmchar::can_have(&wc, m)).map(|m| m.to_string()).collect();
                if fits.is_empty() {
                    return Some(format!("The {} takes no mods.", crate::dmchar::label(&wc)));
                }
                let mut mine = self.mods_of(w);
                let next = cyc(&fits, mine.get(k), dir);
                match next {
                    Some(m) if k < mine.len() => mine[k] = m,
                    Some(m) => mine.push(m),
                    None if k < mine.len() => {
                        mine.remove(k);
                    }
                    None => {}
                }
                self.b.mods.retain(|x| x.0 != wc);
                self.b.mods.extend(mine.into_iter().map(|m| (wc.clone(), m)));
            }
        }
        None
    }
    pub(super) fn move_sel(&mut self, d: i32) {
        let n = self.layout().len() as i32;
        let next = (self.sel.map_or(-1, |s| s as i32) + d).clamp(0, n - 1);
        self.sel = Some(next as usize);
        let (y, h) = (next * ROW_H, 268 - 22);
        if y < self.scroll {
            self.scroll = y;
        }
        if y + ROW_H > self.scroll + h {
            self.scroll = y + ROW_H - h;
        }
    }
    /// The selected row's locked entry (for Unlock).
    pub(super) fn locked_here(&self) -> Option<String> {
        let row = *self.layout().get(self.sel?)?;
        let p = lo_prices();
        let id = match row {
            LRow::Weapon(i) => self.b.weapons.get(i).cloned(),
            LRow::Item(i) => lo_sorted(&p.items).get(i).cloned(),
            LRow::Aug(i) => self.b.augs.get(i).cloned(),
            _ => None,
        }?;
        (!crate::dmchar::unlocked(&self.c, &self.b.class, &id)).then_some(id)
    }
    pub(super) fn unlock(&mut self) -> String {
        let Some(id) = self.locked_here() else { return "Select a locked weapon, item or augmentation to unlock it.".into() };
        let cost = crate::dmchar::unlock_cost(&id).unwrap_or(0);
        if self.c.credits < cost {
            return format!("The {} costs {cost} credits to unlock; you have {}. Credits come from kills, takedowns, hacks, assists, heals and matches.", crate::dmchar::label(&id), self.c.credits);
        }
        match crate::dmchar::buy(&mut self.c, &id, cost) {
            Ok(()) => {
                crate::dmchar::store(self.c.clone());
                format!("{} unlocked for {cost} credits.", crate::dmchar::label(&id))
            }
            Err(e) => e.to_string(),
        }
    }
    /// Save & Use: kept in the character's loadouts and used from the next spawn. Ok(Some) = saved with a warning.
    pub(super) fn save(&mut self) -> Result<Option<String>, String> {
        let name = self.name.get().trim().to_string();
        if name.is_empty() {
            return Err("Name the loadout.".into());
        }
        let l = crate::dmchar::Loadout { name, build: self.b.clone(), ..Default::default() };
        // Same name replaces; a new loadout goes at the end (a renamed one is a new one).
        let i = crate::dmchar::set_loadout(&mut self.c, l).map_err(|e| e.to_string())?;
        self.c.loadout = i;
        self.idx = i;
        crate::dmchar::store(self.c.clone());
        let probs = crate::dmchar::problems(&self.c, &self.b);
        Ok((!probs.is_empty()).then(|| format!("Saved, but it won't be used as it is: {}. You'll get the standard kit until it's fixed.", lo_problems(&probs))))
    }
    pub(super) fn help(&self) -> String {
        let Some(row) = self.sel.and_then(|s| self.layout().get(s).copied()) else { return "Name the loadout above.".into() };
        let p = lo_prices();
        let lock = |id: &str| {
            if crate::dmchar::unlocked(&self.c, &self.b.class, id) {
                String::new()
            } else {
                format!(" Locked: Unlock costs {} credits (you have {}).", crate::dmchar::unlock_cost(id).unwrap_or(0), self.c.credits)
            }
        };
        match row {
            LRow::Which => "Your character's saved loadouts, or a new one. Save & Use makes it the one you spawn with in Modern deathmatch.".into(),
            LRow::Class => crate::deathmatch::class_template(&self.b.class).map_or_else(
                || "Pick a class to start from; its signature perk comes with it whatever you change.".into(),
                |t| format!("{}: {} Click to start from another class (your changes are replaced).", t.name, t.text),
            ),
            LRow::Points => {
                let probs = crate::dmchar::problems(&self.c, &self.b);
                if probs.is_empty() {
                    format!("Everything here is paid for out of the same budget as every other player ({} points). Unlocks add choices, never points.", p.budget)
                } else {
                    format!("Not usable as it is: {}.", lo_problems(&probs))
                }
            }
            LRow::Credits => "Credits buy unlocks (weapons, items and augmentations marked locked). Weapon mods unlock with mastery: kills with that weapon.".into(),
            LRow::Weapon(i) => self.b.weapons.get(i).map_or_else(|| format!("Up to {} weapons.", p.max_weapons), |w| format!("{}{}", crate::dmchar::description(w), lock(w))),
            LRow::Item(i) => {
                let it = lo_sorted(&p.items)[i].clone();
                format!("{} Up to {}.{}", crate::dmchar::description(&it), p.item_max.get(&it).copied().unwrap_or(1), lock(&it))
            }
            LRow::Skill(_) => format!("Skills start Trained; Advanced costs {}, Master {} more.", p.skill_steps.first().copied().unwrap_or(0), p.skill_steps.get(1).copied().unwrap_or(0)),
            LRow::Aug(i) => self.b.augs.get(i).map_or_else(|| format!("Up to {} augmentations, at their top level (slots permitting).", p.max_augs), |a| format!("{}{}", crate::dmchar::description(a), lock(a))),
            LRow::Mod(w, k) => {
                let wc = self.b.weapons.get(w).cloned().unwrap_or_default();
                let (lvl, next) = crate::dmchar::mastery(&self.c, &wc);
                let m = self.mods_of(w).get(k).cloned();
                let need = m.as_ref().and_then(|m| crate::deathmatch::data().loadouts.mod_mastery.get(m).copied()).unwrap_or(0);
                format!(
                    "Mods on the {}: mastery level {lvl}{}. {}",
                    crate::dmchar::label(&wc),
                    next.map_or(String::new(), |n| format!(" (next at {n} kills)")),
                    if need > lvl { format!("This mod needs mastery {need}.") } else { "Each mod costs points.".into() }
                )
            }
        }
    }
}

pub(super) fn lo_problems(probs: &[imsim_core::loadout::Problem]) -> String {
    use imsim_core::loadout::Problem as P;
    probs
        .iter()
        .map(|p| match p {
            P::OverBudget(c, b) => format!("{c} points is over the budget of {b}"),
            P::Unknown(x) => format!("{} isn't allowed", crate::dmchar::label(x)),
            P::Locked(x) => format!("{} is locked", x),
            P::TooManyWeapons => "too many weapons".into(),
            P::TooManyAugs => "too many augmentations".into(),
            P::TooManyOf(x) => format!("too many of {}", crate::dmchar::label(x)),
            P::BadMod(x) => format!("mod problem: {x}"),
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn draw_loadout(u: &mut Ui<W>, d: &mut LoadEdit, cx: i32, cy: i32) {
    header_button(u, W::Header(0), cx + 10, cy + 3, 62, "Name");
    u.c.fill(cx + 73, cy + 3, 262, 18, Style::Normal, BLACK);
    edit_field(u, W::Edit(5), cx + 75, cy + 3, 257, &mut d.name, true, true);
    let rows = d.rows();
    list(u, 0, (cx + 11, cy + 23, 369, 268), &[150, 219], &rows, d.sel, &mut d.scroll, false);
}

/// The creator: Name field over the list's headers, the rows.
pub(super) fn draw_dm_char(u: &mut Ui<W>, d: &mut DmEdit, cx: i32, cy: i32) {
    header_button(u, W::Header(0), cx + 10, cy + 3, 62, "Name");
    u.c.fill(cx + 73, cy + 3, 262, 18, Style::Normal, BLACK);
    edit_field(u, W::Edit(5), cx + 75, cy + 3, 257, &mut d.name, true, true);
    let rows = d.rows();
    list(u, 0, (cx + 11, cy + 23, 369, 268), &[170, 199], &rows, d.sel, &mut d.scroll, false);
}

/// Save Character: named, kept, played from now on.
pub(super) fn dm_char_save(d: &mut DmEdit) -> Result<(), String> {
    let name = d.name.get().trim().to_string();
    if name.is_empty() {
        return Err("Give your character a name.".into());
    }
    if let Some(who) = crate::netplay::name_taken(&name) {
        return Err(name_taken_text(&who));
    }
    d.c.name = name;
    crate::dmchar::save(&mut d.c);
    crate::dmchar::set_current(d.c.clone());
    Ok(())
}
