//! Bibliothèque d'images des touches : grille de miniatures, ajout, suppression, choix.

#[allow(unused_imports)]
use super::*;
use crate::i18n::tr;

impl Application {
    pub(super) fn open_image_library(&self) {
        self.ui.set_show_image_library(true);
        let _ = self.refresh_image_library();
        // En mode choix : l'image déjà posée sur la touche est présélectionnée.
        let current = if *self.image_library_pick_mode.borrow() {
            self.slot_editor_custom_image.borrow().clone()
        } else {
            None
        };
        self.select_image_library_file(current.as_deref());
        if *self.image_library_pick_mode.borrow() {
            self.ui.set_show_slot_editor(true);
        }
    }

    /// Recharge la grille (miniatures et nombre de touches qui utilisent chaque image).
    pub(super) fn refresh_image_library(&self) -> Result<()> {
        let selected = self.selected_image_library_file();
        let files = list_slot_images(&self.paths)?;
        let items: Vec<crate::ImageItem> = files
            .iter()
            .map(|f| crate::ImageItem {
                file: f.as_str().into(),
                name: image_library_label(f).into(),
                thumb: load_slot_photo(&self.paths, f).unwrap_or_default(),
                used: self.repo.count_slots_using_image_file(f).unwrap_or(0) as i32,
            })
            .collect();
        *self.image_library_files.borrow_mut() = files;
        self.ui.set_image_library_items(ModelRc::new(VecModel::from(items)));
        self.select_image_library_file(selected.as_deref());
        Ok(())
    }

    fn select_image_library_file(&self, file: Option<&str>) {
        let index = file
            .and_then(|f| self.image_library_files.borrow().iter().position(|x| x == f))
            .map_or(-1, |i| i as i32);
        self.ui.set_image_library_selected(index);
    }

    fn selected_image_library_file(&self) -> Option<String> {
        let idx = self.ui.get_image_library_selected();
        if idx < 0 {
            return None;
        }
        self.image_library_files.borrow().get(idx as usize).cloned()
    }

    pub(super) fn image_library_add_file(&self) -> Result<()> {
        let file = rfd::FileDialog::new()
            .set_title(crate::i18n::rfd_add_image())
            .add_filter(
                "Images",
                &["png", "jpg", "jpeg", "gif", "webp", "bmp", "PNG", "JPG", "GIF"],
            )
            .pick_file();
        let Some(path) = file else {
            return Ok(());
        };
        let name = import_slot_image_from_file(&self.paths, &path)?;
        self.refresh_image_library()?;
        self.select_image_library_file(Some(&name));
        self.set_status(SharedString::from(tr(
            &format!("Image added: {}", image_library_label(&name)),
            &format!("Image ajoutée : {}", image_library_label(&name)),
        )));
        Ok(())
    }

    /// Télécharge l'image en arrière-plan (la fenêtre ne se fige pas pendant le téléchargement).
    pub(super) fn image_library_add_url(self: &Rc<Self>, url: &str) -> Result<()> {
        let url = url.trim().to_string();
        if url.is_empty() {
            return Ok(());
        }
        let custom_name = self.ui.get_image_library_name().trim().to_string();
        let paths = self.paths.clone();
        self.set_status(SharedString::from(tr("Downloading the image…", "Téléchargement de l'image…")));
        self.run_in_background(
            move || {
                import_slot_image_from_url(
                    &paths,
                    &url,
                    if custom_name.is_empty() { None } else { Some(custom_name.as_str()) },
                )
            },
            |app, res| match res {
                Ok(name) => {
                    app.ui.set_image_library_url("".into());
                    app.ui.set_image_library_name("".into());
                    app.report(app.refresh_image_library());
                    app.select_image_library_file(Some(&name));
                    app.set_status(SharedString::from(tr(
                        &format!("Image added: {}", image_library_label(&name)),
                        &format!("Image ajoutée : {}", image_library_label(&name)),
                    )));
                }
                Err(e) => app.show_error(format!("{e:#}")),
            },
        );
        Ok(())
    }

    pub(super) fn image_library_delete(&self) -> Result<()> {
        let Some(filename) = self.selected_image_library_file() else {
            return Ok(());
        };
        let n = self.repo.count_slots_using_image_file(&filename)?;
        if n > 0 {
            self.set_status(SharedString::from(tr(
                &format!("Image used by {n} key(s): not deleted"),
                &format!("Image utilisée par {n} touche(s) : suppression annulée"),
            )));
            return Ok(());
        }
        if self.slot_editor_custom_image.borrow().as_deref() == Some(filename.as_str()) {
            *self.slot_editor_custom_image.borrow_mut() = None;
            self.sync_slot_editor_photo_preview();
        }
        delete_slot_image_file(&self.paths, &filename);
        self.ui.set_image_library_selected(-1);
        self.refresh_image_library()?;
        self.set_status(SharedString::from(tr("Image deleted", "Image supprimée")));
        Ok(())
    }

    pub(super) fn image_library_choose(&self) -> Result<()> {
        if !*self.image_library_pick_mode.borrow() {
            return Ok(());
        }
        let Some(filename) = self.selected_image_library_file() else {
            self.set_status(SharedString::from(tr("Click an image first", "Cliquez d'abord sur une image")));
            return Ok(());
        };
        *self.slot_editor_custom_image.borrow_mut() = Some(filename);
        self.ui.set_slot_editor_appearance("image".into());
        self.sync_slot_editor_photo_preview();
        self.ui.set_show_image_library(false);
        *self.image_library_pick_mode.borrow_mut() = false;
        self.ui.set_image_library_pick_mode(false);
        // L'éditeur de touche reste ouvert : l'image sera enregistrée avec « Sauver ».
        self.ui.set_show_slot_editor(true);
        Ok(())
    }
}
