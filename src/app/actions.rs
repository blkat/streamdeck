//! Touches Application (ouvrir une appli, un fichier, un dossier, un site) et OBS.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::Result;
use slint::{ModelRc, SharedString, VecModel};

use super::Application;
use crate::apps::{self, InstalledApp};
use crate::db::{Slot, SlotKind};
use crate::obs::{self, ObsAction, ObsConfig};

/// Applis masquées à la main dans la liste.
const APPS_HIDDEN: &str = "apps_hidden";
/// Outils de Windows réaffichés à la main (masqués d'office sinon).
const APPS_SHOWN: &str = "apps_shown";

impl Application {
    // ------------------------------------------------------------ Application

    /// Charge (une fois) la liste des applis installées, puis l'affiche filtrée.
    pub(super) fn load_installed_apps(self: &Rc<Self>) {
        if !self.installed_apps.borrow().is_empty() {
            self.filter_apps(&self.ui.get_app_query());
            return;
        }
        self.ui.set_apps_loading(true);
        self.run_in_background(apps::list_installed_apps, |app, res| {
            app.ui.set_apps_loading(false);
            match res {
                Ok(list) => {
                    *app.installed_apps.borrow_mut() = list;
                    app.filter_apps(&app.ui.get_app_query());
                }
                Err(e) => app.show_error(format!("{e:#}")),
            }
        });
    }

    pub(super) fn filter_apps(&self, query: &str) {
        let q = fold(query.trim());
        let show_all = self.ui.get_apps_show_all();
        let (hidden, shown) = (self.app_list_setting(APPS_HIDDEN), self.app_list_setting(APPS_SHOWN));
        let is_hidden = |a: &InstalledApp| hidden.contains(&a.target) || (a.system && !shown.contains(&a.target));
        let apps = self.installed_apps.borrow();
        let hidden_count = apps.iter().filter(|a| is_hidden(a)).count();
        let items: Vec<crate::AppItem> = apps
            .iter()
            .filter(|a| show_all || !is_hidden(a))
            .filter(|a| q.is_empty() || fold(&a.name).contains(&q))
            .map(|a| crate::AppItem {
                name: a.name.clone().into(),
                target: a.target.clone().into(),
                hidden: is_hidden(a),
            })
            .collect();
        self.ui.set_apps_hidden_count(hidden_count as i32);
        self.ui.set_app_items(ModelRc::new(VecModel::from(items)));
    }

    /// Masque une appli de la liste, ou la réaffiche (y compris un outil de Windows).
    pub(super) fn app_set_hidden(&self, target: &str, hide: bool) {
        let mut hidden = self.app_list_setting(APPS_HIDDEN);
        let mut shown = self.app_list_setting(APPS_SHOWN);
        if hide {
            hidden.insert(target.to_string());
            shown.remove(target);
        } else {
            hidden.remove(target);
            shown.insert(target.to_string());
        }
        self.report(self.save_app_list_setting(APPS_HIDDEN, &hidden));
        self.report(self.save_app_list_setting(APPS_SHOWN, &shown));
        self.filter_apps(&self.ui.get_app_query());
    }

    /// Liste de cibles rangée dans un réglage (une par ligne). Commune à tous les profils.
    fn app_list_setting(&self, key: &str) -> HashSet<String> {
        self.repo
            .get_setting(key)
            .ok()
            .flatten()
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()
    }

    fn save_app_list_setting(&self, key: &str, set: &HashSet<String>) -> Result<()> {
        let mut v: Vec<&str> = set.iter().map(String::as_str).collect();
        v.sort_unstable();
        self.repo.set_setting(key, &v.join("\n"))
    }

    /// Une appli choisie dans la liste (ou un fichier) : nom et icône proposés sur la touche.
    pub(super) fn app_pick(self: &Rc<Self>, target: &str, name: &str) {
        self.ui.set_slot_editor_app_target(target.into());
        self.ui.set_slot_editor_app_name(name.into());
        if !target.starts_with(apps::APPS_FOLDER_PREFIX) {
            self.ui.set_slot_editor_app_custom(target.into());
        } else {
            self.ui.set_slot_editor_app_custom(SharedString::new());
        }
        let previous = self.ui.get_slot_editor_label().to_string();
        let previous_name = self.ui.get_slot_editor_app_name_before();
        if previous.trim().is_empty() || previous == previous_name.as_str() {
            self.ui.set_slot_editor_label(name.into());
        }
        self.ui.set_slot_editor_app_name_before(name.into());
        self.fetch_app_icon_for_editor(target.to_string());
    }

    /// Adresse ou chemin tapé à la main.
    pub(super) fn app_custom_entered(&self, text: &str) {
        let t = text.trim();
        self.ui.set_slot_editor_app_target(t.into());
        self.ui.set_slot_editor_app_name(apps::display_name(t).into());
    }

    pub(super) fn app_browse(self: &Rc<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Choose what the key opens", "Choisir ce que la touche ouvre"))
            .add_filter(crate::i18n::tr("Programs and shortcuts", "Programmes et raccourcis"), &["exe", "lnk", "url", "appref-ms", "bat", "cmd"])
            .add_filter(crate::i18n::tr("All files", "Tous les fichiers"), &["*"])
            .pick_file()
        else {
            return;
        };
        let target = path.display().to_string();
        self.app_pick(&target, &apps::display_name(&target));
    }

    fn app_icon_file_name(target: &str) -> String {
        let mut h = DefaultHasher::new();
        target.trim().to_lowercase().hash(&mut h);
        format!("{}{:016x}.png", crate::slot_image::APP_ICON_PREFIX, h.finish())
    }

    /// Icône de l'appli extraite en arrière-plan, enregistrée dans le dossier images.
    fn fetch_app_icon(self: &Rc<Self>, target: String, done: impl FnOnce(&Rc<Self>, Option<String>) + 'static) {
        let name = Self::app_icon_file_name(&target);
        let dest = self.paths.images.join(&name);
        if dest.is_file() {
            done(self, Some(name));
            return;
        }
        self.run_in_background(
            move || {
                let png = apps::extract_icon_png(&target)?;
                std::fs::write(&dest, png)?;
                Ok(name)
            },
            move |app, res| done(app, res.ok()),
        );
    }

    fn fetch_app_icon_for_editor(self: &Rc<Self>, target: String) {
        self.fetch_app_icon(target.clone(), move |app, icon| {
            // L'utilisateur a peut-être choisi autre chose entre-temps.
            if app.ui.get_slot_editor_app_target().as_str() != target || !app.ui.get_show_slot_editor() {
                return;
            }
            if let Some(icon) = icon {
                app.ui.set_slot_editor_appearance("color".into());
                app.ui.set_slot_editor_icon(icon.into());
                app.sync_slot_editor_icon_preview();
            }
        });
    }

    /// Appui sur une touche Application.
    pub(super) fn run_app_slot(self: &Rc<Self>, slot: &Slot) {
        let Some(target) = slot.app_target.clone().filter(|t| !t.trim().is_empty()) else {
            self.show_error(crate::i18n::tr(
                "This key doesn't open anything yet: edit it to choose an app.",
                "Cette touche n'ouvre rien pour l'instant : modifiez-la pour choisir une appli.",
            ));
            return;
        };
        let name = slot
            .label
            .clone()
            .filter(|l| !l.trim().is_empty())
            .unwrap_or_else(|| apps::display_name(&target));
        let focus = slot.app_focus;
        let shown = name.clone();
        self.run_in_background(
            move || {
                if focus && apps::focus_existing_window(&target, &name) {
                    return Ok(true);
                }
                apps::launch(&target).map(|_| false)
            },
            move |app, res| match res {
                Ok(true) => app.set_status(SharedString::from(crate::i18n::tr(
                    &format!("« {shown} » brought to the front"),
                    &format!("« {shown} » ramené au premier plan"),
                ))),
                Ok(false) => app.set_status(SharedString::from(crate::i18n::tr(
                    &format!("Opening « {shown} »…"),
                    &format!("Ouverture de « {shown} »…"),
                ))),
                Err(e) => app.show_error(format!("{e:#}")),
            },
        );
    }

    /// Fichier, raccourci ou dossier déposé sur une touche : touche Application qui l'ouvre.
    pub(super) fn handle_dropped_app(self: &Rc<Self>, path: PathBuf) {
        let page_id = self.nav.borrow().current();
        let Some((row, col)) = self.drop_target_cell(page_id, SlotKind::App) else {
            self.show_error(crate::i18n::tr(
                "Drop it on an empty key (or an Application key) of the grid.",
                "Déposez-le sur une touche vide (ou une touche Application) de la grille.",
            ));
            return;
        };
        self.drop_state.borrow_mut().pending.insert((page_id, row, col));
        let target = path.display().to_string();
        let name = apps::display_name(&target);
        let t = target.clone();
        self.fetch_app_icon(target.clone(), move |app, icon| {
            app.drop_state.borrow_mut().pending.remove(&(page_id, row, col));
            let res = app.assign_app_to_cell(page_id, row, col, &t, &name, icon);
            match res {
                Ok(()) => {
                    app.report(app.refresh_grid());
                    app.set_status(SharedString::from(crate::i18n::tr(
                        &format!("Key « {name} » created: it opens {t}"),
                        &format!("Touche « {name} » créée : elle ouvre {t}"),
                    )));
                }
                Err(e) => app.show_error(format!("{e:#}")),
            }
        });
    }

    fn assign_app_to_cell(&self, page_id: i64, row: i32, col: i32, target: &str, name: &str, icon: Option<String>) -> Result<()> {
        let existing = self.repo.list_slots(page_id)?.into_iter().find(|s| s.row == row && s.col == col);
        let mut slot = match existing {
            Some(s) if s.kind == SlotKind::App => s,
            Some(s) if s.kind != SlotKind::Empty => return Ok(()),
            other => {
                let mut s = Slot::empty(page_id, row, col);
                s.shortcut_key = other.and_then(|o| o.shortcut_key);
                s
            }
        };
        slot.kind = SlotKind::App;
        slot.label = Some(name.to_string());
        slot.app_target = Some(target.to_string());
        slot.app_focus = true;
        slot.slot_appearance = "color".into();
        if icon.is_some() {
            slot.image_path = icon;
        }
        self.repo.upsert_slot(&slot)
    }

    // ------------------------------------------------------------ OBS

    pub(super) fn obs_config(&self) -> ObsConfig {
        let get = |k: &str| self.repo.get_setting(k).ok().flatten().unwrap_or_default();
        let host = get("obs_host");
        ObsConfig {
            host: if host.trim().is_empty() { "localhost".into() } else { host.trim().to_string() },
            port: get("obs_port").trim().parse().unwrap_or(obs::DEFAULT_PORT),
            password: get("obs_password"),
        }
    }

    pub(super) fn load_obs_settings_ui(&self) {
        let cfg = self.obs_config();
        self.ui.set_settings_obs_host(cfg.host.into());
        self.ui.set_settings_obs_port(cfg.port.to_string().into());
        self.ui.set_settings_obs_password(cfg.password.into());
    }

    pub(super) fn save_obs_settings(&self) -> Result<()> {
        let port = self.ui.get_settings_obs_port();
        if let Ok(p) = port.trim().parse::<u16>() {
            self.repo.set_setting("obs_port", &p.to_string())?;
        }
        self.repo.set_setting("obs_host", self.ui.get_settings_obs_host().trim())?;
        self.repo.set_setting("obs_password", &self.ui.get_settings_obs_password())?;
        Ok(())
    }

    /// Interroge OBS : version, scènes, entrées, sources (listes de l'éditeur, test de connexion).
    pub(super) fn obs_refresh(self: &Rc<Self>) {
        if self.ui.get_obs_loading() {
            return;
        }
        self.ui.set_obs_loading(true);
        let cfg = self.obs_config();
        self.run_in_background(
            move || obs::fetch_catalog(&cfg),
            |app, res| {
                app.ui.set_obs_loading(false);
                let strings = |v: &[String]| {
                    ModelRc::new(VecModel::from(v.iter().map(|s| SharedString::from(s.as_str())).collect::<Vec<_>>()))
                };
                match res {
                    Ok(cat) => {
                        app.ui.set_obs_ok(true);
                        app.ui.set_obs_status(SharedString::from(crate::i18n::tr(
                            &format!("Connected to OBS {} — {} scene(s), {} input(s).", cat.version, cat.scenes.len(), cat.inputs.len()),
                            &format!("Connecté à OBS {} — {} scène(s), {} entrée(s).", cat.version, cat.scenes.len(), cat.inputs.len()),
                        )));
                        app.ui.set_obs_scenes(strings(&cat.scenes));
                        app.ui.set_obs_inputs(strings(&cat.inputs));
                        *app.obs_catalog.borrow_mut() = Some(cat);
                        app.obs_scene_chosen(&app.ui.get_slot_editor_obs_target());
                    }
                    Err(e) => {
                        app.ui.set_obs_ok(false);
                        app.ui.set_obs_status(SharedString::from(format!("{e:#}")));
                        app.ui.set_obs_scenes(strings(&[]));
                        app.ui.set_obs_inputs(strings(&[]));
                        app.ui.set_obs_sources(strings(&[]));
                    }
                }
            },
        );
    }

    /// Sources de la scène choisie (action « afficher / masquer une source »).
    pub(super) fn obs_scene_chosen(&self, scene: &str) {
        let sources: Vec<SharedString> = self
            .obs_catalog
            .borrow()
            .as_ref()
            .and_then(|c| c.scene_sources.get(scene))
            .map(|v| v.iter().map(|s| SharedString::from(s.as_str())).collect())
            .unwrap_or_default();
        self.ui.set_obs_sources(ModelRc::new(VecModel::from(sources)));
    }

    /// Appui sur une touche OBS.
    pub(super) fn run_obs_slot(self: &Rc<Self>, slot: &Slot) {
        let Some(action) = slot.obs_action.as_deref().and_then(ObsAction::from_setting) else {
            self.show_error(crate::i18n::tr("Choose an action for this OBS key.", "Choisissez une action pour cette touche OBS."));
            return;
        };
        let cfg = self.obs_config();
        let target = slot.obs_target.clone().unwrap_or_default();
        let source = slot.obs_source.clone().unwrap_or_default();
        self.run_in_background(
            move || obs::run_action(&cfg, action, &target, &source),
            |app, res| match res {
                Ok(msg) => app.set_status(SharedString::from(msg)),
                Err(e) => app.show_error(format!("{e:#}")),
            },
        );
    }
}

/// Minuscules sans accents, pour la recherche (« télé » trouve « Telegram »).
fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'À' | 'Â' | 'Ä' | 'Á' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'î' | 'ï' | 'í' | 'Î' | 'Ï' => 'i',
            'ô' | 'ö' | 'ó' | 'Ô' | 'Ö' => 'o',
            'ù' | 'û' | 'ü' | 'ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            c => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

