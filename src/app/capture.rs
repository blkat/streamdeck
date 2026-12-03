//! Capture audio (micro ou son du PC).

#[allow(unused_imports)]
use super::*;

impl Application {
    pub(super) fn capture_toggle(self: &Rc<Self>) -> Result<()> {
        let state = self.ui.get_capture_state();
        if state.as_str() == "recording" {
            self.stop_recording()?;
        } else if state.as_str() == "ready" {
            self.discard_capture_file();
            self.reset_capture_ui();
            self.start_recording()?;
        } else {
            self.start_recording()?;
        }
        Ok(())
    }

    pub(super) fn reset_capture_ui(&self) {
        self.stop_capture_poll();
        *self.recording.borrow_mut() = None;
        self.ui.set_capture_state("idle".into());
        self.ui.set_capture_timer("00:00".into());
        self.ui
            .set_capture_duration_label(SharedString::from(crate::i18n::duration_placeholder()));
        self.ui.set_capture_level(0.0);
        self.ui.set_capture_can_save(false);
    }

    pub(super) fn start_capture_poll(self: &Rc<Self>) {
        self.stop_capture_poll();
        let weak = Rc::downgrade(self);
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, Duration::from_millis(200), move || {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let (ms, level) = {
                let guard = app.recording.borrow();
                let Some(session) = guard.as_ref() else {
                    return;
                };
                (session.elapsed_ms(), session.level_rms())
            };
            let max_ms = app.repo.capture_max_duration_ms().unwrap_or(60_000);
            app.ui
                .set_capture_timer(SharedString::from(format_mm_ss(ms)));
            app.ui.set_capture_level(level);
            app.ui.set_capture_duration_label(SharedString::from(
                crate::i18n::duration_label(&format_mm_ss(ms)),
            ));
            if ms >= max_ms {
                app.report(app.stop_recording());
            }
        });
        *self.capture_poll.borrow_mut() = Some(timer);
    }

    pub(super) fn stop_capture_poll(&self) {
        if let Some(timer) = self.capture_poll.borrow_mut().take() {
            timer.stop();
        }
    }

    pub(super) fn start_recording(self: &Rc<Self>) -> Result<()> {
        if *self.capture_saving.borrow() {
            return Ok(());
        }
        self.discard_capture_file();
        let source = CaptureSource::from_setting(&self.ui.get_capture_source().to_string());
        if source == CaptureSource::SystemLoopback && !CaptureSource::loopback_available() {
            self.show_error(crate::i18n::tr(
                "PC output capture is not available on this system",
                "Capture de la sortie PC indisponible sur ce système",
            ));
            return Ok(());
        }
        let device = self
            .repo
            .get_setting(source.device_setting_key())?
            .unwrap_or_default();
        let session = RecordingSession::start(source, Some(device.as_str())).map_err(|e| {
            let what = if source == CaptureSource::SystemLoopback {
                crate::i18n::tr("PC output capture", "Capture sortie PC")
            } else {
                crate::i18n::tr("Microphone", "Micro")
            };
            anyhow::anyhow!("{what} : {e:#}")
        })?;
        *self.recording.borrow_mut() = Some(session);
        self.ui.set_capture_state("recording".into());
        self.ui.set_capture_can_save(false);
        self.ui.set_capture_timer("00:00".into());
        self.ui
            .set_capture_duration_label(SharedString::from(crate::i18n::duration_zero()));
        self.start_capture_poll();
        Ok(())
    }

    /// Remplit la liste des périphériques de la source courante (index 0 = défaut système).
    pub(super) fn refresh_capture_devices(&self, source: CaptureSource) {
        let saved = self
            .repo
            .get_setting(source.device_setting_key())
            .ok()
            .flatten()
            .unwrap_or_default();
        let devices = crate::capture::list_devices(source);
        let mut items: Vec<SharedString> = vec![SharedString::from(crate::i18n::tr(
            "System default",
            "Défaut du système",
        ))];
        items.extend(devices.iter().map(|d| SharedString::from(d.as_str())));
        let mut index = 0;
        let mut hint_device = None;
        if !saved.trim().is_empty() {
            match devices.iter().position(|d| d == &saved) {
                Some(i) => {
                    index = i as i32 + 1;
                    hint_device = Some(saved.clone());
                }
                None => {
                    // Périphérique mémorisé absent : on l'affiche quand même pour que l'erreur soit claire.
                    items.push(SharedString::from(format!(
                        "{saved} ({})",
                        crate::i18n::tr("not connected", "non connecté")
                    )));
                    index = items.len() as i32 - 1;
                    hint_device = Some(saved.clone());
                }
            }
        }
        self.ui
            .set_capture_devices(ModelRc::new(VecModel::from(items)));
        self.ui.set_capture_device_index(index);
        self.ui.set_capture_device_hint(SharedString::from(capture_source_label(
            source,
            hint_device.as_deref(),
        )));
    }

    pub(super) fn set_capture_device(&self, index: i32) {
        let source = CaptureSource::from_setting(&self.ui.get_capture_source());
        let devices = crate::capture::list_devices(source);
        let name = if index <= 0 {
            String::new()
        } else {
            match devices.get(index as usize - 1) {
                Some(n) => n.clone(),
                // Entrée « non connecté » : on garde le réglage tel quel.
                None => return,
            }
        };
        self.report(self.repo.set_setting(source.device_setting_key(), &name));
        self.refresh_capture_devices(source);
    }

    pub(super) fn set_capture_source(&self, raw: &str) {
        let source = CaptureSource::from_setting(raw);
        if source == CaptureSource::SystemLoopback && !CaptureSource::loopback_available() {
            self.show_error(crate::i18n::tr(
                "PC output capture is not available on this system",
                "Capture de la sortie PC indisponible sur ce système",
            ));
            return;
        }
        if self.recording.borrow().is_some() {
            return;
        }
        self.ui
            .set_capture_source(SharedString::from(source.as_setting()));
        self.report(self.repo.set_setting("capture_source", source.as_setting()));
        self.refresh_capture_devices(source);
    }

    pub(super) fn sync_capture_source_ui(&self) -> Result<()> {
        self.ui
            .set_capture_loopback_available(CaptureSource::loopback_available());
        let stored = self
            .repo
            .get_setting("capture_source")?
            .unwrap_or_else(|| "microphone".to_string());
        let source = CaptureSource::from_setting(&stored);
        self.ui
            .set_capture_source(SharedString::from(source.as_setting()));
        self.refresh_capture_devices(source);
        Ok(())
    }

    pub(super) fn stop_recording(&self) -> Result<()> {
        self.stop_capture_poll();
        let session = self.recording.borrow_mut().take();
        let Some(session) = session else {
            return Ok(());
        };
        let min_ms = self.repo.capture_min_duration_ms()?;
        let elapsed = session.elapsed_ms();
        let source = CaptureSource::from_setting(&self.ui.get_capture_source());
        let result = session.stop();
        if elapsed < min_ms {
            self.reset_capture_ui();
            self.set_status(SharedString::from(crate::i18n::tr(
                &format!("Too short (min. {} s) — try again", (min_ms + 999) / 1000),
                &format!("Trop court (min. {} s) — recommencez", (min_ms + 999) / 1000),
            )));
            return Ok(());
        }
        let mut captured = match result {
            Ok(c) => c,
            Err(e) => {
                self.reset_capture_ui();
                return Err(e);
            }
        };
        captured.trim_silence(150);
        let dur = captured.duration_ms();
        let silent = captured.is_silent();
        let wav = self.paths.temp.join(format!("cap_{}.wav", uuid::Uuid::new_v4()));
        captured.write_wav(&wav)?;
        *self.last_capture_wav.borrow_mut() = Some(wav);
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.ui
            .set_capture_title(SharedString::from(format!("capture_{ts}")));
        self.ui.set_capture_state("ready".into());
        self.ui
            .set_capture_timer(SharedString::from(format_mm_ss(dur)));
        self.ui.set_capture_duration_label(SharedString::from(
            crate::i18n::duration_label(&format_mm_ss(dur)),
        ));
        self.ui.set_capture_level(0.0);
        self.ui.set_capture_can_save(true);
        if silent {
            let msg = if source == CaptureSource::SystemLoopback {
                crate::i18n::tr(
                    "Nothing was heard on this output. Check that the browser / video plays on the selected output (Windows sound settings → App volume) and is not muted, then REC again.",
                    "Aucun son reçu sur cette sortie. Vérifiez que le navigateur / la vidéo joue bien sur la sortie choisie (Paramètres son Windows → Volume des applications) et n'est pas en sourdine, puis refaites REC.",
                )
            } else {
                crate::i18n::tr(
                    "The recording is silent. Check the selected microphone, that it is not muted and that Windows allows apps to use it (Privacy → Microphone).",
                    "L'enregistrement est silencieux. Vérifiez le micro choisi, qu'il n'est pas coupé et que Windows autorise les applis à l'utiliser (Confidentialité → Microphone).",
                )
            };
            self.show_error(msg);
        } else {
            self.set_status(SharedString::from(crate::i18n::tr(
                "Recording done — check the name, then Save",
                "Enregistrement terminé — vérifiez le nom puis Sauver",
            )));
        }
        Ok(())
    }

    pub(super) fn discard_capture_file(&self) {
        if let Some(path) = self.last_capture_wav.borrow_mut().take() {
            let _ = std::fs::remove_file(path);
        }
    }

    pub(super) fn cancel_capture(&self) {
        self.stop_capture_poll();
        *self.recording.borrow_mut() = None;
        if *self.capture_saving.borrow() {
            // La normalisation en cours se termine en arrière-plan.
            return;
        }
        self.discard_capture_file();
        self.reset_capture_ui();
        self.ui.set_capture_title("".into());
    }

    pub(super) fn capture_save(self: &Rc<Self>) -> Result<()> {
        if *self.capture_saving.borrow() {
            return Ok(());
        }
        if self.ui.get_capture_state().as_str() != "ready" {
            self.set_status(SharedString::from(crate::i18n::tr(
                "Press REC then Stop before saving",
                "REC puis Stop avant de sauver",
            )));
            return Ok(());
        }
        let title = self.ui.get_capture_title().trim().to_string();
        if title.is_empty() {
            self.show_error(crate::i18n::tr(
                "Give the recording a name",
                "Donnez un nom à l'enregistrement",
            ));
            return Ok(());
        }
        // On retire le fichier de l'état pour qu'une annulation ne le supprime pas pendant ffmpeg.
        let Some(wav) = self.last_capture_wav.borrow_mut().take() else {
            self.set_status(SharedString::from(crate::i18n::tr(
                "No recording — REC then Stop",
                "Aucun enregistrement — REC puis Stop",
            )));
            return Ok(());
        };

        *self.capture_saving.borrow_mut() = true;
        self.ui.set_capture_state("saving".into());
        self.ui.set_capture_can_save(false);

        let pipeline = SoundPipeline::new(self.paths.clone(), self.pipeline.target_lufs());
        let wav_bg = wav.clone();
        let title_bg = title.clone();
        self.run_in_background(
            move || pipeline.import_file(&wav_bg, &title_bg, None, None, "capture"),
            move |app, result| {
                *app.capture_saving.borrow_mut() = false;
                let saved = result.and_then(|(mut sound, _)| {
                    sound.id = app.repo.insert_sound(&sound)?;
                    Ok(())
                });
                match saved {
                    Ok(()) => {
                        let _ = std::fs::remove_file(&wav);
                        app.report(app.refresh_library());
                        if app.ui.get_show_capture() {
                            app.close_utility_modal(UtilityModal::Capture);
                        }
                        app.reset_capture_ui();
                        app.ui.set_capture_title("".into());
                        app.set_status(SharedString::from(crate::i18n::tr(
                            &format!("Added to the library: {title}"),
                            &format!("Ajouté à la bibliothèque : {title}"),
                        )));
                    }
                    Err(e) => {
                        // On garde l'enregistrement pour pouvoir réessayer.
                        *app.last_capture_wav.borrow_mut() = Some(wav);
                        app.ui.set_capture_state("ready".into());
                        app.ui.set_capture_can_save(true);
                        app.show_error(crate::i18n::tr(
                            &format!("Save failed: {e:#}"),
                            &format!("Sauvegarde impossible : {e:#}"),
                        ));
                    }
                }
            },
        );
        Ok(())
    }

    pub(super) fn capture_refine(&self) -> Result<()> {
        let wav = self.last_capture_wav.borrow().clone();
        let Some(wav) = wav else {
            return Ok(());
        };
        self.ui
            .set_clip_source_path(wav.display().to_string().into());
        self.report(self.load_clip_source(wav.as_path()));
        self.open_utility_modal(UtilityModal::ClipEditor);
        Ok(())
    }
}
