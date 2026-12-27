//! Joins songs together: gapless changes, crossfades and the EQ.
//! It knows nothing about sound devices, so it can be tested on its own.

use crate::dsp::{Equalizer, Frame, limit};
use crate::source::Voice;
use std::f32::consts::FRAC_PI_2;

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    /// The prepared next song has begun.
    Started(u64),
    /// The last song ended and nothing was prepared.
    Finished(u64),
}

struct Fade {
    voice: Voice,
    done: usize,
    total: usize,
}

pub struct Mixer {
    rate: u32,
    pub current: Option<Voice>,
    pub next: Option<Voice>,
    fading: Option<Fade>,
    /// Seconds of overlap. Zero means gapless.
    pub crossfade: f32,
    pub eq: Equalizer,
}

impl Mixer {
    pub fn new(rate: u32) -> Self {
        Mixer {
            rate,
            current: None,
            next: None,
            fading: None,
            crossfade: 0.0,
            eq: Equalizer::new(rate),
        }
    }

    /// Replaces everything that is playing.
    pub fn load(&mut self, voice: Option<Voice>) {
        self.current = voice;
        self.next = None;
        self.fading = None;
    }

    pub fn seek(&mut self, to: f64) -> Result<(), crate::AudioError> {
        self.fading = None;
        match &mut self.current {
            Some(v) => v.seek(to),
            None => Ok(()),
        }
    }

    fn start_crossfade(&mut self) -> Option<Change> {
        if self.crossfade <= 0.0 || self.fading.is_some() {
            return None;
        }
        let (now, next) = (self.current.as_ref()?, self.next.as_ref()?);
        let left = now.seconds()? - now.position();
        // Never let a fade take over more than half of a short song.
        let half = |v: &Voice| v.seconds().map_or(f64::MAX, |s| s / 2.0);
        let length = f64::from(self.crossfade).min(half(now)).min(half(next));
        if left > length || left <= 0.05 {
            return None;
        }
        let voice = self.current.take()?;
        self.current = self.next.take();
        self.fading = Some(Fade {
            voice,
            done: 0,
            total: ((left * f64::from(self.rate)) as usize).max(1),
        });
        self.current.as_ref().map(|v| Change::Started(v.id))
    }

    /// Fills `out`, and reports any song change that happened within it.
    pub fn render(&mut self, out: &mut [Frame], changes: &mut Vec<Change>) {
        out.fill([0.0; 2]);
        changes.extend(self.start_crossfade());

        // Equal-power curves keep the loudness steady through the fade.
        let fade = self.fading.as_ref().map(|f| (f.done, f.total));
        let angle = move |i: usize| match fade {
            Some((done, total)) => ((done + i) as f32 / total as f32).min(1.0) * FRAC_PI_2,
            None => FRAC_PI_2,
        };
        if let Some(f) = &mut self.fading {
            let n = f.voice.mix(out, |i| angle(i).cos());
            f.done += out.len();
            if n < out.len() || f.done >= f.total {
                self.fading = None;
            }
        }

        let mut at = 0;
        while at < out.len() {
            let Some(voice) = &mut self.current else {
                break;
            };
            let from = at;
            let rest = out.get_mut(from..).unwrap_or_default();
            at += voice.mix(rest, |i| angle(from + i).sin());
            if at < out.len() {
                let ended = voice.id;
                self.current = self.next.take();
                changes.push(match &self.current {
                    Some(v) => Change::Started(v.id),
                    None => Change::Finished(ended),
                });
            }
        }

        self.eq.process(out);
        for s in out.iter_mut().flatten() {
            *s = limit(*s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    const RATE: u32 = 44100;

    /// Writes a 16-bit mono WAV and returns its path.
    fn wav(name: &str, rate: u32, samples: impl Iterator<Item = f32>) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("diver-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data: Vec<u8> = samples
            .flat_map(|s| ((s * 32767.0) as i16).to_le_bytes())
            .collect();
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + data.len() as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([1, 0, 1, 0]);
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes());
        b.extend([2, 0, 16, 0]);
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        let path = dir.join(name);
        std::fs::write(&path, b).unwrap();
        path
    }

    fn tone(i: usize) -> f32 {
        (i as f32 * 0.05).sin() * 0.5
    }

    fn render(m: &mut Mixer, frames: usize) -> (Vec<Frame>, Vec<Change>) {
        let mut out = vec![[0.0; 2]; frames];
        let mut changes = Vec::new();
        for part in out.chunks_mut(512) {
            m.render(part, &mut changes);
        }
        (out, changes)
    }

    fn item(id: u64, path: &Path) -> crate::Item {
        crate::Item {
            id,
            path: path.into(),
            gain: 1.0,
            remote: None,
        }
    }

    fn voice(id: u64, path: &Path, rate: u32) -> Voice {
        Voice::of(&item(id, path), rate).unwrap()
    }

    #[test]
    fn gapless_join_is_exact() {
        // One tone cut into two files must come out as the original tone.
        let a = wav("gap-a.wav", RATE, (0..10_007).map(tone));
        let b = wav("gap-b.wav", RATE, (10_007..20_000).map(tone));
        let mut m = Mixer::new(RATE);
        m.load(Some(voice(1, &a, RATE)));
        m.next = Some(voice(2, &b, RATE));
        let (out, changes) = render(&mut m, 21_000);
        assert_eq!(changes, [Change::Started(2), Change::Finished(2)]);
        for (i, f) in out.iter().enumerate() {
            let want = if i < 20_000 { tone(i) } else { 0.0 };
            assert!((f[0] - want).abs() < 0.0002, "frame {i}: {} vs {want}", f[0]);
        }
    }

    #[test]
    fn crossfade_overlaps_and_reports_once() {
        let second = RATE as usize;
        let a = wav("x-a.wav", RATE, (0..second * 3).map(|_| 0.4));
        let b = wav("x-b.wav", RATE, (0..second * 3).map(|_| 0.4));
        let mut m = Mixer::new(RATE);
        m.crossfade = 1.0;
        m.load(Some(voice(1, &a, RATE)));
        m.next = Some(voice(2, &b, RATE));
        let (out, changes) = render(&mut m, second * 6);
        assert_eq!(changes, [Change::Started(2), Change::Finished(2)]);
        let middle = out[second * 5 / 2][0];
        assert!((middle - 0.4 * std::f32::consts::SQRT_2).abs() < 0.02, "{middle}");
        assert!((out[second * 4][0] - 0.4).abs() < 0.001);
        // Three seconds plus three seconds, minus one second of overlap.
        let end = out.iter().rposition(|f| f[0] != 0.0).unwrap();
        assert!(end.abs_diff(second * 5) < 1024, "{end}");
    }

    #[test]
    fn seeking_lands_on_the_right_sample() {
        let a = wav("seek.wav", RATE, (0..RATE as usize * 4).map(tone));
        let mut m = Mixer::new(RATE);
        m.load(Some(voice(1, &a, RATE)));
        render(&mut m, 5000);
        m.seek(2.0).unwrap();
        let (out, _) = render(&mut m, 1000);
        assert!((out[0][0] - tone(RATE as usize * 2)).abs() < 0.001);
        let pos = m.current.as_ref().unwrap().position();
        assert!((pos - 2.0 - 1000.0 / f64::from(RATE)).abs() < 1e-6);
    }

    #[test]
    fn other_sample_rates_keep_their_length() {
        let a = wav("rate.wav", 22050, (0..22050).map(tone));
        let mut m = Mixer::new(48000);
        m.load(Some(voice(1, &a, 48000)));
        let (out, changes) = render(&mut m, 60_000);
        assert_eq!(changes, [Change::Finished(1)]);
        let end = out.iter().rposition(|f| f[0] != 0.0).unwrap();
        assert!(end.abs_diff(48000) < 4, "{end}");
    }

    #[test]
    fn songs_play_while_they_arrive() {
        let file = wav("arrive.wav", RATE, (0..RATE as usize * 3).map(tone));
        let bytes = std::fs::read(&file).unwrap();
        let remote = crate::Remote::new(Some(bytes.len() as u64), 3.0);
        remote.push(&bytes[..60_000]);
        let feed = remote.clone();
        let rest = bytes[60_000..].to_vec();
        let feeder = std::thread::spawn(move || {
            for part in rest.chunks(20_000) {
                std::thread::sleep(std::time::Duration::from_millis(5));
                feed.push(part);
            }
            feed.finish(true);
        });
        let song = crate::Item { remote: Some(remote), ..item(1, Path::new("online")) };
        let mut m = Mixer::new(RATE);
        m.load(Some(Voice::of(&song, RATE).unwrap()));
        let (out, _) = render(&mut m, RATE as usize);
        for i in [0, 25_000, 44_000] {
            assert!((out[i][0] - tone(i)).abs() < 0.001, "frame {i}");
        }
        // Forward to a part that may not be there yet, then back.
        for at in [2, 0] {
            m.seek(f64::from(at)).unwrap();
            let (out, _) = render(&mut m, 1000);
            let first = RATE as usize * at as usize;
            assert!((out[500][0] - tone(first + 500)).abs() < 0.001, "at {at}");
        }
        feeder.join().unwrap();
        m.seek(2.9).unwrap();
        let (_, changes) = render(&mut m, RATE as usize);
        assert_eq!(changes, [Change::Finished(1)]);
    }

    #[test]
    fn a_lost_connection_ends_the_song() {
        let file = wav("lost.wav", RATE, (0..RATE as usize * 3).map(tone));
        let bytes = std::fs::read(&file).unwrap();
        let remote = crate::Remote::new(Some(bytes.len() as u64), 3.0);
        remote.push(&bytes[..100_000]);
        remote.finish(false);
        let song = crate::Item { remote: Some(remote), ..item(1, Path::new("online")) };
        let mut m = Mixer::new(RATE);
        m.load(Some(Voice::of(&song, RATE).unwrap()));
        let (_, changes) = render(&mut m, RATE as usize * 3);
        assert_eq!(changes, [Change::Finished(1)]);
    }

    #[test]
    fn bad_files_give_errors() {
        let dir = std::env::temp_dir();
        assert!(Voice::of(&item(1, &dir.join("missing.mp3")), RATE).is_err());
        let junk = wav("junk.wav", RATE, std::iter::empty()).with_file_name("junk.mp3");
        std::fs::write(&junk, b"this is not music").unwrap();
        assert!(Voice::of(&item(1, &junk), RATE).is_err());
    }

    #[test]
    fn outline_follows_loudness() {
        let quiet_then_loud = (0..RATE as usize * 2).map(|i| {
            let v = tone(i);
            if i < RATE as usize { v * 0.1 } else { v }
        });
        let a = wav("peaks.wav", RATE, quiet_then_loud);
        let p = crate::source::peaks(&a, 10).unwrap();
        assert_eq!(p.len(), 10);
        assert!(p[1] < 80 && p[8] > 240, "{p:?}");
    }
}
