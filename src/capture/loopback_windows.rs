//! Capture de la sortie audio système (WASAPI loopback) — Windows uniquement.

use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use wasapi::{
    get_default_device, initialize_mta, AudioCaptureClient, AudioClient, Device,
    DeviceCollection, Direction, Handle, SampleType, StreamMode, WaveFormat,
};

use super::{CapturedAudio, LevelMeter};

/// Exécute `f` dans un thread COM MTA dédié (le thread UI est en STA).
fn with_mta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    std::thread::spawn(move || {
        let _ = initialize_mta();
        f()
    })
    .join()
    .ok()
}

/// Noms des sorties audio actives (haut-parleurs, casque, câble virtuel…).
pub fn list_output_devices() -> Vec<String> {
    with_mta(|| {
        let Ok(coll) = DeviceCollection::new(&Direction::Render) else {
            return Vec::new();
        };
        (&coll)
            .into_iter()
            .filter_map(|d| d.ok()?.get_friendlyname().ok())
            .collect()
    })
    .unwrap_or_default()
}

fn default_output_name() -> Option<String> {
    with_mta(|| {
        get_default_device(&Direction::Render)
            .ok()?
            .get_friendlyname()
            .ok()
    })
    .flatten()
}

pub fn loopback_label(device_name: Option<&str>) -> String {
    let name = device_name
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or_else(default_output_name);
    match name {
        Some(n) => crate::i18n::tr(
            &format!("Records everything played on: {n}"),
            &format!("Enregistre tout ce qui sort de : {n}"),
        ),
        None => crate::i18n::tr(
            "PC output — default speakers",
            "Sortie PC — haut-parleurs par défaut",
        ),
    }
}

fn find_render_device(name: Option<&str>) -> Result<Device> {
    let wanted = name.map(str::trim).filter(|s| !s.is_empty());
    let Some(wanted) = wanted else {
        return get_default_device(&Direction::Render).context(crate::i18n::tr("no default audio output", "aucune sortie audio par défaut"));
    };
    let coll = DeviceCollection::new(&Direction::Render).context("liste des sorties audio")?;
    for dev in &coll {
        let dev = dev.context("sortie audio")?;
        if dev.get_friendlyname().ok().as_deref() == Some(wanted) {
            return Ok(dev);
        }
    }
    anyhow::bail!(crate::i18n::tr(&format!("audio output « {wanted} » not found (unplugged?)"), &format!("sortie audio « {wanted} » introuvable (débranchée ?)")))
}

pub struct LoopbackSession {
    samples: Arc<Mutex<Vec<f32>>>,
    meter: Arc<LevelMeter>,
    stop: Arc<AtomicBool>,
    sample_rate: u32,
    channels: u16,
    thread: Option<JoinHandle<Result<()>>>,
}

impl LoopbackSession {
    pub fn start(device_name: Option<&str>) -> Result<Self> {
        let samples: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
        let meter = Arc::new(LevelMeter::default());
        let stop = Arc::new(AtomicBool::new(false));

        let samples_t = samples.clone();
        let meter_t = meter.clone();
        let stop_t = stop.clone();
        let device_name = device_name.map(str::to_string);

        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(u32, u16)>>(1);

        let thread = std::thread::Builder::new()
            .name("wasapi-loopback".into())
            .spawn(move || {
                // COM doit être initialisé dans CE thread (le thread UI est déjà en STA).
                let _ = initialize_mta();
                let ctx = match open_loopback(device_name.as_deref()) {
                    Ok(ctx) => ctx,
                    Err(e) => {
                        let msg = format!("{e:#}");
                        let _ = ready_tx.send(Err(e));
                        anyhow::bail!(msg);
                    }
                };
                let _ = ready_tx.send(Ok((ctx.sample_rate, ctx.channels)));
                capture_loop(ctx, samples_t, meter_t, stop_t)
            })
            .context("démarrer le thread loopback")?;

        let (sample_rate, channels) = ready_rx
            .recv()
            .context(crate::i18n::tr("the capture stopped", "la capture s'est arrêtée"))?
            .context("capture sortie PC")?;

        Ok(Self {
            samples,
            meter,
            stop,
            sample_rate,
            channels,
            thread: Some(thread),
        })
    }

    pub fn level_rms(&self) -> f32 {
        self.meter.get()
    }

    pub fn stop(mut self) -> Result<CapturedAudio> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.thread.take() {
            match handle.join() {
                Ok(res) => res.context("capture sortie PC interrompue")?,
                Err(_) => anyhow::bail!(crate::i18n::tr("the capture crashed", "la capture a planté")),
            }
        }
        let samples = std::mem::take(&mut *self.samples.lock().unwrap_or_else(|e| e.into_inner()));
        Ok(CapturedAudio {
            samples,
            sample_rate: self.sample_rate,
            channels: self.channels,
        })
    }
}

struct LoopbackCtx {
    audio_client: AudioClient,
    capture_client: AudioCaptureClient,
    h_event: Handle,
    wavefmt: WaveFormat,
    sample_rate: u32,
    channels: u16,
}

fn open_loopback(device_name: Option<&str>) -> Result<LoopbackCtx> {
    let device = find_render_device(device_name)?;
    let mut audio_client = device
        .get_iaudioclient()
        .context("ouvrir le client WASAPI")?;

    let wavefmt = audio_client
        .get_mixformat()
        .context("format mixage de la sortie")?;
    let sample_rate = wavefmt.get_samplespersec();
    let channels = wavefmt.get_nchannels();

    let (_, min_time) = audio_client.get_device_period().context("période device")?;
    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: min_time,
    };
    audio_client
        .initialize_client(&wavefmt, &Direction::Capture, &mode)
        .context("initialiser capture loopback")?;

    let h_event = audio_client
        .set_get_eventhandle()
        .context("événement WASAPI")?;
    let capture_client = audio_client
        .get_audiocaptureclient()
        .context("client capture")?;
    audio_client.start_stream().context("démarrer loopback")?;

    Ok(LoopbackCtx {
        audio_client,
        capture_client,
        h_event,
        wavefmt,
        sample_rate,
        channels,
    })
}

fn capture_loop(
    ctx: LoopbackCtx,
    samples: Arc<Mutex<Vec<f32>>>,
    meter: Arc<LevelMeter>,
    stop: Arc<AtomicBool>,
) -> Result<()> {
    let blockalign = ctx.wavefmt.get_blockalign() as usize;
    let channels = ctx.channels.max(1) as u64;
    let rate = ctx.sample_rate as u64;
    let mut byte_queue: VecDeque<u8> = VecDeque::new();
    let mut chunk_f32: Vec<f32> = Vec::new();
    let started = std::time::Instant::now();
    let mut frames_captured: u64 = 0;

    let result = (|| -> Result<()> {
        while !stop.load(Ordering::Relaxed) {
            ctx.capture_client
                .read_from_device_to_deque(&mut byte_queue)
                .context("lire loopback")?;

            if blockalign > 0 && byte_queue.len() >= blockalign {
                let take = byte_queue.len() - (byte_queue.len() % blockalign);
                let chunk: Vec<u8> = byte_queue.drain(..take).collect();
                chunk_f32.clear();
                append_pcm_bytes(&mut chunk_f32, &chunk, &ctx.wavefmt)?;
                meter.update(&chunk_f32);
                frames_captured += chunk_f32.len() as u64 / channels;
                if let Ok(mut buf) = samples.lock() {
                    buf.extend_from_slice(&chunk_f32);
                }
            } else {
                // Une sortie où rien ne joue n'envoie AUCUN paquet : on comble par du silence
                // pour que l'enregistrement garde la durée réelle (pas de « trous » recollés).
                let expected = started.elapsed().as_millis() as u64 * rate / 1000;
                let lag_tolerance = rate / 5; // 200 ms
                if expected > frames_captured + lag_tolerance {
                    let pad = expected - frames_captured - rate / 20; // garde 50 ms de marge
                    frames_captured += pad;
                    meter.update(&[0.0]);
                    if let Ok(mut buf) = samples.lock() {
                        let new_len = buf.len() + (pad * channels) as usize;
                        buf.resize(new_len, 0.0);
                    }
                }
            }

            // Timeout = pas de son joué : on boucle simplement.
            let _ = ctx.h_event.wait_for_event(200);
        }
        Ok(())
    })();

    let _ = ctx.audio_client.stop_stream();
    result
}

fn append_pcm_bytes(out: &mut Vec<f32>, bytes: &[u8], fmt: &WaveFormat) -> Result<()> {
    let block_align = fmt.get_blockalign() as usize;
    if block_align == 0 {
        return Ok(());
    }
    let channels = fmt.get_nchannels() as usize;
    let sample_type = fmt.get_subformat().context("format PCM")?;
    let bytes_per_sample = (fmt.get_bitspersample() / 8) as usize;

    for frame in bytes.chunks(block_align) {
        if frame.len() < block_align {
            break;
        }
        for ch in 0..channels {
            let offset = ch * bytes_per_sample;
            if offset + bytes_per_sample > frame.len() {
                break;
            }
            let s = &frame[offset..offset + bytes_per_sample];
            let v = match (sample_type, bytes_per_sample) {
                (SampleType::Float, 4) => f32::from_le_bytes(s.try_into()?),
                (SampleType::Int, 2) => i16::from_le_bytes(s.try_into()?) as f32 / 32768.0,
                (SampleType::Int, 3) => {
                    let v = i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8;
                    v as f32 / 8_388_608.0
                }
                (SampleType::Int, 4) => i32::from_le_bytes(s.try_into()?) as f32 / 2_147_483_648.0,
                _ => anyhow::bail!(
                    "format de sortie non géré ({:?} {} bits)",
                    sample_type,
                    bytes_per_sample * 8
                ),
            };
            out.push(v.clamp(-1.0, 1.0));
        }
    }
    Ok(())
}
