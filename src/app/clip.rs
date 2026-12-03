//! Découpe d'un extrait (fichier local ou adresse web).

#[allow(unused_imports)]
use super::*;

impl Application {
    pub(super) fn prepare_clip_editor(&self) {
        self.ui.set_clip_source_path("".into());
        self.ui.set_clip_title("".into());
        self.ui.set_clip_duration_secs(0.0);
        self.ui.set_clip_range_start(0.0);
        self.ui.set_clip_range_end(1.0);
        self.ui.set_clip_waveform(ModelRc::new(VecModel::from(Vec::<f32>::new())));
        self.ui.set_clip_status_msg("".into());
        self.sync_clip_range_labels();
    }

    pub(super) fn cleanup_url_preview(&self) {
        if let Some(path) = self.url_preview_wav.lock().ok().and_then(|mut g| g.take()) {
            let _ = std::fs::remove_file(&path);
        }
    }

    pub(super) fn prepare_url_clip(&self) {
        self.cleanup_url_preview();
        self.ui.set_url_input("".into());
        self.ui.set_url_title("".into());
        self.ui.set_url_duration_secs(0.0);
        self.ui.set_url_range_start(0.0);
        self.ui.set_url_range_end(1.0);
        self.ui
            .set_url_waveform(ModelRc::new(VecModel::from(Vec::<f32>::new())));
        self.ui.set_url_bypass_limit(false);
        self.ui.set_url_loading(false);
        self.ui.set_url_status_msg("".into());
        self.ui.set_url_status_msg("".into());
        self.sync_url_range_labels();
    }

    pub(super) fn sync_url_range_labels(&self) {
        sync_url_range_labels_ui(&self.ui);
    }

    pub(super) fn url_load(self: &Rc<Self>) {
        if self.ui.get_url_loading() {
            return;
        }
        let url = self.ui.get_url_input().to_string();
        self.ui.set_url_status_msg("".into());
        if url.trim().is_empty() {
            self.ui
                .set_url_status_msg(crate::i18n::url_need_url().into());
            return;
        }
        let bypass = self.ui.get_url_bypass_limit();

        let info = match probe_url_info(&self.paths, url.trim()) {
            Ok(info) => info,
            Err(e) => {
                self.ui
                    .set_url_status_msg(format!("{e:#}").into());
                return;
            }
        };
        let duration = info.duration_secs.max(0.0);

        if duration > URL_DEFAULT_MAX_DURATION_SECS && !bypass {
            self.ui.set_url_status_msg(
                crate::i18n::url_too_long(&format_clip_time(duration)).into(),
            );
            return;
        }

        self.cleanup_url_preview();
        self.ui.set_url_duration_secs(0.0);
        self.ui
            .set_url_waveform(ModelRc::new(VecModel::from(Vec::<f32>::new())));
        self.ui.set_url_loading(true);
        if duration > URL_DEFAULT_MAX_DURATION_SECS {
            self.ui
                .set_url_status_msg(crate::i18n::url_downloading_long(&format_clip_time(duration)).into());
        } else {
            self.ui
                .set_url_status_msg(crate::i18n::url_downloading().into());
        }

        let weak_ui = self.ui.as_weak();
        let url_preview = self.url_preview_wav.clone();
        let paths = self.paths.clone();
        let url_trimmed = url.trim().to_string();
        let probe_info = info;

        std::thread::spawn(move || {
            let result: Result<(PathBuf, ClipSourceInfo), anyhow::Error> = (|| {
                let path = download_url_audio_full(&paths, &url_trimmed)?;
                let analyzed = analyze_clip_source(&paths, path.as_path())?;
                Ok((path, analyzed))
            })();

            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak_ui.upgrade() else {
                    return;
                };
                ui.set_url_loading(false);
                match result {
                    Err(e) => {
                        ui.set_url_status_msg(format!("{e:#}").into());
                    }
                    Ok((path, analyzed)) => {
                        finish_url_load(&ui, &url_preview, probe_info, path, analyzed);
                    }
                }
            });
        });
    }

    pub(super) fn url_preview_selection(&self) -> Result<()> {
        let path = self
            .url_preview_wav
            .lock()
            .map_err(|_| anyhow::anyhow!("verrou URL"))?
            .clone()
            .context("Chargez d'abord l'URL")?;
        let duration = self.ui.get_url_duration_secs() as f64;
        if duration <= 0.0 {
            return Ok(());
        }
        let (start, end) = range_to_seconds(
            duration,
            self.ui.get_url_range_start(),
            self.ui.get_url_range_end(),
        );
        self.audio.lock().unwrap().play_file_segment(
            path.as_path(),
            start,
            end,
        )?;
        self.set_status(SharedString::from(format!(
            "Lecture {start} → {end}",
            start = format_clip_time(start),
            end = format_clip_time(end)
        )));
        Ok(())
    }

    pub(super) fn clip_browse(&self) -> Result<()> {
        let file = rfd::FileDialog::new()
            .set_title(crate::i18n::rfd_clip_source())
            .add_filter(
                "Audio",
                &["wav", "mp3", "ogg", "flac", "m4a", "aac", "WAV", "MP3"],
            )
            .pick_file();
        let Some(path) = file else {
            return Ok(());
        };
        self.ui
            .set_clip_source_path(path.display().to_string().into());
        if self.ui.get_clip_title().trim().is_empty() {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Clip".into());
            self.ui.set_clip_title(stem.into());
        }
        self.load_clip_source(path.as_path())?;
        Ok(())
    }

    pub(super) fn load_clip_source(&self, path: &std::path::Path) -> Result<()> {
        self.ui.set_clip_status_msg("".into());
        let info = analyze_clip_source(&self.paths, path)?;
        let duration = info.duration_secs.max(0.1);
        self.ui.set_clip_duration_secs(duration as f32);
        self.ui
            .set_clip_waveform(ModelRc::new(VecModel::from(info.peaks)));
        self.ui.set_clip_range_start(0.0);
        let end_ratio = (5.0f64 / duration).min(1.0) as f32;
        self.ui.set_clip_range_end(end_ratio.max(0.05));
        self.sync_clip_range_labels();
        Ok(())
    }

    pub(super) fn sync_clip_range_labels(&self) {
        let duration = self.ui.get_clip_duration_secs() as f64;
        let (start, end) = range_to_seconds(
            duration,
            self.ui.get_clip_range_start(),
            self.ui.get_clip_range_end(),
        );
        self.ui
            .set_clip_start_label(SharedString::from(format_clip_time(start)));
        self.ui
            .set_clip_end_label(SharedString::from(format_clip_time(end)));
    }

    pub(super) fn clip_preview_selection(&self) -> Result<()> {
        let path = self.ui.get_clip_source_path();
        if path.is_empty() {
            self.set_status(SharedString::from(crate::i18n::tr("Choose an audio file", "Choisissez un fichier audio")));
            return Ok(());
        }
        let duration = self.ui.get_clip_duration_secs() as f64;
        if duration <= 0.0 {
            return Ok(());
        }
        let (start, end) = range_to_seconds(
            duration,
            self.ui.get_clip_range_start(),
            self.ui.get_clip_range_end(),
        );
        self.audio.lock().unwrap().play_file_segment(
            PathBuf::from(path.as_str()).as_path(),
            start,
            end,
        )?;
        self.set_status(SharedString::from(format!(
            "Lecture {start} → {end}",
            start = format_clip_time(start),
            end = format_clip_time(end)
        )));
        Ok(())
    }

    pub(super) fn clip_export(&self) -> Result<()> {
        let path = self.ui.get_clip_source_path();
        if path.is_empty() {
            self.set_status(SharedString::from(crate::i18n::tr("Choose an audio file", "Choisissez un fichier audio")));
            return Ok(());
        }
        let mut title = self.ui.get_clip_title().to_string();
        if title.trim().is_empty() {
            self.set_status(SharedString::from(crate::i18n::tr("Give the sound a name", "Donnez un nom au son")));
            return Ok(());
        }
        title = title.trim().to_string();
        let duration = self.ui.get_clip_duration_secs() as f64;
        let (start, end) = range_to_seconds(
            duration.max(0.1),
            self.ui.get_clip_range_start(),
            self.ui.get_clip_range_end(),
        );
        self.set_status(SharedString::from(crate::i18n::tr("Trimming…", "Découpe en cours…")));
        let (mut sound, _) = self.pipeline.import_file(
            PathBuf::from(path.as_str()).as_path(),
            &title,
            Some(start),
            Some(end),
            "clip_local",
        )?;
        sound.id = self.repo.insert_sound(&sound)?;
        self.refresh_library()?;
        self.close_utility_modal(UtilityModal::ClipEditor);
        self.set_status(SharedString::from(crate::i18n::tr(&format!("Added to the library: {title}"), &format!("Ajouté à la bibliothèque : {title}"))));
        Ok(())
    }

    pub(super) fn url_extract(&self) -> Result<()> {
        let path = self
            .url_preview_wav
            .lock()
            .map_err(|_| anyhow::anyhow!("verrou URL"))?
            .clone()
            .context("Chargez d'abord l'URL (bouton Charger)")?;
        let mut title = self.ui.get_url_title().to_string();
        if title.trim().is_empty() {
            self.set_status(SharedString::from(crate::i18n::tr("Give the sound a name", "Donnez un nom au son")));
            return Ok(());
        }
        title = title.trim().to_string();
        let duration = self.ui.get_url_duration_secs() as f64;
        if duration <= 0.0 {
            self.set_status(SharedString::from(crate::i18n::tr("Load the address first", "Chargez d'abord l'adresse")));
            return Ok(());
        }
        let (start, end) = range_to_seconds(
            duration,
            self.ui.get_url_range_start(),
            self.ui.get_url_range_end(),
        );
        self.set_status(SharedString::from(crate::i18n::tr("Trimming and importing…", "Découpe et import en cours…")));
        let (mut sound, _) = self.pipeline.import_file(
            path.as_path(),
            &title,
            Some(start),
            Some(end),
            "clip_url",
        )?;
        sound.id = self.repo.insert_sound(&sound)?;
        self.cleanup_url_preview();
        self.ui.set_url_duration_secs(0.0);
        self.refresh_library()?;
        self.close_utility_modal(UtilityModal::UrlClip);
        self.set_status(SharedString::from(crate::i18n::tr(&format!("Added to the library: {title}"), &format!("Ajouté à la bibliothèque : {title}"))));
        Ok(())
    }
}

pub(super) fn sync_url_range_labels_ui(ui: &AppWindow) {
    let duration = ui.get_url_duration_secs() as f64;
    let (start, end) = range_to_seconds(
        duration,
        ui.get_url_range_start(),
        ui.get_url_range_end(),
    );
    ui.set_url_start_label(SharedString::from(format_clip_time(start)));
    ui.set_url_end_label(SharedString::from(format_clip_time(end)));
}

pub(super) fn finish_url_load(
    ui: &AppWindow,
    url_preview: &Arc<Mutex<Option<PathBuf>>>,
    info: UrlProbeInfo,
    path: PathBuf,
    analyzed: ClipSourceInfo,
) {
    if let Ok(mut guard) = url_preview.lock() {
        *guard = Some(path);
    }
    let duration = info.duration_secs.max(0.0);
    let effective_duration = analyzed.duration_secs.max(duration).max(0.1);
    ui.set_url_duration_secs(effective_duration as f32);
    ui.set_url_waveform(ModelRc::new(VecModel::from(analyzed.peaks)));
    ui.set_url_range_start(0.0);
    let end_ratio = (5.0f64 / effective_duration).min(1.0) as f32;
    ui.set_url_range_end(end_ratio.max(0.05));
    sync_url_range_labels_ui(ui);

    if ui.get_url_title().trim().is_empty() {
        if let Some(title) = info.title.filter(|t| !t.trim().is_empty()) {
            ui.set_url_title(title.into());
        }
    }
    ui.set_url_status_msg("".into());
}

