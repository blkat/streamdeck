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
    /// Touche qui a lancé ce son (`page:ligne:colonne`), pour gérer le rappui.
    tag: Option<String>,
    sink: Sink,
    /// Copie du son sur la deuxième sortie (si elle est activée).
    mirror: Option<Sink>,
}

impl PlayingSink {
    fn stop(&self) {
        self.sink.stop();
        if let Some(m) = &self.mirror {
            m.stop();
        }
    }
}

/// Que faire quand on rappuie sur une touche Son pendant que son son joue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    /// Suit le réglage général (Réglages → Audio).
    Default,
    /// Le son repart du début.
    Restart,
    /// Un nouveau son démarre par-dessus.
    Overlap,
    /// Rappuyer arrête le son.
    Toggle,
}

impl RepeatMode {
    pub fn from_setting(s: Option<&str>) -> Self {
        match s.map(str::trim) {
            Some("restart") => Self::Restart,
            Some("overlap") => Self::Overlap,
            Some("toggle") => Self::Toggle,
            _ => Self::Default,
        }
    }

    /// Valeur enregistrée en base (`None` = réglage général).
    pub fn as_setting(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::Restart => Some("restart"),
            Self::Overlap => Some("overlap"),
            Self::Toggle => Some("toggle"),
        }
    }
}

/// Résultat d'un appui sur une touche Son.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayOutcome {
    /// Le son démarre (durée totale si connue).
    Started(Option<Duration>),
    /// Mode « Arrêter » : le son de cette touche jouait, il vient d'être coupé.
    Stopped,
}

/// Décide quels sons en cours couper avant de lancer celui de `tag`.
/// `None` = ne rien lancer (rappui en mode Arrêter : couper les sons de la touche).
fn plan_playback(
    playing: &[Option<&str>],
    tag: Option<&str>,
    repeat: RepeatMode,
    policy: &AudioPolicy,
    max_channels: u32,
) -> Option<Vec<bool>> {
    let same = |t: &Option<&str>| tag.is_some() && *t == tag;
    if repeat == RepeatMode::Toggle && playing.iter().any(same) {
        return None;
    }
    let by_policy = matches!(policy, AudioPolicy::StopPrevious);
    let mut stop: Vec<bool> = playing
        .iter()
        .map(|t| {
            if same(t) {
                match repeat {
                    RepeatMode::Restart | RepeatMode::Toggle => true,
                    RepeatMode::Overlap => false,
                    RepeatMode::Default => by_policy,
                }
            } else {
                by_policy
            }
        })
        .collect();
    if matches!(policy, AudioPolicy::Limited) {
        // Garder au plus max-1 sons pour laisser la place au nouveau (les plus anciens partent).
        let max = max_channels.max(1) as usize;
        let mut kept = stop.iter().filter(|s| !**s).count();
        for s in stop.iter_mut() {
            if kept < max {
                break;
            }
            if !*s {
                *s = true;
                kept -= 1;
            }
        }
    }
    Some(stop)
}

/// Deuxième sortie (« écoute ») : les sons y sont joués en même temps, avec leur propre volume.
/// Usage typique : sortie principale = câble virtuel (Discord, OBS), deuxième = ton casque.
struct SecondOutput {
    _stream: OutputStream,
    handle: OutputStreamHandle,
    volume: f32,
}

pub struct AudioEngine {
    _stream: OutputStream,
    handle: OutputStreamHandle,
    second: Option<SecondOutput>,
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
                second: None,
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

    /// Deuxième sortie : `name` vide = aucune. Ignorée si c'est la même que la principale.
    /// Renvoie un avertissement si la sortie est introuvable ou ne s'ouvre pas.
    pub fn set_second_output(&mut self, name: &str, main_name: &str, volume: f32) -> Option<String> {
        self.stop_all();
        self.second = None;
        let name = name.trim();
        if name.is_empty() || name == main_name.trim() {
            return None;
        }
        use rodio::cpal::traits::{DeviceTrait, HostTrait};
        let device = rodio::cpal::default_host()
            .output_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.name().map(|n| n == name).unwrap_or(false)));
        let Some(device) = device else {
            return Some(format!("« {name} » introuvable — deuxième sortie désactivée"));
        };
        match OutputStream::try_from_device(&device) {
            Ok((stream, handle)) => {
                self.second = Some(SecondOutput {
                    _stream: stream,
                    handle,
                    volume: volume.clamp(0.0, 1.0),
                });
                None
            }
            Err(e) => Some(format!("« {name} » : {e} — deuxième sortie désactivée")),
        }
    }

    pub fn has_second_output(&self) -> bool {
        self.second.is_some()
    }

    /// Volume de la deuxième sortie (appliqué aussi aux sons en cours).
    pub fn set_second_volume(&mut self, v: f32) {
        if let Some(second) = self.second.as_mut() {
            second.volume = v.clamp(0.0, 1.0);
        }
        self.apply_volumes();
    }

    /// Change le volume global et l'applique aussi aux sons en cours (coupure immédiate).
    pub fn set_global_volume(&mut self, v: f32) {
        self.global_volume = v.clamp(0.0, 1.0);
        self.apply_volumes();
    }

    fn apply_volumes(&self) {
        let g = self.global_volume;
        let second = self.second.as_ref().map(|s| s.volume).unwrap_or(1.0);
        if let Ok(sinks) = self.sinks.lock() {
            for s in sinks.iter() {
                s.sink.set_volume((g * s.base_volume).clamp(0.0, 2.0));
                if let Some(m) = &s.mirror {
                    m.set_volume((g * s.base_volume * second).clamp(0.0, 2.0));
                }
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
            s.stop();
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
        match self.play_key(file_path, sound_vol, loudness_gain_db, slot_vol, None, RepeatMode::Default)? {
            PlayOutcome::Started(total) => Ok(total),
            PlayOutcome::Stopped => Ok(None),
        }
    }

    /// Joue le son d'une touche (`tag`), en tenant compte de son comportement au rappui.
    pub fn play_key(
        &self,
        file_path: &str,
        sound_vol: f32,
        loudness_gain_db: f32,
        slot_vol: f32,
        tag: Option<&str>,
        repeat: RepeatMode,
    ) -> Result<PlayOutcome> {
        {
            let mut sinks = self.sinks.lock().unwrap();
            Self::prune_finished(&mut sinks);
            let tags: Vec<Option<&str>> = sinks.iter().map(|s| s.tag.as_deref()).collect();
            if plan_playback(&tags, tag, repeat, &self.policy, self.max_channels).is_none() {
                for s in sinks.iter().filter(|s| s.tag.as_deref() == tag) {
                    s.stop();
                }
                Self::prune_finished(&mut sinks);
                return Ok(PlayOutcome::Stopped);
            }
        }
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
        let tags: Vec<Option<&str>> = sinks.iter().map(|s| s.tag.as_deref()).collect();
        let stop = plan_playback(&tags, tag, repeat, &self.policy, self.max_channels)
            .unwrap_or_else(|| vec![false; tags.len()]);
        let mut i = 0;
        sinks.retain(|s| {
            let keep = !stop[i];
            i += 1;
            if !keep {
                s.stop();
            }
            keep
        });

        // Deuxième sortie : même fichier décodé une seconde fois, lancé au même moment.
        let mirror = match &self.second {
            Some(second) => {
                let file = File::open(&path).with_context(|| format!("open sound {}", path.display()))?;
                let src = Decoder::new(BufReader::new(file)).context("decode audio")?;
                let m = Sink::try_new(&second.handle).context("create sink (2e sortie)")?;
                m.set_volume((vol * second.volume).clamp(0.0, 2.0));
                m.pause();
                m.append(src);
                Some(m)
            }
            None => None,
        };
        let sink = Sink::try_new(&self.handle).context("create sink")?;
        sink.set_volume(vol);
        sink.pause();
        sink.append(source);
        sink.play();
        if let Some(m) = &mirror {
            m.play();
        }
        sinks.push(PlayingSink {
            sink,
            mirror,
            base_volume,
            tag: tag.map(str::to_string),
        });
        Ok(PlayOutcome::Started(total))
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
        self.sinks.lock().unwrap().push(PlayingSink { sink, mirror: None, base_volume: 1.0, tag: None });
        Ok(())
    }
}

pub type SharedAudioEngine = Arc<Mutex<AudioEngine>>;

#[cfg(test)]
mod tests {
    use super::*;
    use AudioPolicy as P;
    use RepeatMode as R;

    const A: Option<&str> = Some("1:0:0");
    const B: Option<&str> = Some("1:0:1");

    #[test]
    fn restart_stops_only_the_same_key() {
        // Réglage général « superposer » : rappui en mode Recommencer coupe seulement ce son.
        assert_eq!(plan_playback(&[A, B], A, R::Restart, &P::Overlap, 3), Some(vec![true, false]));
    }

    #[test]
    fn overlap_keeps_same_key_even_if_general_setting_replaces() {
        // Réglage général « remplacer » : les autres sons s'arrêtent, mais pas celui de la touche.
        assert_eq!(plan_playback(&[A, B], A, R::Overlap, &P::StopPrevious, 3), Some(vec![false, true]));
    }

    #[test]
    fn toggle_stops_when_playing_and_plays_otherwise() {
        assert_eq!(plan_playback(&[A], A, R::Toggle, &P::Overlap, 3), None);
        assert_eq!(plan_playback(&[B], A, R::Toggle, &P::Overlap, 3), Some(vec![false]));
    }

    #[test]
    fn default_follows_general_setting() {
        assert_eq!(plan_playback(&[A, B], A, R::Default, &P::StopPrevious, 3), Some(vec![true, true]));
        assert_eq!(plan_playback(&[A, B], A, R::Default, &P::Overlap, 3), Some(vec![false, false]));
    }

    #[test]
    fn limited_drops_oldest_to_make_room() {
        assert_eq!(
            plan_playback(&[A, B, None], Some("x"), R::Default, &P::Limited, 3),
            Some(vec![true, false, false])
        );
    }

    #[test]
    fn repeat_mode_round_trip() {
        for m in [R::Default, R::Restart, R::Overlap, R::Toggle] {
            assert_eq!(RepeatMode::from_setting(m.as_setting()), m);
        }
    }
}
