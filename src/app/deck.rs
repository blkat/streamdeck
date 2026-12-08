//! Clic sur une touche, navigation entre les pages, lecture des sons.

#[allow(unused_imports)]
use super::*;

impl Application {
    pub(super) fn handle_slot_click(&self, row: i32, col: i32) -> Result<()> {
        if is_home_slot(row, col) {
            self.close_slot_editor_if_open();
            self.nav.borrow_mut().home(self.root_id.get());
            self.refresh_grid()?;
            return Ok(());
        }
        if !self.nav.borrow().is_at_root() && is_back_slot(row, col) {
            self.close_slot_editor_if_open();
            self.nav.borrow_mut().pop();
            self.refresh_grid()?;
            return Ok(());
        }

        if *self.edit_mode.borrow() {
            *self.editing_slot.borrow_mut() = Some((row, col));
            self.ui.set_slot_editor_row(row);
            self.ui.set_slot_editor_col(col);
            let slots = self.repo.list_slots(self.nav.borrow().current())?;
            let slot = slots.iter().find(|s| s.row == row && s.col == col);
            self.ui.set_slot_editor_label(
                slot.and_then(|s| s.label.clone())
                    .unwrap_or_default()
                    .into(),
            );
            self.ui.set_slot_editor_kind(
                slot.map(|s| s.kind.as_str().to_string())
                    .unwrap_or_else(|| "empty".into())
                    .into(),
            );
            let kind_str = slot
                .map(|s| s.kind.as_str())
                .unwrap_or("empty");
            self.ui.set_slot_editor_color(
                hex_for_slot_editor(slot, kind_str).into(),
            );
            self.ui.set_slot_editor_script(
                slot.and_then(|s| s.script_command.clone())
                    .unwrap_or_default()
                    .into(),
            );
            self.ui.set_slot_editor_script_shell(
                slot.and_then(|s| s.script_shell.clone())
                    .unwrap_or_else(|| default_script_shell().to_string())
                    .into(),
            );
            *self.slot_editor_custom_image.borrow_mut() = None;
            if let Some(s) = slot {
                if s.kind == SlotKind::Empty {
                    self.ui.set_slot_editor_appearance("color".into());
                    self.ui.set_slot_editor_color(NEUTRAL_SLOT_COLOR.into());
                    self.ui.set_slot_editor_icon("".into());
                } else if is_image_appearance(&s.slot_appearance) {
                    self.ui.set_slot_editor_appearance("image".into());
                    *self.slot_editor_custom_image.borrow_mut() = s
                        .image_path
                        .clone()
                        .filter(|p| {
                            !is_catalog_icon_id(p) && self.paths.image_file(p).is_file()
                        });
                } else {
                    self.ui.set_slot_editor_appearance("color".into());
                    let icon = s
                        .image_path
                        .clone()
                        .filter(|i| !i.trim().is_empty())
                        // Ancien identifiant d'icône → nouvel identifiant (sélection visible dans le choix).
                        .map(|i| crate::icons::canonical_icon_id(&i).map(str::to_string).unwrap_or(i))
                        .unwrap_or_else(|| DEFAULT_SLOT_ICON.to_string());
                    self.ui.set_slot_editor_icon(icon.into());
                }
            } else {
                self.ui.set_slot_editor_appearance("color".into());
                self.ui.set_slot_editor_color(NEUTRAL_SLOT_COLOR.into());
                self.ui.set_slot_editor_icon("".into());
            }
            self.ui.set_slot_editor_image_url("".into());
            let _ = self.prepare_slot_editor(slot);
            self.sync_slot_editor_shortcut_ui(row, col, slot);
            self.open_slot_editor();
            return Ok(());
        }

        let slots = self.repo.list_slots(self.nav.borrow().current())?;
        let Some(slot) = slots.iter().find(|s| s.row == row && s.col == col) else {
            return Ok(());
        };
        if let (SlotKind::Folder, Some(child)) = (slot.kind, slot.child_page_id) {
            self.nav.borrow_mut().push(child);
            return self.refresh_grid();
        }
        self.activate_slot(slot)
    }

    /// Action d'une touche, hors ouverture d'un dossier (fenêtre, raccourci clavier ou téléphone).
    pub(super) fn activate_slot(&self, slot: &Slot) -> Result<()> {
        match slot.kind {
            SlotKind::Folder => {
                if slot.child_page_id.is_none() {
                    self.set_status(SharedString::from(
                        crate::i18n::tr("Folder without a page: in Edit mode, choose Folder, give it a name, then Save", "Dossier sans page : en mode Édition, choisissez Dossier, donnez un nom, puis Sauver"),
                    ));
                }
            }
            SlotKind::Sound => {
                if let Some(sid) = slot.sound_id {
                    let sound = self.repo.get_sound(sid)?;
                    let title = slot
                        .label
                        .clone()
                        .filter(|l| !l.trim().is_empty())
                        .unwrap_or_else(|| sound.title.clone());
                    let key = format!("{}:{}:{}", slot.page_id, slot.row, slot.col);
                    let repeat = crate::audio::RepeatMode::from_setting(slot.repeat_mode.as_deref());
                    let opts = crate::audio::PlayOptions {
                        looping: slot.loop_playback,
                        fade_in_ms: slot.fade_in_ms.max(0) as u32,
                        fade_out_ms: slot.fade_out_ms.max(0) as u32,
                    };
                    self.play_sound_for_key(&sound, slot.slot_volume, &title, Some(&key), repeat, opts)?;
                }
            }
            SlotKind::Alarm => {
                self.toggle_alarm_armed(slot)?;
            }
            SlotKind::Script => {
                if let Some(ref cmd) = slot.script_command {
                    let paths = self.shell_paths_from_settings();
                    match crate::script::run_slot_script(
                        cmd,
                        slot.script_shell.as_deref(),
                        &paths,
                    ) {
                        Ok(()) => {
                            let name = slot.label.as_deref().unwrap_or("Script");
                            self.set_status(SharedString::from(crate::i18n::tr(&format!("Started: {name}"), &format!("Lancé : {name}"))));
                        }
                        Err(e) => {
                            self.show_error(crate::i18n::tr(&format!("Script: {e:#}"), &format!("Script : {e:#}")));
                        }
                    }
                } else {
                    self.set_status(SharedString::from(
                        crate::i18n::tr("No script: in Edit mode, choose Script", "Aucun script : en mode Édition, choisissez Script"),
                    ));
                }
            }
            SlotKind::App => {
                if let Some(app) = self.rc() {
                    app.run_app_slot(slot);
                }
            }
            SlotKind::Obs => {
                if let Some(app) = self.rc() {
                    app.run_obs_slot(slot);
                }
            }
            SlotKind::Keys => self.run_keys_slot(slot),
            SlotKind::Text => self.run_text_slot(slot),
            SlotKind::Overlay => self.run_overlay_slot(slot),
            SlotKind::Multi => {
                if let Some(app) = self.rc() {
                    app.run_multi_slot(slot);
                }
            }
            SlotKind::Empty => {}
        }
        Ok(())
    }

    pub(super) fn handle_volume(&self, v: f32) -> Result<()> {
        self.repo.set_setting("global_volume", &v.to_string())?;
        self.audio().set_global_volume(v);
        Ok(())
    }

    pub(super) fn toggle_edit(&self) {
        // Le bandeau de la barre du haut explique le mode : pas de message en plus.
        let on = !*self.edit_mode.borrow();
        *self.edit_mode.borrow_mut() = on;
        self.ui.set_edit_mode(on);
        if !on {
            self.close_slot_editor_if_open();
        }
    }

    /// Glisser-déposer en mode édition : déplace la touche (échange avec la case d'arrivée).
    pub(super) fn move_slot(&self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        let at_root = self.nav.borrow().is_at_root();
        let reserved = |(r, c): (i32, i32)| crate::navigation::is_reserved_slot(r, c, at_root);
        if reserved(from) || reserved(to) {
            self.set_status(SharedString::from(crate::i18n::tr(
                "Home and Back keys stay in place (Settings → Grid & shortcuts to hide them).",
                "Les touches Accueil et Retour restent en place (Réglages → Grille et raccourcis pour les masquer).",
            )));
            return Ok(());
        }
        // La touche en cours de modification a pu changer de place : l'éditeur se referme.
        self.close_slot_editor_if_open();
        let page_id = self.nav.borrow().current();
        self.repo.swap_slots(page_id, from, to)?;
        self.refresh_grid()
    }

    pub(super) fn nav_back(&self) -> Result<()> {
        self.close_slot_editor_if_open();
        self.nav.borrow_mut().pop();
        self.refresh_grid()
    }

    /// Remonte jusqu'à l'élément `index` du fil d'Ariane (0 = accueil).
    pub(super) fn nav_to(&self, index: i32) -> Result<()> {
        if index < 0 {
            return Ok(());
        }
        self.close_slot_editor_if_open();
        self.nav.borrow_mut().truncate(index as usize + 1);
        self.refresh_grid()
    }

    /// Joue un son et affiche son nom + progression dans la barre de lecture.
    pub(super) fn play_sound(&self, sound: &crate::db::Sound, slot_volume: f32, title: &str) -> Result<()> {
        self.play_sound_for_key(sound, slot_volume, title, None, crate::audio::RepeatMode::Default, crate::audio::PlayOptions::default())
    }

    /// Joue le son d'une touche ; `key` identifie la touche pour son comportement au rappui
    /// (recommencer, superposer ou arrêter).
    pub(super) fn play_sound_for_key(
        &self,
        sound: &crate::db::Sound,
        slot_volume: f32,
        title: &str,
        key: Option<&str>,
        repeat: crate::audio::RepeatMode,
        opts: crate::audio::PlayOptions,
    ) -> Result<()> {
        let outcome = self.audio().play_key(
            &sound.file_path,
            sound.volume_linear,
            sound.loudness_gain_db,
            slot_volume,
            key,
            repeat,
            opts,
        )?;
        let total = match outcome {
            crate::audio::PlayOutcome::Started(total) => total,
            crate::audio::PlayOutcome::Stopped => {
                // Mode « Arrêter » : la barre de lecture se vide si plus rien ne joue.
                if !self.audio().is_playing() {
                    self.playback_timer.stop();
                    self.ui.set_now_playing(SharedString::new());
                    self.ui.set_playback_progress(0.0);
                }
                return Ok(());
            }
        };
        let total = total.or_else(|| {
            sound
                .duration_ms
                .filter(|ms| *ms > 0)
                .map(|ms| Duration::from_millis(ms as u64))
        });
        self.ui.set_now_playing(SharedString::from(title));
        self.ui.set_playback_progress(0.0);

        let weak_ui = self.ui.as_weak();
        let audio = self.audio.clone();
        let weak_timer = Rc::downgrade(&self.playback_timer);
        self.playback_timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            let (playing, pos) = match audio.lock() {
                Ok(e) => (e.is_playing(), e.last_position()),
                Err(_) => (false, None),
            };
            if !playing {
                ui.set_now_playing(SharedString::new());
                ui.set_playback_progress(0.0);
                if let Some(t) = weak_timer.upgrade() {
                    t.stop();
                }
                return;
            }
            if let (Some(pos), Some(total)) = (pos, total) {
                if total.as_secs_f32() > 0.0 {
                    ui.set_playback_progress((pos.as_secs_f32() / total.as_secs_f32()).min(1.0));
                }
            }
        });
        Ok(())
    }

    pub(super) fn stop_audio(&self) {
        self.audio().stop_all();
        self.playback_timer.stop();
        self.ui.set_now_playing(SharedString::new());
        self.ui.set_playback_progress(0.0);
    }

    /// Coupe le son (volume 0) ou rétablit le volume d'avant.
    pub(super) fn toggle_mute(&self) -> Result<()> {
        let current = self.ui.get_global_volume();
        let next = if current > 0.001 {
            *self.volume_before_mute.borrow_mut() = current;
            0.0
        } else {
            let prev = *self.volume_before_mute.borrow();
            if prev > 0.001 { prev } else { 0.7 }
        };
        self.ui.set_global_volume(next);
        self.handle_volume(next)
    }
}
