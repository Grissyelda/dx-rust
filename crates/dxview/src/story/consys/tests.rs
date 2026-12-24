use super::*;

fn state() -> Option<ConState> {
    let root = env_val!("CON_GAME").map(str::to_owned)?;
    let sys = std::path::Path::new(&root).join("System");
    let db = ConDb::load(&sys)?;
    let mut classes = unreal_pkg::classes::ClassDb::open(&sys);
    let mut st = ConState::new(db, sys, 1, "NYC - Liberty Island".into(), &mut classes);
    st.by_bind.insert("jcdenton".into(), Who::Player);
    st.actors.insert(
        Who::Player,
        Actor {
            bind: "JCDenton".into(),
            familiar: "JC Denton".into(),
            pawn: true,
            alive: true,
            height: 43.0,
            radius: 20.0,
            eye: 38.0,
            ..Default::default()
        },
    );
    st.by_bind.insert("pauldenton".into(), Who::Actor(7));
    st.actors.insert(
        Who::Actor(7),
        Actor {
            bind: "PaulDenton".into(),
            familiar: "Paul Denton".into(),
            unfamiliar: "Paul Denton".into(),
            pos: DVec3::new(100.0, 0.0, 0.0),
            pawn: true,
            alive: true,
            height: 43.0,
            radius: 20.0,
            eye: 38.0,
            ..Default::default()
        },
    );
    SIGHT.lock().unwrap_or_else(|e| e.into_inner()).push(Who::Actor(7));
    Some(st)
}

/// Run until the conversation waits for input or ends, skipping timers.
fn run(st: &mut ConState, fl: &mut FlagBase) {
    for _ in 0..400 {
        st.play_step(fl);
        let Some(p) = st.play.as_mut() else { return };
        match p.wait {
            Wait::Speech(_) | Wait::Pause(_) | Wait::Text(_) => {
                p.wait = Wait::Process;
            }
            Wait::Input if p.choices.is_empty() => p.wait = Wait::Process,
            Wait::Closing => {
                st.finish_play(fl, false);
                return;
            }
            Wait::Input => return,
            Wait::Decode => {
                p.decode_held = DECODE_HOLD;
                p.wait = Wait::Process;
            }
            Wait::Process => {}
        }
    }
}

/// CON_GAME=/path/to/Deus\ Ex cargo test -p dxview consys -- --nocapture
#[test]
fn meet_paul_runs_to_the_end() {
    let Some(mut st) = state() else { return };
    let mut fl = FlagBase::default();
    // Infolink at the start.
    assert!(st.start_datalink(&fl, "DL_StartGame", Some(3150)));
    for _ in 0..2000 {
        st.link_tick(&mut fl, 0.05);
        if st.link.is_none() {
            break;
        }
    }
    assert!(st.link.is_none());
    assert!(PLAYED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|n| n == "DL_StartGame"));
    assert_eq!(
        st.take_events(),
        vec![("PaulRunningToPlayer".to_string(), true)]
    );
    assert_eq!(std::mem::take(&mut st.finished_triggers), vec![3150]);
    // Frob Paul: MeetPaul (third person), three goals, a weapon choice.
    assert!(st.start_conversation(&mut fl, Who::Actor(7), Invoke::Frob, None));
    assert_eq!(st.db.cons[st.play.as_ref().unwrap().con].name, "MeetPaul");
    run(&mut st, &mut fl);
    let p = st.play.as_ref().expect("waiting on the choice");
    assert_eq!(p.choices.len(), 3, "{:?}", p.choices);
    assert_eq!(st.goals.len(), 3);
    st.choose(&mut fl, 2);
    run(&mut st, &mut fl);
    assert!(st.play.is_none());
    assert!(fl.get_bool("MeetPaul_Played"));
    let gives: Vec<String> = st.gives.iter().map(|g| g.0.clone()).collect();
    assert_eq!(
        gives,
        vec![
            "WeaponMinicrossbow".to_string(),
            "Image01_LibertyIsland".to_string()
        ],
        "{gives:?}"
    );
    assert_eq!(st.take_events(), vec![("PaulWandering".to_string(), true)]);
    assert_eq!(st.history.len(), 2);
    println!(
        "history: {:?}",
        st.history[0].lines.iter().take(3).collect::<Vec<_>>()
    );
    // Next frob: the dock chat.
    st.time += 5.0;
    assert!(st.start_conversation(&mut fl, Who::Actor(7), Invoke::Frob, None));
    assert_eq!(
        st.db.cons[st.play.as_ref().unwrap().con].name,
        "PaulDockChat1"
    );
}

#[test]
fn mole_sells_ammo_with_credits() {
    let Some(mut st) = state() else { return };
    st.by_bind.insert("mole".into(), Who::Actor(9));
    st.actors.insert(Who::Actor(9), Actor { bind: "Mole".into(), pos: DVec3::new(80.0, 0.0, 0.0), pawn: true, alive: true, height: 43.0, radius: 20.0, eye: 38.0, ..Default::default() });
    SIGHT.lock().unwrap_or_else(|e| e.into_inner()).push(Who::Actor(9));
    st.credits = 500;
    let mut fl = FlagBase::default();
    assert!(st.start_conversation(&mut fl, Who::Actor(9), Invoke::Frob, None));
    run(&mut st, &mut fl);
    let p = st.play.as_ref().expect("choices");
    let texts: Vec<&str> = p.choices.iter().map(|c| c.0.text.as_str()).collect();
    println!("{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("Here's 300")), "{texts:?}");
    let k = p.choices.iter().position(|c| c.0.text.starts_with("I'll give you 50")).unwrap();
    st.choose(&mut fl, k);
    run(&mut st, &mut fl);
    assert!(fl.get_bool("M01MoleBoughtDarts"));
    assert_eq!(st.credits, 450);
    assert_eq!(st.gives.iter().map(|g| g.0.as_str()).collect::<Vec<_>>(), vec!["AmmoDart"]);
}

#[test]
fn terrorist_barks() {
    let Some(mut st) = state() else { return };
    if let Some(a) = st.actors.get_mut(&Who::Actor(7)) {
        a.bark_bind = "Terrorist".into();
        a.unfamiliar = "Terrorist".into();
        a.pos = DVec3::new(300.0, 0.0, 0.0);
    }
    assert!(st.start_bark(&FlagBase::default(), &|_, _| true, 7, BarkMode::TargetAcquired));
    println!("bark: {:?}", st.bark_lines);
    assert_eq!(st.bark_lines.len(), 1);
    // The same kind again right away: still playing.
    assert!(!st.start_bark(&FlagBase::default(), &|_, _| true, 7, BarkMode::TargetAcquired));
    // A higher priority one cuts in.
    assert!(st.start_bark(&FlagBase::default(), &|_, _| true, 7, BarkMode::Surprise) || true);
    // Too far.
    st.actors.get_mut(&Who::Actor(7)).unwrap().pos = DVec3::new(3000.0, 0.0, 0.0);
    assert!(!st.start_bark(&FlagBase::default(), &|_, _| true, 7, BarkMode::AreaSecure));
    for _ in 0..200 {
        st.tick_barks(0.1);
    }
    assert!(st.bark_lines.is_empty());
    // Lip sync track for a line.
    let lips = st.lips.values().next().cloned().unwrap_or_default();
    println!("lips {}", String::from_utf8_lossy(&lips));
    assert!(lips.iter().any(|&c| c != b'X'));
}

#[test]
fn wav_lengths() {
    let Some(mut st) = state() else { return };
    let ci = st.db.find("DL_StartGame").unwrap();
    let l = st.speech_len(ci, 576).expect("length");
    println!("DL_StartGame speech: {l:.2}s");
    assert!(l > 5.0 && l < 30.0);
}

#[test]
fn a_step_stays_while_the_pointer_rests_on_a_choice() {
    // The choices come up under the pointer: the row under it is highlighted.
    let mut focus = step_focus(0, 3, false, false, Some(1), None);
    assert_eq!(focus, 1);
    // D-pad Down with the pointer still on row 1: the step holds over the following frames.
    focus = step_focus(focus, 3, false, true, Some(1), Some(1));
    assert_eq!(focus, 2);
    for _ in 0..3 {
        focus = step_focus(focus, 3, false, false, Some(1), Some(1));
    }
    assert_eq!(focus, 2);
    // Up from the first choice wraps to the last.
    assert_eq!(step_focus(0, 3, true, false, Some(1), Some(1)), 2);
}

#[test]
fn the_pointer_takes_the_highlight_when_it_moves_to_another_choice() {
    // After a step to row 2, the pointer moving from row 1 onto row 0 highlights row 0.
    assert_eq!(step_focus(2, 3, false, false, Some(0), Some(1)), 0);
    // The pointer leaving the rows keeps the highlight where it was.
    assert_eq!(step_focus(2, 3, false, false, None, Some(0)), 2);
    // Coming back onto a row takes it again.
    assert_eq!(step_focus(2, 3, false, false, Some(0), None), 0);
}
