//! Touches Clavier (raccourci, multimédia), Texte et Multi-actions : exécution.

#[allow(unused_imports)]
use super::*;
use crate::input::Combo;
use crate::multi::Step;
use std::collections::HashMap;

impl Application {
    /// Retient la dernière fenêtre utilisée avant Streamdeck : un clic sur une touche Clavier
    /// ou Texte lui rend la main avant d'envoyer les touches.
    pub(super) fn start_focus_tracking(&self) {
        let weak = self.ui.as_weak();
        self.focus_tracker.start(TimerMode::Repeated, Duration::from_millis(250), move || {
            let Some(ui) = weak.upgrade() else { return };
            crate::input::note_foreground(own_window_handle(ui.window()));
        });
    }

    pub(super) fn run_keys_slot(&self, slot: &Slot) {
        match slot.action.as_deref().and_then(Combo::parse) {
            Some(c) => {
                crate::input::send_combo(&c);
                let label = c.label();
                self.set_status(SharedString::from(crate::i18n::tr(
                    &format!("Sent: {label}"),
                    &format!("Envoyé : {label}"),
                )));
            }
            None => self.set_status(SharedString::from(crate::i18n::tr(
                "No shortcut: in Edit mode, choose one for this key",
                "Aucun raccourci : en mode Édition, choisissez-en un pour cette touche",
            ))),
        }
    }

    pub(super) fn run_text_slot(&self, slot: &Slot) {
        match slot.action.as_deref().filter(|t| !t.is_empty()) {
            Some(text) => crate::input::type_text(text),
            None => self.set_status(SharedString::from(crate::i18n::tr(
                "No text: in Edit mode, type the text of this key",
                "Aucun texte : en mode Édition, saisissez le texte de cette touche",
            ))),
        }
    }

    pub(super) fn run_multi_slot(self: &Rc<Self>, slot: &Slot) {
        let steps = crate::multi::parse_steps(slot.action.as_deref());
        if steps.is_empty() {
            self.set_status(SharedString::from(crate::i18n::tr(
                "No steps: in Edit mode, add some to this key",
                "Aucune étape : en mode Édition, ajoutez-en à cette touche",
            )));
            return;
        }
        self.run_multi_step(slot.clone(), Rc::new(steps), 0);
    }

    /// Joue l'étape `i`, puis la suivante après sa durée (pause, frappe d'un texte…).
    fn run_multi_step(self: &Rc<Self>, base: Slot, steps: Rc<Vec<Step>>, i: usize) {
        let Some(step) = steps.get(i) else { return };
        let wait_ms = match step.kind.as_str() {
            "delay" => step.delay_ms(),
            "keys" => {
                if let Some(c) = Combo::parse(&step.value) {
                    crate::input::send_combo(&c);
                }
                250
            }
            "text" => {
                crate::input::type_text(&step.value);
                crate::input::typing_duration_ms(&step.value) + 150
            }
            _ => {
                if let Some(s) = step_slot(&base, step, i) {
                    self.report(self.activate_slot(&s));
                }
                30
            }
        };
        let weak = Rc::downgrade(self);
        Timer::single_shot(Duration::from_millis(wait_ms), move || {
            if let Some(app) = weak.upgrade() {
                app.run_multi_step(base, steps, i + 1);
            }
        });
    }
}

/// Touche fictive qui fait ce que demande l'étape (son, appli, OBS), pour réutiliser
/// l'action des touches ordinaires.
fn step_slot(base: &Slot, step: &Step, i: usize) -> Option<Slot> {
    let mut s = Slot::empty(base.page_id, base.row, base.col);
    // Colonne fictive : chaque étape Son est une « touche » à part, les sons se superposent.
    s.col = 1000 + i as i32;
    match step.kind.as_str() {
        "sound" => {
            s.kind = SlotKind::Sound;
            s.sound_id = step.sound_id();
            s.repeat_mode = Some("overlap".into());
        }
        "app" => {
            s.kind = SlotKind::App;
            s.app_target = Some(step.value.clone()).filter(|t| !t.trim().is_empty());
        }
        "obs" => {
            s.kind = SlotKind::Obs;
            s.obs_action = Some(step.value.clone());
            s.obs_target = Some(step.target.clone()).filter(|t| !t.is_empty());
        }
        _ => return None,
    }
    Some(s)
}

/// Poignée Windows de la fenêtre de Streamdeck (0 si indisponible).
fn own_window_handle(window: &slint::Window) -> isize {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let mut hwnd = 0isize;
        let _ = window.with_winit_window(|w| {
            if let Ok(h) = w.window_handle() {
                if let RawWindowHandle::Win32(win32) = h.as_raw() {
                    hwnd = win32.hwnd.get();
                }
            }
        });
        hwnd
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        0
    }
}

/// Actions OBS proposées dans une étape (index de la liste de l'éditeur → réglage).
const STEP_OBS_ACTIONS: [&str; 7] = ["scene", "mute", "stream", "record", "record_pause", "virtualcam", "replay_save"];

/// Éditeur de touche : réglages des touches Clavier, Texte et Multi-actions.
impl Application {
    /// Listes fixes de l'éditeur (touches du clavier, touches multimédia), selon la langue.
    pub(super) fn init_keys_editor_lists(&self) {
        let labels = |list: &[crate::input::KeyName]| -> ModelRc<SharedString> {
            ModelRc::new(VecModel::from(list.iter().map(|k| SharedString::from(k.label())).collect::<Vec<_>>()))
        };
        self.ui.set_slot_editor_keys_key_options(labels(crate::input::keys()));
        self.ui.set_slot_editor_keys_media_options(labels(crate::input::media_keys()));
    }

    /// Charge dans l'éditeur le réglage `action` de la touche (raccourci, texte ou étapes).
    pub(super) fn prepare_keys_editor(&self, slot: Option<&Slot>) {
        self.init_keys_editor_lists();
        let kind = slot.map(|s| s.kind).unwrap_or(SlotKind::Empty);
        let action = slot.and_then(|s| s.action.clone()).unwrap_or_default();

        let combo = (kind == SlotKind::Keys).then(|| Combo::parse(&action)).flatten().unwrap_or_default();
        self.set_combo_in_editor(&combo);

        let (text, enter) = match (kind, action.strip_suffix('\n')) {
            (SlotKind::Text, Some(t)) => (t.to_string(), true),
            (SlotKind::Text, None) => (action.clone(), false),
            _ => (String::new(), false),
        };
        self.ui.set_slot_editor_text_value(text.into());
        self.ui.set_slot_editor_text_enter(enter);

        *self.slot_editor_steps.borrow_mut() = if kind == SlotKind::Multi {
            crate::multi::parse_steps(Some(&action))
        } else {
            Vec::new()
        };
        self.ui.set_slot_editor_step_kind(0);
        self.ui.set_slot_editor_step_text("".into());
        self.ui.set_slot_editor_step_app("".into());
        self.ui.set_slot_editor_step_obs_action(0);
        self.ui.set_slot_editor_step_obs_target("".into());
        self.ui.set_slot_editor_step_delay("0,5".into());
        self.ui.set_slot_editor_step_error("".into());
        self.refresh_step_sound_options();
        self.prepare_overlay_editor(slot);
        self.refresh_steps_ui();
    }

    fn set_combo_in_editor(&self, c: &Combo) {
        let media = c.is_media();
        self.ui.set_slot_editor_keys_media(media);
        self.ui.set_slot_editor_keys_ctrl(c.ctrl);
        self.ui.set_slot_editor_keys_shift(c.shift);
        self.ui.set_slot_editor_keys_alt(c.alt);
        self.ui.set_slot_editor_keys_win(c.win);
        let pos = |list: &[crate::input::KeyName]| list.iter().position(|k| k.token == c.key).map(|i| i as i32);
        self.ui.set_slot_editor_keys_key_index(if media { 0 } else { pos(crate::input::keys()).unwrap_or(0) });
        self.ui.set_slot_editor_keys_media_index(if media { pos(crate::input::media_keys()).unwrap_or(0) } else { 0 });
    }

    /// Raccourci choisi dans l'éditeur ; `media` : une touche multimédia plutôt qu'un raccourci.
    fn combo_from_editor(&self, media: bool) -> Combo {
        let pick = |list: &'static [crate::input::KeyName], i: i32| {
            list.get(i.max(0) as usize).or(list.first()).map(|k| k.token.clone()).unwrap_or_default()
        };
        if media {
            return Combo::media(&pick(crate::input::media_keys(), self.ui.get_slot_editor_keys_media_index()));
        }
        Combo {
            ctrl: self.ui.get_slot_editor_keys_ctrl(),
            shift: self.ui.get_slot_editor_keys_shift(),
            alt: self.ui.get_slot_editor_keys_alt(),
            win: self.ui.get_slot_editor_keys_win(),
            key: pick(crate::input::keys(), self.ui.get_slot_editor_keys_key_index()),
        }
    }

    /// Valeur de la colonne `action` à enregistrer pour ce type de touche.
    pub(super) fn editor_action_for_save(&self, kind: SlotKind) -> Option<String> {
        match kind {
            SlotKind::Keys => Some(self.combo_from_editor(self.ui.get_slot_editor_keys_media()).to_setting()),
            SlotKind::Text => {
                let text = self.ui.get_slot_editor_text_value().replace("\r\n", "\n");
                let enter = self.ui.get_slot_editor_text_enter();
                (!text.is_empty() || enter).then(|| if enter { format!("{text}\n") } else { text })
            }
            SlotKind::Multi => crate::multi::steps_to_json(&self.slot_editor_steps.borrow()),
            SlotKind::Overlay => self.overlay_action_for_save(),
            _ => None,
        }
    }

    /// Sons de la bibliothèque proposés dans une étape Son (toute la bibliothèque, par titre).
    fn refresh_step_sound_options(&self) {
        let sounds = self.repo.list_sounds().unwrap_or_default();
        let titles: Vec<SharedString> = sounds.iter().map(|s| SharedString::from(s.title.as_str())).collect();
        *self.slot_editor_step_sound_ids.borrow_mut() = sounds.iter().map(|s| s.id).collect();
        self.ui.set_slot_editor_sound_options(ModelRc::new(VecModel::from(titles)));
        if self.ui.get_slot_editor_step_sound_index() >= self.slot_editor_step_sound_ids.borrow().len() as i32 {
            self.ui.set_slot_editor_step_sound_index(0);
        }
    }

    fn refresh_steps_ui(&self) {
        let titles: HashMap<i64, String> = self
            .repo
            .list_sounds()
            .unwrap_or_default()
            .into_iter()
            .map(|s| (s.id, s.title))
            .collect();
        let labels: Vec<SharedString> = self
            .slot_editor_steps
            .borrow()
            .iter()
            .map(|s| SharedString::from(step_label(s, &titles)))
            .collect();
        self.ui.set_slot_editor_steps(ModelRc::new(VecModel::from(labels)));
    }

    /// Ajoute l'étape décrite par le formulaire de l'éditeur.
    pub(super) fn add_editor_step(&self) {
        let err = |en: &str, fr: &str| self.ui.set_slot_editor_step_error(crate::i18n::tr(en, fr).into());
        let step = match self.ui.get_slot_editor_step_kind() {
            0 => {
                let ids = self.slot_editor_step_sound_ids.borrow();
                match ids.get(self.ui.get_slot_editor_step_sound_index().max(0) as usize) {
                    Some(id) => Step::new("sound", id.to_string(), ""),
                    None => return err("The sound library is empty: import a sound first.", "La bibliothèque de sons est vide : importez d'abord un son."),
                }
            }
            1 => Step::new("keys", self.combo_from_editor(false).to_setting(), ""),
            2 => Step::new("keys", self.combo_from_editor(true).to_setting(), ""),
            3 => {
                let text = self.ui.get_slot_editor_step_text().to_string();
                if text.is_empty() {
                    return err("Type the text to send.", "Saisissez le texte à taper.");
                }
                self.ui.set_slot_editor_step_text("".into());
                Step::new("text", text, "")
            }
            4 => {
                let target = self.ui.get_slot_editor_step_app().trim().to_string();
                if target.is_empty() {
                    return err("Type a program, a file or a web address.", "Indiquez un programme, un fichier ou une adresse web.");
                }
                self.ui.set_slot_editor_step_app("".into());
                Step::new("app", target, "")
            }
            5 => {
                let i = self.ui.get_slot_editor_step_obs_action().clamp(0, STEP_OBS_ACTIONS.len() as i32 - 1) as usize;
                let action = STEP_OBS_ACTIONS[i];
                let target = self.ui.get_slot_editor_step_obs_target().trim().to_string();
                if matches!(action, "scene" | "mute") && target.is_empty() {
                    return err("Choose the OBS scene or input.", "Choisissez la scène ou l'entrée OBS.");
                }
                Step::new("obs", action, if matches!(action, "scene" | "mute") { target } else { String::new() })
            }
            _ => match crate::multi::parse_delay_secs(&self.ui.get_slot_editor_step_delay()) {
                Some(ms) => Step::new("delay", ms.to_string(), ""),
                None => return err("Type a duration in seconds, e.g. 0.5 or 2.", "Saisissez une durée en secondes, par ex. 0,5 ou 2."),
            },
        };
        self.ui.set_slot_editor_step_error("".into());
        self.slot_editor_steps.borrow_mut().push(step);
        self.refresh_steps_ui();
    }

    pub(super) fn remove_editor_step(&self, index: i32) {
        {
            let mut steps = self.slot_editor_steps.borrow_mut();
            if index >= 0 && (index as usize) < steps.len() {
                steps.remove(index as usize);
            }
        }
        self.refresh_steps_ui();
    }

    /// Monte (`delta` = -1) ou descend (+1) une étape.
    pub(super) fn move_editor_step(&self, index: i32, delta: i32) {
        {
            let mut steps = self.slot_editor_steps.borrow_mut();
            let to = index + delta;
            if index >= 0 && to >= 0 && (index as usize) < steps.len() && (to as usize) < steps.len() {
                steps.swap(index as usize, to as usize);
            }
        }
        self.refresh_steps_ui();
    }
}

/// Ligne de la liste des étapes : « Son : Applaudissements », « Pause : 0,5 s »…
fn step_label(step: &Step, sound_titles: &HashMap<i64, String>) -> String {
    let tr = crate::i18n::tr;
    match step.kind.as_str() {
        "sound" => {
            let title = step
                .sound_id()
                .and_then(|id| sound_titles.get(&id).cloned())
                .unwrap_or_else(|| tr("(deleted sound)", "(son supprimé)"));
            tr(&format!("Sound: {title}"), &format!("Son : {title}"))
        }
        "keys" => match Combo::parse(&step.value) {
            Some(c) if c.is_media() => tr(&format!("Media key: {}", c.label()), &format!("Multimédia : {}", c.label())),
            Some(c) => tr(&format!("Shortcut: {}", c.label()), &format!("Raccourci : {}", c.label())),
            None => tr("Shortcut: ?", "Raccourci : ?"),
        },
        "text" => {
            let t = grid_model::text_excerpt(&step.value);
            tr(&format!("Type « {t} »"), &format!("Taper « {t} »"))
        }
        "app" => {
            let name = crate::apps::display_name(&step.value);
            tr(&format!("Open: {name}"), &format!("Ouvrir : {name}"))
        }
        "obs" => {
            let what = crate::obs::ObsAction::from_setting(&step.value)
                .map(|a| a.default_label(&step.target, ""))
                .unwrap_or_else(|| step.value.clone());
            format!("OBS : {what}")
        }
        "delay" => {
            let d = crate::multi::delay_label(step.delay_ms());
            tr(&format!("Wait {d}"), &format!("Attendre {d}"))
        }
        other => other.to_string(),
    }
}

/// Touche Écran : texte affiché par-dessus l'écran, sans fond.
impl Application {
    /// Affiche le texte ; un nouvel appui pendant l'affichage le fait disparaître.
    pub(super) fn run_overlay_slot(&self, slot: &Slot) {
        let spec = crate::overlay::OverlaySpec::parse(slot.action.as_deref());
        if spec.text.trim().is_empty() {
            self.set_status(SharedString::from(crate::i18n::tr(
                "No text: in Edit mode, type the text to show",
                "Aucun texte : en mode Édition, saisissez le texte à afficher",
            )));
            return;
        }
        let key = format!("{}:{}:{}", slot.page_id, slot.row, slot.col);
        let mut shown = self.overlay_shown.borrow_mut();
        if let Some((k, until)) = shown.as_ref() {
            if *k == key && std::time::Instant::now() < *until {
                crate::overlay::hide();
                *shown = None;
                return;
            }
        }
        crate::overlay::show(&spec);
        *shown = Some((key, std::time::Instant::now() + Duration::from_secs(spec.secs as u64)));
    }

    fn overlay_spec_from_editor(&self) -> crate::overlay::OverlaySpec {
        crate::overlay::OverlaySpec {
            text: self.ui.get_slot_editor_overlay_text().replace("\r\n", "\n"),
            secs: self.ui.get_slot_editor_overlay_secs().max(1) as u32,
            pos: self.ui.get_slot_editor_overlay_pos().to_string(),
            size: self.ui.get_slot_editor_overlay_size().to_string(),
            color: self.ui.get_slot_editor_overlay_color().to_string(),
        }
    }

    pub(super) fn prepare_overlay_editor(&self, slot: Option<&Slot>) {
        let spec = match slot {
            Some(s) if s.kind == SlotKind::Overlay => crate::overlay::OverlaySpec::parse(s.action.as_deref()),
            _ => crate::overlay::OverlaySpec::default(),
        };
        self.ui.set_slot_editor_overlay_text(spec.text.into());
        self.ui.set_slot_editor_overlay_secs(spec.secs as i32);
        self.ui.set_slot_editor_overlay_pos(spec.pos.into());
        self.ui.set_slot_editor_overlay_size(spec.size.into());
        self.ui.set_slot_editor_overlay_color(spec.color.into());
    }

    pub(super) fn overlay_action_for_save(&self) -> Option<String> {
        Some(self.overlay_spec_from_editor().to_json())
    }

    /// Bouton « Essayer » de l'éditeur : affiche le texte tel qu'il est réglé.
    pub(super) fn test_overlay_from_editor(&self) {
        let spec = self.overlay_spec_from_editor();
        if spec.text.trim().is_empty() {
            self.set_status(SharedString::from(crate::i18n::tr("Type a text first.", "Saisissez d'abord un texte.")));
            return;
        }
        crate::overlay::show(&spec);
    }
}
