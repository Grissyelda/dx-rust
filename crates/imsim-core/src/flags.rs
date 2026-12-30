//! The game's flag store (Deus Ex FlagBase): named values that record what happened (who died, who was spared,
//! what was said), read by conversations, triggers and mission scripts.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum FlagValue {
    Bool(bool),
    Int(i32),
    Name(String),
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct FlagBase {
    /// Lower-cased name -> (value, expiration mission; 0 = never).
    flags: HashMap<String, (FlagValue, i32)>,
    /// SetDefaultExpiration: what set_bool gives a flag (MissionScript sets missionNumber + 1 on each map).
    #[serde(default)]
    default_exp: i32,
}

// Flag natives (Extension FlagBase). Spec (our words): flags are keyed by name without regard to case; each has a
// type and an expiration mission (0 = never). Set* creates or replaces (the new value and expiration win), Get* of a
// missing flag reads as false / 0 / None, CheckFlag says whether one exists, DeleteExpiredFlags(n) drops every flag
// whose expiration is set and is n or lower.
// native: FlagBase.SetByte (deviation: byte and float flags are stored as Int; one script sets each, through the conversation system's typed flags)
// native: FlagBase.SetFloat (deviation: stored as Int, see SetByte)
// native: FlagBase.GetByte (deviation: read from the Int value)
// native: FlagBase.GetFloat (deviation: read from the Int value)
// native: FlagBase.SetVector (deviation: no vector flags; no script sets one)
// native: FlagBase.GetVector (deviation: no vector flags; no script reads one)
// native: FlagBase.SetRotator (deviation: no rotator flags; no script sets one)
// native: FlagBase.GetRotator (deviation: no rotator flags; no script reads one)
impl FlagBase {
    // native: FlagBase.SetBool
    pub fn set_bool(&mut self, name: &str, v: bool) {
        self.set(name, FlagValue::Bool(v), self.default_exp);
    }

    /// Set with the expiration scripts give when they name none.
    pub fn set_default(&mut self, name: &str, v: FlagValue) {
        self.set(name, v, self.default_exp);
    }

    // native: FlagBase.SetDefaultExpiration
    pub fn set_default_expiration(&mut self, mission: i32) {
        self.default_exp = mission;
    }

    // native: FlagBase.DeleteFlag
    pub fn delete(&mut self, name: &str) {
        self.flags.remove(&name.to_ascii_lowercase());
    }

    // native: FlagBase.SetInt
    // native: FlagBase.SetName
    // native: FlagBase.SetExpiration
    pub fn set(&mut self, name: &str, v: FlagValue, expires: i32) {
        self.flags.insert(name.to_ascii_lowercase(), (v, expires));
    }

    // native: FlagBase.GetBool
    pub fn get_bool(&self, name: &str) -> bool {
        matches!(self.flags.get(&name.to_ascii_lowercase()), Some((FlagValue::Bool(true), _)))
    }

    // native: FlagBase.GetInt
    // native: FlagBase.GetName
    // native: FlagBase.CheckFlag
    pub fn get(&self, name: &str) -> Option<&FlagValue> {
        self.flags.get(&name.to_ascii_lowercase()).map(|(v, _)| v)
    }

    /// DeleteExpiredFlags: drop flags whose expiration mission has passed.
    // native: FlagBase.DeleteExpiredFlags
    pub fn expire(&mut self, mission: i32) {
        self.flags.retain(|_, (_, e)| *e == 0 || *e > mission);
    }

    /// DeleteAllFlags (MissionIntro / MissionEndgame: a new game starts clean).
    // native: FlagBase.DeleteAllFlags
    pub fn delete_all(&mut self) {
        self.flags.clear();
    }

    /// Every flag: (lower-cased name, value, expiration mission).
    // native: FlagBase.CreateIterator
    // native: FlagBase.GetNextFlag
    // native: FlagBase.GetNextFlagName
    // native: FlagBase.DestroyIterator
    // native: FlagBase.GetExpiration
    pub fn iter(&self) -> impl Iterator<Item = (&str, &FlagValue, i32)> {
        self.flags.iter().map(|(k, (v, e))| (k.as_str(), v, *e))
    }

    pub fn len(&self) -> usize {
        self.flags.len()
    }

    pub fn is_empty(&self) -> bool {
        self.flags.is_empty()
    }
}
