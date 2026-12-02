//! Profils : plusieurs decks indépendants (Jeu, Stream, Réunion…).
//! Un profil = une page racine (sans parent) avec ses touches et ses sous-dossiers.
//! Les sons et images de la bibliothèque sont partagés entre profils.

use anyhow::Result;
use slint::{ModelRc, SharedString, VecModel};

use super::Application;
use crate::navigation::Navigation;

impl Application {
    /// Met à jour la liste des profils (réglages + sélecteur de la barre du haut).
    pub fn refresh_profiles_ui(&self) {
        let active = self.root_id.get();
        let pages = self.repo.list_root_pages().unwrap_or_default();
        let single = pages.len() <= 1;
        let items: Vec<crate::ProfileItem> = pages
            .iter()
            .map(|p| crate::ProfileItem {
                id: p.id as i32,
                // Un profil unique garde le nom « Accueil » traduit.
                name: if single {
                    crate::i18n::root_page_name().into()
                } else {
                    p.name.clone().into()
                },
                active: p.id == active,
            })
            .collect();
        self.ui.set_profiles(ModelRc::new(VecModel::from(items)));
        let name = pages
            .iter()
            .find(|p| p.id == active)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        self.ui.set_active_profile_name(SharedString::from(name));
    }

    pub fn switch_profile(&self, id: i64) -> Result<()> {
        if !self.repo.list_root_pages()?.iter().any(|p| p.id == id) {
            return Ok(());
        }
        let get = |k: &str| self.repo.get_setting(k).ok().flatten().unwrap_or_default();
        let before = (get("output_device"), get("second_output_device"));
        self.root_id.set(id);
        self.repo.set_profile_scope(Some(id));
        *self.nav.borrow_mut() = Navigation::new(id);
        self.repo.set_setting("active_profile", &id.to_string())?;
        self.ui.set_show_profile_menu(false);
        self.apply_profile_settings(before);
        self.refresh_profiles_ui();
        self.refresh_grid()?;
        let name = self.repo.get_page(id)?.name;
        self.set_status(SharedString::from(crate::i18n::tr(
            &format!("Profile: {name}"),
            &format!("Profil : {name}"),
        )));
        Ok(())
    }

    /// Applique les réglages du profil qui vient de devenir actif : grille, raccourcis,
    /// lecture, sorties audio, fenêtre. `before` = sorties (principale, deuxième) du profil
    /// précédent, pour ne rouvrir les périphériques que s'ils changent.
    fn apply_profile_settings(&self, before: (String, String)) {
        self.load_grid_layout();
        self.load_grid_shortcuts_setting();

        let policy = self.repo.audio_policy().unwrap_or(crate::db::AudioPolicy::StopPrevious);
        let max_ch: u32 = self
            .repo
            .get_setting("max_channels")
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(3);
        let vol = self.repo.global_volume().unwrap_or(0.7);
        let main = self.repo.get_setting("output_device").ok().flatten().unwrap_or_default();
        let second = self.repo.get_setting("second_output_device").ok().flatten().unwrap_or_default();
        if let Ok(mut audio) = self.audio.lock() {
            audio.set_policy(policy, max_ch);
            audio.set_global_volume(vol);
            if main != before.0 {
                match audio.set_output_device(&main) {
                    Ok(Some(w)) => self.show_error(crate::i18n::tr(
                        &format!("Audio output: {w}"),
                        &format!("Sortie audio : {w}"),
                    )),
                    Ok(None) => {}
                    Err(e) => self.show_error(format!("{e:#}")),
                }
            }
        }
        self.ui.set_global_volume(vol);
        *self.volume_before_mute.borrow_mut() = vol;
        if main != before.0 || second != before.1 {
            self.apply_second_output();
        } else if let Ok(mut audio) = self.audio.lock() {
            audio.set_second_volume(self.second_output_volume());
        }
        self.apply_always_on_top_setting();

        if self.ui.get_show_settings() {
            // Réglages ouverts (Réglages → Profils → Utiliser) : on montre ceux du nouveau profil.
            self.populate_settings_ui();
        } else if self.top_utility_modal().is_none() {
            self.apply_compact_window_size();
        }
    }

    /// Nouveau profil vide (« Profil 2 », « Profil 3 »…), qui devient actif.
    pub fn create_profile(&self) -> Result<()> {
        let pages = self.repo.list_root_pages()?;
        // Le premier profil s'appelait « Home » / « Accueil » : on lui donne un vrai nom
        // maintenant qu'il y en a plusieurs.
        if pages.len() == 1 {
            let first = &pages[0];
            if first.name == "Home" || first.name == "Accueil" {
                self.repo.update_page_name(
                    first.id,
                    &crate::i18n::tr("Main", "Principal"),
                )?;
            }
        }
        let mut n = pages.len() + 1;
        let base = crate::i18n::tr("Profile", "Profil");
        let mut name = format!("{base} {n}");
        while pages.iter().any(|p| p.name == name) {
            n += 1;
            name = format!("{base} {n}");
        }
        let id = self.repo.create_root_page(&name)?;
        // Le nouveau profil part des réglages du profil actuel ; on les change ensuite.
        self.repo.copy_profile_settings(self.root_id.get(), id)?;
        self.switch_profile(id)
    }

    pub fn rename_profile(&self, id: i64, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(());
        }
        self.repo.update_page_name(id, name)?;
        self.refresh_profiles_ui();
        self.refresh_grid()
    }

    /// Supprime un profil, ses touches et ses sous-dossiers (jamais le dernier).
    pub fn delete_profile(&self, id: i64) -> Result<()> {
        let pages = self.repo.list_root_pages()?;
        if pages.len() <= 1 {
            self.show_error(crate::i18n::tr(
                "You can't delete the only profile.",
                "Impossible de supprimer le seul profil.",
            ));
            return Ok(());
        }
        let name = pages.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
        self.repo.delete_page_tree(id)?;
        self.repo.delete_profile_settings(id)?;
        if self.root_id.get() == id {
            let next = self.repo.list_root_pages()?.first().map(|p| p.id);
            if let Some(next) = next {
                self.switch_profile(next)?;
            }
        }
        self.refresh_profiles_ui();
        self.refresh_grid()?;
        self.set_status(SharedString::from(crate::i18n::tr(
            &format!("Profile « {name} » deleted"),
            &format!("Profil « {name} » supprimé"),
        )));
        Ok(())
    }
}
