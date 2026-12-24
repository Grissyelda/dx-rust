//! The Nameless Mod's shared bank accounts and account balances.

use super::*;

// ------------------------------------------------------------------------------------------------ TNM ATMs

/// The Nameless Mod's ATMs share one set of bank accounts for the whole game (tnmATMAccountManager, a travelling
/// actor the player owns): what's taken from an account at one machine is gone at every other, in every map.
pub(super) static TNM_ACCOUNTS: Mutex<Option<Vec<Account>>> = Mutex::new(None);

/// The accounts Trestkon.CreateATMAccountManager starts the game with: read from the player's own copy of the mod
/// (the assignments in that function's script text; the training map has its own single account).
pub(super) fn tnm_starting_accounts(assets: &mut RuntimeAssets, training: bool) -> Vec<Account> {
    accounts_from(assets, "function CreateATMAccountManager", training)
}

/// The UserList assignments in one of Trestkon's functions (CreateATMAccountManager, or the ResetATMs cheat).
pub(super) fn accounts_from(assets: &mut RuntimeAssets, func: &str, training: bool) -> Vec<Account> {
    let Some(src) = assets.classes.script_text("Trestkon") else { return Vec::new() };
    let Some(start) = src.find(func) else { return Vec::new() };
    let body = &src[start..];
    let body = &body[..body.find("\nfunction ").or_else(|| body[1..].find("function ").map(|i| i + 1)).unwrap_or(body.len())];
    // The training branch is the block after the first test of the training map's name; the rest is the game's.
    let lower = body.to_ascii_lowercase();
    let train_at = lower.find("25_tnmtraining");
    let else_at = train_at.and_then(|t| lower[t..].find("else").map(|e| t + e));
    let part = match (training, train_at, else_at) {
        (true, Some(t), Some(e)) => &body[t..e],
        (false, _, Some(e)) => &body[e..],
        _ => body,
    };
    let mut out: Vec<Account> = Vec::new();
    for stmt in part.split(';') {
        let st = stmt.trim();
        let lo = st.to_ascii_lowercase();
        let Some(i) = lo.find("userlist[") else { continue };
        let rest = &st[i + 9..];
        let Some(close) = rest.find(']') else { continue };
        let Ok(idx) = rest[..close].trim().parse::<usize>() else { continue };
        let Some(eq) = rest.find('=') else { continue };
        let field = rest[close + 1..eq].trim().trim_start_matches('.').to_ascii_lowercase();
        let val = rest[eq + 1..].trim().trim_matches('"').to_string();
        if idx >= 9 {
            continue;
        }
        if out.len() <= idx {
            out.resize(idx + 1, Account::default());
        }
        match field.as_str() {
            "accountnumber" => out[idx].number = val,
            "pin" => out[idx].pin = val,
            "balance" => out[idx].balance = val.parse().unwrap_or(0),
            _ => {}
        }
    }
    out.retain(|a| !a.number.is_empty());
    out
}

pub(super) fn tnm_accounts(assets: &mut RuntimeAssets, map: &str) -> Vec<Account> {
    let mut g = TNM_ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        let mut v = tnm_starting_accounts(assets, map.to_ascii_lowercase().starts_with("25_tnmtraining"));
        if let Ok(mut q) = TNM_ACCOUNT_ADDS.lock() {
            for (i, n) in q.drain(..) {
                if let Some(a) = v.get_mut(i) {
                    a.balance += n;
                }
            }
        }
        println!("TNM ATM accounts: {} (total c{})", v.len(), v.iter().map(|a| a.balance).sum::<i32>());
        *g = Some(v);
    }
    g.clone().unwrap_or_default()
}

/// Credits added to shared accounts by index (a mission script topping them up before the manager was made in
/// this session's memory: applied when it is).
pub(super) static TNM_ACCOUNT_ADDS: Mutex<Vec<(usize, i32)>> = Mutex::new(Vec::new());

/// UserList[i].balance += n on the game-wide accounts.
pub fn tnm_accounts_add(adds: &[(usize, i32)]) {
    let mut g = TNM_ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_mut() {
        Some(v) => {
            for &(i, n) in adds {
                if let Some(a) = v.get_mut(i) {
                    a.balance += n;
                }
            }
        }
        None => {
            if let Ok(mut q) = TNM_ACCOUNT_ADDS.lock() {
                q.extend_from_slice(adds);
            }
        }
    }
}

/// Trestkon.ResetATMs (a cheat): the accounts as that function sets them.
// uc: Trestkon.ResetATMs
pub fn tnm_accounts_cheat_reset(assets: &mut RuntimeAssets) {
    let v = accounts_from(assets, "exec function ResetATMs", false);
    if !v.is_empty() {
        if let Ok(mut g) = TNM_ACCOUNTS.lock() {
            *g = Some(v);
        }
    }
}

/// A new game (and the intro, where the original destroys the manager): the accounts start over.
pub fn tnm_accounts_reset() {
    if let Ok(mut q) = TNM_ACCOUNT_ADDS.lock() {
        q.clear();
    }
    if let Ok(mut g) = TNM_ACCOUNTS.lock() {
        *g = None;
    }
}

/// The shared accounts for the save (empty when not made yet).
pub fn tnm_accounts_save() -> Vec<(String, String, i32)> {
    TNM_ACCOUNTS
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .map(|v| v.into_iter().map(|a| (a.number, a.pin, a.balance)).collect())
        .unwrap_or_default()
}

pub fn tnm_accounts_restore(v: &[(String, String, i32)]) {
    if let Ok(mut g) = TNM_ACCOUNTS.lock() {
        *g = if v.is_empty() {
            None
        } else {
            Some(v.iter().map(|(n, p, b)| Account { number: n.clone(), pin: p.clone(), balance: *b }).collect())
        };
    }
}

/// ATM.ModBalance with bSync: take credits from the account, and from the same account (number and PIN) on
/// every other ATM in the map; hacked (-1), every account is zeroed.
pub(super) fn mod_balance(data: &mut HashMap<usize, CompData>, actor: usize, i: i32, n: i32) {
    mod_balance_map(data, actor, i, n);
    // The Nameless Mod's shared accounts: what this machine now shows is what every machine shows.
    if let Some(d) = data.get(&actor) {
        if d.shared_accounts {
            if let Ok(mut g) = TNM_ACCOUNTS.lock() {
                *g = Some(d.accounts.clone());
            }
        }
    }
}

pub(super) fn mod_balance_map(data: &mut HashMap<usize, CompData>, actor: usize, i: i32, n: i32) {
    let Some(d) = data.get_mut(&actor) else { return };
    if i < 0 {
        for a in &mut d.accounts {
            a.balance = 0;
        }
        return;
    }
    let Some(a) = d.accounts.get_mut(i as usize) else { return };
    a.balance -= n;
    let (num, pin) = (a.number.to_uppercase(), a.pin.to_uppercase());
    for (k, other) in data.iter_mut() {
        if *k == actor || other.kind != Kind::Atm {
            continue;
        }
        for acc in &mut other.accounts {
            if acc.number.to_uppercase() == num && acc.pin.to_uppercase() == pin {
                acc.balance -= n;
            }
        }
    }
}
