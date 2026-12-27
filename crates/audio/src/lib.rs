//! Diver's audio engine.
//!
//! One thread decodes and mixes ahead of time into a small lock-free buffer.
//! The sound device's callback only reads that buffer, so it never waits.

mod dsp;
mod mixer;
mod remote;
mod source;

pub use dsp::BANDS;
pub use remote::Remote;
pub use source::peaks;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use dsp::{BassMeter, Frame};
use mixer::{Change, Mixer};
use source::Voice;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("the file could not be opened: {0}")]
    Open(std::io::Error),
    #[error("the file could not be played: {0}")]
    Decode(symphonia::core::errors::Error),
    #[error("the file contains no audio")]
    NoAudio,
    #[error("skipping isn't possible in this file")]
    Seek,
    #[error("no working sound device was found: {0}")]
    Device(String),
    #[error("the audio engine could not start: {0}")]
    Thread(std::io::Error),
}

#[derive(Clone, Debug)]
pub struct Item {
    /// Chosen by the caller, and echoed back in events.
    pub id: u64,
    pub path: PathBuf,
    /// Volume multiplier, used for ReplayGain.
    pub gain: f32,
    /// Set for a song that arrives from the internet instead of from a file.
    pub remote: Option<Arc<Remote>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    pub crossfade: f32,
    pub eq_on: bool,
    pub eq: [f32; 10],
}

#[derive(Debug)]
pub enum Event {
    /// The prepared next song took over.
    Started(u64),
    /// Playback ran out of songs.
    Finished(u64),
    Failed(u64, AudioError),
    /// The sound device went away. Playback is paused.
    DeviceLost,
}

enum Command {
    Load(Item, bool, f64),
    Next(Option<Item>),
    Gain(f32),
    Seek(f64),
    Tune(Tuning),
    Resume,
    Stop,
}

/// State shared with the device callback.
#[derive(Default)]
struct Shared {
    playing: AtomicBool,
    volume: AtomicU32,
    bass: AtomicU32,
    /// Asks the callback to throw away buffered audio, after a seek or skip.
    flush: AtomicBool,
    lost: AtomicBool,
    position: AtomicU32,
    length: AtomicU32,
}

fn store(cell: &AtomicU32, v: f32) {
    cell.store(v.to_bits(), Relaxed);
}

fn load(cell: &AtomicU32) -> f32 {
    f32::from_bits(cell.load(Relaxed))
}

pub struct Engine {
    commands: Sender<Command>,
    shared: Arc<Shared>,
}

impl Engine {
    pub fn start(on_event: impl Fn(Event) + Send + 'static) -> Result<Self, AudioError> {
        let (commands, inbox) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        store(&shared.volume, 1.0);
        let worker = Worker {
            shared: shared.clone(),
            on_event: Box::new(on_event),
            tuning: Tuning {
                crossfade: 0.0,
                eq_on: false,
                eq: [0.0; 10],
            },
            current: None,
            next: None,
            output: None,
        };
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || worker.run(&inbox))
            .map_err(AudioError::Thread)?;
        Ok(Engine { commands, shared })
    }

    fn send(&self, c: Command) {
        // Fails only while the app is shutting down.
        let _ = self.commands.send(c);
    }

    pub fn load(&self, item: Item, play: bool, from: f64) {
        self.send(Command::Load(item, play, from));
    }

    /// Prepares the song to follow the current one.
    pub fn set_next(&self, item: Option<Item>) {
        self.send(Command::Next(item));
    }

    pub fn set_gain(&self, gain: f32) {
        self.send(Command::Gain(gain));
    }

    pub fn seek(&self, seconds: f64) {
        self.send(Command::Seek(seconds));
    }

    pub fn tune(&self, tuning: Tuning) {
        self.send(Command::Tune(tuning));
    }

    pub fn play(&self) {
        self.send(Command::Resume);
    }

    pub fn pause(&self) {
        self.shared.playing.store(false, Relaxed);
    }

    pub fn stop(&self) {
        self.pause();
        self.send(Command::Stop);
    }

    pub fn set_volume(&self, volume: f32) {
        // Squared, because hearing isn't linear.
        let v = volume.clamp(0.0, 1.0);
        store(&self.shared.volume, v * v);
    }

    pub fn position(&self) -> f32 {
        load(&self.shared.position)
    }

    pub fn length(&self) -> f32 {
        load(&self.shared.length)
    }

    /// Strength of the bass being heard right now, from 0 to 1. It doesn't
    /// depend on the volume setting, and falls to zero when paused.
    pub fn bass(&self) -> f32 {
        load(&self.shared.bass)
    }
}

struct Output {
    _stream: cpal::Stream,
    buffer: rtrb::Producer<Frame>,
    capacity: usize,
    rate: u32,
    mixer: Mixer,
}

struct Worker {
    shared: Arc<Shared>,
    on_event: Box<dyn Fn(Event) + Send>,
    tuning: Tuning,
    current: Option<Item>,
    next: Option<Item>,
    output: Option<Output>,
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Command>) {
        loop {
            match inbox.recv_timeout(Duration::from_millis(8)) {
                Ok(c) => {
                    self.handle(c);
                    while let Ok(c) = inbox.try_recv() {
                        self.handle(c);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.shared.lost.swap(false, Relaxed) && self.output.take().is_some() {
                self.shared.playing.store(false, Relaxed);
                store(&self.shared.bass, 0.0);
                (self.on_event)(Event::DeviceLost);
            }
            self.fill();
        }
    }

    fn open_output(&mut self) -> Result<&mut Output, AudioError> {
        if self.output.is_none() {
            let mut out = open_device(&self.shared)?;
            out.mixer.crossfade = self.tuning.crossfade;
            out.mixer.eq.set(self.tuning.eq_on, &self.tuning.eq);
            self.output = Some(out);
        }
        self.output
            .as_mut()
            .ok_or_else(|| AudioError::Device("not open".into()))
    }

    fn load(&mut self, item: Item, from: f64) -> Result<(), AudioError> {
        self.current = Some(item.clone());
        self.next = None;
        let shared = self.shared.clone();
        let out = self.open_output()?;
        let mut voice = Voice::of(&item, out.rate)?;
        if from > 0.0 {
            voice.seek(from)?;
        }
        out.mixer.load(Some(voice));
        flush(&shared, out);
        Ok(())
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Load(item, play, from) => {
                let id = item.id;
                match self.load(item, from) {
                    Ok(()) => self.shared.playing.store(play, Relaxed),
                    Err(e) => {
                        self.shared.playing.store(false, Relaxed);
                        if let Some(out) = &mut self.output {
                            out.mixer.load(None);
                        }
                        (self.on_event)(Event::Failed(id, e));
                    }
                }
            }
            Command::Next(item) => {
                if let Some(out) = &mut self.output {
                    // If it can't be opened, the current song will report
                    // `Finished`, and the caller then loads the next one itself.
                    out.mixer.next = item
                        .as_ref()
                        .and_then(|i| Voice::of(i, out.rate).ok());
                }
                self.next = item;
            }
            Command::Gain(gain) => {
                if let Some(i) = &mut self.current {
                    i.gain = gain;
                }
                if let Some(v) = self.output.as_mut().and_then(|o| o.mixer.current.as_mut()) {
                    v.set_gain(gain);
                }
            }
            Command::Seek(to) => {
                let Some(out) = &mut self.output else { return };
                let end = f64::from(load(&self.shared.length));
                let to = if end > 0.0 {
                    to.clamp(0.0, (end - 0.1).max(0.0))
                } else {
                    to.max(0.0)
                };
                let old = out.mixer.current.as_ref().map(Voice::position);
                if out.mixer.seek(to).is_err() {
                    // Return to where we were rather than stopping.
                    let _ = out.mixer.seek(old.unwrap_or(0.0));
                }
                flush(&self.shared, out);
            }
            Command::Tune(t) => {
                if let Some(out) = &mut self.output {
                    out.mixer.crossfade = t.crossfade;
                    out.mixer.eq.set(t.eq_on, &t.eq);
                }
                self.tuning = t;
            }
            Command::Resume => {
                if self.output.is_none()
                    && let Some(item) = self.current.clone()
                {
                    // The device was lost: reopen and carry on from there.
                    let next = self.next.clone();
                    let from = f64::from(load(&self.shared.position));
                    self.handle(Command::Load(item, true, from));
                    self.handle(Command::Next(next));
                } else {
                    self.shared.playing.store(true, Relaxed);
                }
            }
            Command::Stop => {
                self.current = None;
                self.next = None;
                if let Some(out) = &mut self.output {
                    out.mixer.load(None);
                    flush(&self.shared, out);
                }
                store(&self.shared.position, 0.0);
                store(&self.shared.length, 0.0);
            }
        }
    }

    fn fill(&mut self) {
        let Some(out) = &mut self.output else { return };
        let mut changes = Vec::new();
        let mut block = [[0.0; 2]; 512];
        while out.mixer.current.is_some() && out.buffer.slots() >= block.len() {
            out.mixer.render(&mut block, &mut changes);
            for f in block {
                let _ = out.buffer.push(f);
            }
        }
        let waiting = (out.capacity - out.buffer.slots()) as f64 / f64::from(out.rate);
        if let Some(v) = &out.mixer.current {
            store(
                &self.shared.position,
                (v.position() - waiting).max(0.0) as f32,
            );
            store(&self.shared.length, v.seconds().unwrap_or(0.0) as f32);
        }
        for change in changes {
            match change {
                Change::Started(id) => {
                    self.current = self.next.take();
                    (self.on_event)(Event::Started(id));
                }
                Change::Finished(id) => {
                    // Let the last of the buffered audio be heard.
                    std::thread::sleep(Duration::from_secs_f64(waiting));
                    self.shared.playing.store(false, Relaxed);
                    (self.on_event)(Event::Finished(id));
                }
            }
        }
    }
}

/// Clears buffered audio and waits for the callback to confirm it.
fn flush(shared: &Shared, out: &Output) {
    shared.flush.store(true, Relaxed);
    let start = Instant::now();
    while shared.flush.load(Relaxed)
        && out.buffer.slots() < out.capacity
        && start.elapsed() < Duration::from_millis(150)
    {
        std::thread::sleep(Duration::from_millis(1));
    }
    shared.flush.store(false, Relaxed);
}

fn open_device(shared: &Arc<Shared>) -> Result<Output, AudioError> {
    let fail = |e: cpal::Error| AudioError::Device(e.to_string());
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| AudioError::Device("none is connected".into()))?;
    let supported = device.default_output_config().map_err(fail)?;
    let config = supported.config();
    let rate = config.sample_rate;
    let capacity = (rate as usize / 8).max(2048);
    let (buffer, reader) = rtrb::RingBuffer::new(capacity);
    let s = shared.clone();
    s.lost.store(false, Relaxed);
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => build::<f32>(&device, config, reader, s),
        cpal::SampleFormat::I16 => build::<i16>(&device, config, reader, s),
        cpal::SampleFormat::I32 => build::<i32>(&device, config, reader, s),
        cpal::SampleFormat::U16 => build::<u16>(&device, config, reader, s),
        other => {
            return Err(AudioError::Device(format!("{other} output isn't supported")));
        }
    }
    .map_err(fail)?;
    stream.play().map_err(fail)?;
    Ok(Output {
        _stream: stream,
        buffer,
        capacity,
        rate,
        mixer: Mixer::new(rate),
    })
}

fn build<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut reader: rtrb::Consumer<Frame>,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels).max(1);
    // Volume and pause move over about 10 ms, which avoids clicks.
    let step = 100.0 / config.sample_rate as f32;
    let mut volume = 0.0f32;
    let mut bass = BassMeter::new(config.sample_rate);
    let errors = shared.clone();
    device.build_output_stream(
        config,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
            if shared.flush.load(Relaxed) {
                while reader.pop().is_ok() {}
                shared.flush.store(false, Relaxed);
            }
            let playing = shared.playing.load(Relaxed);
            let target = if playing { load(&shared.volume) } else { 0.0 };
            for frame in out.chunks_mut(channels) {
                volume += (target - volume).clamp(-step, step);
                let [l, r] = if playing || volume > 0.0 {
                    reader.pop().unwrap_or_default()
                } else {
                    [0.0; 2]
                };
                bass.push((l + r) * 0.5);
                if let [only] = frame {
                    *only = T::from_sample((l + r) * 0.5 * volume);
                    continue;
                }
                for (i, s) in frame.iter_mut().enumerate() {
                    *s = T::from_sample(match i {
                        0 => l * volume,
                        1 => r * volume,
                        _ => 0.0,
                    });
                }
            }
            store(&shared.bass, bass.level());
        },
        move |e: cpal::Error| {
            use cpal::ErrorKind::{DeviceNotAvailable, StreamInvalidated};
            if matches!(e.kind(), DeviceNotAvailable | StreamInvalidated) {
                errors.lost.store(true, Relaxed);
            }
        },
        None,
    )
}
