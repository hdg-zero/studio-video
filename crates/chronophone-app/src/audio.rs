//! Sound: one clip at a time (a segment's voice, the music, the whole mix under the preview),
//! through the default output device. Files are decoded on a background thread; the last one
//! stays in memory, so seeking in it is immediate. The device opens at the first clip played,
//! so a machine without sound still runs the window.

use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player, buffer::SamplesBuffer};
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime};

/// A WAV file as interleaved samples.
pub struct Clip {
    samples: Arc<[f32]>,
    channels: NonZero<u16>,
    rate: NonZero<u32>,
}

impl Clip {
    /// Reads `path`.
    pub fn read(path: &Path) -> Result<Self, String> {
        let (channels, rate) = chronophone_audio::mix::read_wav(path).map_err(|e| e.to_string())?;
        let n = channels.first().map_or(0, Vec::len);
        let mut samples = Vec::with_capacity(n * channels.len());
        for i in 0..n {
            for ch in &channels {
                samples.push(ch[i] as f32);
            }
        }
        let channels = u16::try_from(channels.len()).ok().and_then(NonZero::new).ok_or("WAV sans canal")?;
        let rate = NonZero::new(rate).ok_or("WAV sans fréquence")?;
        Ok(Self { samples: samples.into(), channels, rate })
    }

    /// Its length in seconds.
    pub fn duration(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.channels.get()) / f64::from(self.rate.get())
    }
}

/// Where a clip stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    /// Not playing.
    Stopped,
    /// Being read.
    Loading,
    /// Playing, at this time (seconds), of this length.
    Playing(f64, f64),
}

type Key = (PathBuf, Option<SystemTime>);

struct Loading {
    key: String,
    file: Key,
    from: f64,
    done: mpsc::Receiver<Result<Clip, String>>,
}

/// The output device and the clip playing.
#[derive(Default)]
pub struct Audio {
    sink: Option<MixerDeviceSink>,
    player: Option<Player>,
    key: Option<String>,
    started_at: f64,
    loading: Option<Loading>,
    last: Option<(Key, Arc<Clip>)>,
}

fn file_key(path: &Path) -> Key {
    (path.to_owned(), std::fs::metadata(path).and_then(|m| m.modified()).ok())
}

impl Audio {
    /// Plays the WAV file at `path` from `from` seconds, replacing what plays; `key` names it.
    pub fn play_file(&mut self, key: &str, path: &Path, from: f64) -> Result<(), String> {
        self.stop();
        let file = file_key(path);
        if let Some((k, clip)) = &self.last
            && *k == file
        {
            let clip = Arc::clone(clip);
            return self.start(key, &clip, from);
        }
        let (tx, rx) = mpsc::channel();
        let p = path.to_owned();
        std::thread::spawn(move || {
            let _ = tx.send(Clip::read(&p));
        });
        self.loading = Some(Loading { key: key.to_owned(), file, from, done: rx });
        Ok(())
    }

    fn start(&mut self, key: &str, clip: &Clip, from: f64) -> Result<(), String> {
        if self.sink.is_none() {
            let mut sink = DeviceSinkBuilder::open_default_sink().map_err(|e| format!("sortie audio : {e}"))?;
            sink.log_on_drop(false);
            self.sink = Some(sink);
        }
        let sink = self.sink.as_ref().expect("opened above");
        let frame = usize::from(clip.channels.get());
        let start = ((from.max(0.0) * f64::from(clip.rate.get())) as usize * frame).min(clip.samples.len());
        let player = Player::connect_new(sink.mixer());
        player.append(SamplesBuffer::new(clip.channels, clip.rate, clip.samples[start..].to_vec()));
        player.play();
        self.player = Some(player);
        self.key = Some(key.to_owned());
        self.started_at = from;
        Ok(())
    }

    /// Starts a clip once read; the error of a clip that cannot be played.
    pub fn poll(&mut self) -> Option<String> {
        let l = self.loading.as_ref()?;
        let read = match l.done.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("lecture du fichier interrompue".to_owned()),
        };
        let l = self.loading.take().expect("checked above");
        let clip = match read {
            Ok(c) => Arc::new(c),
            Err(e) => return Some(e),
        };
        self.last = Some((l.file, Arc::clone(&clip)));
        self.start(&l.key, &clip, l.from).err()
    }

    /// Stops the clip.
    pub fn stop(&mut self) {
        if let Some(p) = self.player.take() {
            p.stop();
        }
        self.key = None;
        self.loading = None;
    }

    /// Where clip `key` stands.
    pub fn state(&mut self, key: &str) -> State {
        if self.loading.as_ref().is_some_and(|l| l.key == key) {
            return State::Loading;
        }
        if self.player.as_ref().is_some_and(Player::empty) {
            self.stop();
        }
        if self.key.as_deref() != Some(key) {
            return State::Stopped;
        }
        let length = self.last.as_ref().map_or(0.0, |(_, c)| c.duration());
        State::Playing(self.position(), length)
    }

    /// Plays clip `key` from `t` (it must be the last one played).
    pub fn seek(&mut self, key: &str, t: f64) -> Result<(), String> {
        let Some((_, clip)) = &self.last else { return Ok(()) };
        let clip = Arc::clone(clip);
        self.stop();
        self.start(key, &clip, t)
    }

    /// Where the clip is, in seconds from its start.
    pub fn position(&self) -> f64 {
        self.started_at + self.player.as_ref().map_or(Duration::ZERO, Player::get_pos).as_secs_f64()
    }
}
