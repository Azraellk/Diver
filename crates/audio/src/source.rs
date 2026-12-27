//! Opens an audio file and decodes it to stereo.

use crate::remote::Remote;
use crate::{AudioError, Item};
use crate::dsp::{Frame, Resampler};
use std::collections::VecDeque;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::units::{Time, TimeBase, Timestamp};

pub struct Source {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    pub rate: u32,
    pub seconds: Option<f64>,
    samples: Vec<f32>,
    /// Frames to drop so that a seek lands exactly where it was asked to.
    skip: u64,
}

fn seconds(base: TimeBase, ts: i64) -> f64 {
    base.calc_time(Timestamp::new(ts))
        .map_or(0.0, |t| t.as_secs_f64())
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, AudioError> {
        let file = File::open(path).map_err(AudioError::Open)?;
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        Self::begin(Box::new(file), &hint)
    }

    pub fn arriving(remote: &Arc<Remote>) -> Result<Self, AudioError> {
        let (reader, jumps) = remote.reader();
        let mut source = Self::begin(Box::new(reader), &Hint::new())?;
        jumps.store(true, Relaxed);
        source.seconds = source.seconds.or(Some(remote.seconds).filter(|s| *s > 0.0));
        Ok(source)
    }

    fn begin(media: Box<dyn MediaSource>, hint: &Hint) -> Result<Self, AudioError> {
        let stream = MediaSourceStream::new(media, Default::default());
        let format = symphonia::default::get_probe()
            .probe(hint, stream, Default::default(), Default::default())
            .map_err(AudioError::Decode)?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(AudioError::NoAudio)?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or(AudioError::NoAudio)?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(AudioError::Decode)?;
        let rate = params.sample_rate.unwrap_or(44100);
        let time_base = track.time_base;
        let length = match (track.num_frames, track.duration, time_base) {
            (Some(n), _, _) if n > 0 => Some(n as f64 / f64::from(rate.max(1))),
            (_, Some(d), Some(base)) => i64::try_from(d.get()).ok().map(|d| seconds(base, d)),
            _ => None,
        };
        Ok(Source {
            track_id: track.id,
            time_base,
            rate,
            seconds: length.filter(|s| *s > 0.0),
            decoder,
            samples: Vec::new(),
            skip: 0,
            format,
        })
    }

    /// Decodes the next piece into `out`. Returns false at the end of the song.
    pub fn read(&mut self, out: &mut Vec<Frame>) -> Result<bool, AudioError> {
        out.clear();
        let mut damaged = 0;
        while out.is_empty() {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(false),
                // A cut-off file simply ends early.
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(false);
                }
                Err(e) => return Err(AudioError::Decode(e)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let buffer = match self.decoder.decode(&packet) {
                Ok(b) => b,
                // Skip damaged parts, but give up on a file that is all damage.
                Err(Error::DecodeError(_) | Error::IoError(_)) if damaged < 200 => {
                    damaged += 1;
                    continue;
                }
                Err(e) => return Err(AudioError::Decode(e)),
            };
            self.rate = buffer.spec().rate();
            let channels = buffer.num_planes().max(1);
            buffer.copy_to_vec_interleaved(&mut self.samples);
            let frames = self.samples.len() / channels;
            let skip = self.skip.min(frames as u64);
            self.skip -= skip;
            out.extend(
                self.samples
                    .chunks_exact(channels)
                    .skip(skip as usize)
                    .map(to_stereo),
            );
        }
        Ok(true)
    }

    pub fn seek(&mut self, to: f64) -> Result<(), AudioError> {
        let time = Time::try_from_secs_f64(to.max(0.0)).ok_or(AudioError::Seek)?;
        let target = SeekTo::Time {
            time,
            track_id: Some(self.track_id),
        };
        let landed = self
            .format
            .seek(SeekMode::Accurate, target)
            .map_err(|_| AudioError::Seek)?;
        self.decoder.reset();
        let early = landed
            .required_ts
            .get()
            .saturating_sub(landed.actual_ts.get());
        self.skip = match self.time_base {
            Some(base) if early > 0 => {
                (seconds(base, early) * f64::from(self.rate)).round() as u64
            }
            _ => 0,
        };
        Ok(())
    }
}

fn to_stereo(s: &[f32]) -> Frame {
    match *s {
        [] => [0.0, 0.0],
        [m] => [m, m],
        [l, r] => [l, r],
        [l, r, c, ref rest @ ..] => {
            // Channel four is the subwoofer, which stereo mixes leave out.
            let side = 0.707;
            let (mut l, mut r) = (l + c * side, r + c * side);
            for (i, v) in rest.iter().skip(1).enumerate() {
                if i % 2 == 0 {
                    l += v * side;
                } else {
                    r += v * side;
                }
            }
            [l * 0.45, r * 0.45]
        }
    }
}

/// A song being played: decoded, converted to the device rate, and positioned.
pub struct Voice {
    pub id: u64,
    source: Source,
    resampler: Option<(u32, Resampler)>,
    out_rate: u32,
    ready: VecDeque<Frame>,
    chunk: Vec<Frame>,
    ended: bool,
    gain: f32,
    start: f64,
    played: u64,
}

impl Voice {
    pub fn of(item: &Item, out_rate: u32) -> Result<Self, AudioError> {
        let source = match &item.remote {
            Some(r) => Source::arriving(r)?,
            None => Source::open(&item.path)?,
        };
        Self::start(item.id, source, item.gain, out_rate)
    }

    fn start(id: u64, source: Source, gain: f32, out_rate: u32) -> Result<Self, AudioError> {
        let mut voice = Voice {
            id,
            source,
            resampler: None,
            out_rate,
            ready: VecDeque::new(),
            chunk: Vec::new(),
            ended: false,
            gain,
            start: 0.0,
            played: 0,
        };
        // Decode the first piece now, so a bad file is reported right away.
        voice.fill(1)?;
        Ok(voice)
    }

    pub fn position(&self) -> f64 {
        self.start + self.played as f64 / f64::from(self.out_rate)
    }

    pub fn seconds(&self) -> Option<f64> {
        self.source.seconds
    }

    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain;
    }

    fn fill(&mut self, frames: usize) -> Result<(), AudioError> {
        while self.ready.len() < frames && !self.ended {
            let more = self.source.read(&mut self.chunk)?;
            self.ended = !more;
            let rate = self.source.rate;
            if rate == self.out_rate && self.resampler.is_none() {
                self.ready.extend(&self.chunk);
                continue;
            }
            if self.resampler.as_ref().is_none_or(|(r, _)| *r != rate) {
                self.resampler = Some((rate, Resampler::new(rate, self.out_rate)));
            }
            if let Some((_, r)) = &mut self.resampler {
                r.push(&self.chunk);
                if !more {
                    r.finish();
                }
                r.pull(&mut self.ready);
            }
        }
        Ok(())
    }

    /// Adds audio into `out`, scaled by `level(i)`. Returns the frames written;
    /// fewer than asked for means the song is over.
    pub fn mix(&mut self, out: &mut [Frame], level: impl Fn(usize) -> f32) -> usize {
        // A decoding failure part-way through ends the song.
        if self.fill(out.len()).is_err() {
            self.ended = true;
        }
        let n = out.len().min(self.ready.len());
        for (i, (o, s)) in out.iter_mut().zip(self.ready.drain(..n)).enumerate() {
            let g = self.gain * level(i);
            o[0] += s[0] * g;
            o[1] += s[1] * g;
        }
        self.played += n as u64;
        n
    }

    pub fn seek(&mut self, to: f64) -> Result<(), AudioError> {
        self.source.seek(to)?;
        self.resampler = None;
        self.ready.clear();
        self.ended = false;
        self.start = to.max(0.0);
        self.played = 0;
        Ok(())
    }
}

/// Loudness outline of a whole song, for drawing: `count` values from 0 to 255.
pub fn peaks(path: &Path, count: usize) -> Result<Vec<u8>, AudioError> {
    const STEP: usize = 1024;
    let mut source = Source::open(path)?;
    let mut chunk = Vec::new();
    // Summarise in small steps first, since the length may be unknown.
    let mut steps = Vec::new();
    let (mut sum, mut n) = (0.0f32, 0);
    while source.read(&mut chunk)? {
        for f in &chunk {
            let v = (f[0] + f[1]) * 0.5;
            sum += v * v;
            n += 1;
            if n == STEP {
                steps.push((sum / STEP as f32).sqrt());
                (sum, n) = (0.0, 0);
            }
        }
    }
    if n > 0 {
        steps.push((sum / n as f32).sqrt());
    }
    let top = steps.iter().fold(0.0f32, |m, v| m.max(*v)).max(1e-6);
    Ok((0..count)
        .map(|i| {
            let from = i * steps.len() / count;
            let to = ((i + 1) * steps.len() / count).max(from + 1);
            let part = steps.get(from..to.min(steps.len())).unwrap_or_default();
            let max = part.iter().fold(0.0f32, |m, v| m.max(*v));
            ((max / top).powf(0.8) * 255.0) as u8
        })
        .collect())
}
