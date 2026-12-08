//! Éditeur de touche : préparation, enregistrement, couleur, icône, image.

#[allow(unused_imports)]
use super::*;

impl Application {
    pub(super) fn slot_editor_save(&self) -> Result<()> {
        let Some((row, col)) = *self.editing_slot.borrow() else {
            return Ok(());
        };
        let page_id = self.nav.borrow().current();
        let kind = SlotKind::from_name(self.ui.get_slot_editor_kind().as_str());
        let label = self.ui.get_slot_editor_label().to_string();
        let existing = self
            .repo
            .list_slots(page_id)?
            .into_iter()
            .find(|s| s.row == row && s.col == col);

        let sound_id = if kind == SlotKind::Sound || kind == SlotKind::Alarm {
            self.editor_sound_id()?
        } else {
            None
        };

        let child_page_id = if kind == SlotKind::Folder {
            let child_id = self.resolve_folder_child_id(page_id, &existing, &label)?;
            let page_name = folder_page_name(&label);
            self.repo.update_page_name(child_id, &page_name)?;
            Some(child_id)
        } else {
            None
        };

        let (script_command, script_shell) = if kind == SlotKind::Script {
            let cmd = self.ui.get_slot_editor_script().to_string();
            let shell = self.ui.get_slot_editor_script_shell().to_string();
            if cmd.trim().is_empty() {
                (None, None)
            } else {
                (
                    Some(cmd),
                    Some(if shell.trim().is_empty() {
                        default_script_shell().to_string()
                    } else {
                        shell
                    }),
                )
            }
        } else {
            (None, None)
        };

        let alarm_mode = if kind == SlotKind::Alarm {
            self.ui.get_slot_editor_alarm_mode().to_string()
        } else {
            "clock".to_string()
        };

        let (alarm_time, alarm_minutes, alarm_armed, alarm_armed_at_ms) = if kind == SlotKind::Alarm {
            if is_timer_mode(&alarm_mode) {
                let mins = self
                    .parse_editor_alarm_minutes()
                    .or_else(|| existing.as_ref().and_then(|s| s.alarm_minutes))
                    .unwrap_or(10);
                (
                    None,
                    Some(mins),
                    existing.as_ref().map(|s| s.alarm_armed).unwrap_or(false),
                    existing.as_ref().and_then(|s| s.alarm_armed_at_ms),
                )
            } else {
                let h = self.ui.get_slot_editor_alarm_hour_index();
                let m = self.ui.get_slot_editor_alarm_minute_index();
                let Some(at) = alarm_time_from_indices(h, m) else {
                    self.set_status(SharedString::from(crate::i18n::tr("Invalid time", "Heure invalide")));
                    return Ok(());
                };
                (Some(at), None, false, None)
            }
        } else {
            (None, None, false, None)
        };
        let alarm_status_msg = if kind == SlotKind::Alarm {
            if is_timer_mode(&alarm_mode) {
                format!(
                    "Minuteur {} min — clic touche en lecture pour activer",
                    alarm_minutes.unwrap_or(0)
                )
            } else {
                format!(
                    "Alarme enregistrée — sonnera à {}",
                    alarm_time.as_deref().unwrap_or("?")
                )
            }
        } else {
            String::new()
        };

        let appearance = self.ui.get_slot_editor_appearance().to_string();
        let (slot_appearance, image_path, color_hex) = if kind == SlotKind::Empty {
            (
                "color".to_string(),
                None,
                NEUTRAL_SLOT_COLOR.to_string(),
            )
        } else if is_image_appearance(&appearance) {
            let Some(name) = self.resolve_slot_image_filename(&existing) else {
                self.set_status(SharedString::from(
                    crate::i18n::tr("Image mode: a file, the library or a web address, then Save", "Mode image : un fichier, la bibliothèque ou une adresse web, puis Sauver"),
                ));
                return Ok(());
            };
            (
                "image".to_string(),
                Some(name),
                NEUTRAL_SLOT_COLOR.to_string(),
            )
        } else {
            let icon_id = self.ui.get_slot_editor_icon().to_string();
            let path = if icon_id.trim().is_empty() {
                None
            } else {
                Some(icon_id)
            };
            let hex = normalize_color_hex(self.ui.get_slot_editor_color().as_ref());
            ("color".to_string(), path, hex)
        };

        let slot = Slot {
            page_id,
            row,
            col,
            kind,
            label: if label.is_empty() {
                None
            } else {
                Some(label.clone())
            },
            image_path,
            slot_appearance,
            sound_id: if kind == SlotKind::Sound || kind == SlotKind::Alarm {
                sound_id
            } else {
                None
            },
            child_page_id,
            slot_volume: if kind == SlotKind::Sound {
                self.ui.get_slot_editor_volume().clamp(0.0, 1.5)
            } else {
                existing.as_ref().map(|s| s.slot_volume).unwrap_or(1.0)
            },
            color_hex: Some(color_hex),
            script_command,
            script_shell,
            alarm_time,
            alarm_mode,
            alarm_minutes,
            alarm_armed,
            alarm_armed_at_ms,
            shortcut_key: match self.editor_shortcut_key_for_save(row, col, existing.as_ref()) {
                Ok(key) => key,
                Err(conflict) => {
                    self.ui
                        .set_slot_editor_shortcut_error(conflict.message().into());
                    return Ok(());
                }
            },
            repeat_mode: if kind == SlotKind::Sound {
                crate::audio::RepeatMode::from_setting(Some(self.ui.get_slot_editor_repeat_mode().as_str()))
                    .as_setting()
                    .map(str::to_string)
            } else {
                None
            },
            loop_playback: kind == SlotKind::Sound && self.ui.get_slot_editor_loop(),
            fade_in_ms: if kind == SlotKind::Sound { self.ui.get_slot_editor_fade_in() } else { 0 },
            fade_out_ms: if kind == SlotKind::Sound { self.ui.get_slot_editor_fade_out() } else { 0 },
            app_target: if kind == SlotKind::App {
                let custom = self.ui.get_slot_editor_app_custom().trim().to_string();
                let picked = self.ui.get_slot_editor_app_target().trim().to_string();
                Some(if custom.is_empty() { picked } else { custom }).filter(|t| !t.is_empty())
            } else {
                None
            },
            app_focus: kind != SlotKind::App || self.ui.get_slot_editor_app_focus(),
            obs_action: (kind == SlotKind::Obs).then(|| self.ui.get_slot_editor_obs_action().to_string()),
            obs_target: (kind == SlotKind::Obs)
                .then(|| self.ui.get_slot_editor_obs_target().trim().to_string())
                .filter(|t| !t.is_empty()),
            obs_source: (kind == SlotKind::Obs && matches!(self.ui.get_slot_editor_obs_action().as_str(), "source" | "text"))
                .then(|| {
                    let v = self.ui.get_slot_editor_obs_source().to_string();
                    // Nom de source : sans espaces autour ; texte à afficher : tel quel.
                    if self.ui.get_slot_editor_obs_action() == "source" { v.trim().to_string() } else { v }
                })
                .filter(|t| !t.is_empty()),
            action: self.editor_action_for_save(kind),
            hide_label: !self.ui.get_slot_editor_show_label(),
        };
        self.repo.upsert_slot(&slot)?;
        self.close_slot_editor();
        self.refresh_grid()?;
        if kind == SlotKind::Folder {
            let name = folder_page_name(&label);
            self.set_status(SharedString::from(format!(
                "Dossier « {name} » — en Lecture, cliquez la touche pour ouvrir"
            )));
        } else if kind == SlotKind::Alarm {
            self.set_status(SharedString::from(alarm_status_msg));
        } else {
            self.set_status(SharedString::from(crate::i18n::tr("Key saved", "Touche enregistrée")));
        }
        Ok(())
    }

    pub(super) fn resolve_folder_child_id(
        &self,
        page_id: i64,
        existing: &Option<Slot>,
        label: &str,
    ) -> Result<i64> {
        if let Some(s) = existing {
            if let Some(cid) = s.child_page_id {
                return Ok(cid);
            }
        }
        let name = folder_page_name(label);
        self.repo.create_child_page(page_id, &name)
    }

    pub(super) fn create_folder_page(&self) -> Result<()> {
        let _ = self.slot_editor_save();
        Ok(())
    }

    pub(super) fn editing_slot_sound_id(&self) -> Option<i64> {
        let (row, col) = (*self.editing_slot.borrow())?;
        let page_id = self.nav.borrow().current();
        self.repo
            .list_slots(page_id)
            .ok()?
            .into_iter()
            .find(|s| s.row == row && s.col == col)
            .and_then(|s| s.sound_id)
    }

    pub(super) fn resolve_slot_image_filename(&self, existing: &Option<Slot>) -> Option<String> {
        let file = self
            .slot_editor_custom_image
            .borrow()
            .clone()
            .or_else(|| existing.as_ref().and_then(|s| s.image_path.clone()));
        file.filter(|f| {
            let t = f.trim();
            !t.is_empty() && !is_catalog_icon_id(t) && self.paths.image_file(t).is_file()
        })
    }

    pub(super) fn clear_invalid_editor_image_inheritance(&self) {
        let mut guard = self.slot_editor_custom_image.borrow_mut();
        if let Some(ref name) = *guard {
            if is_catalog_icon_id(name) || !self.paths.image_file(name).is_file() {
                *guard = None;
            }
            return;
        }
        let Some((row, col)) = *self.editing_slot.borrow() else {
            return;
        };
        let page_id = self.nav.borrow().current();
        let Ok(slots) = self.repo.list_slots(page_id) else {
            return;
        };
        let Some(s) = slots.iter().find(|s| s.row == row && s.col == col) else {
            return;
        };
        if !is_image_appearance(&s.slot_appearance) {
            return;
        }
        if let Some(ref p) = s.image_path {
            if !is_catalog_icon_id(p) && self.paths.image_file(p).is_file() {
                *guard = Some(p.clone());
            }
        }
    }

    /// L'éditeur a une taille fixe (contenu qui défile) : la fenêtre ne saute plus selon le type.
    /// Ouvre l'éditeur à droite de la grille : la fenêtre s'élargit, la grille reste visible
    /// (un clic sur une autre touche la charge dans l'éditeur).
    pub(super) fn open_slot_editor(&self) {
        self.window_size_before_overlay.borrow_mut().take();
        self.ui.set_library_query("".into());
        self.report(self.refresh_library());
        self.ui.set_show_slot_editor(true);
        self.apply_compact_window_size();
    }

    pub(super) fn close_slot_editor_if_open(&self) {
        if self.ui.get_show_slot_editor() {
            self.close_slot_editor();
        }
    }

    pub(super) fn close_slot_editor(&self) {
        self.ui.set_show_slot_editor(false);
        *self.editing_slot.borrow_mut() = None;
        self.ui.set_slot_editor_row(-1);
        self.ui.set_slot_editor_col(-1);
        self.ui.set_show_image_library(false);
        self.ui.set_show_slot_color_picker(false);
        self.ui.set_show_slot_icon_picker(false);
        self.ui.set_show_library(false);
        *self.image_library_pick_mode.borrow_mut() = false;
        self.ui.set_image_library_pick_mode(false);
        *self.slot_editor_selected_sound_id.borrow_mut() = None;
        self.ui.set_slot_editor_sound_title("".into());
        self.modal_back_stack.borrow_mut().clear();
        *self.slot_editor_custom_image.borrow_mut() = None;
        self.restore_compact_window_after_overlay();
    }

    pub(super) fn init_slot_editor_lists(&self) {
        let hours: Vec<SharedString> = (0..24)
            .map(|h| format!("{h:02}").into())
            .collect();
        let minutes: Vec<SharedString> = (0..60)
            .map(|m| format!("{m:02}").into())
            .collect();
        self.ui.set_slot_editor_hour_options(ModelRc::new(VecModel::from(hours)));
        self.ui
            .set_slot_editor_minute_options(ModelRc::new(VecModel::from(minutes)));
    }

    pub(super) fn refresh_alarm_presets_ui(&self) -> Result<()> {
        let presets = self.repo.alarm_preset_minutes()?;
        self.ui
            .set_alarm_presets(ModelRc::new(VecModel::from(presets)));
        Ok(())
    }

    pub(super) fn sync_slot_editor_sound(&self, sound_id: Option<i64>) -> Result<()> {
        *self.slot_editor_selected_sound_id.borrow_mut() = sound_id;
        self.ui
            .set_slot_editor_sound_id(sound_id.map(|id| id as i32).unwrap_or(-1));
        if let Some(id) = sound_id {
            let sound = self.repo.get_sound(id)?;
            self.ui
                .set_slot_editor_sound_title(SharedString::from(sound.title.as_str()));
        } else {
            self.ui.set_slot_editor_sound_title("".into());
        }
        Ok(())
    }

    pub(super) fn prepare_slot_editor(&self, slot: Option<&Slot>) -> Result<()> {
        self.sync_slot_editor_color_preview();
        self.sync_slot_editor_icon_preview();
        self.sync_slot_editor_photo_preview();
        self.sync_slot_editor_sound(slot.and_then(|s| s.sound_id))?;
        self.prepare_keys_editor(slot);
        self.ui.set_slot_editor_show_label(!slot.map(|s| s.hide_label).unwrap_or(false));
        self.ui.set_slot_editor_repeat_mode(SharedString::from(
            slot.and_then(|s| s.repeat_mode.as_deref()).unwrap_or("default"),
        ));
        self.ui.set_slot_editor_volume(slot.map(|s| s.slot_volume).unwrap_or(1.0));
        self.ui.set_slot_editor_loop(slot.map(|s| s.loop_playback).unwrap_or(false));
        self.ui.set_slot_editor_fade_in(slot.map(|s| s.fade_in_ms).unwrap_or(0));
        self.ui.set_slot_editor_fade_out(slot.map(|s| s.fade_out_ms).unwrap_or(0));
        // Application
        let target = slot.and_then(|s| s.app_target.clone()).unwrap_or_default();
        let app_name = if target.is_empty() { String::new() } else { slot.and_then(|s| s.label.clone()).unwrap_or_else(|| crate::apps::display_name(&target)) };
        self.ui.set_slot_editor_app_custom(if target.starts_with(crate::apps::APPS_FOLDER_PREFIX) { String::new() } else { target.clone() }.into());
        self.ui.set_slot_editor_app_target(target.into());
        self.ui.set_slot_editor_app_name(app_name.clone().into());
        self.ui.set_slot_editor_app_name_before(app_name.into());
        self.ui.set_slot_editor_app_focus(slot.map(|s| s.app_focus).unwrap_or(true));
        // OBS
        self.ui.set_slot_editor_obs_action(slot.and_then(|s| s.obs_action.clone()).unwrap_or_else(|| "scene".into()).into());
        self.ui.set_slot_editor_obs_target(slot.and_then(|s| s.obs_target.clone()).unwrap_or_default().into());
        self.ui.set_slot_editor_obs_source(slot.and_then(|s| s.obs_source.clone()).unwrap_or_default().into());
        if let (Some(s), Some(app)) = (slot, self.rc()) {
            match s.kind {
                SlotKind::App => app.load_installed_apps(),
                SlotKind::Obs => app.obs_refresh(),
                _ => {}
            }
        }
        if let Some(s) = slot {
            if s.kind == SlotKind::Alarm {
                let mode = if is_timer_mode(&s.alarm_mode) {
                    "timer"
                } else {
                    "clock"
                };
                self.ui.set_slot_editor_alarm_mode(mode.into());
                if is_timer_mode(&s.alarm_mode) {
                    let mins = s.alarm_minutes.unwrap_or(10);
                    self.ui.set_slot_editor_alarm_minutes(mins);
                    self.ui
                        .set_slot_editor_alarm_minutes_text(mins.to_string().into());
                } else {
                    let hm = s.alarm_time.as_deref().unwrap_or("12:00");
                    let (h, m) = indices_from_alarm_time(hm);
                    self.ui.set_slot_editor_alarm_hour_index(h);
                    self.ui.set_slot_editor_alarm_minute_index(m);
                }
            }
        }
        Ok(())
    }

    pub(super) fn sync_slot_editor_color_preview(&self) {
        let hex = self.ui.get_slot_editor_color().to_string();
        let brush = parse_hex(&hex)
            .or_else(|| parse_hex(DEFAULT_SLOT_COLOR))
            .unwrap_or_else(|| parse_hex(DEFAULT_SLOT_COLOR).unwrap());
        self.ui.set_slot_editor_color_brush(brush);
    }

    /// Ouvre le sélecteur de couleur sur la couleur actuelle de la touche (transparence comprise).
    pub(super) fn open_slot_color_picker(&self) {
        let hex = self.ui.get_slot_editor_color().to_string();
        let (r, g, b, a) = crate::color::hex_to_rgba(&hex).unwrap_or((0x5b, 0x4b, 0xb7, 255));
        self.set_color_picker_rgba(r, g, b, a);
        self.ui.set_color_picker_hex(crate::color::rgba_to_hex(r, g, b, a).into());
        self.ui.set_show_slot_color_picker(true);
    }

    pub(super) fn set_color_picker_rgba(&self, r: u8, g: u8, b: u8, a: u8) {
        let (h, s, v) = crate::color::rgb_to_hsv(r, g, b);
        // Un gris n'a pas de teinte propre : on garde celle déjà choisie.
        if s > 0.0 {
            self.ui.set_color_picker_hue(h);
        }
        self.ui.set_color_picker_sat(s);
        self.ui.set_color_picker_val(v);
        self.ui.set_color_picker_alpha(a as f32 / 255.0);
        self.sync_color_picker_preview(false);
    }

    /// Recalcule l'aperçu depuis teinte / saturation / valeur / transparence.
    /// `update_hex` : réécrire le code hex (pas pendant que l'utilisateur le tape).
    pub(super) fn sync_color_picker_preview(&self, update_hex: bool) {
        let (h, s, v) = (
            self.ui.get_color_picker_hue(),
            self.ui.get_color_picker_sat(),
            self.ui.get_color_picker_val(),
        );
        let a = (self.ui.get_color_picker_alpha().clamp(0.0, 1.0) * 255.0).round() as u8;
        let (r, g, b) = crate::color::hsv_to_rgb(h, s, v);
        let (hr, hg, hb) = crate::color::hsv_to_rgb(h, 1.0, 1.0);
        self.ui.set_color_picker_hue_color(brush_from_rgb(hr, hg, hb));
        self.ui.set_slot_color_picker_preview(slint::Brush::from(
            slint::Color::from_argb_u8(a, r, g, b),
        ));
        if update_hex {
            self.ui
                .set_color_picker_hex(crate::color::rgba_to_hex(r, g, b, a).into());
        }
    }

    pub(super) fn color_picker_hex_entered(&self, text: &str) {
        if let Some((r, g, b, a)) = crate::color::hex_to_rgba(text) {
            self.set_color_picker_rgba(r, g, b, a);
        }
    }

    pub(super) fn apply_slot_color_from_picker(&self) {
        let (h, s, v) = (
            self.ui.get_color_picker_hue(),
            self.ui.get_color_picker_sat(),
            self.ui.get_color_picker_val(),
        );
        let a = (self.ui.get_color_picker_alpha().clamp(0.0, 1.0) * 255.0).round() as u8;
        let (r, g, b) = crate::color::hsv_to_rgb(h, s, v);
        self.ui
            .set_slot_editor_color(crate::color::rgba_to_hex(r, g, b, a).into());
        self.sync_slot_editor_color_preview();
        self.ui.set_show_slot_color_picker(false);
    }

    /// Catalogue d'icônes et palette de couleurs (chargés une fois au démarrage).
    pub(super) fn init_pickers(&self) {
        let icons: Vec<crate::IconItem> = crate::icons::ICON_IDS
            .iter()
            .map(|id| crate::IconItem {
                id: (*id).into(),
                icon: load_icon(&self.paths.data, id).unwrap_or_default(),
            })
            .collect();
        self.ui.set_icon_catalog(ModelRc::new(VecModel::from(icons)));
        let swatches: Vec<crate::Swatch> = crate::color::PALETTE
            .iter()
            .map(|h| crate::Swatch {
                hex: (*h).into(),
                color: parse_hex(h).unwrap_or_default(),
            })
            .collect();
        self.ui.set_color_palette(ModelRc::new(VecModel::from(swatches)));
    }

    pub(super) fn sync_slot_editor_icon_preview(&self) {
        let id = self.ui.get_slot_editor_icon().to_string();
        let img = if id.trim().is_empty() {
            slint::Image::default()
        } else {
            load_icon(&self.paths.data, &id).unwrap_or_default()
        };
        self.ui.set_slot_editor_icon_preview(img);
    }

    pub(super) fn sync_slot_editor_photo_preview(&self) {
        let img = self
            .slot_editor_custom_image
            .borrow()
            .as_ref()
            .and_then(|f| load_slot_photo(&self.paths, f))
            .unwrap_or_default();
        self.ui.set_slot_editor_photo_preview(img);
    }

    pub(super) fn import_slot_image_from_dialog(&self) -> Result<()> {
        let file = rfd::FileDialog::new()
            .set_title(crate::i18n::rfd_slot_image())
            .add_filter(
                "Images",
                &["png", "jpg", "jpeg", "gif", "webp", "bmp", "PNG", "JPG", "GIF"],
            )
            .pick_file();
        let Some(path) = file else {
            return Ok(());
        };
        let name = import_slot_image_from_file(&self.paths, &path)?;
        *self.slot_editor_custom_image.borrow_mut() = Some(name);
        self.ui.set_slot_editor_appearance("image".into());
        self.sync_slot_editor_photo_preview();
        self.set_status(SharedString::from(
            crate::i18n::tr("Image imported: click Save to put it on the key", "Image importée : cliquez Sauver pour la poser sur la touche"),
        ));
        Ok(())
    }

    pub(super) fn import_slot_image_from_url_field(self: &Rc<Self>, url: &str) -> Result<()> {
        let paths = self.paths.clone();
        let url = url.to_string();
        self.set_status(SharedString::from(crate::i18n::tr("Downloading the image…", "Téléchargement de l'image…")));
        self.run_in_background(
            move || import_slot_image_from_url(&paths, &url, None),
            |app, res| match res {
                Ok(name) => {
                    // L'éditeur a pu être fermé pendant le téléchargement.
                    if !app.ui.get_show_slot_editor() {
                        return;
                    }
                    *app.slot_editor_custom_image.borrow_mut() = Some(name);
                    app.ui.set_slot_editor_appearance("image".into());
                    app.ui.set_slot_editor_image_url("".into());
                    app.sync_slot_editor_photo_preview();
                    app.set_status(SharedString::from(crate::i18n::tr(
                        "Image downloaded — click Save to apply it to the key",
                        "Image téléchargée — cliquez Sauver pour l'appliquer à la touche",
                    )));
                }
                Err(e) => app.show_error(format!("{e:#}")),
            },
        );
        Ok(())
    }

    pub(super) fn clear_slot_editor_custom_image(&self) {
        *self.slot_editor_custom_image.borrow_mut() = None;
        self.ui.set_slot_editor_image_url("".into());
        self.sync_slot_editor_photo_preview();
        self.set_status(SharedString::from(crate::i18n::tr("Image removed (Save to confirm)", "Image retirée (Sauver pour confirmer)")));
    }

    pub(super) fn editor_sound_id(&self) -> Result<Option<i64>> {
        Ok(*self.slot_editor_selected_sound_id.borrow())
    }

    pub(super) fn preview_editor_sound(&self) -> Result<()> {
        let Some(sid) = self.editor_sound_id()? else {
            self.set_status(SharedString::from(
                crate::i18n::tr("Choose a sound from the library", "Choisissez un son dans la bibliothèque"),
            ));
            return Ok(());
        };
        let sound = self.repo.get_sound(sid)?;
        self.play_sound(&sound, 1.0, &sound.title)
    }

    pub(super) fn parse_editor_alarm_minutes(&self) -> Option<i32> {
        let text = self.ui.get_slot_editor_alarm_minutes_text().to_string();
        if let Ok(v) = text.trim().parse::<i32>() {
            if v > 0 && v <= 24 * 60 {
                return Some(v);
            }
        }
        let m = self.ui.get_slot_editor_alarm_minutes();
        if m > 0 { Some(m) } else { None }
    }

    pub(super) fn browse_script_file(&self) -> Result<()> {
        let file = rfd::FileDialog::new()
            .set_title(crate::i18n::rfd_pick_script())
            .add_filter(
                "Scripts",
                &[
                    "ps1", "bat", "cmd", "sh", "py", "pyw", "exe", "PS1", "BAT", "CMD", "SH",
                    "PY",
                ],
            )
            .pick_file();
        let Some(path) = file else {
            return Ok(());
        };
        self.ui
            .set_slot_editor_script(path.display().to_string().into());
        let shell = crate::script::infer_shell_from_path(&path);
        self.ui
            .set_slot_editor_script_shell(SharedString::from(shell.as_str()));
        Ok(())
    }
}
