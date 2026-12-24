//! Small helpers for hot paths: string tests that don't build lower-cased copies.

/// `s` contains `pat`, ASCII case-insensitive.
pub fn contains_ci(s: &str, pat: &str) -> bool {
    let (s, p) = (s.as_bytes(), pat.as_bytes());
    p.is_empty() || s.windows(p.len()).any(|w| w.eq_ignore_ascii_case(p))
}

/// `s` starts with `pat`, ASCII case-insensitive.
pub fn starts_with_ci(s: &str, pat: &str) -> bool {
    s.len() >= pat.len() && s.as_bytes()[..pat.len()].eq_ignore_ascii_case(pat.as_bytes())
}

/// `s` ends with `pat`, ASCII case-insensitive.
pub fn ends_with_ci(s: &str, pat: &str) -> bool {
    s.len() >= pat.len() && s.as_bytes()[s.len() - pat.len()..].eq_ignore_ascii_case(pat.as_bytes())
}

/// Run `f` on `s` lower-cased (ASCII), in a stack buffer when it fits (no allocation for names).
pub fn with_lower<R>(s: &str, f: impl FnOnce(&str) -> R) -> R {
    let mut buf = [0u8; 128];
    if s.len() <= buf.len() {
        let b = &mut buf[..s.len()];
        b.copy_from_slice(s.as_bytes());
        b.make_ascii_lowercase();
        // Only ASCII letters changed, so the bytes are still UTF-8.
        f(std::str::from_utf8(b).unwrap_or(""))
    } else {
        f(&s.to_ascii_lowercase())
    }
}

/// The one shared copy of a name used every frame (sound names held each frame, ...): looked up without
/// allocating; the first sight of a name keeps it for the rest of the run (a bounded set of names).
pub fn intern(s: &str) -> &'static str {
    use std::collections::HashSet;
    use std::sync::RwLock;
    static SET: RwLock<Option<HashSet<&'static str>>> = RwLock::new(None);
    if let Ok(g) = SET.read() {
        if let Some(v) = g.as_ref().and_then(|m| m.get(s)) {
            return v;
        }
    }
    let mut g = SET.write().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashSet::new);
    if let Some(v) = m.get(s) {
        return v;
    }
    let v: &'static str = Box::leak(s.to_owned().into_boxed_str());
    m.insert(v);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ci() {
        assert!(contains_ci("JCDentonCrouchWalk", "crouch"));
        assert!(!contains_ci("Walk", "crouch"));
        assert!(contains_ci("x", ""));
        assert!(starts_with_ci("GestureLeft", "gesture"));
        assert!(ends_with_ci("Glass.GlassFragment", "glassfragment"));
        assert!(!ends_with_ci("ss", "glass"));
        assert!(with_lower("JCDenton", |k| k == "jcdenton"));
        let a = intern(&String::from("Ambient.Hum"));
        assert!(std::ptr::eq(a, intern("Ambient.Hum")));
    }
}

/// FNV-1a of a string (a stable 64-bit key for names compared every frame).
pub fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// One of our shaders (src/shaders/<name>.wesl), importable by the others as `dxview::<name>`. DXVIEW_SHADER_DIR=<dir>
/// takes `<name>.wesl` from there when it exists, to try a change without building.
pub fn shader(name: &str, source: &'static str) -> bevy::shader::Shader {
    let path = format!("embedded://dxview/{name}.wesl");
    if let Some(s) = std::env::var_os("DXVIEW_SHADER_DIR")
        .and_then(|d| std::fs::read_to_string(std::path::Path::new(&d).join(format!("{name}.wesl"))).ok())
    {
        println!("shader: {name} from DXVIEW_SHADER_DIR");
        return bevy::shader::Shader::from_wesl(s, path);
    }
    bevy::shader::Shader::from_wesl(source, path)
}

#[cfg(test)]
mod shader_tests {
    /// Every shader parses. (Bevy only finds out when something is first drawn with it.)
    #[test]
    fn shaders_parse() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/shaders");
        let mut all: Vec<(String, String)> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "wesl"))
            .map(|p| (p.display().to_string(), std::fs::read_to_string(&p).unwrap()))
            .collect();
        assert!(all.len() > 15);
        all.push(("grass".into(), imsim_plants::GRASS_WESL.into()));
        for (name, text) in all {
            if let Err(e) = text.parse::<wesl::syntax::TranslationUnit>() {
                panic!("{name}: {e}");
            }
        }
    }
}
