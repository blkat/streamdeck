//! Export / import du deck.
//!
//! Un fichier `.sdeck` est un zip qui contient :
//! - `deck.json` : profils (pages, touches, réglages du profil), sons de la bibliothèque ;
//! - `sounds/…` et `images/…` : les fichiers utilisés.
//!
//! Import : « ajouter » crée de nouveaux profils à côté des existants ; « remplacer »
//! supprime les profils existants une fois les nouveaux créés. La bibliothèque de sons
//! n'est jamais vidée : les sons du fichier y sont ajoutés (sans doublon).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::db::{DbRepository, Slot, SlotKind, Sound};
use crate::paths::AppPaths;

pub const EXTENSION: &str = "sdeck";
const FORMAT_VERSION: u32 = 1;
const DECK_JSON: &str = "deck.json";

/// Réglages communs repris par un import « remplacer ».
const COMMON_SETTINGS: &[&str] = &["ui_language", "normalize_target_lufs", "capture_max_duration_ms"];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Deck {
    pub format: u32,
    pub exported_at: String,
    pub profiles: Vec<ProfileExport>,
    pub sounds: Vec<SoundExport>,
    pub common_settings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileExport {
    pub name: String,
    pub settings: BTreeMap<String, String>,
    /// `pages[0]` = la page d'accueil du profil ; les autres sont ses dossiers.
    pub pages: Vec<PageExport>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PageExport {
    pub parent: Option<usize>,
    pub name: String,
    pub slots: Vec<SlotExport>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SlotExport {
    pub row: i32,
    pub col: i32,
    pub kind: String,
    pub label: Option<String>,
    pub appearance: String,
    /// Icône du catalogue (apparence couleur) ou nom du fichier image (apparence image).
    pub image: Option<String>,
    pub sound: Option<i64>,
    pub folder: Option<usize>,
    pub volume: f32,
    pub color: Option<String>,
    pub script_command: Option<String>,
    pub script_shell: Option<String>,
    pub alarm_time: Option<String>,
    pub alarm_mode: String,
    pub alarm_minutes: Option<i32>,
    pub shortcut_key: Option<String>,
    pub repeat_mode: Option<String>,
    pub loop_playback: bool,
    pub fade_in_ms: i32,
    pub fade_out_ms: i32,
    pub app_target: Option<String>,
    pub app_focus: bool,
    pub obs_action: Option<String>,
    pub obs_target: Option<String>,
    pub obs_source: Option<String>,
    pub action: Option<String>,
    #[serde(default)]
    pub hide_label: bool,
}

impl Default for SlotExport {
    fn default() -> Self {
        Self {
            row: 0,
            col: 0,
            kind: "empty".into(),
            label: None,
            appearance: "color".into(),
            image: None,
            sound: None,
            folder: None,
            volume: 1.0,
            color: None,
            script_command: None,
            script_shell: None,
            alarm_time: None,
            alarm_mode: "clock".into(),
            alarm_minutes: None,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundExport {
    /// Identifiant d'origine, référencé par `SlotExport::sound`.
    pub key: i64,
    pub title: String,
    pub file: String,
    pub volume: f32,
    pub gain_db: f32,
    pub peak_db: Option<f32>,
    pub duration_ms: Option<i32>,
    pub source_kind: String,
}

impl Deck {
    pub fn image_files(&self) -> Vec<String> {
        let mut set = HashSet::new();
        for p in &self.profiles {
            for page in &p.pages {
                for s in &page.slots {
                    if uses_image_file(s) {
                        if let Some(f) = s.image.as_ref().filter(|f| !f.is_empty()) {
                            set.insert(f.clone());
                        }
                    }
                }
            }
        }
        let mut v: Vec<String> = set.into_iter().collect();
        v.sort();
        v
    }

    pub fn key_count(&self) -> usize {
        self.profiles
            .iter()
            .flat_map(|p| &p.pages)
            .map(|pg| pg.slots.iter().filter(|s| s.kind != "empty" || s.label.is_some()).count())
            .sum()
    }
}

// ---------------------------------------------------------------- export

/// Décrit les profils demandés. `include_library` : tous les sons de la bibliothèque,
/// sinon seulement ceux utilisés par les touches exportées.
pub fn build_deck(repo: &DbRepository, profile_ids: &[i64], include_library: bool) -> Result<Deck> {
    let mut deck = Deck {
        format: FORMAT_VERSION,
        exported_at: chrono::Local::now().to_rfc3339(),
        ..Default::default()
    };
    let mut used_sounds: HashSet<i64> = HashSet::new();
    for &root in profile_ids {
        let root_page = repo.get_page(root)?;
        // Parcours des dossiers : index de page dans l'export pour chaque page de la base.
        let mut order: Vec<(i64, Option<usize>)> = vec![(root, None)];
        let mut index: HashMap<i64, usize> = HashMap::new();
        let mut i = 0;
        while i < order.len() {
            let (id, _) = order[i];
            index.insert(id, i);
            for child in repo.list_child_pages(id)? {
                if !index.contains_key(&child.id) && !order.iter().any(|(o, _)| *o == child.id) {
                    order.push((child.id, Some(i)));
                }
            }
            i += 1;
        }
        let mut pages = Vec::with_capacity(order.len());
        for (id, parent) in &order {
            let page = repo.get_page(*id)?;
            let mut slots = Vec::new();
            for s in repo.list_slots(*id)? {
                if let Some(sid) = s.sound_id {
                    used_sounds.insert(sid);
                }
                // Sons joués par les étapes d'une multi-action.
                if s.kind == SlotKind::Multi {
                    used_sounds.extend(
                        crate::multi::parse_steps(s.action.as_deref()).iter().filter_map(|st| st.sound_id()),
                    );
                }
                slots.push(slot_to_export(&s, &index));
            }
            pages.push(PageExport {
                parent: *parent,
                name: page.name,
                slots,
            });
        }
        deck.profiles.push(ProfileExport {
            name: root_page.name,
            settings: repo.profile_settings(root)?.into_iter().collect(),
            pages,
        });
    }
    for s in repo.list_sounds()? {
        if include_library || used_sounds.contains(&s.id) {
            deck.sounds.push(SoundExport {
                key: s.id,
                title: s.title,
                file: s.file_path,
                volume: s.volume_linear,
                gain_db: s.loudness_gain_db,
                peak_db: s.peak_db,
                duration_ms: s.duration_ms,
                source_kind: s.source_kind,
            });
        }
    }
    for k in COMMON_SETTINGS {
        if let Some(v) = repo.get_setting(k)? {
            deck.common_settings.insert(k.to_string(), v);
        }
    }
    Ok(deck)
}

fn slot_to_export(s: &Slot, index: &HashMap<i64, usize>) -> SlotExport {
    SlotExport {
        row: s.row,
        col: s.col,
        kind: s.kind.as_str().to_string(),
        label: s.label.clone(),
        appearance: s.slot_appearance.clone(),
        image: s.image_path.clone(),
        sound: s.sound_id,
        folder: s.child_page_id.and_then(|id| index.get(&id).copied()),
        volume: s.slot_volume,
        color: s.color_hex.clone(),
        script_command: s.script_command.clone(),
        script_shell: s.script_shell.clone(),
        alarm_time: s.alarm_time.clone(),
        alarm_mode: s.alarm_mode.clone(),
        alarm_minutes: s.alarm_minutes,
        shortcut_key: s.shortcut_key.clone(),
        repeat_mode: s.repeat_mode.clone(),
        loop_playback: s.loop_playback,
        fade_in_ms: s.fade_in_ms,
        fade_out_ms: s.fade_out_ms,
        app_target: s.app_target.clone(),
        app_focus: s.app_focus,
        obs_action: s.obs_action.clone(),
        obs_target: s.obs_target.clone(),
        obs_source: s.obs_source.clone(),
        action: s.action.clone(),
        hide_label: s.hide_label,
    }
}

/// Écrit le fichier `.sdeck` (via un fichier temporaire, pour ne jamais laisser un export à moitié écrit).
/// Retourne le nombre de fichiers absents du disque (ignorés).
pub fn write_archive(deck: &Deck, sounds_dir: &Path, images_dir: &Path, dest: &Path) -> Result<usize> {
    let tmp = dest.with_extension("sdeck.part");
    let file = fs::File::create(&tmp).with_context(|| crate::i18n::tr(&format!("creating {}", tmp.display()), &format!("création de {}", tmp.display())))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    zip.start_file(DECK_JSON, opts)?;
    zip.write_all(serde_json::to_string_pretty(deck)?.as_bytes())?;

    let mut missing = 0;
    let mut add = |zip: &mut zip::ZipWriter<fs::File>, dir: &Path, folder: &str, name: &str| -> Result<()> {
        let Some(name) = safe_name(name) else { return Ok(()) };
        let path = dir.join(&name);
        match fs::read(&path) {
            Ok(bytes) => {
                zip.start_file(format!("{folder}/{name}"), opts)?;
                zip.write_all(&bytes)?;
            }
            Err(_) => missing += 1,
        }
        Ok(())
    };
    let mut seen = HashSet::new();
    for s in &deck.sounds {
        if seen.insert(s.file.clone()) {
            add(&mut zip, sounds_dir, "sounds", &s.file)?;
        }
    }
    for f in deck.image_files() {
        add(&mut zip, images_dir, "images", &f)?;
    }
    zip.finish()?;
    fs::rename(&tmp, dest).with_context(|| crate::i18n::tr(&format!("writing {}", dest.display()), &format!("écriture de {}", dest.display())))?;
    Ok(missing)
}

// ---------------------------------------------------------------- import

/// Nom de fichier simple (sans dossier ni `..`), sinon `None`.
fn safe_name(name: &str) -> Option<String> {
    let n = Path::new(name).file_name()?.to_str()?.to_string();
    (!n.is_empty() && n != ".." && n == name.trim_start_matches(['/', '\\'])).then_some(n)
}

/// Lit un fichier `.sdeck` : renvoie sa description et extrait ses fichiers dans `extract_dir`
/// (`sounds/`, `images/`).
pub fn read_archive(file: &Path, extract_dir: &Path) -> Result<Deck> {
    let f = fs::File::open(file).with_context(|| format!("ouverture de {}", file.display()))?;
    let mut zip = zip::ZipArchive::new(f).map_err(|_| {
        anyhow::anyhow!(crate::i18n::tr(
            "This file is not a deck export (.sdeck).",
            "Ce fichier n'est pas un export de deck (.sdeck).",
        ))
    })?;
    let deck: Deck = {
        let mut entry = zip.by_name(DECK_JSON).map_err(|_| {
            anyhow::anyhow!(crate::i18n::tr(
                "This file is not a deck export (deck.json missing).",
                "Ce fichier n'est pas un export de deck (deck.json absent).",
            ))
        })?;
        let mut text = String::new();
        entry.read_to_string(&mut text)?;
        serde_json::from_str(&text).context("deck.json illisible")?
    };
    if deck.format > FORMAT_VERSION {
        bail!(crate::i18n::tr(
            "This file comes from a newer version of the app: update it first.",
            "Ce fichier vient d'une version plus récente de l'app : mettez-la à jour d'abord.",
        ));
    }
    fs::create_dir_all(extract_dir.join("sounds"))?;
    fs::create_dir_all(extract_dir.join("images"))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(path) = entry.enclosed_name() else { continue };
        let mut parts = path.components();
        let (Some(folder), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let folder = folder.as_os_str().to_string_lossy().to_string();
        if folder != "sounds" && folder != "images" {
            continue;
        }
        let Some(name) = safe_name(&name.as_os_str().to_string_lossy()) else { continue };
        let mut out = fs::File::create(extract_dir.join(&folder).join(name))?;
        std::io::copy(&mut entry, &mut out)?;
    }
    Ok(deck)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    /// Les profils du fichier s'ajoutent aux profils existants.
    Add,
    /// Les profils existants sont remplacés par ceux du fichier.
    Replace,
}

#[derive(Debug, Default)]
pub struct ImportReport {
    pub profiles: usize,
    pub sounds_added: usize,
    pub missing_files: usize,
    pub first_profile: Option<i64>,
}

/// Applique un import (fichiers d'abord, puis la base en une seule transaction).
pub fn apply_import(
    repo: &DbRepository,
    paths: &AppPaths,
    deck: &Deck,
    extract_dir: &Path,
    mode: ImportMode,
) -> Result<ImportReport> {
    let mut report = ImportReport::default();

    // Images : même nom mais contenu différent → copie sous un autre nom.
    let mut image_names: HashMap<String, String> = HashMap::new();
    for name in deck.image_files() {
        let Some(name) = safe_name(&name) else { continue };
        let src = extract_dir.join("images").join(&name);
        if !src.is_file() {
            if !paths.images.join(&name).is_file() {
                report.missing_files += 1;
            }
            continue;
        }
        let target = free_name(&paths.images, &name, &src)?;
        if !paths.images.join(&target).is_file() {
            fs::copy(&src, paths.images.join(&target))?;
        }
        image_names.insert(name, target);
    }
    // Fichiers son : copiés s'ils ne sont pas déjà là.
    let mut sound_files: HashMap<String, String> = HashMap::new();
    for s in &deck.sounds {
        let Some(name) = safe_name(&s.file) else { continue };
        let src = extract_dir.join("sounds").join(&name);
        if !src.is_file() {
            if !paths.sounds.join(&name).is_file() {
                report.missing_files += 1;
            }
            sound_files.insert(s.file.clone(), name);
            continue;
        }
        let target = free_name(&paths.sounds, &name, &src)?;
        if !paths.sounds.join(&target).is_file() {
            fs::copy(&src, paths.sounds.join(&target))?;
        }
        sound_files.insert(s.file.clone(), target);
    }

    repo.in_transaction(|| {
        // Sons : réutilise un son déjà présent (même fichier), sinon l'ajoute.
        let mut sound_ids: HashMap<i64, i64> = HashMap::new();
        for s in &deck.sounds {
            let file = sound_files.get(&s.file).cloned().unwrap_or_else(|| s.file.clone());
            let id = match repo.find_sound_by_file(&file)? {
                Some(id) => id,
                None => {
                    report.sounds_added += 1;
                    repo.insert_sound(&Sound {
                        id: 0,
                        title: s.title.clone(),
                        file_path: file,
                        volume_linear: s.volume,
                        loudness_gain_db: s.gain_db,
                        peak_db: s.peak_db,
                        duration_ms: s.duration_ms,
                        source_kind: if s.source_kind.is_empty() { "import".into() } else { s.source_kind.clone() },
                    })?
                }
            };
            sound_ids.insert(s.key, id);
        }

        let old_profiles = repo.list_root_pages()?;
        let mut taken: HashSet<String> = match mode {
            ImportMode::Add => old_profiles.iter().map(|p| p.name.clone()).collect(),
            ImportMode::Replace => HashSet::new(),
        };
        for p in &deck.profiles {
            if p.pages.is_empty() {
                continue;
            }
            let name = unique_name(&p.name, &taken);
            taken.insert(name.clone());
            let root = repo.create_root_page(&name)?;
            report.first_profile.get_or_insert(root);
            report.profiles += 1;
            // Pages : la page i a toujours son parent avant elle.
            let mut ids: Vec<i64> = Vec::with_capacity(p.pages.len());
            for (i, page) in p.pages.iter().enumerate() {
                let id = if i == 0 {
                    root
                } else {
                    let parent = page.parent.and_then(|j| ids.get(j).copied()).unwrap_or(root);
                    repo.create_child_page(parent, &page.name)?
                };
                ids.push(id);
            }
            for (i, page) in p.pages.iter().enumerate() {
                for s in &page.slots {
                    repo.upsert_slot(&slot_from_export(s, ids[i], &ids, &sound_ids, &image_names))?;
                }
            }
            for (k, v) in &p.settings {
                repo.set_profile_setting(root, k, v)?;
            }
        }
        if report.profiles == 0 {
            bail!(crate::i18n::tr("This file contains no profile.", "Ce fichier ne contient aucun profil."));
        }
        if mode == ImportMode::Replace {
            for p in old_profiles {
                repo.delete_page_tree(p.id)?;
                repo.delete_profile_settings(p.id)?;
            }
            for (k, v) in &deck.common_settings {
                if COMMON_SETTINGS.contains(&k.as_str()) {
                    repo.set_setting(k, v)?;
                }
            }
        }
        Ok(())
    })?;
    Ok(report)
}

fn slot_from_export(
    s: &SlotExport,
    page_id: i64,
    pages: &[i64],
    sounds: &HashMap<i64, i64>,
    images: &HashMap<String, String>,
) -> Slot {
    let kind = SlotKind::from_name(&s.kind);
    let image_path = if uses_image_file(s) {
        s.image.as_ref().map(|f| images.get(f).cloned().unwrap_or_else(|| f.clone()))
    } else {
        s.image.clone()
    };
    Slot {
        page_id,
        row: s.row,
        col: s.col,
        kind,
        label: s.label.clone(),
        image_path,
        slot_appearance: if s.appearance.is_empty() { "color".into() } else { s.appearance.clone() },
        sound_id: s.sound.and_then(|k| sounds.get(&k).copied()),
        child_page_id: s.folder.and_then(|i| pages.get(i).copied()),
        slot_volume: s.volume,
        color_hex: s.color.clone(),
        script_command: s.script_command.clone(),
        script_shell: s.script_shell.clone(),
        alarm_time: s.alarm_time.clone(),
        alarm_mode: if s.alarm_mode.is_empty() { "clock".into() } else { s.alarm_mode.clone() },
        alarm_minutes: s.alarm_minutes,
        // Une alarme importée n'est jamais armée d'office.
        alarm_armed: false,
        alarm_armed_at_ms: None,
        shortcut_key: s.shortcut_key.clone(),
        repeat_mode: s.repeat_mode.clone(),
        loop_playback: s.loop_playback,
        fade_in_ms: s.fade_in_ms,
        fade_out_ms: s.fade_out_ms,
        app_target: s.app_target.clone(),
        app_focus: s.app_focus,
        obs_action: s.obs_action.clone(),
        obs_target: s.obs_target.clone(),
        obs_source: s.obs_source.clone(),
        action: if kind == SlotKind::Multi { remap_step_sounds(s.action.as_deref(), sounds) } else { s.action.clone() },
        hide_label: s.hide_label,
    }
}

/// Étapes d'une multi-action importée : les sons reçoivent leur nouvel identifiant.
fn remap_step_sounds(action: Option<&str>, sounds: &HashMap<i64, i64>) -> Option<String> {
    let mut steps = crate::multi::parse_steps(action);
    for st in &mut steps {
        if let Some(new_id) = st.sound_id().and_then(|old| sounds.get(&old)) {
            st.value = new_id.to_string();
        }
    }
    crate::multi::steps_to_json(&steps)
}

/// La touche utilise un fichier image (photo, ou icône d'appli extraite) plutôt qu'une icône du catalogue.
fn uses_image_file(s: &SlotExport) -> bool {
    s.appearance == "image"
        || s.image.as_deref().is_some_and(crate::slot_image::is_image_file_name)
}

fn unique_name(name: &str, taken: &HashSet<String>) -> String {
    let base = if name.trim().is_empty() { "Profil" } else { name.trim() };
    if !taken.contains(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base} ({n})"))
        .find(|n| !taken.contains(n))
        .unwrap()
}

/// Nom libre dans `dir` pour `src` : le même nom si absent ou identique, sinon `nom-2.ext`…
fn free_name(dir: &Path, name: &str, src: &Path) -> Result<String> {
    let same = |p: &Path| -> bool {
        match (fs::metadata(p), fs::metadata(src)) {
            (Ok(a), Ok(b)) if a.len() == b.len() => fs::read(p).ok() == fs::read(src).ok(),
            _ => false,
        }
    };
    let candidate = dir.join(name);
    if !candidate.exists() || same(&candidate) {
        return Ok(name.to_string());
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("fichier");
    let ext = p.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    for n in 2.. {
        let alt = format!("{stem}-{n}{ext}");
        let c = dir.join(&alt);
        if !c.exists() || same(&c) {
            return Ok(alt);
        }
    }
    unreachable!()
}

// ---------------------------------------------------------------- sauvegardes automatiques

/// Copie de la base au démarrage (une par jour), les 7 dernières sont gardées.
pub fn daily_db_backup(repo: &DbRepository, data_dir: &Path) -> Result<Option<PathBuf>> {
    let dir = data_dir.join("backups");
    fs::create_dir_all(&dir)?;
    let today = chrono::Local::now().format("%Y-%m-%d");
    let dest = dir.join(format!("soundboard-{today}.db"));
    if dest.exists() {
        return Ok(None);
    }
    repo.backup_to(&dest)?;
    let mut old: Vec<PathBuf> = fs::read_dir(&dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("soundboard-") && n.ends_with(".db"))
        })
        .collect();
    old.sort();
    while old.len() > 7 {
        let _ = fs::remove_file(old.remove(0));
    }
    Ok(Some(dest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_name_rejects_paths() {
        assert_eq!(safe_name("a.wav").as_deref(), Some("a.wav"));
        assert_eq!(safe_name("../a.wav"), None);
        assert_eq!(safe_name("x/a.wav"), None);
        assert_eq!(safe_name(".."), None);
    }

    fn setup() -> (tempfile::TempDir, AppPaths, DbRepository) {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().to_path_buf();
        let paths = AppPaths::with_data(base.clone(), base);
        paths.ensure_dirs().unwrap();
        let repo = crate::db::init_database(&paths).unwrap();
        (dir, paths, repo)
    }

    fn slot(page: i64, row: i32, col: i32, kind: SlotKind) -> Slot {
        let e = SlotExport::default();
        let mut s = slot_from_export(&e, page, &[], &HashMap::new(), &HashMap::new());
        s.row = row;
        s.col = col;
        s.kind = kind;
        s
    }

    #[test]
    fn export_then_import_round_trip() {
        // --- Source : un profil avec un son, une image et un dossier contenant une touche.
        let (_d1, p1, src) = setup();
        fs::write(p1.sounds.join("clap.wav"), b"RIFF-clap").unwrap();
        fs::write(p1.images.join("chat.png"), b"PNG-chat").unwrap();
        let sid = src
            .insert_sound(&Sound {
                id: 0,
                title: "Clap".into(),
                file_path: "clap.wav".into(),
                volume_linear: 1.0,
                loudness_gain_db: -2.0,
                peak_db: None,
                duration_ms: Some(900),
                source_kind: "import".into(),
            })
            .unwrap();
        let root = src.root_page_id().unwrap();
        src.update_page_name(root, "Stream").unwrap();
        let folder = src.create_child_page(root, "Musique").unwrap();
        let mut a = slot(root, 0, 0, SlotKind::Sound);
        a.sound_id = Some(sid);
        a.label = Some("Bravo".into());
        a.loop_playback = true;
        a.fade_out_ms = 1000;
        src.upsert_slot(&a).unwrap();
        let mut f = slot(root, 0, 1, SlotKind::Folder);
        f.child_page_id = Some(folder);
        f.slot_appearance = "image".into();
        f.image_path = Some("chat.png".into());
        src.upsert_slot(&f).unwrap();
        let mut inner = slot(folder, 1, 1, SlotKind::Sound);
        inner.sound_id = Some(sid);
        src.upsert_slot(&inner).unwrap();
        src.set_profile_scope(Some(root));
        src.set_setting("show_home_key", "0").unwrap();

        let deck = build_deck(&src, &[root], false).unwrap();
        let file = p1.data.join("export.sdeck");
        assert_eq!(write_archive(&deck, &p1.sounds, &p1.images, &file).unwrap(), 0);

        // --- Destination : un autre deck, avec déjà une image « chat.png » différente.
        let (_d2, p2, dst) = setup();
        fs::write(p2.images.join("chat.png"), b"autre chat").unwrap();
        let extract = p2.temp.join("imp");
        let read = read_archive(&file, &extract).unwrap();
        assert_eq!(read.profiles.len(), 1);
        let rep = apply_import(&dst, &p2, &read, &extract, ImportMode::Add).unwrap();
        assert_eq!(rep.profiles, 1);
        assert_eq!(rep.sounds_added, 1);

        let roots = dst.list_root_pages().unwrap();
        assert_eq!(roots.len(), 2, "ajouté à côté du profil existant");
        let new_root = rep.first_profile.unwrap();
        assert_eq!(dst.get_page(new_root).unwrap().name, "Stream");
        let slots = dst.list_slots(new_root).unwrap();
        let clap = slots.iter().find(|s| s.col == 0).unwrap();
        assert_eq!(clap.label.as_deref(), Some("Bravo"));
        assert!(clap.loop_playback);
        assert_eq!(clap.fade_out_ms, 1000);
        let sound = dst.get_sound(clap.sound_id.unwrap()).unwrap();
        assert_eq!(fs::read(p2.sounds.join(&sound.file_path)).unwrap(), b"RIFF-clap");
        let fold = slots.iter().find(|s| s.col == 1).unwrap();
        let img = fold.image_path.clone().unwrap();
        assert_eq!(img, "chat-2.png", "l'image existante n'est pas écrasée");
        assert_eq!(fs::read(p2.images.join(&img)).unwrap(), b"PNG-chat");
        let child = fold.child_page_id.unwrap();
        assert_eq!(dst.get_page(child).unwrap().parent_id, Some(new_root));
        assert_eq!(dst.list_slots(child).unwrap()[0].sound_id, clap.sound_id, "son partagé, pas dupliqué");
        dst.set_profile_scope(Some(new_root));
        assert_eq!(dst.get_setting("show_home_key").unwrap().as_deref(), Some("0"));

        // --- Remplacer : il ne reste que le profil importé, sans doublon de son.
        let rep = apply_import(&dst, &p2, &read, &extract, ImportMode::Replace).unwrap();
        assert_eq!(rep.sounds_added, 0);
        let roots = dst.list_root_pages().unwrap();
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].name, "Stream");
    }

    #[test]
    fn rejects_non_deck_file() {
        let (_d, p, _r) = setup();
        let f = p.data.join("x.sdeck");
        fs::write(&f, b"pas un zip").unwrap();
        assert!(read_archive(&f, &p.temp.join("x")).is_err());
    }

    #[test]
    fn unique_names() {
        let taken: HashSet<String> = ["Stream".to_string(), "Stream (2)".to_string()].into();
        assert_eq!(unique_name("Stream", &taken), "Stream (3)");
        assert_eq!(unique_name("Jeu", &taken), "Jeu");
    }
}
