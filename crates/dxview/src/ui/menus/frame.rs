//! Reading a menu's own class defaults: its size, art, buttons.

use super::*;

// ------------------------------------------------------------------------------------------------ widgets

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum W {
    Win,
    Title,
    MenuBtn(u8),
    Act(u8),
    ChoiceBtn(u8),
    ChoiceVal(u8),
    Slider(u8),
    Edit(u8),
    Row(u8, usize),
    ScrollUp(u8),
    ScrollDown(u8),
    ScrollTrack(u8),
    Upgrade,
    Downgrade,
    PortraitPrev,
    PortraitNext,
    Portrait,
    Header(u8),
}

impl KitWid for W {
    fn row(list: u8, i: usize) -> Self {
        W::Row(list, i)
    }
    fn scroll_up(id: u8) -> Self {
        W::ScrollUp(id)
    }
    fn scroll_down(id: u8) -> Self {
        W::ScrollDown(id)
    }
    fn scroll_track(id: u8) -> Self {
        W::ScrollTrack(id)
    }
}

// ------------------------------------------------------------------------------------------------ class data

pub(super) fn pstr(p: &[Property], n: &str) -> String {
    match find(p, n) {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

pub(super) fn pint(p: &[Property], n: &str, d: i32) -> i32 {
    match find(p, n) {
        Some(Value::Int(v)) => *v,
        Some(Value::Byte(v)) => *v as i32,
        Some(Value::Float(v)) => *v as i32,
        _ => d,
    }
}

pub(super) fn pfl(p: &[Property], n: &str, d: f32) -> f32 {
    match find(p, n) {
        Some(Value::Float(v)) => *v,
        Some(Value::Int(v)) => *v as f32,
        Some(Value::Byte(v)) => *v as f32,
        _ => d,
    }
}

pub(super) fn pbool(p: &[Property], n: &str) -> bool {
    matches!(find(p, n), Some(Value::Bool(true)))
}

pub(super) fn ppath(p: &[Property], n: &str) -> String {
    match find(p, n) {
        Some(Value::Path(s)) if !s.ends_with(".None") => s.clone(),
        _ => String::new(),
    }
}

pub(super) fn indexed<'a>(p: &'a [Property], n: &str) -> Vec<(u32, &'a Value)> {
    let mut v: Vec<(u32, &Value)> = p.iter().filter(|x| x.name.eq_ignore_ascii_case(n)).map(|x| (x.index, &x.value)).collect();
    v.sort_by_key(|x| x.0);
    v
}

pub(super) fn short(path: &str) -> String {
    path.rsplit('.').next().unwrap_or(path).to_string()
}

pub(super) fn texname(path: &str) -> String {
    path.trim_start_matches("DeusExUI.UserInterface.").to_string()
}

/// MenuUIWindow's frame values for a class.
#[derive(Clone, Debug, Default)]
pub(super) struct Frame {
    pub(super) class: String,
    pub(super) title: String,
    pub(super) cw: i32,
    pub(super) ch: i32,
    pub(super) voff: i32,
    pub(super) textures: Vec<String>,
    pub(super) cols: i32,
    pub(super) left_edge: bool,
    pub(super) right_edge: bool,
    pub(super) bar: bool,
    pub(super) help: bool,
    pub(super) help_always: bool,
    pub(super) help_y: i32,
    /// (align: 0 left / 2 right, AB_ action, label, key)
    pub(super) actions: Vec<(u8, u8, String, String)>,
    /// Shadow: offset, size, textures.
    pub(super) shadow: Option<((i32, i32), (i32, i32))>,
    pub(super) escape_saves: bool,
    pub(super) min_title: i32,
    /// Ours: a band of the client background left out (y, height) - the empty choice wells under the last row of a
    /// screen that offers fewer settings than the original's art has room for. The window is that much shorter.
    pub(super) cuts: Vec<(i32, i32)>,
    /// Ours: a band of the client background drawn twice (y, height), the copy right under it - a row added to the
    /// art (the main menu's Achievements button). The window is that much taller.
    pub(super) dups: Vec<(i32, i32)>,
}

pub(super) fn frame(assets: &mut RuntimeAssets, class: &str) -> Frame {
    let d = assets.classes.defaults(class);
    let mut f = Frame {
        class: class.to_string(),
        title: pstr(&d, "Title"),
        cw: pint(&d, "ClientWidth", 300),
        ch: pint(&d, "ClientHeight", 200),
        voff: pint(&d, "verticalOffset", 0),
        cols: pint(&d, "textureCols", 1).max(1),
        left_edge: pbool(&d, "bLeftEdgeActive"),
        right_edge: pbool(&d, "bRightEdgeActive"),
        bar: pbool(&d, "bActionButtonBarActive"),
        help: pbool(&d, "bUsesHelpWindow"),
        help_always: pbool(&d, "bHelpAlwaysOn"),
        help_y: pint(&d, "helpPosY", 0),
        escape_saves: pbool(&d, "bEscapeSavesSettings"),
        min_title: 200,
        ..default()
    };
    for (_, v) in indexed(&d, "clientTextures") {
        if let Value::Path(p) = v {
            if !p.ends_with(".None") {
                f.textures.push(texname(p));
            }
        }
    }
    let label_of = |k: &str| pstr(&d, k);
    for (_, v) in indexed(&d, "actionButtons") {
        if let Value::Struct(_, b) = v {
            let mut r = Reader::new(b, 0);
            let align = r.u8().unwrap_or(0);
            let action = r.u8().unwrap_or(0);
            let text = r.fstring().unwrap_or_default();
            let key = r.fstring().unwrap_or_default();
            if action == 0 {
                break;
            }
            let lbl = match action {
                1 => label_of("btnLabelOK"),
                2 => label_of("btnLabelCancel"),
                3 => label_of("btnLabelResetToDefaults"),
                4 => label_of("btnLabelPrevious"),
                _ => text,
            };
            f.actions.push((align, action, lbl, key));
        }
    }
    let shadow = ppath(&d, "winShadowClass");
    if !shadow.is_empty() {
        let s = assets.classes.defaults(&short(&shadow));
        f.shadow = Some(((pint(&s, "shadowOffsetX", 0), pint(&s, "shadowOffsetY", 0)), (pint(&s, "shadowWidth", 0), pint(&s, "shadowHeight", 0))));
    }
    f
}

pub(super) fn menu_buttons(assets: &mut RuntimeAssets, class: &str) -> (Vec<MenuBtn>, i32, i32) {
    let d = assets.classes.defaults(class);
    // Invoked classes are object indices in the menu class's own package.
    let pkg = assets.classes.package_of(class).unwrap_or_else(|| "deusex".into());
    let names: Vec<String> = indexed(&d, "ButtonNames")
        .into_iter()
        .filter_map(|(_, v)| match v {
            Value::Str(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    let defs = indexed(&d, "buttonDefaults");
    let mut out = Vec::new();
    for (i, n) in names.iter().enumerate() {
        if n.is_empty() {
            break;
        }
        let Some((_, Value::Struct(_, b))) = defs.iter().find(|x| x.0 as usize == i) else { continue };
        let mut r = Reader::new(b, 0);
        let y = r.i32().unwrap_or(0);
        let action = r.u8().unwrap_or(0);
        let invoke_i = r.compact_index().unwrap_or(0);
        let key = r.fstring().unwrap_or_default();
        let invoke = if invoke_i != 0 {
            assets.classes.packages.get(&pkg).map(|p| short(&p.object_path(invoke_i))).unwrap_or_default()
        } else {
            String::new()
        };
        out.push(MenuBtn { label: n.clone(), y, action, invoke, key, enabled: true });
    }
    (out, pint(&d, "buttonXPos", 7), pint(&d, "buttonWidth", 245))
}
