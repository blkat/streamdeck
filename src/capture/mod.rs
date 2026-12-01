mod mic;

#[cfg(windows)]
mod loopback_windows;

#[cfg(target_os = "linux")]
mod loopback_linux;

use anyhow::{Context, Result};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

pub use mic::list_input_devices;

/// Source de capture : micro ou sortie systeme (loopback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureSource {
    Microphone,
    SystemLoopback,
}

impl CaptureSource {
    pub fn from_setting(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "loopback" | "system" | "pc" | "sortie" => Self::SystemLoopback,
            _ => Self::Microphone,
        }
    }

    pub fn as_setting(&self) -> &'static str {
        match self {
            Self::Microphone => "microphone",
            Self::SystemLoopback => "loopback",
        }
    }

    /// Clé de réglage mémorisant le périphérique choisi pour cette source.
    pub fn device_setting_key(&self) -> &'static str {
        match self {
            Self::Microphone => "capture_input_device",
            Self::SystemLoopback => "capture_loopback_device",
        }
    }

    pub fn loopback_available() -> bool {
        #[cfg(windows)]
        {
            true
        }
        #[cfg(target_os = "linux")]
        {
            loopback_linux::loopback_available()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            false
        }
    }
}

/// Périphériques sélectionnables pour une source (hors « défaut système »).
pub fn list_devices(source: CaptureSource) -> Vec<String> {
    match source {
        CaptureSource::Microphone => list_input_devices().unwrap_or_default(),
        CaptureSource::SystemLoopback => {
            #[cfg(windows)]
            {
                loopback_windows::list_output_devices()
            }
            #[cfg(target_os = "linux")]
            {
                loopback_linux::list_monitor_devices()
            }
            #[cfg(not(any(windows, target_os = "linux")))]
            {
                Vec::new()
            }
        }
    }
}

/// Niveau RMS du dernier bloc reçu, partagé sans verrou avec le thread audio.
#[derive(Default)]
pub struct LevelMeter(AtomicU32);

impl LevelMeter {
    pub fn update(&self, block: &[f32]) {
        if block.is_empty() {
            return;
        }
        let sum: f32 = block.iter().map(|s| s * s).sum();
        let rms = (sum / block.len() as f32).sqrt().min(1.0);
        self.0.store(rms.to_bits(), Ordering::Relaxed);
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

enum RecordingBackend {
    Mic(mic::MicSession),
    #[cfg(windows)]
    Loopback(loopback_windows::LoopbackSession),
}

pub struct RecordingSession {
    backend: RecordingBackend,
    started: Instant,
}

impl RecordingSession {
    /// `device_name` : nom exact du périphérique, ou `None` / vide = défaut système.
    pub fn start(source: CaptureSource, device_name: Option<&str>) -> Result<Self> {
        let backend = match source {
            CaptureSource::Microphone => RecordingBackend::Mic(mic::MicSession::start(device_name)?),
            CaptureSource::SystemLoopback => {
                #[cfg(windows)]
                {
                    RecordingBackend::Loopback(loopback_windows::LoopbackSession::start(device_name)?)
                }
                #[cfg(target_os = "linux")]
                {
                    RecordingBackend::Mic(loopback_linux::start(device_name)?)
                }
                #[cfg(not(any(windows, target_os = "linux")))]
                {
                    let _ = device_name;
                    anyhow::bail!(
                        "Capture sortie PC : Windows (WASAPI) ou Linux (monitor Pulse/PipeWire) uniquement."
                    );
                }
            }
        };
        Ok(Self {
            backend,
            started: Instant::now(),
        })
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// Niveau 0..1 pour le VU-mètre (échelle racine pour rendre visibles les sons faibles).
    pub fn level_rms(&self) -> f32 {
        let rms = match &self.backend {
            RecordingBackend::Mic(s) => s.level_rms(),
            #[cfg(windows)]
            RecordingBackend::Loopback(s) => s.level_rms(),
        };
        rms.sqrt().min(1.0)
    }

    pub fn stop(self) -> Result<CapturedAudio> {
        match self.backend {
            RecordingBackend::Mic(s) => s.stop(),
            #[cfg(windows)]
            RecordingBackend::Loopback(s) => s.stop(),
        }
    }
}

pub struct CapturedAudio {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

/// En dessous de ce pic (~ -54 dBFS), l'enregistrement est considéré silencieux.
pub const SILENCE_PEAK: f32 = 0.002;

impl CapturedAudio {
    pub fn duration_ms(&self) -> u64 {
        if self.channels == 0 || self.sample_rate == 0 {
            return 0;
        }
        let frames = self.samples.len() as u64 / self.channels as u64;
        frames * 1000 / self.sample_rate as u64
    }

    pub fn peak(&self) -> f32 {
        self.samples.iter().fold(0f32, |a, s| a.max(s.abs()))
    }

    pub fn is_silent(&self) -> bool {
        self.peak() < SILENCE_PEAK
    }

    /// Retire le silence au début et à la fin (garde `margin_ms` autour du son).
    /// Utile pour la sortie PC : on lance REC puis on va cliquer « lecture » dans le navigateur.
    pub fn trim_silence(&mut self, margin_ms: u64) {
        let ch = self.channels.max(1) as usize;
        if self.samples.len() < ch || self.is_silent() {
            return;
        }
        let loud = |frame: &[f32]| frame.iter().any(|s| s.abs() >= SILENCE_PEAK);
        let frames: Vec<&[f32]> = self.samples.chunks(ch).collect();
        let Some(first) = frames.iter().position(|f| loud(f)) else {
            return;
        };
        let last = frames.iter().rposition(|f| loud(f)).unwrap_or(frames.len() - 1);
        let margin = (self.sample_rate as u64 * margin_ms / 1000) as usize;
        let start = first.saturating_sub(margin);
        let end = (last + 1 + margin).min(frames.len());
        self.samples = self.samples[start * ch..end * ch].to_vec();
    }

    pub fn write_wav(&self, path: &std::path::Path) -> Result<()> {
        let spec = hound::WavSpec {
            channels: self.channels,
            sample_rate: self.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).context("create wav")?;
        for &s in &self.samples {
            let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            writer.write_sample(v)?;
        }
        writer.finalize()?;
        Ok(())
    }
}

/// Texte d'aide affiché sous le choix de source.
pub fn capture_source_label(source: CaptureSource, device_name: Option<&str>) -> String {
    match source {
        CaptureSource::Microphone => mic::mic_label(device_name),
        CaptureSource::SystemLoopback => {
            #[cfg(windows)]
            {
                loopback_windows::loopback_label(device_name)
            }
            #[cfg(target_os = "linux")]
            {
                loopback_linux::loopback_label(device_name)
            }
            #[cfg(not(any(windows, target_os = "linux")))]
            {
                let _ = device_name;
                crate::i18n::tr(
                    "PC output — not available on this platform",
                    "Sortie PC — non disponible sur cette plateforme",
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(samples: Vec<f32>) -> CapturedAudio {
        CapturedAudio { samples, sample_rate: 1000, channels: 2 }
    }

    #[test]
    fn silence_detection() {
        assert!(audio(vec![0.0; 2000]).is_silent());
        assert!(audio(vec![0.001; 2000]).is_silent());
        assert!(!audio(vec![0.0, 0.0, 0.5, 0.0]).is_silent());
    }

    #[test]
    fn trim_keeps_margin_around_sound() {
        // 1 s silence, 0,5 s son, 1 s silence (stéréo, 1 kHz)
        let mut s = vec![0.0f32; 2000];
        s.extend(vec![0.3f32; 1000]);
        s.extend(vec![0.0f32; 2000]);
        let mut a = audio(s);
        a.trim_silence(100);
        assert_eq!(a.duration_ms(), 700); // 100 + 500 + 100
        assert!((a.samples[200] - 0.3).abs() < f32::EPSILON);
    }

    #[test]
    fn trim_leaves_silent_recording_untouched() {
        let mut a = audio(vec![0.0; 2000]);
        a.trim_silence(100);
        assert_eq!(a.duration_ms(), 1000);
    }

    #[test]
    fn level_meter_rms() {
        let m = LevelMeter::default();
        m.update(&[0.5, -0.5]);
        assert!((m.get() - 0.5).abs() < 1e-6);
    }
}
