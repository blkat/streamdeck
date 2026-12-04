//! Panneau Réglages : chargement, enregistrement, sorties audio, interpréteurs de scripts.

#[allow(unused_imports)]
use super::*;

impl Application {
    /// Enregistre et applique tous les réglages du panneau. Appelé à chaque modification
    /// (enregistrement automatique, pas de bouton Sauver).
    pub(super) fn apply_settings(&self) -> Result<()> {
        let policy = self.ui.get_settings_policy().to_string();
        let max_ch: u32 = self
            .ui
            .get_settings_max_channels()
            .parse()
            .unwrap_or(3);
        let cap_s: u64 = self
            .ui
            .get_settings_capture_max_s()
            .parse()
            .unwrap_or(60);

        self.repo.set_setting("audio_policy", &policy)?;
        self.repo.set_setting("max_channels", &max_ch.to_string())?;
        // Valeur LUFS saisie à la main : on n'enregistre que si elle est valide (frappe en cours).
        if let Ok(lufs) = self.ui.get_settings_lufs().trim().replace(',', ".").parse::<f32>() {
            if (-40.0..=-5.0).contains(&lufs) {
                self.repo.set_setting("normalize_target_lufs", &lufs.to_string())?;
                self.pipeline.set_target_lufs(lufs);
            }
        }
        self.repo
            .set_setting("capture_max_duration_ms", &(cap_s * 1000).to_string())?;
        let always_on_top = self.ui.get_settings_always_on_top();
        self.repo
            .set_setting("always_on_top", if always_on_top { "1" } else { "0" })?;
        let grid_shortcuts = self.ui.get_settings_grid_shortcuts_enabled();
        self.repo.set_setting(
            "grid_shortcuts_enabled",
            if grid_shortcuts { "1" } else { "0" },
        )?;
        *self.grid_shortcuts_enabled.borrow_mut() = grid_shortcuts;
        let show_letters = self.ui.get_settings_show_shortcut_labels();
        self.repo
            .set_setting("show_shortcut_labels", if show_letters { "1" } else { "0" })?;
        self.ui.set_show_shortcut_labels(show_letters && grid_shortcuts);
        let lang = crate::i18n::Lang::from_setting(&self.ui.get_settings_language());
        let lang_changed = lang != crate::i18n::current();
        self.repo.set_setting("ui_language", lang.as_setting())?;
        self.apply_always_on_top(always_on_top);
        self.save_shell_path_settings()?;
        self.save_obs_settings()?;
        self.apply_remote_settings()?;

        let pol = crate::db::AudioPolicy::from_setting(&policy);
        self.audio.lock().unwrap().set_policy(pol, max_ch);
        self.save_output_device_setting()?;
        self.save_second_output_setting()?;
        self.apply_grid_settings()?;
        // Raccourcis globaux : enregistrés puis réappliqués (combinaison ou activation changée).
        self.repo.set_setting(
            "global_hotkeys_enabled",
            if self.ui.get_settings_global_hotkeys() { "1" } else { "0" },
        )?;
        self.repo.set_setting(
            "global_hotkeys_modifiers",
            crate::global_hotkeys::Modifiers::from_setting(&self.ui.get_settings_global_modifiers()).as_setting(),
        )?;
        self.refresh_global_hotkeys();

        if lang_changed {
            // Langue appliquée tout de suite : textes de l'interface + libellés construits en Rust.
            crate::i18n::apply_slint(lang);
            self.populate_output_devices_ui();
            self.refresh_grid()?;
        }
        Ok(())
    }

    pub(super) fn populate_settings_ui(&self) {
        let policy = self
            .repo
            .get_setting("audio_policy")
            .ok()
            .flatten()
            .unwrap_or_else(|| "stop_previous".into());
        let max_ch = self
            .repo
            .get_setting("max_channels")
            .ok()
            .flatten()
            .unwrap_or_else(|| "3".into());
        let lufs = self
            .repo
            .get_setting("normalize_target_lufs")
            .ok()
            .flatten()
            .unwrap_or_else(|| "-16".into());
        let cap_max = self
            .repo
            .capture_max_duration_ms()
            .unwrap_or(60_000)
            / 1000;
        self.ui.set_settings_policy(policy.into());
        self.ui
            .set_settings_max_channels(SharedString::from(max_ch));
        self.ui.set_settings_lufs(SharedString::from(lufs));
        self.ui
            .set_settings_capture_max_s(SharedString::from(cap_max.to_string()));
        self.ui
            .set_settings_always_on_top(self.always_on_top_enabled());
        self.populate_output_devices_ui();
        self.load_grid_shortcuts_setting();
        self.load_shell_path_settings_ui();
        self.refresh_backup_ui();
        self.load_obs_settings_ui();
        self.sync_remote_ui();
        let lang = self
            .repo
            .get_setting("ui_language")
            .ok()
            .flatten()
            .unwrap_or_else(|| "en".into());
        self.ui
            .set_settings_language(SharedString::from(crate::i18n::Lang::from_setting(&lang).as_setting()));
    }

    pub(super) fn load_settings_ui(self: &Rc<Self>) {
        self.populate_settings_ui();
        self.ui.set_settings_section("general".into());
        self.open_utility_modal(UtilityModal::Settings);
        self.refresh_ytdlp_version();
    }

    /// Lit la version de yt-dlp en arrière-plan (affichée dans Réglages → Avancé).
    pub(super) fn refresh_ytdlp_version(self: &Rc<Self>) {
        let base = self.paths.base.clone();
        self.run_in_background(
            move || {
                let exe = crate::external_tools::resolve_yt_dlp(&base).context("yt-dlp absent")?;
                let mut cmd = std::process::Command::new(exe);
                cmd.arg("--version");
                crate::external_tools::configure_subprocess(&mut cmd);
                let out = cmd.output()?;
                Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
            },
            |app, res| {
                app.ui
                    .set_settings_ytdlp_version(res.unwrap_or_default().into());
            },
        );
    }

    /// Met yt-dlp à jour en arrière-plan (YouTube change souvent sa protection).
    pub(super) fn update_ytdlp(self: &Rc<Self>) {
        self.ui.set_settings_ytdlp_updating(true);
        let base = self.paths.base.clone();
        self.run_in_background(
            move || crate::pipeline::update_yt_dlp(&base),
            |app, res| {
                app.ui.set_settings_ytdlp_updating(false);
                match res {
                    Ok(v) => {
                        app.ui.set_settings_ytdlp_version(v.clone().into());
                        app.set_status(SharedString::from(crate::i18n::tr(
                            &format!("yt-dlp is up to date (version {v})"),
                            &format!("yt-dlp est à jour (version {v})"),
                        )));
                    }
                    Err(e) => app.show_error(format!("{e:#}")),
                }
            },
        );
    }

    /// Liste des sorties de diffusion (index 0 = défaut système) + sélection mémorisée.
    pub(super) fn populate_output_devices_ui(&self) {
        let saved = self
            .repo
            .get_setting("output_device")
            .ok()
            .flatten()
            .unwrap_or_default();
        let devices = crate::audio::engine::list_output_devices();
        let mut items: Vec<SharedString> = vec![SharedString::from(crate::i18n::tr(
            "System default",
            "Défaut du système",
        ))];
        items.extend(devices.iter().map(|d| SharedString::from(d.as_str())));
        let mut index = 0;
        if !saved.trim().is_empty() {
            index = match devices.iter().position(|d| d == &saved) {
                Some(i) => i as i32 + 1,
                None => {
                    items.push(SharedString::from(format!(
                        "{saved} ({})",
                        crate::i18n::tr("not connected", "non connecté")
                    )));
                    items.len() as i32 - 1
                }
            };
        }
        // Deuxième sortie : « Aucune » en premier, puis les mêmes sorties.
        let second_saved = self.repo.get_setting("second_output_device").ok().flatten().unwrap_or_default();
        let mut second_items: Vec<SharedString> =
            vec![SharedString::from(crate::i18n::tr("None", "Aucune"))];
        second_items.extend(devices.iter().map(|d| SharedString::from(d.as_str())));
        let second_index = devices
            .iter()
            .position(|d| !second_saved.is_empty() && d == &second_saved)
            .map(|i| i as i32 + 1)
            .unwrap_or(0);
        self.ui
            .set_settings_second_outputs(ModelRc::new(VecModel::from(second_items)));
        self.ui.set_settings_second_output_index(second_index);
        self.ui.set_settings_second_volume(self.second_output_volume());
        *self.output_device_choices.borrow_mut() = devices;
        self.ui
            .set_settings_output_devices(ModelRc::new(VecModel::from(items)));
        self.ui.set_settings_output_device_index(index);
    }

    pub(super) fn second_output_volume(&self) -> f32 {
        self.repo
            .get_setting("second_output_volume")
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0)
    }

    /// Ouvre (ou ferme) la deuxième sortie selon les réglages enregistrés.
    pub(super) fn apply_second_output(&self) {
        let main = self.repo.get_setting("output_device").ok().flatten().unwrap_or_default();
        let second = self.repo.get_setting("second_output_device").ok().flatten().unwrap_or_default();
        let warning = self
            .audio
            .lock()
            .ok()
            .and_then(|mut a| a.set_second_output(&second, &main, self.second_output_volume()));
        if let Some(w) = warning {
            self.show_error(crate::i18n::tr(
                &format!("Second output: {w}"),
                &format!("Deuxième sortie : {w}"),
            ));
        }
    }

    /// Enregistre le choix de la deuxième sortie et son volume ; rouvre la sortie si elle a changé.
    pub(super) fn save_second_output_setting(&self) -> Result<()> {
        let index = self.ui.get_settings_second_output_index();
        let choices = self.output_device_choices.borrow().clone();
        let name = if index <= 0 {
            String::new()
        } else {
            choices.get(index as usize - 1).cloned().unwrap_or_default()
        };
        let vol = self.ui.get_settings_second_volume().clamp(0.0, 1.0);
        if (vol - self.second_output_volume()).abs() > 0.001 {
            self.repo.set_setting("second_output_volume", &vol.to_string())?;
            if let Ok(mut a) = self.audio.lock() {
                a.set_second_volume(vol);
            }
        }
        let current = self.repo.get_setting("second_output_device")?.unwrap_or_default();
        if current != name {
            self.repo.set_setting("second_output_device", &name)?;
            self.apply_second_output();
        }
        Ok(())
    }

    /// Applique la sortie choisie dans les réglages si elle a changé.
    pub(super) fn save_output_device_setting(&self) -> Result<()> {
        let index = self.ui.get_settings_output_device_index();
        let choices = self.output_device_choices.borrow().clone();
        let name = if index <= 0 {
            String::new()
        } else {
            match choices.get(index as usize - 1) {
                Some(n) => n.clone(),
                None => return Ok(()), // entrée « non connecté » : inchangé
            }
        };
        let current = self.repo.get_setting("output_device")?.unwrap_or_default();
        if current == name {
            return Ok(());
        }
        self.repo.set_setting("output_device", &name)?;
        let warning = self
            .audio
            .lock()
            .map_err(|_| anyhow::anyhow!(crate::i18n::tr("audio engine locked", "moteur audio verrouillé")))?
            .set_output_device(&name)?;
        if let Some(w) = warning {
            self.show_error(crate::i18n::tr(
                &format!("Audio output: {w}"),
                &format!("Sortie audio : {w}"),
            ));
        }
        // La deuxième sortie est ignorée si elle devient identique à la principale.
        self.apply_second_output();
        Ok(())
    }

    pub(super) fn shell_paths_from_settings(&self) -> crate::script::ShellPaths {
        crate::script::ShellPaths {
            powershell: self.repo.get_setting("shell_path_powershell").ok().flatten(),
            cmd: self.repo.get_setting("shell_path_cmd").ok().flatten(),
            bash: self.repo.get_setting("shell_path_bash").ok().flatten(),
            python: self.repo.get_setting("shell_path_python").ok().flatten(),
        }
    }

    pub(super) fn load_shell_path_settings_ui(&self) {
        self.ui.set_settings_shell_powershell(
            self.repo
                .get_setting("shell_path_powershell")
                .ok()
                .flatten()
                .unwrap_or_default()
                .into(),
        );
        self.ui.set_settings_shell_cmd(
            self.repo
                .get_setting("shell_path_cmd")
                .ok()
                .flatten()
                .unwrap_or_default()
                .into(),
        );
        self.ui.set_settings_shell_bash(
            self.repo
                .get_setting("shell_path_bash")
                .ok()
                .flatten()
                .unwrap_or_default()
                .into(),
        );
        self.ui.set_settings_shell_python(
            self.repo
                .get_setting("shell_path_python")
                .ok()
                .flatten()
                .unwrap_or_default()
                .into(),
        );
    }

    pub(super) fn save_shell_path_settings(&self) -> Result<()> {
        self.repo.set_setting(
            "shell_path_powershell",
            &self.ui.get_settings_shell_powershell().to_string(),
        )?;
        self.repo
            .set_setting("shell_path_cmd", &self.ui.get_settings_shell_cmd().to_string())?;
        self.repo
            .set_setting("shell_path_bash", &self.ui.get_settings_shell_bash().to_string())?;
        self.repo.set_setting(
            "shell_path_python",
            &self.ui.get_settings_shell_python().to_string(),
        )?;
        Ok(())
    }
}
