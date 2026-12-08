//! Déposer des fichiers audio depuis l'Explorateur sur la fenêtre du deck.
//!
//! - Sur une touche vide ou une touche Son : le fichier est importé (normalisé) puis
//!   associé à la touche.
//! - Plusieurs fichiers d'un coup : le premier va sur la touche visée, les suivants sur
//!   les touches vides qui suivent.
//! - Ailleurs (ou sur un dossier, un script…) : le son est seulement ajouté à la bibliothèque.
//! - Un raccourci, un programme, un document ou un dossier devient une touche Application.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use slint::{ComponentHandle, SharedString};

use super::Application;
use crate::db::{Slot, SlotKind};

const AUDIO_EXTS: &[&str] = &["wav", "mp3", "ogg", "flac", "m4a", "aac", "opus", "wma"];

/// Cases déjà promises à un fichier en cours d'import (dépôt de plusieurs fichiers).
#[derive(Default)]
pub struct DropState {
    pub(super) pending: HashSet<(i64, i32, i32)>,
}

impl Application {
    pub fn handle_dropped_file(self: &Rc<Self>, path: PathBuf) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !AUDIO_EXTS.contains(&ext.as_str()) {
            // Raccourci, programme, document ou dossier : une touche Application qui l'ouvre.
            self.handle_dropped_app(path);
            return;
        }
        let page_id = self.nav.borrow().current();
        let target = self.drop_target_cell(page_id, SlotKind::Sound);
        if let Some((r, c)) = target {
            self.drop_state.borrow_mut().pending.insert((page_id, r, c));
        }

        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Son".into());
        let pipeline = crate::pipeline::SoundPipeline::new(self.paths.clone(), self.pipeline.target_lufs());
        self.set_status(SharedString::from(crate::i18n::tr(
            &format!("Importing « {title} »…"),
            &format!("Import de « {title} »…"),
        )));
        let title_bg = title.clone();
        self.run_in_background(
            move || pipeline.import_file(&path, &title_bg, None, None, "import"),
            move |app, result| {
                if let Some((r, c)) = target {
                    app.drop_state.borrow_mut().pending.remove(&(page_id, r, c));
                }
                let assigned = result.and_then(|(mut sound, _)| {
                    sound.id = app.repo.insert_sound(&sound)?;
                    let Some((r, c)) = target else { return Ok(None) };
                    app.assign_sound_to_cell(page_id, r, c, sound.id, &title)
                });
                match assigned {
                    Ok(cell) => {
                        app.report(app.refresh_library());
                        app.report(app.refresh_grid());
                        let msg = match cell {
                            Some(_) => crate::i18n::tr(
                                &format!("« {title} » added to the key"),
                                &format!("« {title} » ajouté sur la touche"),
                            ),
                            None => crate::i18n::tr(
                                &format!("« {title} » added to the library"),
                                &format!("« {title} » ajouté à la bibliothèque"),
                            ),
                        };
                        app.set_status(SharedString::from(msg));
                    }
                    Err(e) => app.show_error(crate::i18n::tr(
                        &format!("Couldn't import « {title} »: {e:#}"),
                        &format!("Import de « {title} » impossible : {e:#}"),
                    )),
                }
            },
        );
    }

    /// Case visée par le dépôt : celle sous le pointeur si elle peut recevoir un son,
    /// sinon (déjà promise à un autre fichier du même dépôt) la prochaine case libre.
    pub(super) fn drop_target_cell(&self, page_id: i64, replaces: SlotKind) -> Option<(i32, i32)> {
        // Pas de dépôt sur la grille quand un panneau la recouvre.
        if self.ui.get_show_slot_editor() || self.top_utility_modal().is_some() {
            return None;
        }
        let (x, y) = self.cursor_in_window()?;
        let index = self.ui.invoke_grid_cell_at(x, y);
        if index < 0 {
            return None;
        }
        let grid = crate::navigation::grid();
        let at_root = self.nav.borrow().is_at_root();
        let slots = self.repo.list_slots(page_id).unwrap_or_default();
        let pending = &self.drop_state.borrow().pending;
        let free = |r: i32, c: i32, sound_ok: bool| {
            if crate::navigation::is_reserved_slot(r, c, at_root) || pending.contains(&(page_id, r, c)) {
                return false;
            }
            match slots.iter().find(|s| s.row == r && s.col == c) {
                None => true,
                Some(s) => s.kind == SlotKind::Empty || (sound_ok && s.kind == replaces),
            }
        };
        let (r0, c0) = (index / grid.cols, index % grid.cols);
        // La case visée accepte aussi une touche Son (on remplace son son).
        if free(r0, c0, true) {
            return Some((r0, c0));
        }
        // Sinon : prochaine case vide (dépôt de plusieurs fichiers).
        (index..grid.rows * grid.cols)
            .map(|i| (i / grid.cols, i % grid.cols))
            .find(|&(r, c)| free(r, c, false))
    }

    /// Associe le son à la case : crée une touche Son (ou change le son d'une touche Son).
    fn assign_sound_to_cell(
        &self,
        page_id: i64,
        row: i32,
        col: i32,
        sound_id: i64,
        title: &str,
    ) -> anyhow::Result<Option<(i32, i32)>> {
        let existing = self
            .repo
            .list_slots(page_id)?
            .into_iter()
            .find(|s| s.row == row && s.col == col);
        let slot = match existing {
            Some(mut s) if s.kind == SlotKind::Sound => {
                s.sound_id = Some(sound_id);
                s
            }
            Some(s) if s.kind != SlotKind::Empty => return Ok(None),
            other => Slot {
                page_id,
                row,
                col,
                kind: SlotKind::Sound,
                label: Some(title.to_string()),
                image_path: None,
                slot_appearance: "color".into(),
                sound_id: Some(sound_id),
                child_page_id: None,
                slot_volume: 1.0,
                color_hex: None,
                script_command: None,
                script_shell: None,
                alarm_time: None,
                alarm_mode: "clock".into(),
                alarm_minutes: None,
                alarm_armed: false,
                alarm_armed_at_ms: None,
                shortcut_key: other.and_then(|s| s.shortcut_key),
                repeat_mode: None,
                loop_playback: false,
                fade_in_ms: 0,
                fade_out_ms: 0,
                app_target: None,
                app_focus: true,
                obs_action: None,
                obs_target: None,
                obs_source: None,
                action: None,
                hide_label: false,
            },
        };
        self.repo.upsert_slot(&slot)?;
        Ok(Some((row, col)))
    }

    /// Position du pointeur dans la fenêtre, en pixels logiques (Windows).
    #[cfg(windows)]
    fn cursor_in_window(&self) -> Option<(f32, f32)> {
        use slint::winit_030::WinitWindowAccessor;
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut p = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut p) } == 0 {
            return None;
        }
        let window = self.ui.window();
        let origin = window
            .with_winit_window(|w| w.inner_position().ok())
            .flatten()?;
        let scale = window.scale_factor();
        Some(((p.x - origin.x) as f32 / scale, (p.y - origin.y) as f32 / scale))
    }

    #[cfg(not(windows))]
    fn cursor_in_window(&self) -> Option<(f32, f32)> {
        None
    }
}
