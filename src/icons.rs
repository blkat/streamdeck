use rust_embed::RustEmbed;
use slint::Image;
use std::path::Path;

/// Icônes de touches (SVG au trait, blanches), embarquées dans l'exe.
#[derive(RustEmbed)]
#[folder = "ui/icons/keys/"]
struct EmbeddedKeyIcons;

/// Icônes de l'interface (accueil, retour, type de touche…), pour la page du téléphone.
#[derive(RustEmbed)]
#[folder = "ui/icons/ui/"]
struct EmbeddedUiIcons;

/// SVG d'une icône de touche du catalogue (identifiant actuel ou ancien).
pub fn key_icon_svg(id: &str) -> Option<Vec<u8>> {
    let id = canonical_icon_id(id)?;
    EmbeddedKeyIcons::get(&format!("{id}.svg")).map(|f| f.data.into_owned())
}

/// SVG d'une icône de l'interface (`home`, `folder`…).
pub fn ui_icon_svg(name: &str) -> Option<Vec<u8>> {
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    EmbeddedUiIcons::get(&format!("{name}.svg")).map(|f| f.data.into_owned())
}

/// Catalogue affiché dans le sélecteur, dans cet ordre (regroupé par thème).
/// L'identifiant est le nom du fichier `ui/icons/keys/<id>.svg`.
pub const ICON_IDS: &[&str] = &[
    // Son
    "music-note", "music-single", "headphones", "microphone", "speaker", "mute", "megaphone", "drum",
    // Lecture
    "play", "pause", "stop", "record", "repeat", "skip", "live",
    // Écran / médias
    "camera", "video", "photo", "monitor", "code", "terminal", "keyboard",
    // Jeux / fun
    "gamepad", "trophy", "crown", "dice", "rocket", "bomb", "ghost", "party", "sparkles",
    // Réactions
    "smile", "laugh", "heart", "thumbs-up", "star", "fire", "bolt", "check", "cross", "warning", "help",
    // Quotidien
    "bell", "alarm", "hourglass", "folder", "home", "chat", "phone", "mail", "link", "globe",
    "lightbulb", "coffee", "gift", "moon", "sun", "flag", "lock", "cloud", "settings", "pencil",
    "arrow-left",
];

/// Anciens identifiants (premier jeu d'icônes) → nouvelle icône équivalente,
/// pour que les touches déjà configurées gardent une icône.
const LEGACY_ALIASES: &[(&str, &str)] = &[
    ("note_musique", "music-note"),
    ("musique_alt", "music-single"),
    ("musique", "music-note"),
    ("dossier", "folder"),
    ("cloche", "bell"),
    ("crayon", "pencil"),
    ("fleche", "arrow-left"),
    ("code8", "code"),
    ("coding", "terminal"),
    ("mic", "microphone"),
    ("game", "gamepad"),
    ("cam", "camera"),
    ("aide", "help"),
];

/// Identifiant actuel d'une icône (traduit les anciens identifiants).
pub fn canonical_icon_id(id: &str) -> Option<&'static str> {
    let id = id.trim();
    if let Some(found) = ICON_IDS.iter().find(|i| **i == id) {
        return Some(found);
    }
    LEGACY_ALIASES
        .iter()
        .find(|(old, _)| *old == id)
        .map(|(_, new)| *new)
}

pub fn is_catalog_icon_id(id: &str) -> bool {
    canonical_icon_id(id).is_some()
}

/// Icône d'une touche : du catalogue intégré, ou fichier du dossier images
/// (icône d'application extraite). `data` = dossier des données.
pub fn load_icon(data: &Path, icon_id: &str) -> Option<Image> {
    if crate::slot_image::is_image_file_name(icon_id) {
        return crate::slot_image::load_slot_photo_at_base(data, icon_id);
    }
    let id = canonical_icon_id(icon_id)?;
    let file = EmbeddedKeyIcons::get(&format!("{id}.svg"))?;
    Image::load_from_svg_data(file.data.as_ref()).ok()
}

pub fn slot_display_icon(
    base: &Path,
    appearance: &str,
    image_path: &Option<String>,
) -> Option<Image> {
    if crate::slot_image::is_image_appearance(appearance) {
        return None;
    }
    let id = image_path.as_ref()?.trim();
    if id.is_empty() {
        return None;
    }
    load_icon(base, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_icon_is_embedded_and_valid() {
        for id in ICON_IDS {
            let file = EmbeddedKeyIcons::get(&format!("{id}.svg"))
                .unwrap_or_else(|| panic!("icône absente : {id}"));
            assert!(
                resvg::usvg::Tree::from_data(file.data.as_ref(), &Default::default()).is_ok(),
                "SVG invalide : {id}"
            );
        }
    }

    #[test]
    fn legacy_ids_still_resolve() {
        for (old, _) in LEGACY_ALIASES {
            assert!(canonical_icon_id(old).is_some(), "{old}");
            assert!(ICON_IDS.contains(&canonical_icon_id(old).unwrap()));
        }
        assert_eq!(canonical_icon_id("star"), Some("star"));
        assert_eq!(canonical_icon_id("inconnu"), None);
    }
}
