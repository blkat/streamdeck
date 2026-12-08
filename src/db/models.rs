use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct Page {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub sort_order: i32,
}

#[derive(Debug, Clone)]
pub struct Sound {
    pub id: i64,
    pub title: String,
    pub file_path: String,
    pub volume_linear: f32,
    pub loudness_gain_db: f32,
    pub peak_db: Option<f32>,
    pub duration_ms: Option<i32>,
    pub source_kind: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    Sound,
    Folder,
    Script,
    Alarm,
    /// Ouvre une application, un fichier, un dossier ou un site.
    App,
    /// Pilote OBS Studio (obs-websocket).
    Obs,
    /// Raccourci clavier ou touche multimédia (`action` = « Ctrl+C », « MediaPlayPause »).
    Keys,
    /// Tape un texte (`action` = le texte).
    Text,
    /// Suite d'étapes (`action` = JSON, voir `crate::multi`).
    Multi,
    /// Affiche un texte à l'écran, sans fond (`action` = JSON, voir `crate::overlay`).
    Overlay,
    Empty,
}

impl SlotKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SlotKind::Sound => "sound",
            SlotKind::Folder => "folder",
            SlotKind::Script => "script",
            SlotKind::Alarm => "alarm",
            SlotKind::App => "app",
            SlotKind::Obs => "obs",
            SlotKind::Keys => "keys",
            SlotKind::Text => "text",
            SlotKind::Multi => "multi",
            SlotKind::Overlay => "overlay",
            SlotKind::Empty => "empty",
        }
    }

    pub fn from_name(s: &str) -> Self {
        match s {
            "sound" => SlotKind::Sound,
            "folder" => SlotKind::Folder,
            "script" => SlotKind::Script,
            "alarm" => SlotKind::Alarm,
            "app" => SlotKind::App,
            "obs" => SlotKind::Obs,
            "keys" => SlotKind::Keys,
            "text" => SlotKind::Text,
            "multi" => SlotKind::Multi,
            "overlay" => SlotKind::Overlay,
            _ => SlotKind::Empty,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Slot {
    pub page_id: i64,
    pub row: i32,
    pub col: i32,
    pub kind: SlotKind,
    pub label: Option<String>,
    pub image_path: Option<String>,
    /// `color` = fond couleur + icône catalogue optionnelle ; `image` = photo (fichier dans assets/images/)
    pub slot_appearance: String,
    pub sound_id: Option<i64>,
    pub child_page_id: Option<i64>,
    pub slot_volume: f32,
    pub color_hex: Option<String>,
    pub script_command: Option<String>,
    /// `powershell` | `cmd` | `bash` | `python`
    pub script_shell: Option<String>,
    pub alarm_time: Option<String>,
    /// `clock` = heure fixe (HH:MM), `timer` = compte à rebours activable sur la touche
    pub alarm_mode: String,
    pub alarm_minutes: Option<i32>,
    pub alarm_armed: bool,
    pub alarm_armed_at_ms: Option<i64>,
    /// Code touche physique winit (`KeyQ`, …) ; `None` = raccourci par défaut de la cellule.
    pub shortcut_key: Option<String>,
    /// Touche Son, rappui pendant la lecture : `restart` | `overlap` | `toggle` ; `None` = réglage général.
    pub repeat_mode: Option<String>,
    /// Touche Son : le son tourne en boucle jusqu'au Stop (ou au rappui).
    pub loop_playback: bool,
    /// Fondu à l'ouverture, en ms (0 = aucun).
    pub fade_in_ms: i32,
    /// Fondu à l'arrêt et en fin de son, en ms (0 = aucun).
    pub fade_out_ms: i32,
    /// Touche Application : ce qu'on ouvre (`shell:AppsFolder\…`, chemin d'un fichier,
    /// d'un raccourci ou d'un dossier, adresse web).
    pub app_target: Option<String>,
    /// Touche Application : ramener la fenêtre si l'appli est déjà ouverte.
    pub app_focus: bool,
    /// Touche OBS : action (`scene`, `mute`, `source`, `stream`, `record`, …).
    pub obs_action: Option<String>,
    /// Touche OBS : scène ou entrée audio visée.
    pub obs_target: Option<String>,
    /// Touche OBS : source à afficher / masquer dans la scène `obs_target`.
    pub obs_source: Option<String>,
    /// Touches Clavier, Texte et Multi-actions : raccourci, texte ou étapes (JSON).
    pub action: Option<String>,
    /// Ni nom ni bandeau sur la touche : seulement l'image ou l'icône.
    pub hide_label: bool,
}

impl Slot {
    /// Touche vide à cette position (base pour en créer une).
    pub fn empty(page_id: i64, row: i32, col: i32) -> Self {
        Slot {
            page_id,
            row,
            col,
            kind: SlotKind::Empty,
            label: None,
            image_path: None,
            slot_appearance: "color".into(),
            sound_id: None,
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
            shortcut_key: None,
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
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AudioPolicy {
    #[serde(rename = "stop_previous")]
    StopPrevious,
    #[serde(rename = "overlap")]
    Overlap,
    #[serde(rename = "limited")]
    Limited,
}

impl AudioPolicy {
    pub fn from_setting(s: &str) -> Self {
        match s {
            "overlap" => AudioPolicy::Overlap,
            "limited" => AudioPolicy::Limited,
            _ => AudioPolicy::StopPrevious,
        }
    }

    pub fn to_setting(&self) -> &'static str {
        match self {
            AudioPolicy::StopPrevious => "stop_previous",
            AudioPolicy::Overlap => "overlap",
            AudioPolicy::Limited => "limited",
        }
    }
}
