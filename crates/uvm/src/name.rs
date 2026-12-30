//! Names: compared without case, small and quick to copy. The first spelling met is the one shown.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Nm(u32);

#[derive(Default)]
struct Table {
    /// (as shown, lower case).
    list: Vec<(&'static str, &'static str)>,
    of: HashMap<&'static str, u32>,
}

static TABLE: LazyLock<RwLock<Table>> = LazyLock::new(|| {
    let mut t = Table::default();
    t.list.push(("None", "none"));
    t.of.insert("none", 0);
    RwLock::new(t)
});

impl Nm {
    pub const NONE: Nm = Nm(0);

    pub fn new(s: &str) -> Nm {
        let low = s.to_ascii_lowercase();
        if let Some(&i) = TABLE.read().unwrap_or_else(|e| e.into_inner()).of.get(low.as_str()) {
            return Nm(i);
        }
        let mut t = TABLE.write().unwrap_or_else(|e| e.into_inner());
        if let Some(&i) = t.of.get(low.as_str()) {
            return Nm(i);
        }
        let i = t.list.len() as u32;
        let low: &'static str = low.leak();
        let shown = if s == low { low } else { s.to_string().leak() };
        t.list.push((shown, low));
        t.of.insert(low, i);
        Nm(i)
    }

    /// The name if it was ever met (no new one is made).
    pub fn find(s: &str) -> Option<Nm> {
        TABLE.read().unwrap_or_else(|e| e.into_inner()).of.get(s.to_ascii_lowercase().as_str()).map(|&i| Nm(i))
    }

    pub fn as_str(self) -> &'static str {
        TABLE.read().unwrap_or_else(|e| e.into_inner()).list[self.0 as usize].0
    }

    pub fn lower(self) -> &'static str {
        TABLE.read().unwrap_or_else(|e| e.into_inner()).list[self.0 as usize].1
    }

    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

impl serde::Serialize for Nm {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for Nm {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Nm, D::Error> {
        Ok(Nm::new(&String::deserialize(d)?))
    }
}

impl std::fmt::Debug for Nm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "'{}'", self.as_str())
    }
}

impl std::fmt::Display for Nm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
