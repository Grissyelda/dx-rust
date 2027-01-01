//! Playing a conversation: its events, jumps, checks, gifts and choices.

use super::*;

impl ConState {
    /// How many conversations this mission lists (the quest rig's report).
    pub fn mission_conversations(&self) -> usize {
        self.db.missions.get(&self.mission).map_or(0, |m| m.len())
    }

    /// The conversation called `name`, this mission's first.
    pub(super) fn con_named(&self, name: &str) -> Option<usize> {
        let mine = self.db.missions.get(&self.mission);
        mine.into_iter()
            .flatten()
            .copied()
            .find(|&i| self.db.cons[i].name.eq_ignore_ascii_case(name))
            .or_else(|| {
                self.db
                    .cons
                    .iter()
                    .position(|c| c.name.eq_ignore_ascii_case(name))
            })
    }

    /// ConPlayBark.GetBarkSpeech: follow jumps and random labels to the first speech (Lay D Denton's version also
    /// follows flag checks, which its barks use to pick lines for her).
    pub(super) fn bark_speech(&self, flags: &FlagBase, con: usize) -> Option<(String, i32)> {
        let check = crate::travel::lddp();
        let c = &self.db.cons[con];
        let mut i = 0usize;
        for _ in 0..64 {
            let e = c.events.get(i)?;
            match &e.kind {
                EventKind::Speech { text, sound_id, .. } => return Some((text.clone(), *sound_id)),
                EventKind::Jump { label, con: jc } => {
                    if label.is_empty() {
                        i += 1;
                    } else if jc.is_some_and(|j| j != con) {
                        return None;
                    } else {
                        i = c.label_index(label)?;
                    }
                }
                EventKind::Random { labels, .. } => {
                    if labels.is_empty() {
                        return None;
                    }
                    let k = ((sfrand() * labels.len() as f32) as usize).min(labels.len() - 1);
                    i = c.label_index(&labels[k])?;
                }
                EventKind::CheckFlag { flags: refs, label } if check => {
                    if Self::check_flags(flags, refs) {
                        i = c.label_index(label)?;
                    } else {
                        i += 1;
                    }
                }
                EventKind::End => return None,
                _ => i += 1,
            }
        }
        None
    }

    /// BarkManager.Tick: age the current and recent barks and the HUD lines.
    pub(super) fn tick_barks(&mut self, dt: f32) {
        for k in 0..self.barks.len() {
            let done = match self.barks[k].as_mut() {
                Some(b) => {
                    b.timer += dt;
                    b.timer >= b.duration
                }
                None => false,
            };
            if done {
                self.remove_current_bark(k);
            }
        }
        for b in &mut self.recent_barks {
            b.timer += dt;
        }
        self.recent_barks.retain(|b| b.timer < b.duration);
        for l in &mut self.bark_lines {
            l.shown += dt;
        }
        self.bark_lines.retain(|l| l.shown <= l.duration);
    }

    /// RemoveCurrentBark: into recentBarks (replacing the one closest to expiring when all 32 are in use).
    pub(super) fn remove_current_bark(&mut self, k: usize) {
        let Some(mut b) = self.barks[k].take() else { return };
        b.duration = b.mode.timeout();
        b.timer = 0.0;
        if self.recent_barks.len() >= 32 {
            if let Some((i, _)) = self
                .recent_barks
                .iter()
                .enumerate()
                .min_by(|a, c| (a.1.duration - a.1.timer).total_cmp(&(c.1.duration - c.1.timer)))
            {
                self.recent_barks.remove(i);
            }
        }
        self.recent_barks.push(b);
    }

    /// BarkManager.StartBark.
    pub(super) fn start_bark(&mut self, flags: &FlagBase, sees: &dyn Fn(DVec3, DVec3) -> bool, who: usize, mode: BarkMode) -> bool {
        // StartAIBarkConversation: not during a third-person conversation.
        if self.play.as_ref().is_some_and(|p| !p.first_person) {
            return false;
        }
        let (Some(pawn), Some(me)) = (self.actors.get(&Who::Actor(who)), self.actors.get(&Who::Player)) else {
            return false;
        };
        if !pawn.alive || pawn.bark_bind.is_empty() {
            return false;
        }
        // CheckRadius / CheckHeightDifference.
        if pawn.pos.distance(me.pos) > 1000.0 {
            return false;
        }
        let visible = sees(me.pos, pawn.pos);
        let offset = if visible { 500.0 } else { 100.0 };
        if (me.pos.z - pawn.pos.z).abs() > (me.height - pawn.height).abs() + offset {
            return false;
        }
        let name = format!("{}_Bark{}", pawn.bark_bind, mode.suffix());
        let Some(con) = self.con_named(&name) else {
            return false;
        };
        // GetAvailableCurrentBarkSlot.
        let prio = mode.priority();
        let mut slot = None;
        for k in 0..self.barks.len() {
            match &self.barks[k] {
                None => slot = Some(k),
                Some(b) if b.who == who => {
                    if b.priority < prio {
                        slot = Some(k);
                        break;
                    }
                }
                Some(b) if b.mode == mode
                    && b.timer < 1.0 => {
                        break;
                    }
                _ => {}
            }
        }
        let Some(slot) = slot else { return false };
        // IsBarkPlaying / HasBarkTypePlayedRecently.
        if self.barks.iter().flatten().any(|b| b.con == con) {
            return false;
        }
        if self.recent_barks.iter().any(|b| b.who == who && b.mode == mode) {
            return false;
        }
        let Some((text, sound_id)) = self.bark_speech(flags, con) else {
            return false;
        };
        let mut duration = None;
        if sound_id >= 0 {
            if let (Some(len), Some(path)) = (self.speech_len(con, sound_id), self.speech_path(con, sound_id)) {
                crate::sound::play_owned(
                    crate::sound::npc_owner(who),
                    crate::sound::slot::TALK,
                    &path,
                    Some(pawn_pos(self, who)),
                    1.0,
                    1024.0,
                    1.0,
                );
                duration = Some(len);
            }
        }
        let duration = duration.unwrap_or_else(|| (text.chars().count() as f32 * 0.1).max(3.0));
        // BarkManager: the line shows only with Subtitles on.
        if !text.trim().is_empty() && crate::settings::subtitles() {
            // TNMHUDBarkDisplayItem.SetBarkSpeech: a decoration or item that barks goes by its ItemName.
            // uc: TNMHUDBarkDisplayItem.SetBarkSpeech
            let name = self
                .actors
                .get(&Who::Actor(who))
                .map(|a| if crate::tnmmode::active() && !a.pawn { a.item_name.clone() } else { a.unfamiliar.clone() })
                .unwrap_or_default();
            self.bark_lines.push(BarkLine {
                name,
                text: text.trim().to_string(),
                duration: duration + crate::access::extra_time(text.trim().chars().count()),
                shown: 0.0,
            });
        }
        // SetBarkInfo (a lower-priority bark of the same pawn is cut short into the recent list).
        self.remove_current_bark(slot);
        self.barks[slot] = Some(BarkSlot {
            con,
            who,
            mode,
            duration,
            timer: 0.0,
            priority: prio,
        });
        true
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Invoke {
    Forced,
    Frob,
    Radius,
    Named,
}

pub(super) fn fold(s: &str) -> String {
    s.to_ascii_lowercase()
}

pub(super) fn is_bark(c: &dx_level::conversations::Conversation) -> bool {
    let p = format!("{}_bark", c.owner_name.to_ascii_lowercase());
    c.name.to_ascii_lowercase().starts_with(&p)
}

impl Link {
    /// The window is up (not waiting for a conversation to end).
    pub fn is_visible(&self) -> bool {
        self.phase != LinkPhase::Held
    }
}

impl ConState {
    pub(super) fn new(
        db: impl Into<std::sync::Arc<ConDb>>,
        sys_dir: PathBuf,
        mission: i32,
        location: String,
        classes: &mut unreal_pkg::classes::ClassDb,
    ) -> ConState {
        let db: Arc<ConDb> = db.into();
        let mut owners: HashMap<String, Vec<usize>> = HashMap::new();
        for &i in db.missions.get(&mission).into_iter().flatten() {
            owners
                .entry(fold(&db.cons[i].owner_name))
                .or_default()
                .push(i);
        }
        let d = classes.defaults("DataLinkPlay");
        let mut names = HashMap::new();
        for p in d
            .iter()
            .filter(|p| p.name.eq_ignore_ascii_case("infoLinkNames"))
        {
            if let Value::Struct(_, b) = &p.value {
                let mut r = unreal_pkg::Reader::new(b, 0);
                if let (Ok(a), Ok(n)) = (r.fstring(), r.fstring()) {
                    names.insert(a, n);
                }
            }
        }
        // The Nameless Mod (tnmdatalinkplay.newinfoLinkNames): its own speakers, each with a portrait texture (or
        // none: the infolink then shows no picture).
        if crate::tnmmode::active() {
            let mut ports = HashMap::new();
            for p in classes.defaults("tnmdatalinkplay").iter().filter(|p| p.name.eq_ignore_ascii_case("newinfoLinkNames")) {
                if let Value::Struct(_, b) = &p.value {
                    let mut r = unreal_pkg::Reader::new(b, 0);
                    if let (Ok(a), Ok(n), Ok(pt)) = (r.fstring(), r.fstring(), r.fstring()) {
                        ports.insert(fold(&a), pt);
                        names.insert(a, n);
                    }
                }
            }
            if let Ok(mut t) = TNM_PORTRAITS.lock() {
                *t = ports.into_iter().collect();
            }
        }
        let st = |p: &[unreal_pkg::props::Property], n: &str, dflt: &str| match find(p, n) {
            Some(Value::Str(s)) => s.clone(),
            _ => dflt.to_string(),
        };
        let end_transmission = st(&d, "EndTransmission", "END TRANSMISSION...");
        let h = classes.defaults("HUDInfoLinkDisplay");
        let incoming = st(&h, "IncomingTransmission", "INCOMING TRANSMISSION...");
        let queued_text = st(&h, "strQueued", "message waiting...");
        let pl = classes.defaults("DeusExPlayer");
        let mut strings = HashMap::new();
        for (k, dflt) in [
            ("GoalAdded", "Goal Received - Check DataVault For Details"),
            ("NoteAdded", "Note Received - Check DataVault For Details"),
            ("PrimaryGoalCompleted", "Primary Goal Completed"),
            ("SecondaryGoalCompleted", "Secondary Goal Completed"),
        ] {
            strings.insert(k, st(&pl, k, dflt));
        }
        ConState {
            force_next: false,
            db,
            sys_dir,
            mission,
            location,
            audio: HashMap::new(),
            lens: HashMap::new(),
            lips: HashMap::new(),
            barks: Default::default(),
            recent_barks: Vec::new(),
            bark_lines: Vec::new(),
            actors: HashMap::new(),
            owners,
            by_bind: HashMap::new(),
            play: None,
            link: None,
            link_queue: Vec::new(),
            history: Vec::new(),
            goals: Vec::new(),
            notes: Vec::new(),
            images: Vec::new(),
            image_notes: HashMap::new(),
            pinned: Vec::new(),
            time: 0.0,
            last_first: None,
            last_third: None,
            con_played_at: HashMap::new(),
            last_con_end: HashMap::new(),
            events: Vec::new(),
            messages: Vec::new(),
            gives: Vec::new(),
            finished_triggers: Vec::new(),
            radius_timer: 0.0,
            names,
            end_transmission,
            incoming,
            queued_text,
            strings,
            player_falling: false,
            player_swimming: false,
            player_dead: false,
            credits: 0,
            health: 100,
        }
    }

    pub(super) fn pos(&self, w: Who) -> DVec3 {
        self.actors.get(&w).map_or(DVec3::ZERO, |a| a.pos)
    }

    pub(super) fn who(&self, bind: &str) -> Option<Who> {
        self.by_bind.get(&fold(bind)).copied()
    }

    /// A pawn in the conversation playing went into a state of its own after it started.
    pub(super) fn engaged_since_start(&self, con: usize) -> bool {
        let Some(p) = self.play.as_ref() else { return false };
        self.actors.iter().any(|(w, a)| {
            a.pawn
                && a.engaged_at.is_some_and(|t| t > p.started)
                && (p.invoke == *w || p.speaker == Some(*w) || p.speaking_to == Some(*w) || self.speaks_in(con, *w))
        })
    }

    pub(super) fn speaks_in(&self, con: usize, w: Who) -> bool {
        let Some(a) = self.actors.get(&w) else {
            return false;
        };
        self.db.cons[con].events.iter().any(|e| match &e.kind {
            EventKind::Speech {
                speaker,
                speaking_to,
                ..
            } => speaker.eq_ignore_ascii_case(&a.bind) || speaking_to.eq_ignore_ascii_case(&a.bind),
            _ => false,
        })
    }

    /// GetDisplayName: FamiliarName once a conversation with the actor has ended (or when asked for), else
    /// UnfamiliarName, else the BindName.
    pub(super) fn display_name(&self, bind: &str, familiar: bool) -> String {
        let Some(w) = self.who(bind) else {
            return bind.to_string();
        };
        let Some(a) = self.actors.get(&w) else {
            return bind.to_string();
        };
        let met =
            familiar || self.last_con_end.get(&w).is_some_and(|t| *t > 0.0) || w == Who::Player;
        if met && !a.familiar.is_empty() {
            return a.familiar.clone();
        }
        if !a.unfamiliar.is_empty() {
            return a.unfamiliar.clone();
        }
        a.bind.clone()
    }

    pub(super) fn check_flags(flags: &FlagBase, refs: &[FlagRef]) -> bool {
        // (The Nameless Mod reads some flag names as questions about the game: tnmpawn::flag_set.)
        refs.iter().all(|r| crate::tnmpawn::flag_set(flags, &r.name) == r.value)
    }

    pub(super) fn played(flags: &FlagBase, name: &str) -> bool {
        flags.get_bool(&format!("{name}_Played"))
    }

    /// The speech's length in seconds (Conversation.GetSpeechLength).
    pub(super) fn speech_len(&mut self, con: usize, sound_id: i32) -> Option<f32> {
        if sound_id < 0 {
            return None;
        }
        let pkg = self.db.cons[con].audio_package.clone();
        if let Some(l) = self.lens.get(&(pkg.clone(), sound_id)) {
            return Some(*l);
        }
        let sys = self.sys_dir.clone();
        let au = self
            .audio
            .entry(pkg.clone())
            .or_insert_with(|| ConAudio::load(&sys, &pkg))
            .as_ref()?;
        let e = au.export(sound_id)?;
        let path = format!("{}.{}", dx_level::conversations::audio_file(&pkg), e.name);
        match crate::sound::cached(&path) {
            // Decoded already (prefetched in the background when the conversation began): its exact length and lips.
            Some(Some(clip)) => {
                let (len, lips) = (clip.duration(), phonemes(&clip));
                self.lips.insert((pkg.clone(), sound_id), Arc::new(lips));
                self.lens.insert((pkg, sound_id), len);
                Some(len)
            }
            Some(None) => None,
            // Not decoded yet: the length comes from the MP3 frame headers, so no frame waits on a decode. The
            // background decoder gets the clip; this line has no lip shapes.
            None => {
                crate::sound::prefetch([path]);
                let snd = unreal_pkg::objects::read_sound(&au.package, e).ok()?;
                wav_seconds(&snd.data)
            }
        }
    }

    /// Queue every spoken line of a conversation for background decoding.
    pub(super) fn prefetch_speech(&mut self, con: usize) {
        let ids: Vec<i32> = self.db.cons[con]
            .events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::Speech { sound_id, .. } if *sound_id >= 0 => Some(*sound_id),
                _ => None,
            })
            .collect();
        let paths: Vec<String> = ids
            .into_iter()
            .rev()
            .filter_map(|id| self.speech_path(con, id))
            .collect();
        crate::sound::prefetch(paths);
    }

    pub(super) fn speech_path(&mut self, con: usize, sound_id: i32) -> Option<String> {
        let pkg = self.db.cons[con].audio_package.clone();
        let sys = self.sys_dir.clone();
        let au = self
            .audio
            .entry(pkg.clone())
            .or_insert_with(|| ConAudio::load(&sys, &pkg))
            .as_ref()?;
        let e = au.export(sound_id)?;
        Some(format!("{}.{}", dx_level::conversations::audio_file(&pkg), e.name))
    }

    /// CanStartConversation (the player side).
    pub(super) fn can_start(&self) -> bool {
        let interruptible = self
            .play
            .as_ref()
            .is_none_or(|p| !self.db.cons[p.con].cannot_be_interrupted);
        let first = self.play.as_ref().is_none_or(|p| p.first_person);
        interruptible && first && !self.player_dead && !self.player_swimming && !self.player_falling
    }

    /// GetActiveConversation.
    pub(super) fn active_conversation(&self, flags: &FlagBase, who: Who, how: Invoke) -> Option<usize> {
        let a = self.actors.get(&who)?;
        if let Some(t) = self.last_con_end.get(&who) {
            if *t > 0.0 && self.time - t < 1.0 {
                return None;
            }
        }
        let me = self.actors.get(&Who::Player)?;
        if how == Invoke::Frob && env_on!("DXVIEW_CONLOG") {
            println!("CONLOG frob {} owns {:?}", a.bind, self.owners.get(&fold(&a.bind)).map(|l| l.iter().map(|&i| self.db.cons[i].name.clone()).collect::<Vec<_>>()));
        }
        for &ci in self.owners.get(&fold(&a.bind))? {
            let c = &self.db.cons[ci];
            if is_bark(c) || c.datalink {
                continue;
            }
            let ok = match how {
                Invoke::Forced => false,
                Invoke::Frob => c.invoke_frob || c.invoke_bump,
                Invoke::Radius => {
                    if !c.invoke_radius {
                        false
                    } else {
                        let r = (c.radius as f64).max(16.0);
                        let in_radius = me.pos.distance(a.pos) <= r;
                        let recent3 = self
                            .last_third
                            .is_some_and(|(w, t)| w == who && self.time - t < 10.0);
                        let recent_con = self
                            .con_played_at
                            .get(&ci)
                            .is_some_and(|t| self.time - t < 10.0);
                        let recent1 = self
                            .last_first
                            .is_some_and(|(w, t)| w == who && self.time - t < 5.0);
                        in_radius && !recent3 && !recent_con && !recent1
                    }
                }
                Invoke::Named => true,
            };
            if !ok {
                continue;
            }
            // CheckConversationHeightDifference(20), else CanActorSeePlayer.
            let dz = (me.pos.z - a.pos.z).abs();
            if dz > (me.height - a.height).abs() + 20.0 && !self.can_see(who) {
                if env_on!("DXVIEW_CONLOG") {
                    println!("CONLOG {} height dz {dz:.1} me.h {} a.h {}", c.name, me.height, a.height);
                }
                continue;
            }
            if how == Invoke::Frob && env_on!("DXVIEW_CONLOG") {
                println!("CONLOG {} candidate once {} played {}", c.name, c.display_once, Self::played(flags, &c.name));
            }
            if c.display_once && Self::played(flags, &c.name) {
                continue;
            }
            if !super::wanted(flags, c) {
                if how == Invoke::Frob && env_on!("DXVIEW_CONLOG") {
                    println!("CONLOG {} flags {:?}", c.name, c.flags);
                }
                continue;
            }
            return Some(ci);
        }
        None
    }

    pub(super) fn can_see(&self, _who: Who) -> bool {
        // FastTrace from the player to the actor: resolved by the caller's trace each frame (see `sight`).
        SIGHT.lock().map(|s| s.contains(&_who)).unwrap_or(false)
    }

    /// DeusExPlayer.StartConversation.
    pub(super) fn start_conversation(
        &mut self,
        flags: &mut FlagBase,
        who: Who,
        how: Invoke,
        con: Option<usize>,
    ) -> bool {
        let Some(a) = self.actors.get(&who).cloned() else {
            { conlog(&who, 1); return false; }
        };
        let forced = how == Invoke::Forced;
        if !forced && !self.can_start() {
            { conlog(&who, 2); return false; }
        }
        if !forced && a.pawn && (a.busy || !a.alive) {
            { conlog(&who, 3); return false; }
        }
        let Some(ci) = con.or_else(|| self.active_conversation(flags, who, how)) else {
            { conlog(&who, 4); return false; }
        };
        let c = self.db.cons[ci].clone();
        if self.play.as_ref().is_some_and(|p| p.con == ci) {
            { conlog(&who, 5); return false; }
        }
        if !forced && !c.first_person && a.pawn && a.hostile {
            { conlog(&who, 6); return false; }
        }
        if let Some(p) = &self.play {
            if self.db.cons[p.con].first_person && how == Invoke::Radius {
                { conlog(&who, 7); return false; }
            }
        }
        if self.link.is_some()
            && !matches!(self.link.as_ref().map(|l| l.phase), Some(LinkPhase::Held))
        {
            if c.first_person {
                { conlog(&who, 8); return false; }
            }
            self.abort_link_saving_history(flags);
        }
        if self.play.is_some() {
            // InterruptConversation + TerminateConversation.
            if let Some(p) = &self.play {
                flags.set_bool(&format!("{}_Interrupted", self.db.cons[p.con].name), true);
            }
            self.finish_play(flags, false);
        }
        // ConPlay.StartConversation: every speaker has to be here (bound) and, for third person, within 300 of
        // each other.
        for e in &c.events {
            if let EventKind::Speech {
                speaker,
                speaking_to,
                ..
            } = &e.kind
            {
                let (s, t) = (self.who(speaker), self.who(speaking_to));
                if forced {
                    continue;
                }
                if !c.datalink && (s.is_none() || t.is_none()) {
                    { conlog(&who, 9); return false; }
                }
                if let (Some(s), Some(t)) = (s, t) {
                    if s != Who::Player
                        && t != Who::Player
                        && self.pos(s).distance(self.pos(t)) > 300.0
                    {
                        { conlog(&who, 10); return false; }
                    }
                }
            }
        }
        let pp = self.pos(Who::Player);
        let initial_radius = pp.distance(a.pos);
        let radius = if matches!(how, Invoke::Named | Invoke::Frob) {
            initial_radius
        } else {
            c.radius as f64
        };
        let mut cam = ConCamera::default();
        if c.random_camera {
            cam.setup_random();
        }
        let history = if !forced && !Self::played(flags, &c.name) && !is_bark(&c) {
            Some(History {
                owner: self.display_name(&a.bind, true),
                location: self.location.clone(),
                description: c.description.clone(),
                infolink: false,
                lines: Vec::new(),
            })
        } else {
            None
        };
        println!(
            "CONVERSATION {} ({} person) with {}",
            c.name,
            if c.first_person { "first" } else { "third" },
            a.bind
        );
        self.prefetch_speech(ci);
        self.play = Some(Play {
            con: ci,
            invoke: who,
            ev: if c.events.is_empty() { None } else { Some(0) },
            first_person: c.first_person,
            passive: c.non_interactive,
            wait: Wait::Process,
            name: String::new(),
            text: String::new(),
            player_line: false,
            choices: Vec::new(),
            focus: 0,
            hover_was: None,
            speaker: None,
            speaking_to: None,
            initial_radius,
            radius,
            sound_owner: None,
            lip: None,
            history,
            win_pos: 0.0,
            restrict: true,
            started: self.time,
            cam,
            pending_cam: None,
            setup_initial: false,
            last_len: 0,
            ending: false,
            no_played_flag: false,
            forced: std::mem::take(&mut self.force_next),
            decode_held: 0.0,
            since_skip: 100.0,
            choice_lock: 0.0,
            shown_t: 0.0,
        });
        true
    }

    /// DeusExPlayer.StartDataLinkTransmission + DataLinkPlay.SetConversation / StartConversation.
    pub(super) fn start_datalink(&mut self, flags: &FlagBase, name: &str, trigger: Option<usize>) -> bool {
        // GetActiveDataLink: the player's own list.
        let Some(ci) = self.owners.get("jcdenton").and_then(|l| {
            l.iter().copied().find(|&i| {
                let c = &self.db.cons[i];
                c.name.eq_ignore_ascii_case(name)
                    && !(c.display_once && Self::played(flags, &c.name))
                    && super::wanted(flags, c)
            })
        }) else {
            return false;
        };
        if let Some(l) = &mut self.link {
            // Already transmitting: queue it (PushDataLink), unless it's the one playing.
            if l.start_con == ci || self.link_queue.contains(&ci) {
                return false;
            }
            if self.link_queue.len() >= 12 {
                return false;
            }
            self.link_queue.push(ci);
            if trigger.is_some() {
                l.trigger = l.trigger.or(trigger);
            }
            return true;
        }
        self.begin_link(ci, trigger);
        true
    }

    pub(super) fn begin_link(&mut self, ci: usize, trigger: Option<usize>) {
        self.prefetch_speech(ci);
        let held = self.play.is_some();
        let c = &self.db.cons[ci];
        let first_speaker = c.events.iter().find_map(|e| match &e.kind {
            EventKind::Speech { speaker, .. } => Some(speaker.clone()),
            _ => None,
        });
        let owner = first_speaker
            .map(|s| self.names.get(&s).cloned().unwrap_or_default())
            .unwrap_or_default();
        println!("INFOLINK {}", c.name);
        self.link = Some(Link {
            con: ci,
            start_con: ci,
            ev: if c.events.is_empty() { None } else { Some(0) },
            trigger,
            phase: if held {
                LinkPhase::Held
            } else {
                LinkPhase::Start(0.0)
            },
            blink: 0.0,
            name: self.incoming.clone(),
            portrait: None,
            show_icon: true,
            show_portrait: false,
            name_visible: true,
            text: String::new(),
            typed: 0.0,
            cursor: false,
            silent: false,
            history: Some(History {
                owner,
                location: self.location.clone(),
                description: c.description.clone(),
                infolink: true,
                lines: Vec::new(),
            }),
            last_len: 0,
        });
        if !held {
            crate::sound::play_player("DeusExSounds.UserInterface.DataLinkStart", 1.0, 0.0);
        }
    }

    /// DataLinkPlay.AbortAndSaveHistory: run the rest silently.
    pub(super) fn abort_link_saving_history(&mut self, flags: &mut FlagBase) {
        self.abort_one_link(flags);
        // Optional Fixes: the queued infolinks' events run too (flags, triggers, transfers) instead of waiting.
        if crate::optfixes::fixes() {
            let mut guard = 0;
            while self.link.is_some() && guard < 16 {
                guard += 1;
                self.abort_one_link(flags);
            }
        }
    }

    pub(super) fn abort_one_link(&mut self, flags: &mut FlagBase) {
        let Some(l) = self.link.as_mut() else { return };
        l.silent = true;
        crate::sound::stop(crate::sound::PLAYER, crate::sound::slot::TALK);
        let mut guard = 0;
        while self
            .link
            .as_ref()
            .is_some_and(|l| !matches!(l.phase, LinkPhase::End(_)))
            && guard < 2000
        {
            guard += 1;
            if let Some(l) = self.link.as_mut() {
                l.phase = LinkPhase::Process;
            }
            self.link_process(flags);
        }
        // Gone straight away: no "END TRANSMISSION".
        self.link = None;
        if let Some(n) = (!self.link_queue.is_empty()).then(|| self.link_queue.remove(0)) {
            self.begin_link(n, None);
            if let Some(l) = self.link.as_mut() {
                l.phase = LinkPhase::Held;
            }
        }
    }

    /// Shared event handling (ConPlayBase.SetupEvent*). Returns the next event index, or None to end.
    /// `Err(())` means "this event needs the caller" (speech, choice, camera, animation).
    pub(super) fn common_event(
        &mut self,
        flags: &mut FlagBase,
        con: usize,
        ev: usize,
    ) -> Result<Option<usize>, ()> {
        let c = &self.db.cons[con];
        let next = if ev + 1 < c.events.len() {
            Some(ev + 1)
        } else {
            None
        };
        let label = |l: &str| c.label_index(l);
        match c.events[ev].kind.clone() {
            EventKind::SetFlag(refs) => {
                for r in refs {
                    flags.set(&r.name, FlagValue::Bool(r.value), r.expiration);
                }
                Ok(next)
            }
            EventKind::CheckFlag {
                flags: refs,
                label: l,
            } => {
                if Self::check_flags(flags, &refs) {
                    Ok(label(&l))
                } else {
                    Ok(next)
                }
            }
            EventKind::CheckObject {
                object_name,
                fail_label,
                ..
            } => {
                if HAS
                    .lock()
                    .map(|h| h.iter().any(|x| x.eq_ignore_ascii_case(&object_name)))
                    .unwrap_or(false)
                {
                    Ok(next)
                } else {
                    Ok(label(&fail_label))
                }
            }
            EventKind::TransferObject {
                object_name,
                count,
                from,
                to,
                fail_label,
                ..
            } => {
                let to_player = to.eq_ignore_ascii_case("JCDenton");
                let from_player = from.eq_ignore_ascii_case("JCDenton");
                if to_player && object_name.eq_ignore_ascii_case("NanoKey") {
                    // The giver's nanokey (PickupDistributor) goes onto the ring.
                    if let Some(m) = crate::keys::take_from(&from) {
                        self.messages.push(m);
                        crate::classic_hud::received("NanoKey");
                    }
                    Ok(next)
                } else if to_player || from_player {
                    self.gives.push((object_name, count.max(1), to_player));
                    Ok(next)
                } else if fail_label.is_empty() {
                    Ok(next)
                } else {
                    Ok(label(&fail_label))
                }
            }
            EventKind::Jump {
                label: l,
                con: other,
            } => {
                if l.is_empty() {
                    return Ok(next);
                }
                match other {
                    Some(o) if o != con => Err(()),
                    _ => Ok(label(&l)),
                }
            }
            EventKind::Random { labels, cycle, cycle_once, cycle_random } => {
                if labels.is_empty() {
                    return Ok(next);
                }
                // The Nameless Mod (tnmconplay.SetupEventRandomLabel with bCycleEvents, RandomEventInfoLink.GetLabel):
                // the labels in order; once through, at random (bCycleRandom), the last one for ever (bCycleOnce),
                // or from the top again.
                if cycle && crate::tnmmode::active() {
                    let at = RANDOM_CYCLES.lock().ok().map(|mut m| {
                        let at = match m.iter().position(|x| x.0 == (con, ev)) {
                            Some(p) => p,
                            None => {
                                m.push(((con, ev), 0));
                                m.len() - 1
                            }
                        };
                        let i = &mut m[at].1;
                        if *i >= labels.len() {
                            if cycle_random {
                                return usize::MAX;
                            } else if cycle_once {
                                return labels.len() - 1;
                            }
                            *i = 0;
                        }
                        *i += 1;
                        *i - 1
                    });
                    if let Some(k) = at.filter(|&k| k != usize::MAX) {
                        return Ok(label(&labels[k]));
                    }
                }
                let k = ((sfrand() * labels.len() as f32) as usize).min(labels.len() - 1);
                Ok(label(&labels[k]))
            }
            EventKind::Trigger { tag } => {
                self.events.push((tag, true));
                Ok(next)
            }
            EventKind::AddGoal {
                name,
                completed,
                text,
                primary,
            } => {
                let found = self
                    .goals
                    .iter()
                    .position(|g| g.name.eq_ignore_ascii_case(&name));
                match (found, completed) {
                    (None, false) => {
                        self.goals.insert(
                            0,
                            Goal {
                                name,
                                text,
                                primary,
                                completed: false,
                            },
                        );
                        self.messages.push(self.strings["GoalAdded"].clone());
                        crate::sound::play_player(
                            "DeusExSounds.UserInterface.LogGoalAdded",
                            1.0,
                            0.0,
                        );
                    }
                    (Some(i), true) if !self.goals[i].completed => {
                        self.goals[i].completed = true;
                        let k = if self.goals[i].primary {
                            "PrimaryGoalCompleted"
                        } else {
                            "SecondaryGoalCompleted"
                        };
                        self.messages.push(self.strings[k].clone());
                        crate::sound::play_player(
                            "DeusExSounds.UserInterface.LogGoalCompleted",
                            1.0,
                            0.0,
                        );
                    }
                    // The Nameless Mod (tnmconplay.SetupEventAddGoal): a goal already held gets the new text; one
                    // completed before it was ever given is recorded as done.
                    (Some(i), false) if crate::tnmmode::active() => self.goals[i].text = text,
                    (None, true) if crate::tnmmode::active() => self.goals.insert(0, Goal { name, text, primary, completed: true }),
                    _ => {}
                }
                Ok(next)
            }
            EventKind::AddNote { text } => {
                if !self.notes.contains(&text) {
                    self.notes.insert(0, text);
                    self.messages.push(self.strings["NoteAdded"].clone());
                    crate::sound::play_player("DeusExSounds.UserInterface.LogNoteAdded", 1.0, 0.0);
                }
                Ok(next)
            }
            EventKind::AddSkillPoints { points, .. } => {
                if points > 0 {
                    if let Some(m) = crate::abilities::award_points(points) {
                        self.messages.push(m);
                        crate::sound::play_player(
                            "DeusExSounds.UserInterface.LogSkillPoints",
                            1.0,
                            0.0,
                        );
                    }
                }
                Ok(next)
            }
            EventKind::AddCredits(n) => {
                CREDITS.lock().map(|mut c| *c += n).ok();
                self.credits = (self.credits + n).max(0);
                Ok(next)
            }
            EventKind::CheckPersona {
                persona,
                condition,
                value,
                label: l,
            } => {
                let v = match persona {
                    0 => self.credits,
                    1 => self.health,
                    _ => crate::abilities::lock()
                        .as_ref()
                        .map_or(0, |a| a.skills.points_avail),
                };
                let pass = match condition {
                    0 => v < value,
                    1 => v <= value,
                    2 => v == value,
                    3 => v >= value,
                    _ => v > value,
                };
                Ok(if pass { label(&l) } else { next })
            }
            EventKind::Comment(_) => Ok(next),
            EventKind::End => Ok(None),
            EventKind::Trade { .. } => Ok(next),
            EventKind::Speech { .. }
            | EventKind::Choice { .. }
            | EventKind::MoveCamera { .. }
            | EventKind::Animation { .. } => Err(()),
        }
    }

    // ------------------------------------------------------------------------------------------------
    // ConPlay

    pub(super) fn play_step(&mut self, flags: &mut FlagBase) {
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 500 {
                self.terminate(flags);
                return;
            }
            let Some(p) = self.play.as_ref() else { return };
            if p.wait != Wait::Process || p.ending {
                return;
            }
            let con = p.con;
            let Some(ev) = p.ev else {
                self.terminate(flags);
                return;
            };
            if ev >= self.db.cons[con].events.len() {
                self.terminate(flags);
                return;
            }
            match self.common_event(flags, con, ev) {
                Ok(next) => {
                    let p = self.play.as_mut().unwrap();
                    if next.is_none()
                        && !matches!(self.db.cons[con].events[ev].kind, EventKind::End)
                    {
                        // A label that isn't there ends it (TerminateConversation).
                        p.ev = None;
                    } else {
                        p.ev = next;
                    }
                }
                Err(()) => self.play_special(flags, con, ev),
            }
        }
    }

    pub(super) fn play_special(&mut self, flags: &mut FlagBase, con: usize, ev: usize) {
        let c = self.db.cons[con].clone();
        let next = if ev + 1 < c.events.len() {
            Some(ev + 1)
        } else {
            None
        };
        let kind = c.events[ev].kind.clone();
        match kind {
            EventKind::Jump {
                label,
                con: Some(other),
            } => {
                // JumpToConversation: the first one counts as played.
                let name = c.name.clone();
                set_played(flags, &name);
                let p = self.play.as_mut().unwrap();
                p.con = other;
                let o = &self.db.cons[other];
                p.ev = o
                    .label_index(&label)
                    .or(if label.is_empty() && !o.events.is_empty() {
                        Some(0)
                    } else {
                        None
                    });
                if p.ev.is_none() {
                    self.terminate(flags);
                }
            }
            EventKind::MoveCamera {
                camera_type,
                position,
                rotation,
                offset,
                height,
                center,
                distance,
                ..
            } => {
                let p = self.play.as_mut().unwrap();
                if !p.passive {
                    p.pending_cam = Some(ev);
                    let _ = (
                        camera_type,
                        position,
                        rotation,
                        offset,
                        height,
                        center,
                        distance,
                    );
                }
                p.ev = next;
            }
            EventKind::Animation { .. } => {
                self.play.as_mut().unwrap().ev = next;
            }
            EventKind::Choice {
                clear_screen,
                choices,
            } => {
                let p = self.play.as_ref().unwrap();
                if p.passive || p.first_person {
                    self.play.as_mut().unwrap().ev = next;
                    return;
                }
                let me = Who::Player;
                let invoke = p.invoke;
                let mut shown = Vec::new();
                for ch in choices {
                    if !Self::check_flags(flags, &ch.flags) {
                        continue;
                    }
                    match &ch.skill {
                        Some((skill, lvl)) => {
                            if crate::abilities::skill_level(skill) as i32 >= *lvl {
                                shown.push((ch.clone(), true));
                            }
                        }
                        None => shown.push((ch.clone(), false)),
                    }
                }
                let p = self.play.as_mut().unwrap();
                p.speaker = Some(me);
                p.speaking_to = Some(invoke);
                self.set_camera_actors();
                let p = self.play.as_mut().unwrap();
                if clear_screen {
                    p.name.clear();
                    p.text.clear();
                }
                if shown.is_empty() {
                    p.ev = next;
                } else {
                    p.choices = shown;
                    p.choice_lock = choice_lock_for(p.since_skip);
                    p.focus = 0;
                    p.hover_was = None;
                    p.wait = Wait::Input;
                    p.restrict = false;
                }
            }
            EventKind::Speech {
                speaker,
                speaking_to,
                text,
                sound_id,
                continued,
                ..
            } => {
                // Ours: hold the line until its recording is decoded (Wait::Decode).
                if sound_id >= 0 {
                    if let Some(path) = self.speech_path(con, sound_id) {
                        let ready = crate::sound::cached(&path).is_some();
                        let p = self.play.as_mut().unwrap();
                        if !ready && p.decode_held < DECODE_HOLD {
                            crate::sound::prefetch([path]);
                            p.wait = Wait::Decode;
                            return;
                        }
                        if env_on!("DXVIEW_CINELOG") {
                            println!("CONLINE sound {sound_id} at {:.2} waited {:.2} ready {ready}", self.time, p.decode_held);
                        }
                        p.decode_held = 0.0;
                    }
                }
                let sw = self.who(&speaker);
                let tw = self.who(&speaking_to);
                {
                    let p = self.play.as_mut().unwrap();
                    p.restrict = true;
                    if p.speaker != sw || p.speaking_to != tw {
                        if c.random_camera {
                            p.cam.setup_random();
                        }
                        p.speaker = sw;
                        p.speaking_to = tw;
                    }
                }
                self.set_camera_actors();
                let display = self.display_name(&speaker, false);
                let familiar = self.display_name(&speaker, true);
                let net_name = display.clone();
                let len = self.speech_len(con, sound_id);
                let path = if len.is_some() {
                    self.speech_path(con, sound_id)
                } else {
                    None
                };
                let pos = sw.map(|w| self.pos(w));
                let player_pos = self.pos(Who::Player);
                let p = self.play.as_mut().unwrap();
                p.choices.clear();
                p.last_len = text.chars().count();
                // ConPlay.PlaySpeech: the text shows with Subtitles on, or when the line has no recording.
                // (An overhaul has a choice of its own for cut scenes.)
                let words = crate::settings::subtitles() || (crate::cinematic::active() && their!("bSubtitlesCutscene"));
                if !words && len.is_some() {
                    p.text.clear();
                    p.name.clear();
                } else if continued {
                    if !p.text.is_empty() {
                        p.text.push_str("\n\n");
                    }
                    p.text.push_str(&text);
                } else {
                    p.name = display;
                    p.text = text.clone();
                    p.player_line = sw == Some(Who::Player);
                }
                if let Some(h) = p.history.as_mut() {
                    h.lines.push((familiar, text.clone()));
                }
                match (len, path) {
                    (Some(l), Some(path)) => {
                        // ConPlay.PlaySpeech: from the speaker, SLOT_Talk.
                        let owner = match sw {
                            Some(Who::Actor(b)) => crate::sound::npc_owner(b),
                            _ => crate::sound::PLAYER,
                        };
                        let radius = if c.cannot_be_interrupted || !c.first_person {
                            65536.0
                        } else {
                            512.0 + p.initial_radius as f32
                        };
                        let mut at = if sw == Some(Who::Player) { None } else { pos };
                        // bForcePlay: heard through the player when the speaker is over 400 units away. Ours: always
                        // through the player in a cut scene - from the speaker, Sound Occlusion muffled Bob Page's
                        // line behind the clone tank's glass in the intro.
                        let mut owner = owner;
                        let _ = player_pos;
                        if p.forced && at.is_some() {
                            at = None;
                            owner = crate::sound::PLAYER;
                        }
                        crate::sound::play_owned(
                            owner,
                            crate::sound::slot::TALK,
                            &path,
                            at,
                            1.0,
                            radius,
                            1.0,
                        );
                        // Multiplayer: the other players hear it from where it's said (the host's JC: from his
                        // body), with the line in their logs.
                        crate::netplay::speech(pos.or(Some(player_pos)), &path, &net_name, &text, radius.min(4096.0));
                        p.sound_owner = Some(owner);
                        if let (Some(w), Some(track)) = (
                            sw,
                            self.lips.get(&(c.audio_package.clone(), sound_id)).cloned(),
                        ) {
                            p.lip = Some((w, self.time, track));
                        }
                        p.wait = Wait::Speech(l);
                        p.restrict = p.first_person;
                    }
                    _ => {
                        let next_ev = c.events.get(ev + 1).map(|e| &e.kind);
                        let chained = matches!(
                            next_ev,
                            Some(EventKind::Choice {
                                clear_screen: false,
                                ..
                            })
                        ) || matches!(
                            next_ev,
                            Some(EventKind::Speech {
                                continued: true,
                                ..
                            })
                        );
                        // (Ours: a cut scene's line with no recording reads for its length too - waiting for a
                        // click there held the intro on one line.)
                        if p.passive || p.first_person || p.forced {
                            // Accessibility: Read Aloud speaks for a line without a voice.
                            crate::narrate::line(&p.text);
                            p.wait = Wait::Text((p.last_len as f32 * 0.1).max(3.0) + crate::access::extra_time(p.last_len));
                            p.restrict = p.first_person;
                        } else if chained {
                            p.ev = next;
                            return;
                        } else {
                            p.wait = Wait::Input;
                            p.restrict = false;
                        }
                    }
                }
                p.ev = next;
            }
            _ => {
                self.play.as_mut().unwrap().ev = next;
            }
        }
    }

    /// ConPlay.SetCameraActors.
    pub(super) fn set_camera_actors(&mut self) {
        let Some(p) = self.play.as_mut() else { return };
        if p.first_person {
            return;
        }
        let (Some(a), Some(b)) = (p.speaker, p.speaking_to) else {
            return;
        };
        if let Some(ev) = p.pending_cam.take() {
            if let EventKind::MoveCamera {
                camera_type,
                position,
                rotation,
                offset,
                height,
                center,
                distance,
                ..
            } = self.db.cons[p.con].events[ev].kind.clone()
            {
                p.cam.set_actors(a, b);
                p.cam.from_event(
                    camera_type,
                    position,
                    rotation,
                    offset,
                    height,
                    center,
                    distance,
                );
                p.setup_initial = true;
            }
        } else if p.cam.using_fallback && p.cam.using_headshot() {
            p.cam.set_actors(a, b);
        }
        if !p.setup_initial {
            p.cam.set_actors(a, b);
            p.cam.setup_fallback();
            p.setup_initial = true;
        }
    }

    /// PlayNextEvent (a click, or the speech/text timer).
    pub(super) fn play_next(&mut self) {
        let Some(p) = self.play.as_mut() else { return };
        if let Some(o) = p.sound_owner.take() {
            crate::sound::stop(o, crate::sound::slot::TALK);
        }
        p.lip = None;
        p.restrict = true;
        p.wait = Wait::Process;
    }

    pub(super) fn choose(&mut self, flags: &mut FlagBase, idx: usize) {
        let Some(p) = self.play.as_mut() else { return };
        let Some((ch, _)) = p.choices.get(idx).cloned() else {
            return;
        };
        p.choices.clear();
        if !ch.display_as_speech {
            if let Some(h) = p.history.as_mut() {
                h.lines.push(("JC Denton".into(), ch.text.clone()));
            }
        }
        let con = p.con;
        crate::achievements::choice(&self.db.cons[con].name, &ch.text);
        p.ev = if ch.label.is_empty() {
            p.ev
        } else {
            self.db.cons[con].label_index(&ch.label)
        };
        if p.ev.is_none() {
            self.terminate(flags);
            return;
        }
        p.restrict = true;
        p.wait = Wait::Process;
    }

    /// ConPlay.TerminateConversation: third person slides the letterbox away first.
    pub(super) fn terminate(&mut self, flags: &mut FlagBase) {
        let Some(p) = self.play.as_mut() else { return };
        if p.ending {
            return;
        }
        p.ending = true;
        p.choices.clear();
        if !p.first_person {
            p.wait = Wait::Closing;
            p.restrict = true;
        } else {
            self.finish_play(flags, false);
        }
    }

    /// PostTerminateConversation + ConPlayBase.TerminateConversation.
    pub(super) fn finish_play(&mut self, flags: &mut FlagBase, continue_speech: bool) {
        let Some(p) = self.play.take() else { return };
        if !continue_speech {
            if let Some(o) = p.sound_owner {
                crate::sound::stop(o, crate::sound::slot::TALK);
            }
        }
        if let Some(h) = p.history {
            self.history.insert(0, h);
        }
        let c = &self.db.cons[p.con];
        if !p.no_played_flag {
            self.con_played_at.insert(p.con, self.time);
            set_played(flags, &c.name);
            if p.first_person {
                self.last_first = Some((p.invoke, self.time));
            } else {
                self.last_third = Some((p.invoke, self.time));
            }
        }
        self.last_con_end.insert(p.invoke, self.time);
        println!("CONVERSATION {} ended", c.name);
        // The Nameless Mod (tnmconplay.PostTerminateConversation): triggers tagged "<conversation>_Stopped" fire
        // unless the conversation was interrupted.
        if crate::tnmmode::active() && !flags.get_bool(&format!("{}_Interrupted", c.name)) {
            self.events.push((format!("{}_Stopped", c.name), true));
        }
        // EndConversation -> ResumeDataLinks.
        if let Some(l) = self.link.as_mut() {
            if l.phase == LinkPhase::Held {
                l.phase = LinkPhase::Start(0.0);
                crate::sound::play_player("DeusExSounds.UserInterface.DataLinkStart", 1.0, 0.0);
            }
        }
    }

    // ------------------------------------------------------------------------------------------------
    // DataLinkPlay

    pub(super) fn link_process(&mut self, flags: &mut FlagBase) {
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 500 {
                self.link_terminate();
                return;
            }
            let Some(l) = self.link.as_ref() else { return };
            if l.phase != LinkPhase::Process {
                return;
            }
            let con = l.con;
            let Some(ev) = l.ev else {
                self.link_terminate();
                return;
            };
            if ev >= self.db.cons[con].events.len() {
                self.link_terminate();
                return;
            }
            let c = self.db.cons[con].clone();
            let next = if ev + 1 < c.events.len() {
                Some(ev + 1)
            } else {
                None
            };
            match c.events[ev].kind.clone() {
                EventKind::Speech {
                    speaker,
                    text,
                    sound_id,
                    continued,
                    ..
                } => {
                    let display = self.names.get(&speaker).cloned().unwrap_or_default();
                    let len = self.speech_len(con, sound_id);
                    let path = if len.is_some() {
                        self.speech_path(con, sound_id)
                    } else {
                        None
                    };
                    let l = self.link.as_mut().unwrap();
                    if !l.silent {
                        if continued {
                            l.text.push_str(&text);
                        } else {
                            l.text = text.clone();
                            l.typed = 0.0;
                            l.name = display.clone();
                            if crate::tnmmode::active() {
                                // tnmdatalinkplay.SetupEventSpeech: the speaker's own portrait, or none.
                                let key = fold(&speaker);
                                let pt = TNM_PORTRAITS
                                    .lock()
                                    .ok()
                                    .and_then(|t| t.iter().find(|x| x.0 == key).map(|x| x.1.clone()))
                                    .filter(|p| !p.is_empty());
                                l.show_portrait = pt.is_some();
                                l.portrait = pt;
                            } else {
                                let portrait = crate::travel::portrait(&speaker);
                                l.portrait = Some(portrait);
                                l.show_portrait = true;
                            }
                            l.show_icon = false;
                            l.last_len = text.chars().count();
                        }
                    }
                    if let Some(h) = l.history.as_mut() {
                        h.lines.push((display.clone(), text.clone()));
                    }
                    l.ev = next;
                    if l.silent {
                        continue;
                    }
                    // Multiplayer: every player hears the infolink, with the line in the log.
                    crate::netplay::speech(None, path.as_deref().unwrap_or(""), &display, &text, 0.0);
                    crate::sound::stop(crate::sound::PLAYER, crate::sound::slot::TALK);
                    crate::haptics::stop_speech();
                    match (len, path) {
                        (Some(t), Some(path)) => {
                            // Infolinks Through Controller Speaker (DualSense, USB): the comms come out of the pad.
                            if !crate::haptics::speak(&path) {
                                crate::sound::play_owned(
                                    crate::sound::PLAYER,
                                    crate::sound::slot::TALK,
                                    &path,
                                    None,
                                    1.0,
                                    0.0,
                                    1.0,
                                );
                            }
                            l.phase = LinkPhase::Speech(t);
                        }
                        _ => l.phase = LinkPhase::Speech(l.last_len as f32 * 0.03),
                    }
                }
                EventKind::Jump {
                    label,
                    con: Some(other),
                } if !label.is_empty() => {
                    let l = self.link.as_mut().unwrap();
                    l.con = other;
                    let o = &self.db.cons[other];
                    l.ev =
                        o.label_index(&label)
                            .or(if o.events.is_empty() { None } else { Some(0) });
                }
                EventKind::Choice { .. }
                | EventKind::MoveCamera { .. }
                | EventKind::Animation { .. }
                | EventKind::Trade { .. } => {
                    // DataLinkPlay ignores these (the action stays EA_NextEvent).
                    self.link.as_mut().unwrap().ev = next;
                }
                _ => match self.common_event(flags, con, ev) {
                    Ok(n) => {
                        let ended = matches!(c.events[ev].kind, EventKind::End);
                        let l = self.link.as_mut().unwrap();
                        l.ev = n;
                        if ended || n.is_none() {
                            self.link_terminate();
                            return;
                        }
                    }
                    Err(()) => {
                        self.link.as_mut().unwrap().ev = next;
                    }
                },
            }
        }
    }

    /// DataLinkPlay.TerminateConversation.
    pub(super) fn link_terminate(&mut self) {
        let Some(l) = self.link.as_mut() else { return };
        if matches!(l.phase, LinkPhase::End(_)) {
            return;
        }
        crate::sound::stop(crate::sound::PLAYER, crate::sound::slot::TALK);
        crate::haptics::stop_speech();
        if let Some(h) = l.history.take() {
            self.history.insert(0, h);
        }
        l.name = self.end_transmission.clone();
        l.phase = LinkPhase::End(0.0);
        l.blink = 0.0;
        l.cursor = false;
        let start = l.start_con;
        let trig = l.trigger.take();
        let name = self.db.cons[start].name.clone();
        PLAYED.lock().map(|mut q| q.push(name)).ok();
        self.con_played_at.insert(start, self.time);
        if let Some(t) = trig {
            self.finished_triggers.push(t);
        }
    }

    pub(super) fn link_tick(&mut self, flags: &mut FlagBase, dt: f32) {
        let Some(l) = self.link.as_mut() else { return };
        // The Nameless Mod types infolinks slower (tnmHUDInfoLinkDisplay.CreateControls: 0.05 s a character).
        l.typed += dt / if crate::tnmmode::active() { 0.05 } else { 0.03 };
        l.blink += dt;
        match l.phase {
            LinkPhase::Held => {}
            LinkPhase::Start(t) => {
                let t = t + dt;
                // Timer every blinkRate (0.5 s): the icon blinks; after startDelay (1.5 s) the text begins.
                l.show_icon = ((t / 0.5) as i32) % 2 == 0;
                if t > 1.5 + 0.5 {
                    l.show_icon = false;
                    l.cursor = true;
                    l.phase = LinkPhase::Process;
                } else {
                    l.phase = LinkPhase::Start(t);
                }
            }
            LinkPhase::Process => {}
            LinkPhase::Speech(t) => {
                let t = t - dt;
                l.phase = if t <= 0.0 {
                    LinkPhase::Pause(0.5 + crate::access::extra_time(l.last_len))
                } else {
                    LinkPhase::Speech(t)
                };
            }
            LinkPhase::Pause(t) => {
                let t = t - dt;
                l.phase = if t <= 0.0 {
                    LinkPhase::Process
                } else {
                    LinkPhase::Pause(t)
                };
            }
            LinkPhase::End(t) => {
                let t = t + dt;
                l.name_visible = ((t / 0.5) as i32) % 2 == 1;
                // Setting FasterInfolinks: a queued infolink follows at once.
                let fast = setting!("FasterInfolinks") > 0.5 && !self.link_queue.is_empty();
                if t > if fast { 0.0 } else { 1.0 + 0.5 } {
                    // DestroyInfoLinkWindow; FireNextDataLink.
                    self.link = None;
                    if !self.link_queue.is_empty() {
                        let n = self.link_queue.remove(0);
                        self.begin_link(n, None);
                    }
                    return;
                }
                l.phase = LinkPhase::End(t);
            }
        }
        if self
            .link
            .as_ref()
            .is_some_and(|l| l.phase == LinkPhase::Process)
        {
            self.link_process(flags);
        }
    }

    #[cfg(test)]
    pub(super) fn take_events(&mut self) -> Vec<(String, bool)> {
        std::mem::take(&mut self.events)
    }

    pub fn link_queued(&self) -> bool {
        !self.link_queue.is_empty()
    }
}
