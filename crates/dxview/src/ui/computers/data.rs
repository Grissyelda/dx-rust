//! Terminals from the map: users, accounts, views, options.

use super::*;

// ------------------------------------------------------------------------------------------------ data

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Security,
    Personal,
    Public,
    Atm,
    /// The Nameless Mod's vending machines (TNMVendingMachine: a product list, bought with credits).
    Vending,
    /// The Nameless Mod's puzzle machines (tnmpuzzle.rs): the terminal opens straight on the puzzle.
    Puzzle,
}

#[derive(Clone, Debug, Default)]
pub(super) struct User {
    pub(super) name: String,
    pub(super) password: String,
    pub(super) access: u8,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Account {
    pub(super) number: String,
    pub(super) pin: String,
    pub(super) balance: i32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct View {
    pub(super) title: String,
    pub(super) camera: String,
    pub(super) turret: String,
    pub(super) door: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct SpecialOption {
    pub(super) text: String,
    pub(super) trigger_text: String,
    pub(super) user: String,
    pub(super) trigger_event: String,
    pub(super) untrigger_event: String,
    pub(super) once: bool,
    pub(super) triggered: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Node {
    pub(super) name: String,
    pub(super) desc: String,
    pub(super) address: String,
    pub(super) texture: String,
}

/// One computer's or ATM's state (its properties and what's happened to it).
pub(super) struct CompData {
    pub(super) kind: Kind,
    pub(super) pos: DVec3,
    pub(super) users: Vec<User>,
    pub(super) accounts: Vec<Account>,
    pub(super) views: [View; 3],
    pub(super) specials: Vec<SpecialOption>,
    pub(super) node: Node,
    pub(super) text_package: String,
    /// The Nameless Mod (tnmComputers.AttachedPrinter): a printer is attached - emails can be printed.
    pub(super) printer: bool,
    pub(super) bulletin_tags: Vec<String>,
    pub(super) lockout_delay: f32,
    pub(super) msg_locked_out: String,
    pub(super) locked_out: bool,
    /// How often it has been hacked, and whether that can shut it for good (an overhaul's).
    pub(super) times_hacked: u32,
    pub(super) shuts: bool,
    pub(super) lockout_time: f64,
    pub(super) last_hack_time: f64,
    /// Computers.BeginAlarm time (0 = quiet).
    pub(super) last_alarm_time: f64,
    pub(super) alarm_timeout: f64,
    pub(super) alarm: Option<usize>,
    /// ATM.bSuckedDryByHack.
    pub(super) sucked_dry: bool,
    /// TNMVendingMachine: Products (class, cost), numUses left, bAcceptABIVouchers, Description (the title).
    pub(super) products: Vec<(String, i32)>,
    pub(super) vend_uses: i32,
    pub(super) vend_vouchers: bool,
    pub(super) vend_title: String,
    /// The Nameless Mod's ATMs: the accounts are the game-wide ones (TNM_ACCOUNTS).
    pub(super) shared_accounts: bool,
}

pub(super) fn fstr(r: &mut Reader) -> String {
    r.fstring().unwrap_or_default()
}

pub(super) fn name_at(r: &mut Reader, names: &[String]) -> String {
    let i = r.compact_index().unwrap_or(0);
    match names.get(i.max(0) as usize) {
        Some(n) if n != "None" => n.clone(),
        _ => String::new(),
    }
}

pub(super) fn structs<'a>(p: &'a [Property], name: &str) -> Vec<(u32, &'a [u8])> {
    p.iter()
        .filter(|x| x.name.eq_ignore_ascii_case(name))
        .filter_map(|x| match &x.value {
            Value::Struct(_, b) => Some((x.index, b.as_slice())),
            _ => None,
        })
        .collect()
}

pub(super) fn pstr(p: &[Property], n: &str, d: &str) -> String {
    match find(p, n) {
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Name(s)) if s != "None" => s.clone(),
        _ => d.to_string(),
    }
}

pub(super) fn pfloat(p: &[Property], n: &str, d: f32) -> f32 {
    match find(p, n) {
        Some(Value::Float(v)) => *v,
        Some(Value::Int(v)) => *v as f32,
        Some(Value::Byte(v)) => *v as f32,
        _ => d,
    }
}

/// NodeInfo[ComputerNode] from the Computers class defaults (texture refs resolve in DeusEx.u).
pub(super) fn node_of(class: &str, p: &[Property], assets: &mut RuntimeAssets) -> Node {
    // The Nameless Mod's tnmComputers carry their own node list (NodeInfo) and pick from it by ComputerNodeNEW.
    let tnm = unreal_pkg::tnm::active().is_some() && crate::classtree::is_a(class, "tnmComputers");
    let node_i = if tnm { pfloat(p, "ComputerNodeNEW", 0.0) } else { pfloat(p, "ComputerNode", 0.0) } as u32;
    let mut node = Node::default();
    let d = if tnm { p.to_vec() } else { assets.classes.defaults("Computers").to_vec() };
    if let Some((_, b)) = structs(&d, "NodeInfo").into_iter().find(|x| x.0 == node_i) {
        let mut r = Reader::new(b, 0);
        node.name = fstr(&mut r);
        node.desc = fstr(&mut r);
        node.address = fstr(&mut r);
        let t = r.compact_index().unwrap_or(0);
        if t != 0 {
            // The logo reference counts in the package whose defaults hold the list: the class's own, else the
            // nearest ancestor's.
            let pkgs: Vec<String> = if tnm {
                let chain = assets.classes.ancestry(class);
                chain.iter().filter_map(|c| assets.classes.package_of(c)).collect()
            } else {
                vec!["deusex".to_string()]
            };
            for pk in pkgs {
                if let Some(pkg) = assets.classes.packages.get(&pk) {
                    let path = pkg.object_path(t);
                    if path.contains('.') {
                        node.texture = path;
                        break;
                    }
                }
            }
        }
    }
    node
}

/// A terminal's network node: its name and logo texture (diegetic.rs standby screens).
pub fn node_name_logo(lvl: &dx_level::Level, actor: usize, assets: &mut RuntimeAssets) -> (String, String) {
    let Some(a) = lvl.actors.get(actor) else { return Default::default() };
    if base_class(&a.class) == Some("ATM") {
        return (String::new(), String::new());
    }
    let n = node_of(&a.class, &a.props, assets);
    (n.name, n.texture)
}

/// A terminal or cash machine whose login is among the player's notes.
pub(crate) fn login_noted(a: &dx_level::actors::ActorInfo) -> bool {
    use crate::menus::noted;
    structs(&a.props, "userList").iter().any(|(_, b)| {
        let mut r = Reader::new(b, 0);
        let (name, word) = (fstr(&mut r), fstr(&mut r));
        noted(&name) && noted(&word)
    })
}

impl CompData {
    pub(super) fn load(lvl: &dx_level::Level, actor: usize, assets: &mut RuntimeAssets) -> CompData {
        let a = &lvl.actors[actor];
        let p = &a.props;
        let puzzle = crate::tnmpuzzle::machine(&a.class).is_some();
        let kind = match base_class(&a.class).unwrap_or(if is_vending(&a.class) { "Vending" } else if puzzle { "Puzzle" } else { "ATM" }) {
            "Vending" => Kind::Vending,
            "Puzzle" => Kind::Puzzle,
            "ComputerSecurity" => Kind::Security,
            "ComputerPersonal" => Kind::Personal,
            "ComputerPublic" => Kind::Public,
            _ => Kind::Atm,
        };
        let loc = a.location();
        let mut users = Vec::new();
        let mut accounts = Vec::new();
        // userList[8]: the list stops at the first empty name (NumUsers).
        let mut list = structs(p, "userList");
        list.sort_by_key(|x| x.0);
        for (_, b) in list {
            let mut r = Reader::new(b, 0);
            if kind == Kind::Atm {
                let number = fstr(&mut r);
                let pin = fstr(&mut r);
                let balance = r.i32().unwrap_or(0);
                if number.is_empty() {
                    break;
                }
                accounts.push(Account { number, pin, balance });
            } else {
                let name = fstr(&mut r);
                let password = fstr(&mut r);
                let access = r.u8().unwrap_or(0);
                if name.is_empty() {
                    break;
                }
                users.push(User { name, password, access });
            }
        }
        let mut views: [View; 3] = Default::default();
        for (i, b) in structs(p, "Views") {
            if let Some(v) = views.get_mut(i as usize) {
                let mut r = Reader::new(b, 0);
                v.title = fstr(&mut r);
                v.camera = name_at(&mut r, &lvl.names);
                v.turret = name_at(&mut r, &lvl.names);
                v.door = name_at(&mut r, &lvl.names);
            }
        }
        let mut specials: Vec<SpecialOption> = vec![SpecialOption::default(); 4];
        for (i, b) in structs(p, "specialOptions") {
            if let Some(s) = specials.get_mut(i as usize) {
                let mut r = Reader::new(b, 0);
                s.text = fstr(&mut r);
                s.trigger_text = fstr(&mut r);
                s.user = fstr(&mut r);
                s.trigger_event = name_at(&mut r, &lvl.names);
                s.untrigger_event = name_at(&mut r, &lvl.names);
                s.once = r.u8().unwrap_or(0) != 0;
                s.triggered = r.u8().unwrap_or(0) != 0;
            }
        }
        // NodeInfo[ComputerNode] from the Computers class defaults (texture refs resolve in DeusEx.u).
        let node = if kind != Kind::Atm { node_of(&a.class, p, assets) } else { Node::default() };
        // The Nameless Mod's ATMs use the game-wide accounts instead of their own list.
        let shared = kind == Kind::Atm && unreal_pkg::tnm::active().is_some() && crate::classtree::is_a(&a.class, "tnmATM");
        if shared {
            let map = lvl
                .level_info()
                .and_then(|i| match find(&i.props, "mapName") {
                    Some(Value::Str(m)) => Some(m.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            accounts = tnm_accounts(assets, &map);
        }
        let mut d = CompData {
            kind,
            pos: DVec3::new(loc[0] as f64, loc[1] as f64, loc[2] as f64),
            users,
            accounts,
            views,
            specials,
            node,
            text_package: pstr(p, "TextPackage", "DeusExText"),
            printer: crate::tnmmode::active() && !crate::devices::name_prop(p, "AttachedPrinter").is_empty(),
            bulletin_tags: {
                // bulletinTags[0..10] up to the first empty one (tnmComputerPublic), else the original's bulletinTag.
                let mut v: Vec<(u32, String)> = p
                    .iter()
                    .filter(|x| x.name.eq_ignore_ascii_case("bulletinTags"))
                    .filter_map(|x| match &x.value {
                        Value::Name(n) if n != "None" && !n.is_empty() => Some((x.index, n.clone())),
                        _ => None,
                    })
                    .collect();
                v.sort();
                let mut tags = Vec::new();
                for (i, (k, n)) in v.into_iter().enumerate() {
                    if k as usize != i {
                        break;
                    }
                    tags.push(n);
                }
                if tags.is_empty() {
                    tags.push(pstr(p, "bulletinTag", ""));
                }
                tags
            },
            lockout_delay: pfloat(p, "lockoutDelay", 30.0),
            msg_locked_out: pstr(p, "msgLockedOut", "Terminal is locked out for %d more seconds"),
            locked_out: false,
            times_hacked: 0,
            shuts: matches!(find(p, "allowHackingLockout"), Some(Value::Bool(true))),
            lockout_time: 0.0,
            last_hack_time: pfloat(p, "lastHackTime", -9999.0) as f64,
            last_alarm_time: 0.0,
            alarm_timeout: pfloat(p, "alarmTimeout", 30.0) as f64,
            alarm: None,
            sucked_dry: false,
            products: {
                // Products[0..11] up to the first empty one (HUDVendingMachineWindow.init).
                let mut v: Vec<(u32, String, i32)> = p
                    .iter()
                    .filter(|x| x.name.eq_ignore_ascii_case("Products"))
                    .filter_map(|x| match &x.value {
                        Value::Item(c, cost) if c != "None" && !c.is_empty() => {
                            Some((x.index, c.rsplit('.').next().unwrap_or(c).to_string(), *cost))
                        }
                        _ => None,
                    })
                    .collect();
                v.sort();
                let mut out = Vec::new();
                for (i, (k, c, cost)) in v.into_iter().enumerate() {
                    if k as usize != i {
                        break;
                    }
                    out.push((c, cost));
                }
                out
            },
            vend_uses: pfloat(p, "numUses", 10.0) as i32,
            vend_vouchers: matches!(find(p, "bAcceptABIVouchers"), Some(Value::Bool(true))),
            vend_title: pstr(p, "Description", ""),
            shared_accounts: false,
        };
        d.shared_accounts = shared;
        d
    }

    /// Computers.NumUsers / ATM.NumUsers.
    pub(super) fn num_users(&self) -> usize {
        if self.kind == Kind::Atm {
            self.accounts.len()
        } else {
            self.users.len()
        }
    }

    pub(super) fn user_name(&self, i: i32) -> String {
        if i >= 0 {
            if let Some(u) = self.users.get(i as usize) {
                return u.name.clone();
            }
        }
        // Slots past the list are empty strings; out of range is "ERR".
        if (0..8).contains(&i) {
            String::new()
        } else {
            "ERR".into()
        }
    }

    /// ATM.GetBalance: one account, or (-1, hacked) every account's sum times the modifier.
    pub(super) fn balance(&self, i: i32, modifier: f32) -> i32 {
        if i >= 0 {
            self.accounts.get(i as usize).map_or(0, |a| a.balance)
        } else {
            let sum: i32 = self.accounts.iter().map(|a| a.balance).sum();
            (sum as f32 * modifier) as i32
        }
    }
}
