use crate::alarm::is_timer_mode;
use crate::color::brush_from_hex_or_default;
use crate::db::{Slot, SlotKind};
use crate::icons::slot_display_icon;
use crate::slot_image::{is_image_appearance, load_slot_photo_at_base};
use crate::navigation::{is_back_slot, is_home_slot, is_reserved_slot};
use crate::shortcuts::{effective_label, shortcut_label_for_cell};
use crate::SlotViewModel;
use slint::Image;
use std::path::Path;
use std::collections::HashMap;
use std::sync::RwLock;

const DEFAULT_BTN: (u8, u8, u8) = (0xff, 0x98, 0x00);
const EMPTY_BTN: (u8, u8, u8) = (0x1f, 0x1f, 0x23);

pub const DEFAULT_SLOT_COLOR: &str = "#ff9800";
pub const NEUTRAL_SLOT_COLOR: &str = "#2a2a2f";
/// Ancien gris neutre (plus sombre que les touches vides) : remplacé à l'affichage.
pub(super) const LEGACY_NEUTRAL: &str = "#1a1a1a";
/// Pas d'icône par défaut : la touche affiche alors l'icône de son type (son, dossier…).
pub const DEFAULT_SLOT_ICON: &str = "";

pub fn default_color_for_kind(kind: SlotKind) -> &'static str {
    match kind {
        SlotKind::Sound | SlotKind::Script | SlotKind::Alarm | SlotKind::App
        | SlotKind::Keys | SlotKind::Text | SlotKind::Multi | SlotKind::Overlay => NEUTRAL_SLOT_COLOR,
        SlotKind::Obs => "#302e4a",
        SlotKind::Folder => "#1565c0",
        SlotKind::Empty => NEUTRAL_SLOT_COLOR,
    }
}

pub fn build_grid_slots(
    base: &Path,
    db_slots: &[Slot],
    at_root: bool,
    sound_titles: &HashMap<i64, String>,
) -> Vec<SlotViewModel> {
    // Taille choisie dans Réglages → Grille. Les touches enregistrées hors de cette
    // zone sont simplement masquées (elles réapparaissent si on agrandit la grille).
    let grid = crate::navigation::grid();
    let mut models = Vec::with_capacity(grid.cell_count());
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            if is_home_slot(row, col) {
                models.push(SlotViewModel {
                    row,
                    col,
                    label: "".into(),
                    kind: "home".into(),
                    kind_icon: "".into(),
                    bg_color: brush_from_hex_or_default(Some("#2ecc71"), (0x2e, 0xcc, 0x71)),
                    is_system: true,
                    use_slot_photo: false,
                    slot_photo: Image::default(),
                    show_slot_icon: false,
                    slot_icon: Image::default(),
                    alarm_armed: false,
                    shortcut_label: shortcut_label_for_cell(row, col).into(),
                    state: Default::default(),
                    status_text: Default::default(),
                });
                continue;
            }
            if !at_root && is_back_slot(row, col) {
                models.push(SlotViewModel {
                    row,
                    col,
                    label: "".into(),
                    kind: "back".into(),
                    kind_icon: "".into(),
                    bg_color: brush_from_hex_or_default(Some("#1565c0"), (0x15, 0x65, 0xc0)),
                    is_system: true,
                    use_slot_photo: false,
                    slot_photo: Image::default(),
                    show_slot_icon: false,
                    slot_icon: Image::default(),
                    alarm_armed: false,
                    shortcut_label: shortcut_label_for_cell(row, col).into(),
                    state: Default::default(),
                    status_text: Default::default(),
                });
                continue;
            }
            if is_reserved_slot(row, col, at_root) {
                continue;
            }

            let slot = db_slots.iter().find(|s| s.row == row && s.col == col);

            let (label, kind, kind_icon, bg, use_photo, photo, show_icon, icon_img, alarm_armed) =
                match slot {
                Some(s) => {
                    let label = shown_label(s, sound_titles);
                    let default_hex = default_color_for_kind(s.kind);
                    let hex: &str = if s.kind == SlotKind::Alarm && s.alarm_armed {
                        "#00c853"
                    } else {
                        s.color_hex
                            .as_deref()
                            .filter(|c| !c.eq_ignore_ascii_case(LEGACY_NEUTRAL))
                            .unwrap_or(default_hex)
                    };
                    let armed = s.kind == SlotKind::Alarm && s.alarm_armed;
                    if s.kind == SlotKind::Empty {
                        let bg = brush_from_hex_or_default(Some(NEUTRAL_SLOT_COLOR), EMPTY_BTN);
                        (
                            label,
                            kind_str(s),
                            grid_kind_icon(s),
                            bg,
                            false,
                            Image::default(),
                            false,
                            Image::default(),
                            false,
                        )
                    } else if is_image_appearance(&s.slot_appearance) {
                        let photo = s
                            .image_path
                            .as_ref()
                            .and_then(|f| load_slot_photo_at_base(base, f))
                            .unwrap_or_default();
                        let has_photo = s.image_path.as_ref().is_some_and(|f| !f.is_empty());
                        let bg = brush_from_hex_or_default(
                            if armed { Some("#00c853") } else { Some("#0d0d0d") },
                            EMPTY_BTN,
                        );
                        (
                            label,
                            kind_str(s),
                            grid_kind_icon(s),
                            bg,
                            has_photo,
                            photo,
                            false,
                            Image::default(),
                            armed,
                        )
                    } else {
                        let bg = brush_from_hex_or_default(Some(hex), DEFAULT_BTN);
                        let icon_img =
                            slot_display_icon(base, &s.slot_appearance, &s.image_path)
                                .unwrap_or_default();
                        let show_icon = s
                            .image_path
                            .as_ref()
                            .is_some_and(|id| !id.trim().is_empty());
                        (
                            label,
                            kind_str(s),
                            grid_kind_icon(s),
                            bg,
                            false,
                            Image::default(),
                            show_icon,
                            icon_img,
                            armed,
                        )
                    }
                }
                None => (
                    "".into(),
                    "empty",
                    "",
                    brush_from_hex_or_default(None, EMPTY_BTN),
                    false,
                    Image::default(),
                    false,
                    Image::default(),
                    false,
                ),
            };

            models.push(SlotViewModel {
                row,
                col,
                label: label.into(),
                kind: kind.into(),
                kind_icon: kind_icon.into(),
                bg_color: bg,
                is_system: false,
                use_slot_photo: use_photo,
                slot_photo: photo,
                show_slot_icon: show_icon,
                slot_icon: icon_img,
                alarm_armed,
                shortcut_label: effective_label(slot, row, col).into(),
                state: Default::default(),
                status_text: Default::default(),
            });
        }
    }
    models
}

fn grid_kind_icon(s: &Slot) -> &'static str {
    match s.kind {
        SlotKind::Folder => "📁",
        SlotKind::Sound => "♪",
        SlotKind::Script => "▶",
        SlotKind::App => "↗",
        SlotKind::Obs => "●",
        SlotKind::Keys => "⌨",
        SlotKind::Text => "T",
        SlotKind::Multi => "≡",
        SlotKind::Overlay => "▭",
        SlotKind::Alarm => {
            if s.alarm_armed {
                "▶"
            } else if is_timer_mode(&s.alarm_mode) {
                "⏱"
            } else {
                "⏰"
            }
        }
        SlotKind::Empty => "",
    }
}

pub(super) fn kind_str(s: &Slot) -> &'static str {
    match s.kind {
        SlotKind::Sound => "sound",
        SlotKind::Folder => "folder",
        SlotKind::Script => "script",
        SlotKind::App => "app",
        SlotKind::Obs => "obs",
        SlotKind::Keys => "keys",
        SlotKind::Text => "text",
        SlotKind::Multi => "multi",
        SlotKind::Overlay => "overlay",
        SlotKind::Alarm => "alarm",
        SlotKind::Empty => "empty",
    }
}

pub(super) fn default_label(s: &Slot) -> String {
    match s.kind {
        SlotKind::Folder => s
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| crate::i18n::default_kind_label("folder")),
        SlotKind::Sound => s
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| crate::i18n::default_kind_label("sound")),
        SlotKind::Script => s
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| crate::i18n::default_kind_label("script")),
        SlotKind::Alarm => {
            if is_timer_mode(&s.alarm_mode) {
                let mins = s.alarm_minutes.unwrap_or(0);
                // L'icône d'alarme et la bordure verte (armée) suffisent : pas d'émoji.
                s.label
                    .clone()
                    .filter(|l| !l.is_empty())
                    .unwrap_or_else(|| format!("{mins} min"))
            } else if let Some(lbl) = s.label.clone().filter(|l| !l.is_empty()) {
                lbl
            } else {
                s.alarm_time
                    .as_deref()
                    .map(str::to_string)
                    .unwrap_or_else(crate::i18n::alarm_default_label)
            }
        }
        SlotKind::App => s
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .or_else(|| s.app_target.as_deref().map(crate::apps::display_name))
            .unwrap_or_else(|| crate::i18n::default_kind_label("app")),
        SlotKind::Obs => s
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .or_else(|| {
                let a = crate::obs::ObsAction::from_setting(s.obs_action.as_deref()?)?;
                Some(a.default_label(
                    s.obs_target.as_deref().unwrap_or(""),
                    s.obs_source.as_deref().unwrap_or(""),
                ))
            })
            .unwrap_or_else(|| "OBS".into()),
        SlotKind::Keys => s
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .or_else(|| s.action.as_deref().and_then(crate::input::Combo::parse).map(|c| c.label()))
            .unwrap_or_else(|| crate::i18n::default_kind_label("keys")),
        SlotKind::Text => s
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .or_else(|| s.action.as_deref().map(text_excerpt).filter(|t| !t.is_empty()))
            .unwrap_or_else(|| crate::i18n::default_kind_label("text")),
        SlotKind::Multi => s
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| crate::i18n::default_kind_label("multi")),
        SlotKind::Overlay => s
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .or_else(|| Some(text_excerpt(&crate::overlay::OverlaySpec::parse(s.action.as_deref()).text)).filter(|t| !t.is_empty()))
            .unwrap_or_else(|| crate::i18n::default_kind_label("overlay")),
        SlotKind::Empty => String::new(),
    }
}

/// Début d'un texte à taper, pour le nom d'une touche Texte : première ligne, 14 caractères.
pub fn text_excerpt(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if line.chars().count() > 14 {
        format!("{}…", line.chars().take(13).collect::<String>())
    } else {
        line.to_string()
    }
}

pub fn hex_for_slot_editor(slot: Option<&Slot>, kind: &str) -> String {
    if let Some(s) = slot {
        if let Some(ref c) = s.color_hex {
            return c.clone();
        }
        return default_color_for_kind(s.kind).to_string();
    }
    match kind {
        "sound" | "script" | "alarm" | "app" | "keys" | "text" | "multi" | "overlay" | "empty" => NEUTRAL_SLOT_COLOR.into(),
        "obs" => "#302e4a".into(),
        "folder" => "#1565c0".into(),
        _ => DEFAULT_SLOT_COLOR.into(),
    }
}

/// Touches d'une page pour la page web du téléphone (mêmes couleurs, noms et images que la grille).
/// Les cases vides sont omises.
pub fn remote_keys(db_slots: &[Slot], at_root: bool, sound_titles: &HashMap<i64, String>) -> Vec<serde_json::Value> {
    use crate::slot_image::is_image_file_name;
    use serde_json::json;
    let grid = crate::navigation::grid();
    let mut keys = Vec::new();
    for row in 0..grid.rows {
        for col in 0..grid.cols {
            if is_home_slot(row, col) {
                keys.push(json!({"r": row, "c": col, "k": "home"}));
                continue;
            }
            if !at_root && is_back_slot(row, col) {
                keys.push(json!({"r": row, "c": col, "k": "back"}));
                continue;
            }
            let Some(s) = db_slots.iter().find(|s| s.row == row && s.col == col) else {
                continue;
            };
            if s.kind == SlotKind::Empty {
                continue;
            }
            let armed = s.kind == SlotKind::Alarm && s.alarm_armed;
            let image = is_image_appearance(&s.slot_appearance);
            let file = s.image_path.as_deref().map(str::trim).filter(|f| !f.is_empty());
            let bg = if armed {
                "#00c853".to_string()
            } else if image {
                "#0d0d0d".to_string()
            } else {
                s.color_hex
                    .clone()
                    .filter(|c| !c.eq_ignore_ascii_case(LEGACY_NEUTRAL))
                    .unwrap_or_else(|| default_color_for_kind(s.kind).to_string())
            };
            let (photo, icon_img, icon) = match file {
                Some(f) if image => (Some(f.to_string()), None, None),
                Some(f) if is_image_file_name(f) => (None, Some(f.to_string()), None),
                Some(f) => (None, None, crate::icons::canonical_icon_id(f)),
                None => (None, None, None),
            };
            keys.push(json!({
                "r": row,
                "c": col,
                "k": kind_str(s),
                "l": shown_label(s, sound_titles),
                "bg": bg,
                "photo": photo,
                "iconImg": icon_img,
                "icon": icon,
                "armed": armed,
                "child": s.child_page_id,
            }));
        }
    }
    keys
}

/// Ce qu'affiche une touche dont on a laissé le nom vide (Réglages → Grille et raccourcis).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnnamedLabel {
    /// Rien : l'icône ou l'image seule.
    Nothing,
    /// Le type de touche : « Son », « Appli »…
    Kind,
    /// Ce qu'elle fait : titre du son, nom de l'appli, scène OBS, durée du minuteur…
    Detail,
}

impl UnnamedLabel {
    pub const SETTING: &'static str = "unnamed_key_label";

    pub fn from_setting(s: &str) -> Self {
        match s.trim() {
            "nothing" => Self::Nothing,
            "kind" => Self::Kind,
            _ => Self::Detail,
        }
    }

    pub fn as_setting(self) -> &'static str {
        match self {
            Self::Nothing => "nothing",
            Self::Kind => "kind",
            Self::Detail => "detail",
        }
    }

    /// Position dans la liste des réglages.
    pub fn index(self) -> i32 {
        match self {
            Self::Nothing => 0,
            Self::Kind => 1,
            Self::Detail => 2,
        }
    }

    pub fn from_index(i: i32) -> Self {
        match i {
            0 => Self::Nothing,
            1 => Self::Kind,
            _ => Self::Detail,
        }
    }
}

static UNNAMED_LABEL: RwLock<UnnamedLabel> = RwLock::new(UnnamedLabel::Detail);

pub fn unnamed_label() -> UnnamedLabel {
    *UNNAMED_LABEL.read().unwrap_or_else(|e| e.into_inner())
}

pub fn set_unnamed_label(mode: UnnamedLabel) {
    if let Ok(mut m) = UNNAMED_LABEL.write() {
        *m = mode;
    }
}

/// Nom affiché sur la touche : son nom, sinon selon le réglage « touches sans nom ».
pub fn shown_label(s: &Slot, sound_titles: &HashMap<i64, String>) -> String {
    if s.hide_label {
        return String::new();
    }
    if let Some(l) = s.label.as_deref().filter(|l| !l.trim().is_empty()) {
        return l.to_string();
    }
    match unnamed_label() {
        UnnamedLabel::Nothing => String::new(),
        UnnamedLabel::Kind => crate::i18n::default_kind_label(s.kind.as_str()),
        UnnamedLabel::Detail => match (s.kind, s.sound_id.and_then(|id| sound_titles.get(&id))) {
            (SlotKind::Sound, Some(title)) => title.clone(),
            _ => default_label(s),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unnamed_keys_follow_the_setting() {
        let mut s = Slot::empty(1, 0, 0);
        s.kind = SlotKind::Sound;
        s.sound_id = Some(7);
        let titles = HashMap::from([(7, "Applaudissements".to_string())]);
        // Un seul test touche au réglage global : pas de course entre tests.
        set_unnamed_label(UnnamedLabel::Detail);
        assert_eq!(shown_label(&s, &titles), "Applaudissements");
        set_unnamed_label(UnnamedLabel::Nothing);
        assert_eq!(shown_label(&s, &titles), "");
        set_unnamed_label(UnnamedLabel::Kind);
        assert!(!shown_label(&s, &titles).is_empty());
        s.label = Some("Bravo".into());
        assert_eq!(shown_label(&s, &titles), "Bravo");
        set_unnamed_label(UnnamedLabel::Detail);
        for m in [UnnamedLabel::Nothing, UnnamedLabel::Kind, UnnamedLabel::Detail] {
            assert_eq!(UnnamedLabel::from_setting(m.as_setting()), m);
            assert_eq!(UnnamedLabel::from_index(m.index()), m);
        }
    }
}
