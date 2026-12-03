use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::{CapturedAudio, LevelMeter};

pub struct MicSession {
    active: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<f32>>>,
    meter: Arc<LevelMeter>,
    error: Arc<Mutex<Option<String>>>,
    sample_rate: u32,
    channels: u16,
    _stream: cpal::Stream,
}

impl MicSession {
    pub fn start(device_name: Option<&str>) -> Result<Self> {
        let host = cpal::default_host();
        let device = if let Some(name) = device_name.map(str::trim).filter(|s| !s.is_empty()) {
            host.input_devices()?
                .find(|d| d.name().map(|n| n == name).unwrap_or(false))
                .with_context(|| crate::i18n::tr(&format!("microphone « {name} » not found (unplugged?)"), &format!("micro « {name} » introuvable (débranché ?)")))?
        } else {
            host.default_input_device()
                .context(crate::i18n::tr("no microphone detected by Windows", "aucun micro détecté par Windows"))?
        };
        Self::start_on_device(device)
    }

    pub fn start_on_device(device: cpal::Device) -> Result<Self> {
        let supported = device
            .default_input_config()
            .context("config entrée audio")?;
        let sample_rate = supported.sample_rate().0;
        let channels = supported.channels();
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();

        let samples: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
        let meter = Arc::new(LevelMeter::default());
        let active = Arc::new(AtomicBool::new(true));
        let error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, &config, &samples, &meter, &active, &error, |s| s),
            SampleFormat::I16 => build::<i16>(&device, &config, &samples, &meter, &active, &error, |s| s as f32 / 32768.0),
            SampleFormat::U16 => build::<u16>(&device, &config, &samples, &meter, &active, &error, |s| (s as f32 - 32768.0) / 32768.0),
            SampleFormat::I32 => build::<i32>(&device, &config, &samples, &meter, &active, &error, |s| s as f32 / 2_147_483_648.0),
            SampleFormat::F64 => build::<f64>(&device, &config, &samples, &meter, &active, &error, |s| s as f32),
            other => anyhow::bail!(crate::i18n::tr(&format!("unsupported microphone format: {other:?}"), &format!("format micro non géré : {other:?}"))),
        }
        .context("ouvrir le micro")?;
        stream.play().context(crate::i18n::tr("starting the capture", "démarrer la capture"))?;

        Ok(Self {
            active,
            samples,
            meter,
            error,
            sample_rate,
            channels,
            _stream: stream,
        })
    }

    pub fn level_rms(&self) -> f32 {
        self.meter.get()
    }

    pub fn stop(self) -> Result<CapturedAudio> {
        self.active.store(false, Ordering::Relaxed);
        drop(self._stream);
        let samples = std::mem::take(&mut *self.samples.lock().unwrap_or_else(|e| e.into_inner()));
        if samples.is_empty() {
            if let Some(err) = self.error.lock().ok().and_then(|g| g.clone()) {
                anyhow::bail!("micro : {err}");
            }
        }
        Ok(CapturedAudio {
            samples,
            sample_rate: self.sample_rate,
            channels: self.channels,
        })
    }
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    samples: &Arc<Mutex<Vec<f32>>>,
    meter: &Arc<LevelMeter>,
    active: &Arc<AtomicBool>,
    error: &Arc<Mutex<Option<String>>>,
    to_f32: fn(T) -> f32,
) -> Result<cpal::Stream>
where
    T: SizedSample + Send + 'static,
{
    let samples = samples.clone();
    let meter = meter.clone();
    let active = active.clone();
    let error = error.clone();
    let mut scratch: Vec<f32> = Vec::new();
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _| {
            if !active.load(Ordering::Relaxed) {
                return;
            }
            scratch.clear();
            scratch.extend(data.iter().map(|&s| to_f32(s)));
            meter.update(&scratch);
            if let Ok(mut buf) = samples.lock() {
                buf.extend_from_slice(&scratch);
            }
        },
        move |e| {
            tracing::error!("capture entrée: {e}");
            if let Ok(mut g) = error.lock() {
                *g = Some(e.to_string());
            }
        },
        None,
    )?;
    Ok(stream)
}

pub fn list_input_devices() -> Result<Vec<String>> {
    let host = cpal::default_host();
    let mut names = Vec::new();
    for dev in host.input_devices()? {
        if let Ok(name) = dev.name() {
            names.push(name);
        }
    }
    Ok(names)
}

pub fn mic_label(device_name: Option<&str>) -> String {
    let name = device_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| cpal::default_host().default_input_device().and_then(|d| d.name().ok()));
    match name {
        Some(n) => crate::i18n::tr(&format!("Microphone: {n}"), &format!("Micro : {n}")),
        None => crate::i18n::tr(
            "No microphone detected",
            "Aucun micro détecté",
        ),
    }
}
