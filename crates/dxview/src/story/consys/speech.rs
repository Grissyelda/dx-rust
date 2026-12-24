//! Speech sounds: mouth shapes from the recording, and how long a line lasts.

use super::*;

/// The phoneme `who` is mouthing right now (Pawn.nextPhoneme while bIsSpeaking), if speaking a line.
pub fn mouth(who: Who) -> Option<u8> {
    let g = lock();
    let s = g.as_ref()?;
    let p = s.play.as_ref()?;
    let (w, t0, track) = p.lip.as_ref()?;
    if *w != who {
        return None;
    }
    let i = ((s.time - t0) * 20.0).max(0.0) as usize;
    Some(track.get(i).copied().unwrap_or(b'X'))
}

/// A speech line's mouth shapes, 20 a second, from its loudness and brightness (the original engine drives
/// Pawn.nextPhoneme from the playing speech; this follows the same A/E/F/M/O/T/U/X set): quiet is closed (X),
/// noisy high-frequency sound is F/T, and voiced sound opens the mouth more the louder it is.
pub fn phonemes(c: &imsim_audio::Clip) -> Vec<u8> {
    let ch = c.channels.max(1) as usize;
    let win = (c.rate as usize / 20).max(1);
    let frames = c.data.len() / ch;
    let mono = |i: usize| (0..ch).map(|o| c.at(i * ch + o)).sum::<f32>() / ch as f32;
    let mut stats = Vec::new();
    let mut i = 0;
    while i < frames {
        let n = win.min(frames - i);
        let (mut e, mut z, mut prev) = (0.0f32, 0usize, 0.0f32);
        for k in 0..n {
            let v = mono(i + k);
            e += v * v;
            if (v >= 0.0) != (prev >= 0.0) {
                z += 1;
            }
            prev = v;
        }
        stats.push(((e / n as f32).sqrt(), z as f32 / n as f32));
        i += win;
    }
    // Loudness relative to the line's typical voiced level (the 85th percentile, not the single loudest moment, so
    // ordinary syllables open the mouth properly instead of hovering near closed).
    let mut sorted: Vec<f32> = stats.iter().map(|s| s.0).filter(|r| *r > 1e-4).collect();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let peak = sorted.get(sorted.len() * 85 / 100).copied().unwrap_or(1e-4).max(1e-4);
    stats
        .iter()
        .enumerate()
        .map(|(k, &(rms, zcr))| {
            let a = rms / peak;
            if a < 0.12 {
                b'X'
            } else if zcr > 0.3 {
                if a < 0.4 { b'F' } else { b'T' }
            } else if a > 0.8 {
                if k % 3 == 0 { b'O' } else { b'A' }
            } else if a > 0.5 {
                if zcr > 0.12 { b'E' } else { b'A' }
            } else if a > 0.25 {
                if zcr > 0.12 { b'E' } else { b'O' }
            } else if a > 0.18 {
                b'U'
            } else {
                b'M'
            }
        })
        .collect()
}

/// Length of a speech payload in seconds: a WAV from its data chunk, an MP3 from its frame headers.
pub(super) fn wav_seconds(b: &[u8]) -> Option<f32> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        // MP3 (conversation speech): from the frame headers, without decoding.
        return imsim_audio::mp3_seconds(b);
    }
    let mut i = 12;
    let mut byte_rate = 0u32;
    let mut block_align = 0u16;
    let mut channels = 1u16;
    let mut sample_rate = 0u32;
    let mut fmt_tag = 1u16;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().ok()?) as usize;
        let body = &b[i + 8..(i + 8 + len).min(b.len())];
        if id == b"fmt " && body.len() >= 16 {
            fmt_tag = u16::from_le_bytes([body[0], body[1]]);
            channels = u16::from_le_bytes([body[2], body[3]]);
            sample_rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
            byte_rate = u32::from_le_bytes(body[8..12].try_into().ok()?);
            block_align = u16::from_le_bytes([body[12], body[13]]);
        } else if id == b"data" {
            if fmt_tag == 2 || fmt_tag == 0x11 {
                // ADPCM: count frames from the block layout.
                if let Some(c) = imsim_audio::decode_wav(b) {
                    return Some(c.duration());
                }
            }
            let _ = (channels, block_align);
            if byte_rate > 0 {
                return Some(len as f32 / byte_rate as f32);
            }
            if sample_rate > 0 {
                return Some(len as f32 / sample_rate as f32);
            }
        }
        i += 8 + len + (len & 1);
    }
    None
}
