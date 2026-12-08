mod grid_model;
mod grid_shortcuts;
mod file_drop;
mod profiles;
mod deck_backup;
mod actions;
mod alarms;
mod callbacks;
mod capture;
mod clip;
mod deck;
mod image_library;
mod library;
mod settings;
mod slot_editor;
mod window;
mod remote;
mod keys;
mod key_states;

use callbacks::wire_callbacks;
#[cfg(windows)]
use window::apply_windows_rounded_corners;
use window::wire_window_chrome;

use crate::clip_preview::{
    analyze_clip_source, format_clip_time, range_to_seconds, ClipSourceInfo,
};
use crate::pipeline::UrlProbeInfo;
use crate::alarm::{
    alarm_time_from_indices, indices_from_alarm_time, is_timer_mode, now_ms, AlarmFireTracker,
};
use crate::capture::{capture_source_label, CaptureSource, RecordingSession};
use crate::color::{brush_from_rgb, parse_hex};
use crate::icons::{is_catalog_icon_id, load_icon};
use crate::slot_image::{
    delete_slot_image_file, image_library_label, import_slot_image_from_file,
    import_slot_image_from_url, is_image_appearance, list_slot_images, load_slot_photo,
};
use crate::audio::SharedAudioEngine;
use crate::db::{init_database, DbRepository, Slot, SlotKind};
use crate::external_tools::tool_status_message;
use crate::navigation::{is_back_slot, is_home_slot, Navigation};
use crate::paths::AppPaths;
use crate::pipeline::{
    download_url_audio_full, probe_url_info, SoundPipeline, URL_DEFAULT_MAX_DURATION_SECS,
};
use anyhow::{Context, Result};
use grid_model::{
    build_grid_slots, default_color_for_kind, hex_for_slot_editor, DEFAULT_SLOT_COLOR,
    DEFAULT_SLOT_ICON, NEUTRAL_SLOT_COLOR,
};
use grid_shortcuts::wire_grid_shortcuts;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::AppWindow;

/// Fenêtre principale compacte (grille + barre + volume).
const COMPACT_WINDOW_W: u32 = 520;
const COMPACT_WINDOW_H: u32 = 362;
/// Taille commune des panneaux plein écran (réglages, bibliothèque, capture, éditeur de touche) :
/// la fenêtre ne change pas de taille en passant de l'un à l'autre.
const PANEL_W: u32 = 620;
const PANEL_H: u32 = 460;
/// Largeur du panneau de l'éditeur de touche (`slot-editor-width` dans app-window.slint).
const SLOT_EDITOR_W: u32 = 440;
const SLOT_EDITOR_MIN_H: u32 = 600;
const IMAGE_LIBRARY_MODAL_W: u32 = 540;
const IMAGE_LIBRARY_MODAL_H: u32 = 580;

#[derive(Copy, Clone, Eq, PartialEq)]
enum UtilityModal {
    Settings,
    Library,
    ImageLibrary,
    Capture,
    ClipEditor,
    UrlClip,
}

pub struct Application {
    ui: AppWindow,
    paths: AppPaths,
    repo: DbRepository,
    nav: RefCell<Navigation>,
    /// Page racine du profil actif.
    root_id: std::cell::Cell<i64>,
    audio: SharedAudioEngine,
    pipeline: SoundPipeline,
    edit_mode: RefCell<bool>,
    editing_slot: RefCell<Option<(i32, i32)>>,
    recording: RefCell<Option<RecordingSession>>,
    last_capture_wav: RefCell<Option<PathBuf>>,
    capture_poll: RefCell<Option<Timer>>,
    /// Sauvegarde de capture en cours (ffmpeg dans un thread).
    capture_saving: RefCell<bool>,
    /// Sorties listées dans les réglages (alignées sur l'index ComboBox - 1).
    output_device_choices: RefCell<Vec<String>>,
    /// Masque automatiquement le bandeau de message.
    toast_timer: Timer,
    /// Met à jour la progression du son en cours (barre de lecture).
    playback_timer: Rc<Timer>,
    /// Volume à rétablir après une coupure.
    volume_before_mute: RefCell<f32>,
    /// Raccourcis globaux (actifs même quand l'app est en arrière-plan).
    global_hotkeys: Option<crate::global_hotkeys::GlobalHotkeys>,
    hotkey_poll: RefCell<Option<Timer>>,
    /// Fichiers audio déposés en cours d'import (cases déjà promises).
    drop_state: RefCell<file_drop::DropState>,
    /// Fichier .sdeck lu, en attente du choix « ajouter » / « remplacer ».
    pending_import: RefCell<Option<deck_backup::PendingImport>>,
    /// Applis du menu Démarrer (chargées à la première touche Application).
    installed_apps: RefCell<Vec<crate::apps::InstalledApp>>,
    /// Scènes / entrées d'OBS lues au dernier test de connexion.
    obs_catalog: RefCell<Option<crate::obs::ObsCatalog>>,
    /// Référence vers soi (pour lancer du travail en arrière-plan depuis une méthode `&self`).
    this: RefCell<std::rc::Weak<Application>>,
    /// Taille fenêtre avant ouverture d’un modal (réglages, éditeur de touche, etc.).
    window_size_before_overlay: RefCell<Option<(u32, u32)>>,
    alarm_tracker: RefCell<AlarmFireTracker>,
    alarm_poll: RefCell<Option<Timer>>,
    /// Fichier image importé (assets/images/) en cours d’édition, pas encore sauvegardé sur la touche.
    slot_editor_custom_image: RefCell<Option<String>>,
    /// Noms de fichiers alignés sur `image-library-titles` dans l’UI.
    image_library_files: RefCell<Vec<String>>,
    image_library_pick_mode: RefCell<bool>,
    slot_editor_selected_sound_id: RefCell<Option<i64>>,
    /// Touche Multi-actions en cours de modification : ses étapes.
    slot_editor_steps: RefCell<Vec<crate::multi::Step>>,
    /// Étape Son : identifiants des sons proposés (même ordre que la liste de l'éditeur).
    slot_editor_step_sound_ids: RefCell<Vec<i64>>,
    modal_back_stack: RefCell<Vec<UtilityModal>>,
    /// Fichier audio temporaire chargé depuis une URL (aperçu / découpe).
    url_preview_wav: Arc<Mutex<Option<PathBuf>>>,
    grid_shortcuts_enabled: RefCell<bool>,
    shortcut_capture_active: RefCell<bool>,
    editor_shortcut_override: RefCell<Option<String>>,
    editor_shortcut_use_default: RefCell<bool>,
    modifiers_down: RefCell<winit::keyboard::ModifiersState>,
    /// Télécommande téléphone (serveur web local) quand elle est activée.
    remote: RefCell<Option<crate::remote::RemoteServer>>,
    remote_poll: RefCell<Option<Timer>>,
    /// Suit la fenêtre au premier plan (touches Clavier et Texte : rendre la main à la bonne fenêtre).
    focus_tracker: Timer,
    /// Touche Écran affichée en dernier et fin de son affichage (un 2e appui la masque).
    overlay_shown: RefCell<Option<(String, std::time::Instant)>>,
    /// Dernier état lu dans OBS (touches OBS : scène en cours, micro coupé, live…).
    obs_state: RefCell<Option<crate::obs::ObsState>>,
    obs_state_polling: Cell<bool>,
    obs_state_next: Cell<std::time::Instant>,
    /// Change à chaque modification de la grille : les téléphones rechargent la page.
    remote_version: Arc<std::sync::atomic::AtomicU64>,
    /// Connexions du PC proposées pour le QR code (alignées sur la liste des réglages).
    remote_links: RefCell<Vec<crate::remote::net::Link>>,
}

pub fn run() -> Result<()> {
    let paths = AppPaths::discover()?;
    init_logging(&paths.logs);
    let repo = init_database(&paths)?;
    // Profil actif mémorisé (deck racine), sinon le premier.
    let root_id = repo
        .get_setting("active_profile")?
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|id| repo.list_root_pages().map(|p| p.iter().any(|p| p.id == *id)).unwrap_or(false))
        .map(Ok)
        .unwrap_or_else(|| repo.root_page_id())?;
    repo.set_profile_scope(Some(root_id));
    // Copie quotidienne de la base (les 7 dernières), en cas de souci.
    if let Err(e) = crate::backup::daily_db_backup(&repo, &paths.data) {
        tracing::warn!("sauvegarde quotidienne : {e:#}");
    }
    let nav = RefCell::new(Navigation::new(root_id));

    let policy = repo.audio_policy()?;
    let max_ch: u32 = repo
        .get_setting("max_channels")?
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let global_vol = repo.global_volume()?;
    let lufs: f32 = repo
        .get_setting("normalize_target_lufs")?
        .and_then(|v| v.parse().ok())
        .unwrap_or(-16.0);

    let output_device = repo.get_setting("output_device")?.unwrap_or_default();
    let (engine, output_warning) = crate::audio::AudioEngine::new(
        paths.clone(),
        policy,
        max_ch,
        global_vol,
        &output_device,
    )?;
    // Le moteur reste sur le thread de l'interface ; le type partagé (Arc) sert aux tests et aux aperçus.
    #[allow(clippy::arc_with_non_send_sync)]
    let audio = Arc::new(Mutex::new(engine));
    let pipeline = SoundPipeline::new(paths.clone(), lufs);

    let ui = AppWindow::new().context("create UI")?;
    let lang = crate::i18n::Lang::from_setting(
        &repo
            .get_setting("ui_language")?
            .unwrap_or_else(|| "en".into()),
    );
    crate::i18n::apply_slint(lang);
    ui.set_settings_language(SharedString::from(lang.as_setting()));
    ui.set_global_volume(global_vol);
    let _ = tool_status_message(&paths.base);
    ui.set_capture_loopback_available(CaptureSource::loopback_available());

    let app = Rc::new(Application {
        ui,
        paths,
        repo,
        nav,
        root_id: std::cell::Cell::new(root_id),
        audio,
        pipeline,
        edit_mode: RefCell::new(false),
        editing_slot: RefCell::new(None),
        recording: RefCell::new(None),
        last_capture_wav: RefCell::new(None),
        capture_poll: RefCell::new(None),
        capture_saving: RefCell::new(false),
        output_device_choices: RefCell::new(Vec::new()),
        toast_timer: Timer::default(),
        playback_timer: Rc::new(Timer::default()),
        volume_before_mute: RefCell::new(global_vol),
        global_hotkeys: crate::global_hotkeys::GlobalHotkeys::start(),
        hotkey_poll: RefCell::new(None),
        drop_state: RefCell::new(file_drop::DropState::default()),
        pending_import: RefCell::new(None),
        installed_apps: RefCell::new(Vec::new()),
        obs_catalog: RefCell::new(None),
        this: RefCell::new(std::rc::Weak::new()),
        window_size_before_overlay: RefCell::new(None),
        alarm_tracker: RefCell::new(AlarmFireTracker::new()),
        alarm_poll: RefCell::new(None),
        slot_editor_custom_image: RefCell::new(None),
        image_library_files: RefCell::new(Vec::new()),
        image_library_pick_mode: RefCell::new(false),
        slot_editor_selected_sound_id: RefCell::new(None),
        slot_editor_steps: RefCell::new(Vec::new()),
        slot_editor_step_sound_ids: RefCell::new(Vec::new()),
        modal_back_stack: RefCell::new(Vec::new()),
        url_preview_wav: Arc::new(Mutex::new(None)),
        grid_shortcuts_enabled: RefCell::new(true),
        shortcut_capture_active: RefCell::new(false),
        editor_shortcut_override: RefCell::new(None),
        editor_shortcut_use_default: RefCell::new(true),
        modifiers_down: RefCell::new(winit::keyboard::ModifiersState::empty()),
        remote: RefCell::new(None),
        remote_poll: RefCell::new(None),
        focus_tracker: Timer::default(),
        overlay_shown: RefCell::new(None),
        obs_state: RefCell::new(None),
        obs_state_polling: Cell::new(false),
        obs_state_next: Cell::new(std::time::Instant::now()),
        remote_version: Arc::new(std::sync::atomic::AtomicU64::new(1)),
        remote_links: RefCell::new(Vec::new()),
    });

    *app.this.borrow_mut() = Rc::downgrade(&app);
    app.load_grid_layout();
    app.refresh_profiles_ui();
    app.load_grid_shortcuts_setting();
    wire_callbacks(app.clone());
    wire_window_chrome(app.clone());
    wire_grid_shortcuts(app.clone());
    app.init_slot_editor_lists();
    app.init_pickers();
    app.refresh_alarm_presets_ui()?;
    app.start_alarm_poll();
    app.start_global_hotkeys();
    app.refresh_grid()?;
    app.refresh_library()?;
    app.init_remote();
    app.start_focus_tracking();
    app.restore_window_size()?;
    app.apply_second_output();
    app.apply_always_on_top_setting();
    app.apply_native_window_chrome();
    #[cfg(windows)]
    apply_windows_rounded_corners(app.ui.window());
    if let Some(w) = output_warning {
        app.show_error(crate::i18n::tr(
            &format!("Audio output: {w}"),
            &format!("Sortie audio : {w}"),
        ));
    }

    app.ui.run().context("run UI")?;
    app.save_window_size()?;
    Ok(())
}

/// Combien de jours de journaux garder dans le dossier `logs`.
const LOG_DAYS_KEPT: u64 = 14;

/// Journal à l'écran (développement) et dans `logs/streamdeck-AAAA-MM-JJ.log` : la version
/// distribuée n'a pas de console, le fichier est la seule trace d'un problème chez l'utilisateur.
/// Un plantage y est aussi noté.
fn init_logging(logs: &std::path::Path) {
    use tracing_subscriber::prelude::*;
    let _ = std::fs::create_dir_all(logs);
    prune_old_logs(logs);
    let name = format!("streamdeck-{}.log", chrono::Local::now().format("%Y-%m-%d"));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(logs.join(name))
        .ok()
        .map(|f| {
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(f))
        });
    let _ = tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new("streamdeck=info"))
        .with(tracing_subscriber::fmt::layer())
        .with(file)
        .try_init();

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("plantage : {info}");
        default_hook(info);
    }));
    tracing::info!("Streamdeck {} démarré", env!("CARGO_PKG_VERSION"));
}

fn prune_old_logs(logs: &std::path::Path) {
    let max_age = Duration::from_secs(LOG_DAYS_KEPT * 24 * 3600);
    let Ok(entries) = std::fs::read_dir(logs) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_log = path.extension().is_some_and(|e| e == "log")
            || path.extension().is_some_and(|e| e == "txt");
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > max_age);
        if is_log && old {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn folder_page_name(label: &str) -> String {
    let t = label.trim();
    if t.is_empty() {
        "dossier".to_string()
    } else {
        t.to_string()
    }
}

/// Taille idéale de la fenêtre pour une grille donnée : touches de 72 px, barre du haut (44)
/// et barre de lecture (48). Bornée à 1280×900 ; au-delà, les touches rétrécissent.
fn compact_window_size(g: crate::navigation::GridLayout) -> (u32, u32) {
    let gap = if g.cols > 6 || g.rows > 4 { 6 } else { 8 };
    let key = 72;
    let w = g.cols * key + (g.cols - 1) * gap + 24;
    let h = 44 + 16 + g.rows * key + (g.rows - 1) * gap + 48;
    ((w.clamp(440, 1280)) as u32, (h.clamp(260, 900)) as u32)
}

fn slugify_page_name(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut out = String::new();
    for c in lower.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if (c == ' ' || c == '-' || c == '_')
            && !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "page".to_string()
    } else {
        trimmed.to_string()
    }
}

impl Application {
    fn page_breadcrumb(&self) -> Result<String> {
        let stack: Vec<i64> = self.nav.borrow().stack().to_vec();
        let mut parts = Vec::with_capacity(stack.len());
        for id in stack {
            let page = self.repo.get_page(id)?;
            parts.push(slugify_page_name(&page.name));
        }
        Ok(format!("/{}", parts.join("/")))
    }

    /// Titres des sons utilisés par ces touches (nom affiché quand la touche n'en a pas).
    fn sound_titles(&self, slots: &[Slot]) -> std::collections::HashMap<i64, String> {
        slots
            .iter()
            .filter_map(|s| s.sound_id)
            .filter_map(|id| self.repo.get_sound(id).ok().map(|snd| (id, snd.title)))
            .collect()
    }

    /// L'application en `Rc` (pour le travail en arrière-plan depuis une méthode `&self`).
    fn rc(&self) -> Option<Rc<Self>> {
        self.this.borrow().upgrade()
    }

    /// Moteur audio. Si une lecture a planté en le tenant, on reprend son état au lieu de
    /// fermer toute l'application.
    fn audio(&self) -> std::sync::MutexGuard<'_, crate::audio::AudioEngine> {
        self.audio.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn refresh_grid(&self) -> Result<()> {
        let page_id = self.nav.borrow().current();
        let slots = self.repo.list_slots(page_id)?;
        let at_root = self.nav.borrow().is_at_root();
        let models = build_grid_slots(&self.paths.data, &slots, at_root, &self.sound_titles(&slots));
        self.ui.set_grid_slots(ModelRc::new(VecModel::from(models)));
        self.apply_key_states();
        self.ui
            .set_page_path(self.page_breadcrumb()?.into());
        self.ui
            .set_page_crumbs(ModelRc::new(VecModel::from(self.page_crumbs()?)));
        self.ui.set_can_go_back(!at_root);
        self.notify_remote();
        // Les raccourcis globaux suivent la page affichée.
        self.refresh_global_hotkeys();
        Ok(())
    }

    /// Fil d'Ariane lisible : « Accueil › Musique › Intro ». Au-delà de 3 niveaux,
    /// on garde l'accueil, « … » et les deux derniers.
    fn page_crumbs(&self) -> Result<Vec<crate::Crumb>> {
        let stack: Vec<i64> = self.nav.borrow().stack().to_vec();
        let mut all = Vec::with_capacity(stack.len());
        // Le profil actif est affiché à part (sélecteur de la barre du haut).
        for (i, id) in stack.iter().enumerate() {
            let label = if i == 0 {
                crate::i18n::root_page_name().to_string()
            } else {
                self.repo.get_page(*id)?.name
            };
            all.push(crate::Crumb {
                label: label.into(),
                index: i as i32,
            });
        }
        if all.len() > 3 {
            let n = all.len();
            let mut short = vec![all[0].clone()];
            short.push(crate::Crumb {
                label: "…".into(),
                index: -1,
            });
            short.extend(all[n - 2..].iter().cloned());
            return Ok(short);
        }
        Ok(all)
    }

    /// Exécute `work` dans un thread, puis `done` sur le thread UI (sans figer la fenêtre).
    fn run_in_background<T: Send + 'static>(
        self: &Rc<Self>,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&Rc<Self>, Result<T>) + 'static,
    ) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        fn poll<T: 'static>(
            rx: std::sync::mpsc::Receiver<Result<T>>,
            weak: std::rc::Weak<Application>,
            done: Done<T>,
        ) {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    Timer::single_shot(Duration::from_millis(100), move || poll(rx, weak, done));
                }
                other => {
                    let Some(app) = weak.upgrade() else { return };
                    let result = other.unwrap_or_else(|_| Err(anyhow::anyhow!(crate::i18n::tr("task interrupted", "tâche interrompue"))));
                    done(&app, result);
                }
            }
        }
        poll(rx, Rc::downgrade(self), Box::new(done));
    }

    /// Message d'information : bandeau superposé (ne décale pas la mise en page), masqué après 3 s.
    fn set_status(&self, msg: SharedString) {
        tracing::info!("{msg}");
        self.show_toast(msg, false, Duration::from_secs(3));
    }

    /// Message d'erreur : bandeau rouge + log, masqué après 8 s (ou au clic).
    fn show_error(&self, msg: String) {
        tracing::error!("{msg}");
        self.show_toast(SharedString::from(msg), true, Duration::from_secs(8));
    }

    /// Affiche l'erreur d'une action utilisateur au lieu de l'ignorer.
    fn report<T>(&self, result: Result<T>) {
        if let Err(e) = result {
            self.show_error(format!("{e:#}"));
        }
    }

    fn show_toast(&self, msg: SharedString, error: bool, ttl: Duration) {
        if msg.is_empty() {
            return;
        }
        // Une info ne remplace pas une erreur encore affichée.
        if !error && self.ui.get_toast_error() && !self.ui.get_toast_text().is_empty() {
            return;
        }
        self.ui.set_toast_error(error);
        self.ui.set_toast_text(msg);
        let weak = self.ui.as_weak();
        self.toast_timer.start(TimerMode::SingleShot, ttl, move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_toast_text(SharedString::new());
                ui.set_toast_error(false);
            }
        });
    }

    fn hide_toast(&self) {
        self.toast_timer.stop();
        self.ui.set_toast_text(SharedString::new());
        self.ui.set_toast_error(false);
    }
}

/// Suite d'un travail en arrière-plan, exécutée sur le thread de l'interface.
type Done<T> = Box<dyn FnOnce(&Rc<Application>, Result<T>)>;

fn format_mm_ss(ms: u64) -> String {
    let total_sec = ms / 1000;
    format!("{:02}:{:02}", total_sec / 60, total_sec % 60)
}

fn parse_bool_setting(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn default_script_shell() -> &'static str {
    crate::script::ScriptShell::default_for_platform().as_str()
}

fn normalize_color_hex(input: &str) -> String {
    // `#rrggbb` ou `#rrggbbaa` (transparence) ; sinon couleur par défaut.
    match crate::color::hex_to_rgba(input) {
        Some((r, g, b, a)) => crate::color::rgba_to_hex(r, g, b, a),
        None => DEFAULT_SLOT_COLOR.into(),
    }
}

