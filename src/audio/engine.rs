use crate::audio::volume::effective_volume;
use crate::db::AudioPolicy;
use crate::paths::AppPaths;
use anyhow::{Context, Result};
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
struct PlayingSink {
    /// Volume hors volume global (son × touche × gain), pour réappliquer le global en direct.
    base_volume: f32,
    sink: Sink,
}

pub struct AudioEngine {
    _stream: OutputStream,
    handle: OutputStreamHandle,
    sinks: Mutex<Vec<PlayingSink>>,
    policy: AudioPolicy,
    max_channels: u32,
    global_volume: f32,
    paths: AppPaths,
}

/// Noms des sorties audio disponibles pour la diffusion des sons.
pub fn list_output_devices() -> Vec<String> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    rodio::cpal::default_host()
        .output_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

/// Ouvre la sortie nommée, ou la sortie par défaut si `name` est vide.
/// Renvoie aussi un avertissement si la sortie demandée est introuvable.
fn open_output(name: &str) -> Result<(OutputStream, OutputStreamHandle, Option<String>)> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    let name = name.trim();
    if !name.is_empty() {
        let device = rodio::cpal::default_host()
            .output_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.name().map(|n| n == name).unwrap_or(false)));
        match device {
            Some(dev) => match OutputStream::try_from_device(&dev) {
                Ok((s, h)) => return Ok((s, h, None)),
                Err(e) => {
                    let (s, h) = OutputStream::try_default().context("open default audio output")?;
                    return Ok((s, h, Some(format!("« {name} » : {e} — sortie par défaut utilisée"))));
                }
            },
            None => {
                let (s, h) = OutputStream::try_default().context("open default audio output")?;
                return Ok((
                    s,
                    h,
                    Some(format!("« {name} » introuvable — sortie par défaut utilisée")),
                ));
            }
        }
    }
    let (s, h) = OutputStream::try_default().context("open default audio output")?;
    Ok((s, h, None))
}

impl AudioEngine {
    /// `output_device` : nom de la sortie (vide = défaut). Le 2e élément est un avertissement éventuel.
    pub fn new(
        paths: AppPaths,
        policy: AudioPolicy,
        max_channels: u32,
        global_volume: f32,
        output_device: &str,
    ) -> Result<(Self, Option<String>)> {
        let (stream, handle, warning) = open_output(output_device)?;
        Ok((
            Self {
                _stream: stream,
                handle,
                sinks: Mutex::new(Vec::new()),
                policy,
                max_channels,
                global_volume,
                paths,
            },
            warning,
        ))
    }

    /// Change la sortie de diffusion (arrête les sons en cours).
    pub fn set_output_device(&mut self, output_device: &str) -> Result<Option<String>> {
        self.stop_all();
        let (stream, handle, warning) = open_output(output_device)?;
        self._stream = stream;
        self.handle = handle;
        Ok(warning)
    }

    /// Change le volume global et l'applique aussi aux sons en cours (coupure immédiate).
    pub fn set_global_volume(&mut self, v: f32) {
        self.global_volume = v.clamp(0.0, 1.0);
        let g = self.global_volume;
        if let Ok(sinks) = self.sinks.lock() {
            for s in sinks.iter() {
                s.sink.set_volume((g * s.base_volume).clamp(0.0, 2.0));
            }
        }
    }

    /// Vrai si au moins un son est en cours de lecture.
    pub fn is_playing(&self) -> bool {
        self.sinks
            .lock()
            .map(|s| s.iter().any(|p| !p.sink.empty()))
            .unwrap_or(false)
    }

    /// Position de lecture du dernier son lancé.
    pub fn last_position(&self) -> Option<Duration> {
        let sinks = self.sinks.lock().ok()?;
        sinks.iter().rev().find(|p| !p.sink.empty()).map(|p| p.sink.get_pos())
    }

    pub fn set_policy(&mut self, policy: AudioPolicy, max_channels: u32) {
        self.policy = policy;
        self.max_channels = max_channels.max(1);
    }

    pub fn stop_all(&self) {
        let mut sinks = self.sinks.lock().unwrap();
        for s in sinks.drain(..) {
            s.sink.stop();
        }
    }

    fn prune_finished(sinks: &mut Vec<PlayingSink>) {
        sinks.retain(|s| !s.sink.empty());
    }

    pub fn play_file(
        &self,
        file_path: &str,
        sound_vol: f32,
        loudness_gain_db: f32,
        slot_vol: f32,
    ) -> Result<Option<Duration>> {
        let path = if Path::new(file_path).is_absolute() {
            Path::new(file_path).to_path_buf()
        } else {
            self.paths.sound_file(file_path)
        };
        let file = File::open(&path).with_context(|| format!("open sound {}", path.display()))?;
        let source = Decoder::new(BufReader::new(file)).context("decode audio")?;
        let base_volume = effective_volume(1.0, sound_vol, loudness_gain_db, slot_vol);
        let vol = (self.global_volume * base_volume).clamp(0.0, 2.0);
        let total = source.total_duration();

        let mut sinks = self.sinks.lock().unwrap();
        Self::prune_finished(&mut sinks);

        match self.policy {
            AudioPolicy::StopPrevious => {
                for s in sinks.drain(..) {
                    s.sink.stop();
                }
            }
            AudioPolicy::Limited => {
                while sinks.len() >= self.max_channels as usize {
                    if let Some(old) = sinks.first() {
                        let _ = old.sink.stop();
                    }
                    sinks.remove(0);
                }
            }
            AudioPolicy::Overlap => {}
        }

        let sink = Sink::try_new(&self.handle).context("create sink")?;
        sink.set_volume(vol);
        sink.append(source);
        sinks.push(PlayingSink { sink, base_volume });
        Ok(total)
    }

    pub fn play_file_segment(&self, path: &Path, start_sec: f64, end_sec: f64) -> Result<()> {
        let start_sec = start_sec.max(0.0);
        let end_sec = end_sec.max(start_sec + 0.05);
        let file = File::open(path).with_context(|| format!("open clip {}", path.display()))?;
        let source = Decoder::new(BufReader::new(file)).context("decode clip preview")?;
        let clipped = source
            .skip_duration(Duration::from_secs_f64(start_sec))
            .take_duration(Duration::from_secs_f64(end_sec - start_sec));

        self.stop_all();
        let sink = Sink::try_new(&self.handle).context("create clip preview sink")?;
        sink.set_volume(self.global_volume);
        sink.append(clipped);
        self.sinks.lock().unwrap().push(PlayingSink { sink, base_volume: 1.0 });
        Ok(())
    }
}

pub type SharedAudioEngine = Arc<Mutex<AudioEngine>>;
