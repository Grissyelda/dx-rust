//! Mail and bulletin text.

use super::*;

// ------------------------------------------------------------------------------------------------ text

/// A text document from the text package (DeusExTextParser): body text with paragraphs, and the email / file
/// entries it lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Doc {
    /// Text object name (an email's or file's own text).
    pub(super) name: String,
    pub(super) subject: String,
    pub(super) from: String,
    pub(super) to: String,
    pub(super) cc: String,
    /// Nested documents (not used by the original content; kept so terminals can hold folder trees).
    pub(super) children: Vec<Doc>,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Parsed {
    pub(super) body: String,
    pub(super) emails: Vec<Doc>,
    pub(super) files: Vec<Doc>,
}

/// DeusExTextParser + ComputerUIWindow.ProcessDeusExTextTag: text and player names are kept, <P> starts a new
/// paragraph, <EMAIL=name,subject,from,to,cc> and <FILE=name,desc> are collected (at most 10 each), comments and
/// formatting tags are dropped; line breaks in the source don't count.
pub(super) fn parse_text(raw: &str) -> Parsed {
    let s = raw.replace(['\r', '\n', '\0'], "");
    let mut out = Parsed::default();
    let mut rest = s.as_str();
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            out.body.push_str(rest);
            break;
        };
        out.body.push_str(&rest[..lt]);
        let after = &rest[lt + 1..];
        let Some(gt) = after.find('>') else {
            out.body.push_str(&rest[lt..]);
            break;
        };
        let tag = &after[..gt];
        rest = &after[gt + 1..];
        let upper = tag.to_ascii_uppercase();
        if upper == "COMMENT" {
            match rest.to_ascii_uppercase().find("</COMMENT>") {
                Some(e) => rest = &rest[e + "</COMMENT>".len()..],
                None => rest = "",
            }
        } else if upper == "P" {
            if !out.body.is_empty() {
                out.body.push('\n');
            }
        } else if upper == "PLAYERNAME" {
            out.body.push_str(&crate::travel::player_name());
        } else if upper == "PLAYERFIRSTNAME" {
            out.body.push_str(crate::travel::player_name().split(' ').next().unwrap_or(""));
        } else if let Some(v) = upper.strip_prefix("EMAIL=").map(|_| &tag[6..]) {
            if out.emails.len() < 10 {
                let f: Vec<&str> = v.splitn(5, ',').collect();
                let g = |i: usize| f.get(i).map(|s| s.trim().to_string()).unwrap_or_default();
                out.emails.push(Doc { name: g(0), subject: g(1), from: g(2), to: g(3), cc: g(4), children: vec![] });
            }
        } else if let Some(v) = upper.strip_prefix("FILE=").map(|_| &tag[5..]) {
            if out.files.len() < 10 {
                let (n, d) = v.split_once(',').unwrap_or((v, ""));
                out.files.push(Doc { name: n.trim().into(), subject: d.trim().into(), ..default() });
            }
        }
    }
    out
}

/// Text packages, opened as needed.
#[derive(Default)]
pub(super) struct Texts {
    pub(super) pkgs: HashMap<String, Option<unreal_pkg::Package>>,
}

impl Texts {
    pub(super) fn get(&mut self, assets: &mut RuntimeAssets, pkg: &str, name: &str) -> Option<Parsed> {
        if name.is_empty() {
            return None;
        }
        let dir = assets.lib.system_dir().to_path_buf();
        let p = self
            .pkgs
            .entry(pkg.to_ascii_lowercase())
            .or_insert_with(|| unreal_pkg::Package::open(dir.join(format!("{pkg}.u"))).ok());
        // Lay D Denton's ComputerUIWindow.ProcessDeusExText: "FemJC" + the name first for her, else the original.
        let fem = crate::travel::female().then(|| p.as_ref().and_then(|p| p.text_named(&format!("FemJC{name}")))).flatten();
        fem.or_else(|| p.as_ref().and_then(|p| p.text_named(name))).map(|t| parse_text(&t))
    }
}

/// Unreal's string-to-int (atoi): leading digits, else 0.
pub(super) fn atoi(s: &str) -> i32 {
    let t = s.trim_start();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let mut v: i64 = 0;
    for c in t.chars() {
        match c.to_digit(10) {
            Some(d) => v = (v * 10 + d as i64).min(i32::MAX as i64),
            None => break,
        }
    }
    (if neg { -v } else { v }) as i32
}
