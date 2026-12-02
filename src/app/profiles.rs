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
        self.root_id.set(id);
        *self.nav.borrow_mut() = Navigation::new(id);
        self.repo.set_setting("active_profile", &id.to_string())?;
        self.ui.set_show_profile_menu(false);
        self.refresh_profiles_ui();
        self.refresh_grid()?;
        let name = self.repo.get_page(id)?.name;
        self.set_status(SharedString::from(crate::i18n::tr(
            &format!("Profile: {name}"),
            &format!("Profil : {name}"),
        )));
        Ok(())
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
