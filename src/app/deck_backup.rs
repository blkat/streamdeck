//! Réglages → Sauvegarde : export / import du deck (.sdeck) et dossier des données.

use std::path::PathBuf;
use std::rc::Rc;

use anyhow::Result;
use slint::SharedString;

use super::Application;
use crate::backup::{self, Deck, ImportMode};

/// Fichier lu, en attente du choix « ajouter » / « remplacer ».
pub struct PendingImport {
    deck: Deck,
    extract_dir: PathBuf,
}

impl Application {
    pub(super) fn refresh_backup_ui(&self) {
        let mut dir = self.paths.data.display().to_string();
        if self.paths.is_portable() {
            dir.push_str(&crate::i18n::tr(" (next to the app)", " (à côté de l'app)"));
        }
        self.ui.set_settings_data_dir(dir.into());
    }

    fn pick_export_file(&self, suggested: &str) -> Option<PathBuf> {
        let date = chrono::Local::now().format("%Y-%m-%d");
        let name: String = suggested
            .chars()
            .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
            .collect();
        let path = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Export the deck", "Exporter le deck"))
            .set_file_name(format!("{name} {date}.{}", backup::EXTENSION))
            .add_filter("Streamdeck", &[backup::EXTENSION])
            .save_file()?;
        Some(if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(backup::EXTENSION)) {
            path
        } else {
            path.with_extension(backup::EXTENSION)
        })
    }

    /// `profile` : un seul profil (et ses sons) ; `None` : tout le deck et toute la bibliothèque.
    pub(super) fn export_deck(self: &Rc<Self>, profile: Option<i64>) {
        let (ids, suggested) = match profile {
            Some(id) => {
                let name = self.repo.get_page(id).map(|p| p.name).unwrap_or_default();
                (vec![id], name)
            }
            None => (
                self.repo.list_root_pages().unwrap_or_default().iter().map(|p| p.id).collect(),
                "Streamdeck".to_string(),
            ),
        };
        let Some(dest) = self.pick_export_file(&suggested) else { return };
        let deck = match backup::build_deck(&self.repo, &ids, profile.is_none()) {
            Ok(d) => d,
            Err(e) => return self.show_error(format!("{e:#}")),
        };
        let (sounds, images) = (self.paths.sounds.clone(), self.paths.images.clone());
        self.ui.set_settings_backup_busy(true);
        let shown = dest.display().to_string();
        self.run_in_background(
            move || backup::write_archive(&deck, &sounds, &images, &dest),
            move |app, res| {
                app.ui.set_settings_backup_busy(false);
                match res {
                    Ok(0) => app.set_status(SharedString::from(crate::i18n::tr(
                        &format!("Deck exported: {shown}"),
                        &format!("Deck exporté : {shown}"),
                    ))),
                    Ok(n) => app.show_error(crate::i18n::tr(
                        &format!("Deck exported, but {n} file(s) were missing from the disk: {shown}"),
                        &format!("Deck exporté, mais {n} fichier(s) manquaient sur le disque : {shown}"),
                    )),
                    Err(e) => app.show_error(format!("{e:#}")),
                }
            },
        );
    }

    /// Choisit un fichier .sdeck, le lit en arrière-plan puis affiche son contenu et les choix.
    pub(super) fn pick_import_file(self: &Rc<Self>) {
        let Some(file) = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Import a deck", "Importer un deck"))
            .add_filter("Streamdeck", &[backup::EXTENSION])
            .pick_file()
        else {
            return;
        };
        self.cancel_import();
        let extract_dir = self.paths.temp.join(format!("import-{}", uuid::Uuid::new_v4()));
        let dir = extract_dir.clone();
        let file_name = file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        self.ui.set_settings_backup_busy(true);
        self.run_in_background(
            move || backup::read_archive(&file, &dir),
            move |app, res| {
                app.ui.set_settings_backup_busy(false);
                match res {
                    Ok(deck) => {
                        let names: Vec<&str> = deck.profiles.iter().map(|p| p.name.as_str()).collect();
                        let summary = crate::i18n::tr(
                            &format!(
                                "« {file_name} »: {} profile(s) ({}), {} key(s), {} sound(s).",
                                deck.profiles.len(),
                                names.join(", "),
                                deck.key_count(),
                                deck.sounds.len()
                            ),
                            &format!(
                                "« {file_name} » : {} profil(s) ({}), {} touche(s), {} son(s).",
                                deck.profiles.len(),
                                names.join(", "),
                                deck.key_count(),
                                deck.sounds.len()
                            ),
                        );
                        app.ui.set_settings_import_confirm_replace(false);
                        app.ui.set_settings_import_summary(summary.into());
                        *app.pending_import.borrow_mut() = Some(PendingImport { deck, extract_dir });
                    }
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&extract_dir);
                        app.show_error(format!("{e:#}"));
                    }
                }
            },
        );
    }

    pub(super) fn cancel_import(&self) {
        if let Some(p) = self.pending_import.borrow_mut().take() {
            let _ = std::fs::remove_dir_all(&p.extract_dir);
        }
        self.ui.set_settings_import_summary(SharedString::new());
        self.ui.set_settings_import_confirm_replace(false);
    }

    pub(super) fn confirm_import(&self, mode: ImportMode) -> Result<()> {
        let Some(pending) = self.pending_import.borrow_mut().take() else {
            return Ok(());
        };
        self.ui.set_settings_import_summary(SharedString::new());
        // Copie de la base avant d'y toucher : on peut toujours revenir en arrière.
        let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
        let backups = self.paths.data.join("backups");
        std::fs::create_dir_all(&backups)?;
        self.repo
            .backup_to(&backups.join(format!("soundboard-avant-import-{stamp}.db")))?;

        let result = backup::apply_import(&self.repo, &self.paths, &pending.deck, &pending.extract_dir, mode);
        let _ = std::fs::remove_dir_all(&pending.extract_dir);
        let report = result?;

        if mode == ImportMode::Replace {
            // La langue fait partie des réglages repris.
            let lang = crate::i18n::Lang::from_setting(
                &self.repo.get_setting("ui_language")?.unwrap_or_else(|| "en".into()),
            );
            if lang != crate::i18n::current() {
                crate::i18n::apply_slint(lang);
            }
            if let Ok(lufs) = self
                .repo
                .get_setting("normalize_target_lufs")?
                .unwrap_or_default()
                .parse::<f32>()
            {
                self.pipeline.set_target_lufs(lufs);
            }
        }
        if let Some(first) = report.first_profile {
            self.switch_profile(first)?;
        }
        self.refresh_profiles_ui();
        self.populate_settings_ui();
        self.refresh_library()?;
        let msg = crate::i18n::tr(
            &format!("{} profile(s) imported, {} new sound(s).", report.profiles, report.sounds_added),
            &format!("{} profil(s) importé(s), {} nouveau(x) son(s).", report.profiles, report.sounds_added),
        );
        if report.missing_files > 0 {
            self.show_error(crate::i18n::tr(
                &format!("{msg} {} file(s) were missing from the export.", report.missing_files),
                &format!("{msg} {} fichier(s) manquaient dans l'export.", report.missing_files),
            ));
        } else {
            self.set_status(SharedString::from(msg));
        }
        Ok(())
    }

    pub(super) fn open_data_dir(&self) {
        #[cfg(windows)]
        let _ = std::process::Command::new("explorer").arg(&self.paths.data).spawn();
    }
}
