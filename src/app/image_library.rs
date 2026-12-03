//! Bibliothèque d'images des touches.

#[allow(unused_imports)]
use super::*;

impl Application {
    pub(super) fn open_image_library(&self) {
        self.ui.set_show_image_library(true);
        self.ui.set_image_library_selected(-1);
        self.ui.set_image_library_thumb(slint::Image::default());
        let _ = self.refresh_image_library();
        if *self.image_library_pick_mode.borrow() {
            self.ui.set_show_slot_editor(true);
        }
    }

    pub(super) fn refresh_image_library(&self) -> Result<()> {
        let files = list_slot_images(&self.paths)?;
        *self.image_library_files.borrow_mut() = files.clone();
        let titles: Vec<SharedString> = files
            .iter()
            .map(|f| SharedString::from(image_library_label(f)))
            .collect();
        self.ui
            .set_image_library_titles(ModelRc::new(VecModel::from(titles)));
        Ok(())
    }

    pub(super) fn selected_image_library_file(&self) -> Option<String> {
        let idx = self.ui.get_image_library_selected();
        if idx < 0 {
            return None;
        }
        self.image_library_files
            .borrow()
            .get(idx as usize)
            .cloned()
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
        let _name = import_slot_image_from_file(&self.paths, &path)?;
        self.refresh_image_library()?;
        self.set_status(SharedString::from("Image ajoutée à la bibliothèque"));
        Ok(())
    }

    /// Télécharge l'image en arrière-plan (la fenêtre ne se fige pas pendant le téléchargement).
    pub(super) fn image_library_add_url(self: &Rc<Self>, url: &str) -> Result<()> {
        let custom_name = self.ui.get_image_library_name().trim().to_string();
        let paths = self.paths.clone();
        let url = url.to_string();
        self.set_status(SharedString::from(crate::i18n::tr("Downloading the image…", "Téléchargement de l'image…")));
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
                    app.set_status(SharedString::from(crate::i18n::tr(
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
            self.set_status(SharedString::from(format!(
                "Image utilisée par {n} bouton(s) — suppression annulée"
            )));
            return Ok(());
        }
        if self
            .slot_editor_custom_image
            .borrow()
            .as_deref()
            == Some(filename.as_str())
        {
            *self.slot_editor_custom_image.borrow_mut() = None;
            self.sync_slot_editor_photo_preview();
        }
        delete_slot_image_file(&self.paths, &filename);
        self.refresh_image_library()?;
        self.ui.set_image_library_thumb(slint::Image::default());
        self.set_status(SharedString::from("Image supprimée"));
        Ok(())
    }

    pub(super) fn image_library_preview_thumb(&self) -> Result<()> {
        let Some(filename) = self.selected_image_library_file() else {
            return Ok(());
        };
        let img = load_slot_photo(&self.paths, &filename).unwrap_or_default();
        self.ui.set_image_library_thumb(img);
        Ok(())
    }

    pub(super) fn image_library_choose(&self) -> Result<()> {
        if !*self.image_library_pick_mode.borrow() {
            return Ok(());
        }
        let Some(filename) = self.selected_image_library_file() else {
            self.set_status(SharedString::from("Selectionnez une image dans la liste"));
            return Ok(());
        };
        *self.slot_editor_custom_image.borrow_mut() = Some(filename);
        self.ui.set_slot_editor_appearance("image".into());
        self.sync_slot_editor_photo_preview();
        self.ui.set_show_image_library(false);
        *self.image_library_pick_mode.borrow_mut() = false;
        self.ui.set_image_library_pick_mode(false);
        // Garder l'editeur de touche ouvert
        self.ui.set_show_slot_editor(true);
        self.set_status(SharedString::from(
            "Image choisie — verifiez l apercu puis cliquez Sauver",
        ));
        Ok(())
    }
}
