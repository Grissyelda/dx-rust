//! The system's own text-to-speech, for Read Aloud (ui/narrate.rs): SAPI on Windows, `say` on macOS, speech-dispatcher
//! or eSpeak on Linux, TextToSpeech on Android. A thread of its own takes the lines, so the game never waits for a voice;
//! nothing starts until the first line.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

enum Cmd {
    /// (text, cutting off what is being said)
    Say(String, bool),
    Stop,
    /// 0 slow .. 3 very fast.
    Rate(i32),
}

static TX: Mutex<Option<Sender<Cmd>>> = Mutex::new(None);

fn send(c: Cmd) {
    let mut tx = TX.lock().unwrap_or_else(|e| e.into_inner());
    let tx = tx.get_or_insert_with(|| {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("voice".into()).spawn(move || run(rx));
        tx
    });
    let _ = tx.send(c);
}

/// Say `text`, after what is being said or instead of it.
pub fn say(text: &str, interrupt: bool) {
    let t = clean(text);
    if env_on!("DXVIEW_VOICELOG") && (interrupt || !t.is_empty()) {
        println!("VOICE {}{t}", if interrupt { "! " } else { "" });
    }
    if t.is_empty() {
        if interrupt {
            stop();
        }
        return;
    }
    send(Cmd::Say(t, interrupt));
}

pub fn stop() {
    // (No voice is started just to be quiet.)
    if TX.lock().map(|t| t.is_some()).unwrap_or(false) {
        send(Cmd::Stop);
    }
}

pub fn set_rate(step: i32) {
    send(Cmd::Rate(step.clamp(0, 3)));
}

/// Text as a voice should get it: no control characters or list signs in front, menu paths and dashes as pauses.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '>' | '|' => out.push(','),
            '_' | '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    let t = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // (Also keeps a line from being taken for an option by the command-line voices.)
    t.trim_start_matches(|c: char| !c.is_alphanumeric()).trim_end().to_string()
}

/// Whether the system says a screen reader is running: Read Aloud then starts on.
pub fn screen_reader() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETSCREENREADER};
        let mut on: i32 = 0;
        let ok = unsafe { SystemParametersInfoW(SPI_GETSCREENREADER, 0, (&mut on as *mut i32).cast(), 0) };
        ok != 0 && on != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
fn run(rx: Receiver<Cmd>) {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    let voice: ISpVoice = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        match CoCreateInstance(&SpVoice, None, CLSCTX_ALL) {
            Ok(v) => v,
            Err(e) => {
                println!("voice: Windows has no voice to read with: {e}");
                return;
            }
        }
    };
    let (later, purge, plain) = (SPF_ASYNC.0 as u32, SPF_PURGEBEFORESPEAK.0 as u32, SPF_IS_NOT_XML.0 as u32);
    while let Ok(c) = rx.recv() {
        let r = unsafe {
            match c {
                Cmd::Say(t, cut) => {
                    let t = HSTRING::from(t);
                    voice.Speak(PCWSTR(t.as_ptr()), later | plain | if cut { purge } else { 0 }, None)
                }
                Cmd::Stop => voice.Speak(PCWSTR::null(), later | purge, None),
                Cmd::Rate(s) => voice.SetRate([-3, 0, 4, 7][s as usize]),
            }
        };
        if let Err(e) = r {
            println!("voice: {e}");
        }
    }
}

#[cfg(target_os = "android")]
fn run(rx: Receiver<Cmd>) {
    let mut tts = crate::android::Speech::new();
    while let Ok(c) = rx.recv() {
        match c {
            Cmd::Say(t, cut) => tts.speak(&t, cut),
            Cmd::Stop => tts.stop(),
            Cmd::Rate(s) => tts.rate([0.75, 1.0, 1.5, 2.1][s as usize]),
        }
    }
}

/// macOS and Linux: one process per line, the next started when the last is done, killed to cut it off.
#[cfg(not(any(windows, target_os = "android")))]
fn run(rx: Receiver<Cmd>) {
    use std::collections::VecDeque;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;
    let wpm = |s: i32| [130, 175, 260, 340][s as usize].to_string();
    // The voices to try, in order; the first that starts is kept.
    let start = |which: usize, s: i32, text: &str| -> Option<std::io::Result<Child>> {
        let (cmd, args): (&str, Vec<String>) = if cfg!(target_os = "macos") {
            match which {
                0 => ("say", vec!["-r".into(), wpm(s)]),
                _ => return None,
            }
        } else {
            match which {
                0 => ("spd-say", vec!["-w".into(), "-r".into(), ["-30", "0", "45", "80"][s as usize].into()]),
                1 => ("espeak-ng", vec!["-s".into(), wpm(s)]),
                2 => ("espeak", vec!["-s".into(), wpm(s)]),
                _ => return None,
            }
        };
        Some(Command::new(cmd).args(args).arg(text).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn())
    };
    let (mut queue, mut child, mut which, mut speed) = (VecDeque::<String>::new(), None::<Child>, 0usize, 1i32);
    let quiet = |child: &mut Option<Child>, which: usize| {
        if let Some(mut c) = child.take() {
            let _ = c.kill();
            let _ = c.wait();
            // (speech-dispatcher goes on without the program that asked.)
            if which == 0 && !cfg!(target_os = "macos") {
                let _ = Command::new("spd-say").arg("-C").stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
        }
    };
    loop {
        // (Nothing to say and nobody speaking: wait for the next line.)
        let got = if child.is_none() && queue.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(Duration::from_millis(40)) };
        match got {
            Ok(Cmd::Say(t, cut)) => {
                if cut {
                    queue.clear();
                    quiet(&mut child, which);
                }
                queue.push_back(t);
            }
            Ok(Cmd::Stop) => {
                queue.clear();
                quiet(&mut child, which);
            }
            Ok(Cmd::Rate(s)) => speed = s,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                quiet(&mut child, which);
                return;
            }
        }
        if child.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
            child = None;
        }
        if child.is_none() {
            if let Some(t) = queue.pop_front() {
                loop {
                    match start(which, speed, &t) {
                        Some(Ok(c)) => {
                            child = Some(c);
                            break;
                        }
                        Some(Err(_)) => which += 1,
                        None => {
                            println!("voice: no text-to-speech found (install speech-dispatcher or espeak-ng)");
                            // Nothing will come of it: take the lines and drop them.
                            while rx.recv().is_ok() {}
                            return;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_is_made_fit_to_speak() {
        assert_eq!(super::clean("+ Seeing and\nReading "), "Seeing and Reading");
        assert_eq!(super::clean("Settings > Accessibility..."), "Settings , Accessibility...");
        assert_eq!(super::clean("--help"), "help");
        assert_eq!(super::clean(" ... "), "");
    }
}
