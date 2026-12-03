//! Bibliothèque de sons : ajout, suppression, écoute, découpe.

#[allow(unused_imports)]
use super::*;

impl Application {
    /// Liste des sons affichée (bibliothèque et éditeur de touche), filtrée par la recherche.
    pub(super) fn refresh_library(&self) -> Result<()> {
        let query = self.ui.get_library_query().trim().to_lowercase();
        let items: Vec<crate::LibraryItem> = self
            .repo
            .list_sounds()?
            .into_iter()
            .filter(|s| query.is_empty() || s.title.to_lowercase().contains(&query))
            .map(|s| crate::LibraryItem {
                id: s.id as i32,
                title: s.title.into(),
                duration: s
                    .duration_ms
                    .filter(|ms| *ms > 0)
                    .map(|ms| format_mm_ss(ms as u64))
                    .unwrap_or_default()
                    .into(),
            })
            .collect();
        self.ui
            .set_library_items(ModelRc::new(VecModel::from(items)));
        Ok(())
    }

    pub(super) fn library_add_file(&self) -> Result<()> {
        let file = rfd::FileDialog::new()
            .set_title(crate::i18n::rfd_add_sound())
            .add_filter(
                crate::i18n::rfd_audio_files(),
                &["wav", "WAV", "mp3", "MP3", "ogg", "flac", "m4a", "aac"],
            )
            .pick_file();
        let Some(path) = file else { return Ok(()) };
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Son".into());
        let (mut sound, _) = self
            .pipeline
            .import_file(&path, &title, None, None, "import")?;
        sound.id = self.repo.insert_sound(&sound)?;
        // Import depuis l'éditeur de touche : le nouveau son est choisi directement.
        if self.ui.get_show_slot_editor() {
            self.ui.set_library_query("".into());
            self.sync_slot_editor_sound(Some(sound.id))?;
        }
        self.refresh_library()?;
        self.set_status(SharedString::from(crate::i18n::tr(
            &format!("Added: {}", sound.title),
            &format!("Ajouté : {}", sound.title),
        )));
        Ok(())
    }

    pub(super) fn library_delete(&self, id: i64) -> Result<()> {
        let sound = self.repo.get_sound(id)?;
        let n = self.repo.count_slots_using_sound(sound.id)?;
        if n > 0 {
            self.show_error(crate::i18n::tr(
                &format!("« {} » is used by {n} key(s): change those keys first.", sound.title),
                &format!("« {} » est utilisé par {n} touche(s) : modifiez-les d'abord.", sound.title),
            ));
            return Ok(());
        }
        self.repo.delete_sound(sound.id)?;
        let path = self.paths.sounds.join(&sound.file_path);
        let _ = std::fs::remove_file(path);
        self.refresh_library()?;
        self.set_status(SharedString::from(crate::i18n::tr(
            &format!("Deleted: {}", sound.title),
            &format!("Supprimé : {}", sound.title),
        )));
        Ok(())
    }

    pub(super) fn library_play(&self, id: i64) -> Result<()> {
        let sound = self.repo.get_sound(id)?;
        self.play_sound(&sound, 1.0, &sound.title)
    }

    /// Ouvre la découpe sur ce son ; l'extrait est enregistré comme un nouveau son.
    pub(super) fn library_trim(&self, id: i64) -> Result<()> {
        let sound = self.repo.get_sound(id)?;
        let path = self.paths.sounds.join(&sound.file_path);
        self.prepare_clip_editor();
        self.ui
            .set_clip_source_path(path.display().to_string().into());
        self.ui.set_clip_title(SharedString::from(crate::i18n::tr(
            &format!("{} (extract)", sound.title),
            &format!("{} (extrait)", sound.title),
        )));
        self.load_clip_source(&path)?;
        self.open_utility_modal(UtilityModal::ClipEditor);
        Ok(())
    }
}
