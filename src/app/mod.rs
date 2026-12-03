mod grid_model;
mod grid_shortcuts;
mod file_drop;
mod profiles;
mod deck_backup;
mod actions;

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
use std::cell::RefCell;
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
const IMAGE_LIBRARY_MODAL_W: u32 = 460;
const IMAGE_LIBRARY_MODAL_H: u32 = 600;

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
    modal_back_stack: RefCell<Vec<UtilityModal>>,
    /// Fichier audio temporaire chargé depuis une URL (aperçu / découpe).
    url_preview_wav: Arc<Mutex<Option<PathBuf>>>,
    grid_shortcuts_enabled: RefCell<bool>,
    shortcut_capture_active: RefCell<bool>,
    editor_shortcut_override: RefCell<Option<String>>,
    editor_shortcut_use_default: RefCell<bool>,
    modifiers_down: RefCell<winit::keyboard::ModifiersState>,
}

pub fn run() -> Result<()> {
    init_logging();
    let paths = AppPaths::discover()?;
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
        modal_back_stack: RefCell::new(Vec::new()),
        url_preview_wav: Arc::new(Mutex::new(None)),
        grid_shortcuts_enabled: RefCell::new(true),
        shortcut_capture_active: RefCell::new(false),
        editor_shortcut_override: RefCell::new(None),
        editor_shortcut_use_default: RefCell::new(true),
        modifiers_down: RefCell::new(winit::keyboard::ModifiersState::empty()),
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
    app.restore_window_size()?;
    app.apply_second_output();
    app.apply_always_on_top_setting();
    app.apply_native_window_chrome();
    #[cfg(windows)]
    apply_windows_rounded_corners(&app.ui.window());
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

fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("streamdeck=info")
        .try_init();
}

fn wire_callbacks(app: Rc<Application>) {
    let a = app.clone();
    app.ui.on_slot_clicked(move |row, col| {
        a.report(a.handle_slot_click(row, col));
    });

    let a = app.clone();
    app.ui.on_volume_changed(move |v| {
        let _ = a.handle_volume(v);
    });

    let a = app.clone();
    app.ui.on_stop_audio(move || a.stop_audio());
    let a = app.clone();
    app.ui.on_slot_moved(move |r1, c1, r2, c2| a.report(a.move_slot((r1, c1), (r2, c2))));
    let a = app.clone();
    app.ui.on_toggle_mute(move || a.report(a.toggle_mute()));
    let a = app.clone();
    app.ui.on_nav_back(move || a.report(a.nav_back()));
    let a = app.clone();
    app.ui.on_nav_to(move |i| a.report(a.nav_to(i)));

    let a = app.clone();
    app.ui.on_toggle_edit(move || a.toggle_edit());

    let a = app.clone();
    app.ui.on_refresh_grid(move || {
        let _ = a.refresh_grid();
    });

    let a = app.clone();
    app.ui.on_open_library(move || {
        a.ui.set_library_query("".into());
        a.open_utility_modal(UtilityModal::Library);
        a.report(a.refresh_library());
    });
    let a = app.clone();
    app.ui.on_close_library(move || a.close_utility_modal(UtilityModal::Library));
    let a = app.clone();
    app.ui.on_library_search(move |_| a.report(a.refresh_library()));
    let a = app.clone();
    app.ui.on_library_play(move |id| a.report(a.library_play(id as i64)));
    let a = app.clone();
    app.ui.on_library_trim(move |id| a.report(a.library_trim(id as i64)));
    let a = app.clone();
    app.ui.on_slot_sound_pick(move |id| a.report(a.sync_slot_editor_sound(Some(id as i64))));

    let a = app.clone();
    app.ui.on_open_image_library(move || {
        *a.image_library_pick_mode.borrow_mut() = false;
        a.ui.set_image_library_pick_mode(false);
        a.open_utility_modal(UtilityModal::ImageLibrary);
        a.open_image_library();
    });
    let a = app.clone();
    app.ui.on_close_image_library(move || {
        a.close_utility_modal(UtilityModal::ImageLibrary);
        *a.image_library_pick_mode.borrow_mut() = false;
        a.ui.set_image_library_pick_mode(false);
    });
    let a = app.clone();
    app.ui.on_image_library_add_file(move || {
        if let Err(e) = a.image_library_add_file() {
            a.show_error(format!("Image : {e:#}"));
        }
    });
    let a = app.clone();
    app.ui.on_image_library_add_url(move |url| {
        if let Err(e) = a.image_library_add_url(url.as_str()) {
            a.show_error(format!("Image : {e:#}"));
        }
    });
    let a = app.clone();
    app.ui.on_image_library_delete(move || {
        a.report(a.image_library_delete());
    });
    let a = app.clone();
    app.ui.on_image_library_preview(move || {
        a.report(a.image_library_preview_thumb());
    });
    let a = app.clone();
    app.ui.on_image_library_choose(move || {
        a.report(a.image_library_choose());
    });
    let a = app.clone();
    app.ui.on_slot_open_image_library(move || {
        *a.image_library_pick_mode.borrow_mut() = true;
        a.ui.set_image_library_pick_mode(true);
        a.open_image_library();
    });

    let a = app.clone();
    app.ui.on_open_settings(move || a.load_settings_ui());
    let a = app.clone();
    app.ui
        .on_close_settings(move || a.close_utility_modal(UtilityModal::Settings));
    let a = app.clone();
    app.ui.on_profile_switch(move |id| a.report(a.switch_profile(id as i64)));
    let a = app.clone();
    app.ui.on_profile_create(move || a.report(a.create_profile()));
    let a = app.clone();
    app.ui.on_profile_rename(move |id, n| a.report(a.rename_profile(id as i64, &n)));
    let a = app.clone();
    app.ui.on_profile_delete(move |id| a.report(a.delete_profile(id as i64)));
    let a = app.clone();
    app.ui.on_open_profile_settings(move || {
        a.load_settings_ui();
        a.ui.set_settings_section("profiles".into());
    });
    let a = app.clone();
    app.ui.on_settings_update_ytdlp(move || a.update_ytdlp());
    let a = app.clone();
    app.ui.on_backup_export_all(move || a.export_deck(None));
    let a = app.clone();
    app.ui.on_backup_export_profile(move || a.export_deck(Some(a.root_id.get())));
    let a = app.clone();
    app.ui.on_backup_import_pick(move || a.pick_import_file());
    let a = app.clone();
    app.ui.on_backup_import_add(move || a.report(a.confirm_import(crate::backup::ImportMode::Add)));
    let a = app.clone();
    app.ui.on_backup_import_replace(move || a.report(a.confirm_import(crate::backup::ImportMode::Replace)));
    let a = app.clone();
    app.ui.on_backup_import_cancel(move || a.cancel_import());
    let a = app.clone();
    app.ui.on_backup_open_data_dir(move || a.open_data_dir());
    let a = app.clone();
    app.ui.on_settings_changed(move || {
        a.report(a.apply_settings());
    });

    let a = app.clone();
    app.ui.on_open_capture(move || {
        a.open_utility_modal(UtilityModal::Capture);
        a.reset_capture_ui();
        a.ui.set_capture_title("".into());
        let _ = a.sync_capture_source_ui();
    });
    let a = app.clone();
    app.ui.on_capture_set_source(move |src| {
        a.set_capture_source(&src);
    });
    let a = app.clone();
    app.ui.on_capture_set_device(move |idx| {
        a.set_capture_device(idx);
    });
    let a = app.clone();
    app.ui.on_toast_dismiss(move || a.hide_toast());
    let a = app.clone();
    app.ui.on_close_capture(move || {
        a.cancel_capture();
        a.close_utility_modal(UtilityModal::Capture);
    });
    let a = app.clone();
    app.ui.on_capture_record_toggle(move || {
        if let Err(e) = Application::capture_toggle(&a) {
            a.show_error(format!("Micro : {e:#}"));
        }
    });
    let a = app.clone();
    app.ui.on_capture_cancel(move || a.cancel_capture());
    let a = app.clone();
    app.ui.on_capture_save(move || {
        if let Err(e) = a.capture_save() {
            a.show_error(format!("Sauvegarde : {e:#}"));
        }
    });
    let a = app.clone();
    app.ui.on_capture_refine(move || {
        a.report(a.capture_refine());
    });

    let a = app.clone();
    app.ui.on_open_clip_editor(move || {
        a.prepare_clip_editor();
        a.open_utility_modal(UtilityModal::ClipEditor);
    });
    let a = app.clone();
    app.ui
        .on_close_clip_editor(move || a.close_utility_modal(UtilityModal::ClipEditor));
    let a = app.clone();
    app.ui.on_clip_browse(move || {
        if let Err(e) = a.clip_browse() {
            a.ui.set_clip_status_msg(format!("{e:#}").into());
        }
    });
    let a = app.clone();
    app.ui.on_clip_range_start_changed(move |r| {
        a.ui.set_clip_range_start(r);
        a.sync_clip_range_labels();
    });
    let a = app.clone();
    app.ui.on_clip_range_end_changed(move |r| {
        a.ui.set_clip_range_end(r);
        a.sync_clip_range_labels();
    });
    let a = app.clone();
    app.ui.on_clip_preview_selection(move || {
        if let Err(e) = a.clip_preview_selection() {
            a.show_error(format!("Clip : {e:#}"));
        }
    });
    let a = app.clone();
    app.ui.on_clip_export(move || {
        if let Err(e) = a.clip_export() {
            a.show_error(format!("Clip : {e:#}"));
        }
    });

    let a = app.clone();
    app.ui.on_open_url_clip(move || {
        a.prepare_url_clip();
        a.open_utility_modal(UtilityModal::UrlClip);
    });
    let a = app.clone();
    app.ui.on_close_url_clip(move || {
        a.cleanup_url_preview();
        a.close_utility_modal(UtilityModal::UrlClip);
    });
    let a = app.clone();
    app.ui.on_url_load(move || {
        a.url_load();
    });
    let a = app.clone();
    app.ui.on_url_range_start_changed(move |r| {
        a.ui.set_url_range_start(r);
        a.sync_url_range_labels();
    });
    let a = app.clone();
    app.ui.on_url_range_end_changed(move |r| {
        a.ui.set_url_range_end(r);
        a.sync_url_range_labels();
    });
    let a = app.clone();
    app.ui.on_url_preview_selection(move || {
        if let Err(e) = a.url_preview_selection() {
            a.show_error(format!("URL : {e:#}"));
        }
    });
    let a = app.clone();
    app.ui.on_url_extract(move || {
        if let Err(e) = a.url_extract() {
            a.show_error(format!("URL : {e:#}"));
        }
    });

    let a = app.clone();
    app.ui.on_library_add_file(move || {
        if let Err(e) = a.library_add_file() {
            a.show_error(format!("Import impossible: {e:#}"));
        }
    });
    let a = app.clone();
    app.ui.on_library_delete(move |id| a.report(a.library_delete(id as i64)));

    let a = app.clone();
    app.ui.on_slot_editor_save(move || {
        a.report(a.slot_editor_save());
    });
    let a = app.clone();
    app.ui.on_slot_editor_close(move || a.close_slot_editor());
    let a = app.clone();
    app.ui.on_slot_create_folder(move || {
        a.report(a.create_folder_page());
    });
    let a = app.clone();
    app.ui.on_slot_shortcut_capture_start(move || {
        a.start_shortcut_capture();
    });
    let a = app.clone();
    app.ui.on_slot_shortcut_reset_default(move || {
        if let Some((row, col)) = *a.editing_slot.borrow() {
            a.reset_editor_shortcut_to_default(row, col);
        }
    });
    let a = app.clone();
    app.ui.on_slot_set_kind_empty(move || {
        a.ui.set_slot_editor_kind("empty".into());
        a.ui.set_slot_editor_appearance("color".into());
        *a.slot_editor_custom_image.borrow_mut() = None;
        a.ui.set_slot_editor_color(NEUTRAL_SLOT_COLOR.into());
        a.sync_slot_editor_color_preview();
        a.ui.set_slot_editor_icon("".into());
        a.sync_slot_editor_icon_preview();
    });
    let a = app.clone();
    app.ui.on_slot_set_kind_sound(move || {
        a.ui.set_slot_editor_kind("sound".into());
        a.ui
            .set_slot_editor_color(NEUTRAL_SLOT_COLOR.into());
        a.sync_slot_editor_color_preview();
        let sid = a.editing_slot_sound_id();
        let _ = a.sync_slot_editor_sound(sid);
    });
    let a = app.clone();
    app.ui.on_slot_set_kind_folder(move || {
        a.ui.set_slot_editor_kind("folder".into());
        a.ui
            .set_slot_editor_color(default_color_for_kind(SlotKind::Folder).into());
    });
    let a = app.clone();
    app.ui.on_slot_set_kind_script(move || {
        a.ui.set_slot_editor_kind("script".into());
        a.ui.set_slot_editor_color(NEUTRAL_SLOT_COLOR.into());
        a.sync_slot_editor_color_preview();
        a.ui
            .set_slot_editor_script_shell(default_script_shell().into());
    });
    let a = app.clone();
    app.ui.on_slot_set_script_shell(move |shell| {
        a.ui.set_slot_editor_script_shell(shell);
    });
    let a = app.clone();
    app.ui.on_slot_browse_script(move || {
        if let Err(e) = a.browse_script_file() {
            a.show_error(format!("Script : {e:#}"));
        }
    });
    let a = app.clone();
    app.ui.on_slot_set_kind_alarm(move || {
        a.ui.set_slot_editor_kind("alarm".into());
        a.ui.set_slot_editor_color(NEUTRAL_SLOT_COLOR.into());
        a.sync_slot_editor_color_preview();
        a.ui.set_slot_editor_icon("alarm".into());
        a.sync_slot_editor_icon_preview();
        a.ui.set_slot_editor_alarm_mode("timer".into());
        let sid = a.editing_slot_sound_id();
        let _ = a.sync_slot_editor_sound(sid);
    });
    let a = app.clone();
    app.ui.on_slot_set_kind_app(move || {
        a.ui.set_slot_editor_kind("app".into());
        a.ui.set_slot_editor_color(NEUTRAL_SLOT_COLOR.into());
        a.sync_slot_editor_color_preview();
        a.load_installed_apps();
    });
    let a = app.clone();
    app.ui.on_slot_set_kind_obs(move || {
        a.ui.set_slot_editor_kind("obs".into());
        a.ui.set_slot_editor_color(default_color_for_kind(SlotKind::Obs).into());
        a.sync_slot_editor_color_preview();
        a.obs_refresh();
    });
    let a = app.clone();
    app.ui.on_app_search(move |q| a.filter_apps(&q));
    let a = app.clone();
    app.ui.on_app_pick(move |t, n| a.app_pick(&t, &n));
    let a = app.clone();
    app.ui.on_app_set_hidden(move |t, hide| a.app_set_hidden(&t, hide));
    let a = app.clone();
    app.ui.on_app_browse(move || a.app_browse());
    let a = app.clone();
    app.ui.on_app_custom_entered(move |t| a.app_custom_entered(&t));
    let a = app.clone();
    app.ui.on_obs_refresh(move || a.obs_refresh());
    let a = app.clone();
    app.ui.on_obs_scene_chosen(move |s| a.obs_scene_chosen(&s));
    let a = app.clone();
    app.ui.on_settings_obs_test(move || {
        a.report(a.save_obs_settings());
        a.obs_refresh();
    });
    let a = app.clone();
    app.ui.on_slot_set_alarm_mode_clock(move || {
        a.ui.set_slot_editor_alarm_mode("clock".into());
    });
    let a = app.clone();
    app.ui.on_slot_set_alarm_mode_timer(move || {
        a.ui.set_slot_editor_alarm_mode("timer".into());
    });
    let a = app.clone();
    app.ui.on_slot_test_alarm(move || {
        a.report(a.test_alarm_from_editor());
    });
    let a = app.clone();
    app.ui.on_alarm_popup_dismiss(move || a.dismiss_alarm_popup());
    let a = app.clone();
    app.ui.on_slot_pick_icon(move |id| {
        a.ui.set_slot_editor_icon(id);
        a.sync_slot_editor_icon_preview();
        a.ui.set_show_slot_icon_picker(false);
    });
    let a = app.clone();
    app.ui.on_slot_pick_color(move |hex| {
        a.ui.set_slot_editor_color(hex);
        a.sync_slot_editor_color_preview();
        a.ui.set_show_slot_color_picker(false);
    });
    let a = app.clone();
    app.ui.on_color_picker_changed(move || a.sync_color_picker_preview(true));
    let a = app.clone();
    app.ui.on_color_picker_hex_entered(move |t| a.color_picker_hex_entered(&t));
    let a = app.clone();
    app.ui.on_slot_color_picker_apply(move || a.apply_slot_color_from_picker());
    let a = app.clone();
    app.ui.on_slot_open_color_picker(move || a.open_slot_color_picker());
    let a = app.clone();
    app.ui.on_slot_close_color_picker(move || a.ui.set_show_slot_color_picker(false));
    let a = app.clone();
    app.ui.on_slot_open_icon_picker(move || a.ui.set_show_slot_icon_picker(true));
    let a = app.clone();
    app.ui.on_slot_close_icon_picker(move || a.ui.set_show_slot_icon_picker(false));
    let a = app.clone();
    app.ui.on_slot_editor_sound_preview(move || {
        a.report(a.preview_editor_sound());
    });

    let a = app.clone();
    app.ui.on_slot_set_appearance_color(move || {
        a.ui.set_slot_editor_appearance("color".into());
        a.sync_slot_editor_icon_preview();
    });
    let a = app.clone();
    app.ui.on_slot_set_appearance_image(move || {
        a.ui.set_slot_editor_appearance("image".into());
        a.clear_invalid_editor_image_inheritance();
        a.sync_slot_editor_photo_preview();
    });
    let a = app.clone();
    app.ui.on_slot_import_image_file(move || {
        a.report(a.import_slot_image_from_dialog());
    });
    let a = app.clone();
    app.ui.on_slot_import_image_url(move |url| {
        if let Err(e) = a.import_slot_image_from_url_field(url.as_str()) {
            a.show_error(format!("Image : {e:#}"));
        }
    });
    let a = app.clone();
    app.ui.on_slot_clear_custom_image(move || {
        a.clear_slot_editor_custom_image();
    });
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
        } else if c == ' ' || c == '-' || c == '_' {
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "page".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sync_url_range_labels_ui(ui: &AppWindow) {
    let duration = ui.get_url_duration_secs() as f64;
    let (start, end) = range_to_seconds(
        duration,
        ui.get_url_range_start(),
        ui.get_url_range_end(),
    );
    ui.set_url_start_label(SharedString::from(format_clip_time(start)));
    ui.set_url_end_label(SharedString::from(format_clip_time(end)));
}

fn finish_url_load(
    ui: &AppWindow,
    url_preview: &Arc<Mutex<Option<PathBuf>>>,
    info: UrlProbeInfo,
    path: PathBuf,
    analyzed: ClipSourceInfo,
) {
    if let Ok(mut guard) = url_preview.lock() {
        *guard = Some(path);
    }
    let duration = info.duration_secs.max(0.0);
    let effective_duration = analyzed.duration_secs.max(duration).max(0.1);
    ui.set_url_duration_secs(effective_duration as f32);
    ui.set_url_waveform(ModelRc::new(VecModel::from(analyzed.peaks)));
    ui.set_url_range_start(0.0);
    let end_ratio = (5.0f64 / effective_duration).min(1.0) as f32;
    ui.set_url_range_end(end_ratio.max(0.05));
    sync_url_range_labels_ui(ui);

    if ui.get_url_title().trim().is_empty() {
        if let Some(title) = info.title.filter(|t| !t.trim().is_empty()) {
            ui.set_url_title(title.into());
        }
    }
    ui.set_url_status_msg("".into());
}

impl Application {
    fn utility_modal_size(modal: UtilityModal) -> (u32, u32) {
        match modal {
            UtilityModal::Settings => (PANEL_W, PANEL_H),
            UtilityModal::Library => (PANEL_W, PANEL_H),
            UtilityModal::ImageLibrary => (IMAGE_LIBRARY_MODAL_W, IMAGE_LIBRARY_MODAL_H),
            UtilityModal::Capture => (PANEL_W, PANEL_H),
            UtilityModal::ClipEditor => (PANEL_W, PANEL_H),
            UtilityModal::UrlClip => (PANEL_W, PANEL_H),
        }
    }

    fn show_utility_modal(&self, modal: UtilityModal) {
        match modal {
            UtilityModal::Settings => self.ui.set_show_settings(true),
            UtilityModal::Library => self.ui.set_show_library(true),
            UtilityModal::ImageLibrary => self.ui.set_show_image_library(true),
            UtilityModal::Capture => self.ui.set_show_capture(true),
            UtilityModal::ClipEditor => self.ui.set_show_clip_editor(true),
            UtilityModal::UrlClip => self.ui.set_show_url_clip(true),
        }
    }

    fn hide_utility_modal(&self, modal: UtilityModal) {
        match modal {
            UtilityModal::Settings => self.ui.set_show_settings(false),
            UtilityModal::Library => self.ui.set_show_library(false),
            UtilityModal::ImageLibrary => self.ui.set_show_image_library(false),
            UtilityModal::Capture => self.ui.set_show_capture(false),
            UtilityModal::ClipEditor => self.ui.set_show_clip_editor(false),
            UtilityModal::UrlClip => self.ui.set_show_url_clip(false),
        }
    }

    fn top_utility_modal(&self) -> Option<UtilityModal> {
        if self.ui.get_show_url_clip() {
            return Some(UtilityModal::UrlClip);
        }
        if self.ui.get_show_clip_editor() {
            return Some(UtilityModal::ClipEditor);
        }
        if self.ui.get_show_capture() {
            return Some(UtilityModal::Capture);
        }
        if self.ui.get_show_image_library() {
            return Some(UtilityModal::ImageLibrary);
        }
        if self.ui.get_show_library() {
            return Some(UtilityModal::Library);
        }
        if self.ui.get_show_settings() {
            return Some(UtilityModal::Settings);
        }
        None
    }

    fn open_utility_modal(&self, modal: UtilityModal) {
        if let Some(current) = self.top_utility_modal() {
            if current != modal {
                self.hide_utility_modal(current);
                self.modal_back_stack.borrow_mut().push(current);
            }
        }
        let (w, h) = Self::utility_modal_size(modal);
        self.resize_window_for_overlay(w, h);
        self.show_utility_modal(modal);
    }

    fn close_utility_modal(&self, modal: UtilityModal) {
        self.hide_utility_modal(modal);
        if let Some(prev) = self.modal_back_stack.borrow_mut().pop() {
            let (w, h) = Self::utility_modal_size(prev);
            self.resize_window_for_overlay(w, h);
            self.show_utility_modal(prev);
        } else {
            self.restore_compact_window_after_overlay();
        }
    }

    fn page_breadcrumb(&self) -> Result<String> {
        let stack: Vec<i64> = self.nav.borrow().stack().to_vec();
        let mut parts = Vec::with_capacity(stack.len());
        for id in stack {
            let page = self.repo.get_page(id)?;
            parts.push(slugify_page_name(&page.name));
        }
        Ok(format!("/{}", parts.join("/")))
    }

    /// L'application en `Rc` (pour le travail en arrière-plan depuis une méthode `&self`).
    fn rc(&self) -> Option<Rc<Self>> {
        self.this.borrow().upgrade()
    }

    fn refresh_grid(&self) -> Result<()> {
        let page_id = self.nav.borrow().current();
        let slots = self.repo.list_slots(page_id)?;
        let at_root = self.nav.borrow().is_at_root();
        let models = build_grid_slots(&self.paths.data, &slots, at_root);
        self.ui.set_grid_slots(ModelRc::new(VecModel::from(models)));
        self.ui
            .set_page_path(self.page_breadcrumb()?.into());
        self.ui
            .set_page_crumbs(ModelRc::new(VecModel::from(self.page_crumbs()?)));
        self.ui.set_can_go_back(!at_root);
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

    /// Liste des sons affichée (bibliothèque et éditeur de touche), filtrée par la recherche.
    fn refresh_library(&self) -> Result<()> {
        let query = self.ui.get_library_query().trim().to_lowercase();
        let items: Vec<crate::LibraryItem> = self
            .repo
            .list_sounds()?
            .into_iter()
            .filter(|s| query.is_empty() || s.title.to_lowercase().contains(&query))
            .map(|s| crate::LibraryItem {
                id: s.id as i32,
                title: s.title.into(),
                duration: s
                    .duration_ms
                    .filter(|ms| *ms > 0)
                    .map(|ms| format_mm_ss(ms as u64))
                    .unwrap_or_default()
                    .into(),
            })
            .collect();
        self.ui
            .set_library_items(ModelRc::new(VecModel::from(items)));
        Ok(())
    }

    fn open_image_library(&self) {
        self.ui.set_show_image_library(true);
        self.ui.set_image_library_selected(-1);
        self.ui.set_image_library_thumb(slint::Image::default());
        let _ = self.refresh_image_library();
        if *self.image_library_pick_mode.borrow() {
            self.ui.set_show_slot_editor(true);
        }
    }

    fn refresh_image_library(&self) -> Result<()> {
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

    fn selected_image_library_file(&self) -> Option<String> {
        let idx = self.ui.get_image_library_selected();
        if idx < 0 {
            return None;
        }
        self.image_library_files
            .borrow()
            .get(idx as usize)
            .cloned()
    }

    fn image_library_add_file(&self) -> Result<()> {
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
    fn image_library_add_url(self: &Rc<Self>, url: &str) -> Result<()> {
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

    fn image_library_delete(&self) -> Result<()> {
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

    fn image_library_preview_thumb(&self) -> Result<()> {
        let Some(filename) = self.selected_image_library_file() else {
            return Ok(());
        };
        let img = load_slot_photo(&self.paths, &filename).unwrap_or_default();
        self.ui.set_image_library_thumb(img);
        Ok(())
    }

    fn image_library_choose(&self) -> Result<()> {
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

    fn handle_slot_click(&self, row: i32, col: i32) -> Result<()> {
        if is_home_slot(row, col) {
            self.nav.borrow_mut().home(self.root_id.get());
            self.refresh_grid()?;
            return Ok(());
        }
        if !self.nav.borrow().is_at_root() && is_back_slot(row, col) {
            self.nav.borrow_mut().pop();
            self.refresh_grid()?;
            return Ok(());
        }

        if *self.edit_mode.borrow() {
            *self.editing_slot.borrow_mut() = Some((row, col));
            let slots = self.repo.list_slots(self.nav.borrow().current())?;
            let slot = slots.iter().find(|s| s.row == row && s.col == col);
            self.ui.set_slot_editor_label(
                slot.and_then(|s| s.label.clone())
                    .unwrap_or_default()
                    .into(),
            );
            self.ui.set_slot_editor_kind(
                slot.map(|s| s.kind.as_str().to_string())
                    .unwrap_or_else(|| "empty".into())
                    .into(),
            );
            let kind_str = slot
                .map(|s| s.kind.as_str())
                .unwrap_or("empty");
            self.ui.set_slot_editor_color(
                hex_for_slot_editor(slot, kind_str).into(),
            );
            self.ui.set_slot_editor_script(
                slot.and_then(|s| s.script_command.clone())
                    .unwrap_or_default()
                    .into(),
            );
            self.ui.set_slot_editor_script_shell(
                slot.and_then(|s| s.script_shell.clone())
                    .unwrap_or_else(|| default_script_shell().to_string())
                    .into(),
            );
            *self.slot_editor_custom_image.borrow_mut() = None;
            if let Some(s) = slot {
                if s.kind == SlotKind::Empty {
                    self.ui.set_slot_editor_appearance("color".into());
                    self.ui.set_slot_editor_color(NEUTRAL_SLOT_COLOR.into());
                    self.ui.set_slot_editor_icon("".into());
                } else if is_image_appearance(&s.slot_appearance) {
                    self.ui.set_slot_editor_appearance("image".into());
                    *self.slot_editor_custom_image.borrow_mut() = s
                        .image_path
                        .clone()
                        .filter(|p| {
                            !is_catalog_icon_id(p) && self.paths.image_file(p).is_file()
                        });
                } else {
                    self.ui.set_slot_editor_appearance("color".into());
                    let icon = s
                        .image_path
                        .clone()
                        .filter(|i| !i.trim().is_empty())
                        // Ancien identifiant d'icône → nouvel identifiant (sélection visible dans le choix).
                        .map(|i| crate::icons::canonical_icon_id(&i).map(str::to_string).unwrap_or(i))
                        .unwrap_or_else(|| DEFAULT_SLOT_ICON.to_string());
                    self.ui.set_slot_editor_icon(icon.into());
                }
            } else {
                self.ui.set_slot_editor_appearance("color".into());
                self.ui.set_slot_editor_color(NEUTRAL_SLOT_COLOR.into());
                self.ui.set_slot_editor_icon("".into());
            }
            self.ui.set_slot_editor_image_url("".into());
            let _ = self.prepare_slot_editor(slot);
            self.sync_slot_editor_shortcut_ui(row, col, slot);
            self.open_slot_editor();
            return Ok(());
        }

        let slots = self.repo.list_slots(self.nav.borrow().current())?;
        let Some(slot) = slots.iter().find(|s| s.row == row && s.col == col) else {
            return Ok(());
        };

        match slot.kind {
            SlotKind::Folder => {
                if let Some(child) = slot.child_page_id {
                    self.nav.borrow_mut().push(child);
                    self.refresh_grid()?;
                } else {
                    self.set_status(SharedString::from(
                        "Dossier sans page — Édition : type Dossier, nom (ex. toto), puis Sauver",
                    ));
                }
            }
            SlotKind::Sound => {
                if let Some(sid) = slot.sound_id {
                    let sound = self.repo.get_sound(sid)?;
                    let title = slot
                        .label
                        .clone()
                        .filter(|l| !l.trim().is_empty())
                        .unwrap_or_else(|| sound.title.clone());
                    let key = format!("{}:{}:{}", slot.page_id, slot.row, slot.col);
                    let repeat = crate::audio::RepeatMode::from_setting(slot.repeat_mode.as_deref());
                    let opts = crate::audio::PlayOptions {
                        looping: slot.loop_playback,
                        fade_in_ms: slot.fade_in_ms.max(0) as u32,
                        fade_out_ms: slot.fade_out_ms.max(0) as u32,
                    };
                    self.play_sound_for_key(&sound, slot.slot_volume, &title, Some(&key), repeat, opts)?;
                }
            }
            SlotKind::Alarm => {
                self.toggle_alarm_armed(slot)?;
            }
            SlotKind::Script => {
                if let Some(ref cmd) = slot.script_command {
                    let paths = self.shell_paths_from_settings();
                    match crate::script::run_slot_script(
                        cmd,
                        slot.script_shell.as_deref(),
                        &paths,
                    ) {
                        Ok(()) => {
                            let name = slot.label.as_deref().unwrap_or("Script");
                            self.set_status(SharedString::from(format!("Lancé : {name}")));
                        }
                        Err(e) => {
                            self.show_error(format!("Script : {e:#}"));
                        }
                    }
                } else {
                    self.set_status(SharedString::from(
                        "Aucun script — mode Édition → Script",
                    ));
                }
            }
            SlotKind::App => {
                if let Some(app) = self.rc() {
                    app.run_app_slot(slot);
                }
            }
            SlotKind::Obs => {
                if let Some(app) = self.rc() {
                    app.run_obs_slot(slot);
                }
            }
            SlotKind::Empty => {}
        }
        Ok(())
    }

    fn handle_volume(&self, v: f32) -> Result<()> {
        self.repo.set_setting("global_volume", &v.to_string())?;
        self.audio.lock().unwrap().set_global_volume(v);
        Ok(())
    }

    fn toggle_edit(&self) {
        // Le bandeau de la barre du haut explique le mode : pas de message en plus.
        let mut m = self.edit_mode.borrow_mut();
        *m = !*m;
        self.ui.set_edit_mode(*m);
    }

    /// Glisser-déposer en mode édition : déplace la touche (échange avec la case d'arrivée).
    fn move_slot(&self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        let at_root = self.nav.borrow().is_at_root();
        let reserved = |(r, c): (i32, i32)| crate::navigation::is_reserved_slot(r, c, at_root);
        if reserved(from) || reserved(to) {
            self.set_status(SharedString::from(crate::i18n::tr(
                "Home and Back keys stay in place (Settings → Grid to hide them).",
                "Les touches Accueil et Retour restent en place (Réglages → Grille pour les masquer).",
            )));
            return Ok(());
        }
        let page_id = self.nav.borrow().current();
        self.repo.swap_slots(page_id, from, to)?;
        self.refresh_grid()
    }

    fn nav_back(&self) -> Result<()> {
        self.nav.borrow_mut().pop();
        self.refresh_grid()
    }

    /// Remonte jusqu'à l'élément `index` du fil d'Ariane (0 = accueil).
    fn nav_to(&self, index: i32) -> Result<()> {
        if index < 0 {
            return Ok(());
        }
        self.nav.borrow_mut().truncate(index as usize + 1);
        self.refresh_grid()
    }

    /// Joue un son et affiche son nom + progression dans la barre de lecture.
    fn play_sound(&self, sound: &crate::db::Sound, slot_volume: f32, title: &str) -> Result<()> {
        self.play_sound_for_key(sound, slot_volume, title, None, crate::audio::RepeatMode::Default, crate::audio::PlayOptions::default())
    }

    /// Joue le son d'une touche ; `key` identifie la touche pour son comportement au rappui
    /// (recommencer, superposer ou arrêter).
    fn play_sound_for_key(
        &self,
        sound: &crate::db::Sound,
        slot_volume: f32,
        title: &str,
        key: Option<&str>,
        repeat: crate::audio::RepeatMode,
        opts: crate::audio::PlayOptions,
    ) -> Result<()> {
        let outcome = self.audio.lock().unwrap().play_key(
            &sound.file_path,
            sound.volume_linear,
            sound.loudness_gain_db,
            slot_volume,
            key,
            repeat,
            opts,
        )?;
        let total = match outcome {
            crate::audio::PlayOutcome::Started(total) => total,
            crate::audio::PlayOutcome::Stopped => {
                // Mode « Arrêter » : la barre de lecture se vide si plus rien ne joue.
                if !self.audio.lock().unwrap().is_playing() {
                    self.playback_timer.stop();
                    self.ui.set_now_playing(SharedString::new());
                    self.ui.set_playback_progress(0.0);
                }
                return Ok(());
            }
        };
        let total = total.or_else(|| {
            sound
                .duration_ms
                .filter(|ms| *ms > 0)
                .map(|ms| Duration::from_millis(ms as u64))
        });
        self.ui.set_now_playing(SharedString::from(title));
        self.ui.set_playback_progress(0.0);

        let weak_ui = self.ui.as_weak();
        let audio = self.audio.clone();
        let weak_timer = Rc::downgrade(&self.playback_timer);
        self.playback_timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
            let Some(ui) = weak_ui.upgrade() else { return };
            let (playing, pos) = match audio.lock() {
                Ok(e) => (e.is_playing(), e.last_position()),
                Err(_) => (false, None),
            };
            if !playing {
                ui.set_now_playing(SharedString::new());
                ui.set_playback_progress(0.0);
                if let Some(t) = weak_timer.upgrade() {
                    t.stop();
                }
                return;
            }
            if let (Some(pos), Some(total)) = (pos, total) {
                if total.as_secs_f32() > 0.0 {
                    ui.set_playback_progress((pos.as_secs_f32() / total.as_secs_f32()).min(1.0));
                }
            }
        });
        Ok(())
    }

    fn stop_audio(&self) {
        self.audio.lock().unwrap().stop_all();
        self.playback_timer.stop();
        self.ui.set_now_playing(SharedString::new());
        self.ui.set_playback_progress(0.0);
    }

    /// Coupe le son (volume 0) ou rétablit le volume d'avant.
    fn toggle_mute(&self) -> Result<()> {
        let current = self.ui.get_global_volume();
        let next = if current > 0.001 {
            *self.volume_before_mute.borrow_mut() = current;
            0.0
        } else {
            let prev = *self.volume_before_mute.borrow();
            if prev > 0.001 { prev } else { 0.7 }
        };
        self.ui.set_global_volume(next);
        self.handle_volume(next)
    }

    /// Enregistre et applique tous les réglages du panneau. Appelé à chaque modification
    /// (enregistrement automatique, pas de bouton Sauver).
    fn apply_settings(&self) -> Result<()> {
        let policy = self.ui.get_settings_policy().to_string();
        let max_ch: u32 = self
            .ui
            .get_settings_max_channels()
            .parse()
            .unwrap_or(3);
        let cap_s: u64 = self
            .ui
            .get_settings_capture_max_s()
            .parse()
            .unwrap_or(60);

        self.repo.set_setting("audio_policy", &policy)?;
        self.repo.set_setting("max_channels", &max_ch.to_string())?;
        // Valeur LUFS saisie à la main : on n'enregistre que si elle est valide (frappe en cours).
        if let Ok(lufs) = self.ui.get_settings_lufs().trim().replace(',', ".").parse::<f32>() {
            if (-40.0..=-5.0).contains(&lufs) {
                self.repo.set_setting("normalize_target_lufs", &lufs.to_string())?;
                self.pipeline.set_target_lufs(lufs);
            }
        }
        self.repo
            .set_setting("capture_max_duration_ms", &(cap_s * 1000).to_string())?;
        let always_on_top = self.ui.get_settings_always_on_top();
        self.repo
            .set_setting("always_on_top", if always_on_top { "1" } else { "0" })?;
        let grid_shortcuts = self.ui.get_settings_grid_shortcuts_enabled();
        self.repo.set_setting(
            "grid_shortcuts_enabled",
            if grid_shortcuts { "1" } else { "0" },
        )?;
        *self.grid_shortcuts_enabled.borrow_mut() = grid_shortcuts;
        let show_letters = self.ui.get_settings_show_shortcut_labels();
        self.repo
            .set_setting("show_shortcut_labels", if show_letters { "1" } else { "0" })?;
        self.ui.set_show_shortcut_labels(show_letters && grid_shortcuts);
        let lang = crate::i18n::Lang::from_setting(&self.ui.get_settings_language());
        let lang_changed = lang != crate::i18n::current();
        self.repo.set_setting("ui_language", lang.as_setting())?;
        self.apply_always_on_top(always_on_top);
        self.save_shell_path_settings()?;
        self.save_obs_settings()?;

        let pol = crate::db::AudioPolicy::from_setting(&policy);
        self.audio.lock().unwrap().set_policy(pol, max_ch);
        self.save_output_device_setting()?;
        self.save_second_output_setting()?;
        self.apply_grid_settings()?;
        // Raccourcis globaux : enregistrés puis réappliqués (combinaison ou activation changée).
        self.repo.set_setting(
            "global_hotkeys_enabled",
            if self.ui.get_settings_global_hotkeys() { "1" } else { "0" },
        )?;
        self.repo.set_setting(
            "global_hotkeys_modifiers",
            crate::global_hotkeys::Modifiers::from_setting(&self.ui.get_settings_global_modifiers()).as_setting(),
        )?;
        self.refresh_global_hotkeys();

        if lang_changed {
            // Langue appliquée tout de suite : textes de l'interface + libellés construits en Rust.
            crate::i18n::apply_slint(lang);
            self.populate_output_devices_ui();
            self.refresh_grid()?;
        }
        Ok(())
    }

    fn library_add_file(&self) -> Result<()> {
        let file = rfd::FileDialog::new()
            .set_title(crate::i18n::rfd_add_sound())
            .add_filter(
                crate::i18n::rfd_audio_files(),
                &["wav", "WAV", "mp3", "MP3", "ogg", "flac", "m4a", "aac"],
            )
            .pick_file();
        let Some(path) = file else { return Ok(()) };
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Son".into());
        let (mut sound, _) = self
            .pipeline
            .import_file(&path, &title, None, None, "import")?;
        sound.id = self.repo.insert_sound(&sound)?;
        // Import depuis l'éditeur de touche : le nouveau son est choisi directement.
        if self.ui.get_show_slot_editor() {
            self.ui.set_library_query("".into());
            self.sync_slot_editor_sound(Some(sound.id))?;
        }
        self.refresh_library()?;
        self.set_status(SharedString::from(crate::i18n::tr(
            &format!("Added: {}", sound.title),
            &format!("Ajouté : {}", sound.title),
        )));
        Ok(())
    }

    fn library_delete(&self, id: i64) -> Result<()> {
        let sound = self.repo.get_sound(id)?;
        let n = self.repo.count_slots_using_sound(sound.id)?;
        if n > 0 {
            self.show_error(crate::i18n::tr(
                &format!("« {} » is used by {n} key(s): change those keys first.", sound.title),
                &format!("« {} » est utilisé par {n} touche(s) : modifiez-les d'abord.", sound.title),
            ));
            return Ok(());
        }
        self.repo.delete_sound(sound.id)?;
        let path = self.paths.sounds.join(&sound.file_path);
        let _ = std::fs::remove_file(path);
        self.refresh_library()?;
        self.set_status(SharedString::from(crate::i18n::tr(
            &format!("Deleted: {}", sound.title),
            &format!("Supprimé : {}", sound.title),
        )));
        Ok(())
    }

    fn library_play(&self, id: i64) -> Result<()> {
        let sound = self.repo.get_sound(id)?;
        self.play_sound(&sound, 1.0, &sound.title)
    }

    /// Ouvre la découpe sur ce son ; l'extrait est enregistré comme un nouveau son.
    fn library_trim(&self, id: i64) -> Result<()> {
        let sound = self.repo.get_sound(id)?;
        let path = self.paths.sounds.join(&sound.file_path);
        self.prepare_clip_editor();
        self.ui
            .set_clip_source_path(path.display().to_string().into());
        self.ui.set_clip_title(SharedString::from(crate::i18n::tr(
            &format!("{} (extract)", sound.title),
            &format!("{} (extrait)", sound.title),
        )));
        self.load_clip_source(&path)?;
        self.open_utility_modal(UtilityModal::ClipEditor);
        Ok(())
    }

    fn slot_editor_save(&self) -> Result<()> {
        let Some((row, col)) = *self.editing_slot.borrow() else {
            return Ok(());
        };
        let page_id = self.nav.borrow().current();
        let kind = SlotKind::from_str(self.ui.get_slot_editor_kind().as_str());
        let label = self.ui.get_slot_editor_label().to_string();
        let existing = self
            .repo
            .list_slots(page_id)?
            .into_iter()
            .find(|s| s.row == row && s.col == col);

        let sound_id = if kind == SlotKind::Sound || kind == SlotKind::Alarm {
            self.editor_sound_id()?
        } else {
            None
        };

        let child_page_id = if kind == SlotKind::Folder {
            let child_id = self.resolve_folder_child_id(page_id, &existing, &label)?;
            let page_name = folder_page_name(&label);
            self.repo.update_page_name(child_id, &page_name)?;
            Some(child_id)
        } else {
            None
        };

        let (script_command, script_shell) = if kind == SlotKind::Script {
            let cmd = self.ui.get_slot_editor_script().to_string();
            let shell = self.ui.get_slot_editor_script_shell().to_string();
            if cmd.trim().is_empty() {
                (None, None)
            } else {
                (
                    Some(cmd),
                    Some(if shell.trim().is_empty() {
                        default_script_shell().to_string()
                    } else {
                        shell
                    }),
                )
            }
        } else {
            (None, None)
        };

        let alarm_mode = if kind == SlotKind::Alarm {
            self.ui.get_slot_editor_alarm_mode().to_string()
        } else {
            "clock".to_string()
        };

        let (alarm_time, alarm_minutes, alarm_armed, alarm_armed_at_ms) = if kind == SlotKind::Alarm {
            if is_timer_mode(&alarm_mode) {
                let mins = self
                    .parse_editor_alarm_minutes()
                    .or_else(|| existing.as_ref().and_then(|s| s.alarm_minutes))
                    .unwrap_or(10);
                (
                    None,
                    Some(mins),
                    existing.as_ref().map(|s| s.alarm_armed).unwrap_or(false),
                    existing.as_ref().and_then(|s| s.alarm_armed_at_ms),
                )
            } else {
                let h = self.ui.get_slot_editor_alarm_hour_index();
                let m = self.ui.get_slot_editor_alarm_minute_index();
                let Some(at) = alarm_time_from_indices(h, m) else {
                    self.set_status(SharedString::from("Heure invalide"));
                    return Ok(());
                };
                (Some(at), None, false, None)
            }
        } else {
            (None, None, false, None)
        };
        let alarm_status_msg = if kind == SlotKind::Alarm {
            if is_timer_mode(&alarm_mode) {
                format!(
                    "Minuteur {} min — clic touche en lecture pour activer",
                    alarm_minutes.unwrap_or(0)
                )
            } else {
                format!(
                    "Alarme enregistrée — sonnera à {}",
                    alarm_time.as_deref().unwrap_or("?")
                )
            }
        } else {
            String::new()
        };

        let appearance = self.ui.get_slot_editor_appearance().to_string();
        let (slot_appearance, image_path, color_hex) = if kind == SlotKind::Empty {
            (
                "color".to_string(),
                None,
                NEUTRAL_SLOT_COLOR.to_string(),
            )
        } else if is_image_appearance(&appearance) {
            let Some(name) = self.resolve_slot_image_filename(&existing) else {
                self.set_status(SharedString::from(
                    "Mode image : fichier, bibliotheque ou URL puis Sauver",
                ));
                return Ok(());
            };
            (
                "image".to_string(),
                Some(name),
                NEUTRAL_SLOT_COLOR.to_string(),
            )
        } else {
            let icon_id = self.ui.get_slot_editor_icon().to_string();
            let path = if icon_id.trim().is_empty() {
                None
            } else {
                Some(icon_id)
            };
            let hex = normalize_color_hex(&self.ui.get_slot_editor_color().to_string());
            ("color".to_string(), path, hex)
        };

        let slot = Slot {
            page_id,
            row,
            col,
            kind,
            label: if label.is_empty() {
                None
            } else {
                Some(label.clone())
            },
            image_path,
            slot_appearance,
            sound_id: if kind == SlotKind::Sound || kind == SlotKind::Alarm {
                sound_id
            } else {
                None
            },
            child_page_id,
            slot_volume: if kind == SlotKind::Sound {
                self.ui.get_slot_editor_volume().clamp(0.0, 1.5)
            } else {
                existing.as_ref().map(|s| s.slot_volume).unwrap_or(1.0)
            },
            color_hex: Some(color_hex),
            script_command,
            script_shell,
            alarm_time,
            alarm_mode,
            alarm_minutes,
            alarm_armed,
            alarm_armed_at_ms,
            shortcut_key: match self.editor_shortcut_key_for_save(row, col, existing.as_ref()) {
                Ok(key) => key,
                Err(conflict) => {
                    self.ui
                        .set_slot_editor_shortcut_error(conflict.message().into());
                    return Ok(());
                }
            },
            repeat_mode: if kind == SlotKind::Sound {
                crate::audio::RepeatMode::from_setting(Some(self.ui.get_slot_editor_repeat_mode().as_str()))
                    .as_setting()
                    .map(str::to_string)
            } else {
                None
            },
            loop_playback: kind == SlotKind::Sound && self.ui.get_slot_editor_loop(),
            fade_in_ms: if kind == SlotKind::Sound { self.ui.get_slot_editor_fade_in() } else { 0 },
            fade_out_ms: if kind == SlotKind::Sound { self.ui.get_slot_editor_fade_out() } else { 0 },
            app_target: if kind == SlotKind::App {
                let custom = self.ui.get_slot_editor_app_custom().trim().to_string();
                let picked = self.ui.get_slot_editor_app_target().trim().to_string();
                Some(if custom.is_empty() { picked } else { custom }).filter(|t| !t.is_empty())
            } else {
                None
            },
            app_focus: kind != SlotKind::App || self.ui.get_slot_editor_app_focus(),
            obs_action: (kind == SlotKind::Obs).then(|| self.ui.get_slot_editor_obs_action().to_string()),
            obs_target: (kind == SlotKind::Obs)
                .then(|| self.ui.get_slot_editor_obs_target().trim().to_string())
                .filter(|t| !t.is_empty()),
            obs_source: (kind == SlotKind::Obs && self.ui.get_slot_editor_obs_action() == "source")
                .then(|| self.ui.get_slot_editor_obs_source().trim().to_string())
                .filter(|t| !t.is_empty()),
        };
        self.repo.upsert_slot(&slot)?;
        self.close_slot_editor();
        self.refresh_grid()?;
        if kind == SlotKind::Folder {
            let name = folder_page_name(&label);
            self.set_status(SharedString::from(format!(
                "Dossier « {name} » — en Lecture, cliquez la touche pour ouvrir"
            )));
        } else if kind == SlotKind::Alarm {
            self.set_status(SharedString::from(alarm_status_msg));
        } else {
            self.set_status(SharedString::from("Bouton enregistré"));
        }
        Ok(())
    }

    fn resolve_folder_child_id(
        &self,
        page_id: i64,
        existing: &Option<Slot>,
        label: &str,
    ) -> Result<i64> {
        if let Some(s) = existing {
            if let Some(cid) = s.child_page_id {
                return Ok(cid);
            }
        }
        let name = folder_page_name(label);
        self.repo.create_child_page(page_id, &name)
    }

    fn create_folder_page(&self) -> Result<()> {
        let _ = self.slot_editor_save();
        Ok(())
    }

    fn prepare_clip_editor(&self) {
        self.ui.set_clip_source_path("".into());
        self.ui.set_clip_title("".into());
        self.ui.set_clip_duration_secs(0.0);
        self.ui.set_clip_range_start(0.0);
        self.ui.set_clip_range_end(1.0);
        self.ui.set_clip_waveform(ModelRc::new(VecModel::from(Vec::<f32>::new())));
        self.ui.set_clip_status_msg("".into());
        self.sync_clip_range_labels();
    }

    fn cleanup_url_preview(&self) {
        if let Some(path) = self.url_preview_wav.lock().ok().and_then(|mut g| g.take()) {
            let _ = std::fs::remove_file(&path);
        }
    }

    fn prepare_url_clip(&self) {
        self.cleanup_url_preview();
        self.ui.set_url_input("".into());
        self.ui.set_url_title("".into());
        self.ui.set_url_duration_secs(0.0);
        self.ui.set_url_range_start(0.0);
        self.ui.set_url_range_end(1.0);
        self.ui
            .set_url_waveform(ModelRc::new(VecModel::from(Vec::<f32>::new())));
        self.ui.set_url_bypass_limit(false);
        self.ui.set_url_loading(false);
        self.ui.set_url_status_msg("".into());
        self.ui.set_url_status_msg("".into());
        self.sync_url_range_labels();
    }

    fn sync_url_range_labels(&self) {
        sync_url_range_labels_ui(&self.ui);
    }

    fn url_load(self: &Rc<Self>) {
        if self.ui.get_url_loading() {
            return;
        }
        let url = self.ui.get_url_input().to_string();
        self.ui.set_url_status_msg("".into());
        if url.trim().is_empty() {
            self.ui
                .set_url_status_msg(crate::i18n::url_need_url().into());
            return;
        }
        let bypass = self.ui.get_url_bypass_limit();

        let info = match probe_url_info(&self.paths, url.trim()) {
            Ok(info) => info,
            Err(e) => {
                self.ui
                    .set_url_status_msg(format!("{e:#}").into());
                return;
            }
        };
        let duration = info.duration_secs.max(0.0);

        if duration > URL_DEFAULT_MAX_DURATION_SECS && !bypass {
            self.ui.set_url_status_msg(
                crate::i18n::url_too_long(&format_clip_time(duration)).into(),
            );
            return;
        }

        self.cleanup_url_preview();
        self.ui.set_url_duration_secs(0.0);
        self.ui
            .set_url_waveform(ModelRc::new(VecModel::from(Vec::<f32>::new())));
        self.ui.set_url_loading(true);
        if duration > URL_DEFAULT_MAX_DURATION_SECS {
            self.ui
                .set_url_status_msg(crate::i18n::url_downloading_long(&format_clip_time(duration)).into());
        } else {
            self.ui
                .set_url_status_msg(crate::i18n::url_downloading().into());
        }

        let weak_ui = self.ui.as_weak();
        let url_preview = self.url_preview_wav.clone();
        let paths = self.paths.clone();
        let url_trimmed = url.trim().to_string();
        let probe_info = info;

        std::thread::spawn(move || {
            let result: Result<(PathBuf, ClipSourceInfo), anyhow::Error> = (|| {
                let path = download_url_audio_full(&paths, &url_trimmed)?;
                let analyzed = analyze_clip_source(&paths, path.as_path())?;
                Ok((path, analyzed))
            })();

            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = weak_ui.upgrade() else {
                    return;
                };
                ui.set_url_loading(false);
                match result {
                    Err(e) => {
                        ui.set_url_status_msg(format!("{e:#}").into());
                    }
                    Ok((path, analyzed)) => {
                        finish_url_load(&ui, &url_preview, probe_info, path, analyzed);
                    }
                }
            });
        });
    }

    fn url_preview_selection(&self) -> Result<()> {
        let path = self
            .url_preview_wav
            .lock()
            .map_err(|_| anyhow::anyhow!("verrou URL"))?
            .clone()
            .context("Chargez d'abord l'URL")?;
        let duration = self.ui.get_url_duration_secs() as f64;
        if duration <= 0.0 {
            return Ok(());
        }
        let (start, end) = range_to_seconds(
            duration,
            self.ui.get_url_range_start(),
            self.ui.get_url_range_end(),
        );
        self.audio.lock().unwrap().play_file_segment(
            path.as_path(),
            start,
            end,
        )?;
        self.set_status(SharedString::from(format!(
            "Lecture {start} → {end}",
            start = format_clip_time(start),
            end = format_clip_time(end)
        )));
        Ok(())
    }

    fn clip_browse(&self) -> Result<()> {
        let file = rfd::FileDialog::new()
            .set_title(crate::i18n::rfd_clip_source())
            .add_filter(
                "Audio",
                &["wav", "mp3", "ogg", "flac", "m4a", "aac", "WAV", "MP3"],
            )
            .pick_file();
        let Some(path) = file else {
            return Ok(());
        };
        self.ui
            .set_clip_source_path(path.display().to_string().into());
        if self.ui.get_clip_title().trim().is_empty() {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Clip".into());
            self.ui.set_clip_title(stem.into());
        }
        self.load_clip_source(path.as_path())?;
        Ok(())
    }

    fn load_clip_source(&self, path: &std::path::Path) -> Result<()> {
        self.ui.set_clip_status_msg("".into());
        let info = analyze_clip_source(&self.paths, path)?;
        let duration = info.duration_secs.max(0.1);
        self.ui.set_clip_duration_secs(duration as f32);
        self.ui
            .set_clip_waveform(ModelRc::new(VecModel::from(info.peaks)));
        self.ui.set_clip_range_start(0.0);
        let end_ratio = (5.0f64 / duration).min(1.0) as f32;
        self.ui.set_clip_range_end(end_ratio.max(0.05));
        self.sync_clip_range_labels();
        Ok(())
    }

    fn sync_clip_range_labels(&self) {
        let duration = self.ui.get_clip_duration_secs() as f64;
        let (start, end) = range_to_seconds(
            duration,
            self.ui.get_clip_range_start(),
            self.ui.get_clip_range_end(),
        );
        self.ui
            .set_clip_start_label(SharedString::from(format_clip_time(start)));
        self.ui
            .set_clip_end_label(SharedString::from(format_clip_time(end)));
    }

    fn clip_preview_selection(&self) -> Result<()> {
        let path = self.ui.get_clip_source_path();
        if path.is_empty() {
            self.set_status(SharedString::from("Choisissez un fichier audio"));
            return Ok(());
        }
        let duration = self.ui.get_clip_duration_secs() as f64;
        if duration <= 0.0 {
            return Ok(());
        }
        let (start, end) = range_to_seconds(
            duration,
            self.ui.get_clip_range_start(),
            self.ui.get_clip_range_end(),
        );
        self.audio.lock().unwrap().play_file_segment(
            PathBuf::from(path.as_str()).as_path(),
            start,
            end,
        )?;
        self.set_status(SharedString::from(format!(
            "Lecture {start} → {end}",
            start = format_clip_time(start),
            end = format_clip_time(end)
        )));
        Ok(())
    }

    fn clip_export(&self) -> Result<()> {
        let path = self.ui.get_clip_source_path();
        if path.is_empty() {
            self.set_status(SharedString::from("Choisissez un fichier audio"));
            return Ok(());
        }
        let mut title = self.ui.get_clip_title().to_string();
        if title.trim().is_empty() {
            self.set_status(SharedString::from("Donnez un nom au son"));
            return Ok(());
        }
        title = title.trim().to_string();
        let duration = self.ui.get_clip_duration_secs() as f64;
        let (start, end) = range_to_seconds(
            duration.max(0.1),
            self.ui.get_clip_range_start(),
            self.ui.get_clip_range_end(),
        );
        self.set_status(SharedString::from("Découpe en cours…"));
        let (mut sound, _) = self.pipeline.import_file(
            PathBuf::from(path.as_str()).as_path(),
            &title,
            Some(start),
            Some(end),
            "clip_local",
        )?;
        sound.id = self.repo.insert_sound(&sound)?;
        self.refresh_library()?;
        self.close_utility_modal(UtilityModal::ClipEditor);
        self.set_status(SharedString::from(format!("Ajouté à la bibliothèque : {title}")));
        Ok(())
    }

    fn url_extract(&self) -> Result<()> {
        let path = self
            .url_preview_wav
            .lock()
            .map_err(|_| anyhow::anyhow!("verrou URL"))?
            .clone()
            .context("Chargez d'abord l'URL (bouton Charger)")?;
        let mut title = self.ui.get_url_title().to_string();
        if title.trim().is_empty() {
            self.set_status(SharedString::from("Donnez un nom au son"));
            return Ok(());
        }
        title = title.trim().to_string();
        let duration = self.ui.get_url_duration_secs() as f64;
        if duration <= 0.0 {
            self.set_status(SharedString::from("Chargez d'abord l'URL"));
            return Ok(());
        }
        let (start, end) = range_to_seconds(
            duration,
            self.ui.get_url_range_start(),
            self.ui.get_url_range_end(),
        );
        self.set_status(SharedString::from("Découpe et import en cours…"));
        let (mut sound, _) = self.pipeline.import_file(
            path.as_path(),
            &title,
            Some(start),
            Some(end),
            "clip_url",
        )?;
        sound.id = self.repo.insert_sound(&sound)?;
        self.cleanup_url_preview();
        self.ui.set_url_duration_secs(0.0);
        self.refresh_library()?;
        self.close_utility_modal(UtilityModal::UrlClip);
        self.set_status(SharedString::from(format!("Ajouté à la bibliothèque : {title}")));
        Ok(())
    }

    fn capture_toggle(self: &Rc<Self>) -> Result<()> {
        let state = self.ui.get_capture_state();
        if state.as_str() == "recording" {
            self.stop_recording()?;
        } else if state.as_str() == "ready" {
            self.discard_capture_file();
            self.reset_capture_ui();
            self.start_recording()?;
        } else {
            self.start_recording()?;
        }
        Ok(())
    }

    fn reset_capture_ui(&self) {
        self.stop_capture_poll();
        *self.recording.borrow_mut() = None;
        self.ui.set_capture_state("idle".into());
        self.ui.set_capture_timer("00:00".into());
        self.ui
            .set_capture_duration_label(SharedString::from(crate::i18n::duration_placeholder()));
        self.ui.set_capture_level(0.0);
        self.ui.set_capture_can_save(false);
    }

    fn start_capture_poll(self: &Rc<Self>) {
        self.stop_capture_poll();
        let weak = Rc::downgrade(self);
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, Duration::from_millis(200), move || {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let (ms, level) = {
                let guard = app.recording.borrow();
                let Some(session) = guard.as_ref() else {
                    return;
                };
                (session.elapsed_ms(), session.level_rms())
            };
            let max_ms = app.repo.capture_max_duration_ms().unwrap_or(60_000);
            app.ui
                .set_capture_timer(SharedString::from(format_mm_ss(ms)));
            app.ui.set_capture_level(level);
            app.ui.set_capture_duration_label(SharedString::from(
                crate::i18n::duration_label(&format_mm_ss(ms)),
            ));
            if ms >= max_ms {
                app.report(app.stop_recording());
            }
        });
        *self.capture_poll.borrow_mut() = Some(timer);
    }

    fn stop_capture_poll(&self) {
        if let Some(timer) = self.capture_poll.borrow_mut().take() {
            timer.stop();
        }
    }

    fn start_recording(self: &Rc<Self>) -> Result<()> {
        if *self.capture_saving.borrow() {
            return Ok(());
        }
        self.discard_capture_file();
        let source = CaptureSource::from_setting(&self.ui.get_capture_source().to_string());
        if source == CaptureSource::SystemLoopback && !CaptureSource::loopback_available() {
            self.show_error(crate::i18n::tr(
                "PC output capture is not available on this system",
                "Capture de la sortie PC indisponible sur ce système",
            ));
            return Ok(());
        }
        let device = self
            .repo
            .get_setting(source.device_setting_key())?
            .unwrap_or_default();
        let session = RecordingSession::start(source, Some(device.as_str())).map_err(|e| {
            let what = if source == CaptureSource::SystemLoopback {
                crate::i18n::tr("PC output capture", "Capture sortie PC")
            } else {
                crate::i18n::tr("Microphone", "Micro")
            };
            anyhow::anyhow!("{what} : {e:#}")
        })?;
        *self.recording.borrow_mut() = Some(session);
        self.ui.set_capture_state("recording".into());
        self.ui.set_capture_can_save(false);
        self.ui.set_capture_timer("00:00".into());
        self.ui
            .set_capture_duration_label(SharedString::from(crate::i18n::duration_zero()));
        self.start_capture_poll();
        Ok(())
    }

    /// Remplit la liste des périphériques de la source courante (index 0 = défaut système).
    fn refresh_capture_devices(&self, source: CaptureSource) {
        let saved = self
            .repo
            .get_setting(source.device_setting_key())
            .ok()
            .flatten()
            .unwrap_or_default();
        let devices = crate::capture::list_devices(source);
        let mut items: Vec<SharedString> = vec![SharedString::from(crate::i18n::tr(
            "System default",
            "Défaut du système",
        ))];
        items.extend(devices.iter().map(|d| SharedString::from(d.as_str())));
        let mut index = 0;
        let mut hint_device = None;
        if !saved.trim().is_empty() {
            match devices.iter().position(|d| d == &saved) {
                Some(i) => {
                    index = i as i32 + 1;
                    hint_device = Some(saved.clone());
                }
                None => {
                    // Périphérique mémorisé absent : on l'affiche quand même pour que l'erreur soit claire.
                    items.push(SharedString::from(format!(
                        "{saved} ({})",
                        crate::i18n::tr("not connected", "non connecté")
                    )));
                    index = items.len() as i32 - 1;
                    hint_device = Some(saved.clone());
                }
            }
        }
        self.ui
            .set_capture_devices(ModelRc::new(VecModel::from(items)));
        self.ui.set_capture_device_index(index);
        self.ui.set_capture_device_hint(SharedString::from(capture_source_label(
            source,
            hint_device.as_deref(),
        )));
    }

    fn set_capture_device(&self, index: i32) {
        let source = CaptureSource::from_setting(&self.ui.get_capture_source());
        let devices = crate::capture::list_devices(source);
        let name = if index <= 0 {
            String::new()
        } else {
            match devices.get(index as usize - 1) {
                Some(n) => n.clone(),
                // Entrée « non connecté » : on garde le réglage tel quel.
                None => return,
            }
        };
        self.report(self.repo.set_setting(source.device_setting_key(), &name));
        self.refresh_capture_devices(source);
    }

    fn set_capture_source(&self, raw: &str) {
        let source = CaptureSource::from_setting(raw);
        if source == CaptureSource::SystemLoopback && !CaptureSource::loopback_available() {
            self.show_error(crate::i18n::tr(
                "PC output capture is not available on this system",
                "Capture de la sortie PC indisponible sur ce système",
            ));
            return;
        }
        if self.recording.borrow().is_some() {
            return;
        }
        self.ui
            .set_capture_source(SharedString::from(source.as_setting()));
        self.report(self.repo.set_setting("capture_source", source.as_setting()));
        self.refresh_capture_devices(source);
    }

    fn sync_capture_source_ui(&self) -> Result<()> {
        self.ui
            .set_capture_loopback_available(CaptureSource::loopback_available());
        let stored = self
            .repo
            .get_setting("capture_source")?
            .unwrap_or_else(|| "microphone".to_string());
        let source = CaptureSource::from_setting(&stored);
        self.ui
            .set_capture_source(SharedString::from(source.as_setting()));
        self.refresh_capture_devices(source);
        Ok(())
    }

    fn stop_recording(&self) -> Result<()> {
        self.stop_capture_poll();
        let session = self.recording.borrow_mut().take();
        let Some(session) = session else {
            return Ok(());
        };
        let min_ms = self.repo.capture_min_duration_ms()?;
        let elapsed = session.elapsed_ms();
        let source = CaptureSource::from_setting(&self.ui.get_capture_source());
        let result = session.stop();
        if elapsed < min_ms {
            self.reset_capture_ui();
            self.set_status(SharedString::from(crate::i18n::tr(
                &format!("Too short (min. {} s) — try again", (min_ms + 999) / 1000),
                &format!("Trop court (min. {} s) — recommencez", (min_ms + 999) / 1000),
            )));
            return Ok(());
        }
        let mut captured = match result {
            Ok(c) => c,
            Err(e) => {
                self.reset_capture_ui();
                return Err(e);
            }
        };
        captured.trim_silence(150);
        let dur = captured.duration_ms();
        let silent = captured.is_silent();
        let wav = self.paths.temp.join(format!("cap_{}.wav", uuid::Uuid::new_v4()));
        captured.write_wav(&wav)?;
        *self.last_capture_wav.borrow_mut() = Some(wav);
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.ui
            .set_capture_title(SharedString::from(format!("capture_{ts}")));
        self.ui.set_capture_state("ready".into());
        self.ui
            .set_capture_timer(SharedString::from(format_mm_ss(dur)));
        self.ui.set_capture_duration_label(SharedString::from(
            crate::i18n::duration_label(&format_mm_ss(dur)),
        ));
        self.ui.set_capture_level(0.0);
        self.ui.set_capture_can_save(true);
        if silent {
            let msg = if source == CaptureSource::SystemLoopback {
                crate::i18n::tr(
                    "Nothing was heard on this output. Check that the browser / video plays on the selected output (Windows sound settings → App volume) and is not muted, then REC again.",
                    "Aucun son reçu sur cette sortie. Vérifiez que le navigateur / la vidéo joue bien sur la sortie choisie (Paramètres son Windows → Volume des applications) et n'est pas en sourdine, puis refaites REC.",
                )
            } else {
                crate::i18n::tr(
                    "The recording is silent. Check the selected microphone, that it is not muted and that Windows allows apps to use it (Privacy → Microphone).",
                    "L'enregistrement est silencieux. Vérifiez le micro choisi, qu'il n'est pas coupé et que Windows autorise les applis à l'utiliser (Confidentialité → Microphone).",
                )
            };
            self.show_error(msg);
        } else {
            self.set_status(SharedString::from(crate::i18n::tr(
                "Recording done — check the name, then Save",
                "Enregistrement terminé — vérifiez le nom puis Sauver",
            )));
        }
        Ok(())
    }

    fn discard_capture_file(&self) {
        if let Some(path) = self.last_capture_wav.borrow_mut().take() {
            let _ = std::fs::remove_file(path);
        }
    }

    fn cancel_capture(&self) {
        self.stop_capture_poll();
        *self.recording.borrow_mut() = None;
        if *self.capture_saving.borrow() {
            // La normalisation en cours se termine en arrière-plan.
            return;
        }
        self.discard_capture_file();
        self.reset_capture_ui();
        self.ui.set_capture_title("".into());
    }

    fn capture_save(self: &Rc<Self>) -> Result<()> {
        if *self.capture_saving.borrow() {
            return Ok(());
        }
        if self.ui.get_capture_state().as_str() != "ready" {
            self.set_status(SharedString::from(crate::i18n::tr(
                "Press REC then Stop before saving",
                "REC puis Stop avant de sauver",
            )));
            return Ok(());
        }
        let title = self.ui.get_capture_title().trim().to_string();
        if title.is_empty() {
            self.show_error(crate::i18n::tr(
                "Give the recording a name",
                "Donnez un nom à l'enregistrement",
            ));
            return Ok(());
        }
        // On retire le fichier de l'état pour qu'une annulation ne le supprime pas pendant ffmpeg.
        let Some(wav) = self.last_capture_wav.borrow_mut().take() else {
            self.set_status(SharedString::from(crate::i18n::tr(
                "No recording — REC then Stop",
                "Aucun enregistrement — REC puis Stop",
            )));
            return Ok(());
        };

        *self.capture_saving.borrow_mut() = true;
        self.ui.set_capture_state("saving".into());
        self.ui.set_capture_can_save(false);

        let pipeline = SoundPipeline::new(self.paths.clone(), self.pipeline.target_lufs());
        let wav_bg = wav.clone();
        let title_bg = title.clone();
        self.run_in_background(
            move || pipeline.import_file(&wav_bg, &title_bg, None, None, "capture"),
            move |app, result| {
                *app.capture_saving.borrow_mut() = false;
                let saved = result.and_then(|(mut sound, _)| {
                    sound.id = app.repo.insert_sound(&sound)?;
                    Ok(())
                });
                match saved {
                    Ok(()) => {
                        let _ = std::fs::remove_file(&wav);
                        app.report(app.refresh_library());
                        if app.ui.get_show_capture() {
                            app.close_utility_modal(UtilityModal::Capture);
                        }
                        app.reset_capture_ui();
                        app.ui.set_capture_title("".into());
                        app.set_status(SharedString::from(crate::i18n::tr(
                            &format!("Added to the library: {title}"),
                            &format!("Ajouté à la bibliothèque : {title}"),
                        )));
                    }
                    Err(e) => {
                        // On garde l'enregistrement pour pouvoir réessayer.
                        *app.last_capture_wav.borrow_mut() = Some(wav);
                        app.ui.set_capture_state("ready".into());
                        app.ui.set_capture_can_save(true);
                        app.show_error(crate::i18n::tr(
                            &format!("Save failed: {e:#}"),
                            &format!("Sauvegarde impossible : {e:#}"),
                        ));
                    }
                }
            },
        );
        Ok(())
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
            done: Box<dyn FnOnce(&Rc<Application>, Result<T>)>,
        ) {
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    Timer::single_shot(Duration::from_millis(100), move || poll(rx, weak, done));
                }
                other => {
                    let Some(app) = weak.upgrade() else { return };
                    let result = other.unwrap_or_else(|_| Err(anyhow::anyhow!("tâche interrompue")));
                    done(&app, result);
                }
            }
        }
        poll(rx, Rc::downgrade(self), Box::new(done));
    }

    fn capture_refine(&self) -> Result<()> {
        let wav = self.last_capture_wav.borrow().clone();
        let Some(wav) = wav else {
            return Ok(());
        };
        self.ui
            .set_clip_source_path(wav.display().to_string().into());
        self.report(self.load_clip_source(wav.as_path()));
        self.open_utility_modal(UtilityModal::ClipEditor);
        Ok(())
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

    fn current_window_logical_size(&self) -> (u32, u32) {
        let window = self.ui.window();
        let scale = window.scale_factor();
        let size = window.size();
        let w = ((size.width as f32) / scale).round().max(480.0) as u32;
        let h = ((size.height as f32) / scale).round().max(420.0) as u32;
        (w, h)
    }

    fn apply_window_logical_size(&self, w: u32, h: u32) {
        let window = self.ui.window();
        let scale = window.scale_factor();
        window.set_size(slint::PhysicalSize::new(
            (w as f32 * scale).round() as u32,
            (h as f32 * scale).round() as u32,
        ));
    }

    fn editing_slot_sound_id(&self) -> Option<i64> {
        let (row, col) = (*self.editing_slot.borrow())?;
        let page_id = self.nav.borrow().current();
        self.repo
            .list_slots(page_id)
            .ok()?
            .into_iter()
            .find(|s| s.row == row && s.col == col)
            .and_then(|s| s.sound_id)
    }

    fn resolve_slot_image_filename(&self, existing: &Option<Slot>) -> Option<String> {
        let file = self
            .slot_editor_custom_image
            .borrow()
            .clone()
            .or_else(|| existing.as_ref().and_then(|s| s.image_path.clone()));
        file.filter(|f| {
            let t = f.trim();
            !t.is_empty() && !is_catalog_icon_id(t) && self.paths.image_file(t).is_file()
        })
    }

    fn clear_invalid_editor_image_inheritance(&self) {
        let mut guard = self.slot_editor_custom_image.borrow_mut();
        if let Some(ref name) = *guard {
            if is_catalog_icon_id(name) || !self.paths.image_file(name).is_file() {
                *guard = None;
            }
            return;
        }
        let Some((row, col)) = *self.editing_slot.borrow() else {
            return;
        };
        let page_id = self.nav.borrow().current();
        let Ok(slots) = self.repo.list_slots(page_id) else {
            return;
        };
        let Some(s) = slots.iter().find(|s| s.row == row && s.col == col) else {
            return;
        };
        if !is_image_appearance(&s.slot_appearance) {
            return;
        }
        if let Some(ref p) = s.image_path {
            if !is_catalog_icon_id(p) && self.paths.image_file(p).is_file() {
                *guard = Some(p.clone());
            }
        }
    }

    /// L'éditeur a une taille fixe (contenu qui défile) : la fenêtre ne saute plus selon le type.
    fn open_slot_editor(&self) {
        self.resize_window_for_overlay(PANEL_W, PANEL_H);
        self.ui.set_library_query("".into());
        self.report(self.refresh_library());
        self.ui.set_show_slot_editor(true);
    }

    fn close_slot_editor(&self) {
        self.ui.set_show_slot_editor(false);
        self.ui.set_show_image_library(false);
        self.ui.set_show_slot_color_picker(false);
        self.ui.set_show_slot_icon_picker(false);
        self.ui.set_show_library(false);
        *self.image_library_pick_mode.borrow_mut() = false;
        self.ui.set_image_library_pick_mode(false);
        *self.slot_editor_selected_sound_id.borrow_mut() = None;
        self.ui.set_slot_editor_sound_title("".into());
        self.modal_back_stack.borrow_mut().clear();
        *self.slot_editor_custom_image.borrow_mut() = None;
        self.restore_compact_window_after_overlay();
    }

    fn init_slot_editor_lists(&self) {
        let hours: Vec<SharedString> = (0..24)
            .map(|h| format!("{h:02}").into())
            .collect();
        let minutes: Vec<SharedString> = (0..60)
            .map(|m| format!("{m:02}").into())
            .collect();
        self.ui.set_slot_editor_hour_options(ModelRc::new(VecModel::from(hours)));
        self.ui
            .set_slot_editor_minute_options(ModelRc::new(VecModel::from(minutes)));
    }

    fn refresh_alarm_presets_ui(&self) -> Result<()> {
        let presets = self.repo.alarm_preset_minutes()?;
        self.ui
            .set_alarm_presets(ModelRc::new(VecModel::from(presets)));
        Ok(())
    }

    fn sync_slot_editor_sound(&self, sound_id: Option<i64>) -> Result<()> {
        *self.slot_editor_selected_sound_id.borrow_mut() = sound_id;
        self.ui
            .set_slot_editor_sound_id(sound_id.map(|id| id as i32).unwrap_or(-1));
        if let Some(id) = sound_id {
            let sound = self.repo.get_sound(id)?;
            self.ui
                .set_slot_editor_sound_title(SharedString::from(sound.title.as_str()));
        } else {
            self.ui.set_slot_editor_sound_title("".into());
        }
        Ok(())
    }

    fn prepare_slot_editor(&self, slot: Option<&Slot>) -> Result<()> {
        self.sync_slot_editor_color_preview();
        self.sync_slot_editor_icon_preview();
        self.sync_slot_editor_photo_preview();
        self.sync_slot_editor_sound(slot.and_then(|s| s.sound_id))?;
        self.ui.set_slot_editor_repeat_mode(SharedString::from(
            slot.and_then(|s| s.repeat_mode.as_deref()).unwrap_or("default"),
        ));
        self.ui.set_slot_editor_volume(slot.map(|s| s.slot_volume).unwrap_or(1.0));
        self.ui.set_slot_editor_loop(slot.map(|s| s.loop_playback).unwrap_or(false));
        self.ui.set_slot_editor_fade_in(slot.map(|s| s.fade_in_ms).unwrap_or(0));
        self.ui.set_slot_editor_fade_out(slot.map(|s| s.fade_out_ms).unwrap_or(0));
        // Application
        let target = slot.and_then(|s| s.app_target.clone()).unwrap_or_default();
        let app_name = if target.is_empty() { String::new() } else { slot.and_then(|s| s.label.clone()).unwrap_or_else(|| crate::apps::display_name(&target)) };
        self.ui.set_slot_editor_app_custom(if target.starts_with(crate::apps::APPS_FOLDER_PREFIX) { String::new() } else { target.clone() }.into());
        self.ui.set_slot_editor_app_target(target.into());
        self.ui.set_slot_editor_app_name(app_name.clone().into());
        self.ui.set_slot_editor_app_name_before(app_name.into());
        self.ui.set_slot_editor_app_focus(slot.map(|s| s.app_focus).unwrap_or(true));
        // OBS
        self.ui.set_slot_editor_obs_action(slot.and_then(|s| s.obs_action.clone()).unwrap_or_else(|| "scene".into()).into());
        self.ui.set_slot_editor_obs_target(slot.and_then(|s| s.obs_target.clone()).unwrap_or_default().into());
        self.ui.set_slot_editor_obs_source(slot.and_then(|s| s.obs_source.clone()).unwrap_or_default().into());
        if let (Some(s), Some(app)) = (slot, self.rc()) {
            match s.kind {
                SlotKind::App => app.load_installed_apps(),
                SlotKind::Obs => app.obs_refresh(),
                _ => {}
            }
        }
        if let Some(s) = slot {
            if s.kind == SlotKind::Alarm {
                let mode = if is_timer_mode(&s.alarm_mode) {
                    "timer"
                } else {
                    "clock"
                };
                self.ui.set_slot_editor_alarm_mode(mode.into());
                if is_timer_mode(&s.alarm_mode) {
                    let mins = s.alarm_minutes.unwrap_or(10);
                    self.ui.set_slot_editor_alarm_minutes(mins);
                    self.ui
                        .set_slot_editor_alarm_minutes_text(mins.to_string().into());
                } else {
                    let hm = s.alarm_time.as_deref().unwrap_or("12:00");
                    let (h, m) = indices_from_alarm_time(hm);
                    self.ui.set_slot_editor_alarm_hour_index(h);
                    self.ui.set_slot_editor_alarm_minute_index(m);
                }
            }
        }
        Ok(())
    }

    fn sync_slot_editor_color_preview(&self) {
        let hex = self.ui.get_slot_editor_color().to_string();
        let brush = parse_hex(&hex)
            .or_else(|| parse_hex(DEFAULT_SLOT_COLOR))
            .unwrap_or_else(|| parse_hex(DEFAULT_SLOT_COLOR).unwrap());
        self.ui.set_slot_editor_color_brush(brush);
    }

    /// Ouvre le sélecteur de couleur sur la couleur actuelle de la touche (transparence comprise).
    fn open_slot_color_picker(&self) {
        let hex = self.ui.get_slot_editor_color().to_string();
        let (r, g, b, a) = crate::color::hex_to_rgba(&hex).unwrap_or((0x5b, 0x4b, 0xb7, 255));
        self.set_color_picker_rgba(r, g, b, a);
        self.ui.set_color_picker_hex(crate::color::rgba_to_hex(r, g, b, a).into());
        self.ui.set_show_slot_color_picker(true);
    }

    fn set_color_picker_rgba(&self, r: u8, g: u8, b: u8, a: u8) {
        let (h, s, v) = crate::color::rgb_to_hsv(r, g, b);
        // Un gris n'a pas de teinte propre : on garde celle déjà choisie.
        if s > 0.0 {
            self.ui.set_color_picker_hue(h);
        }
        self.ui.set_color_picker_sat(s);
        self.ui.set_color_picker_val(v);
        self.ui.set_color_picker_alpha(a as f32 / 255.0);
        self.sync_color_picker_preview(false);
    }

    /// Recalcule l'aperçu depuis teinte / saturation / valeur / transparence.
    /// `update_hex` : réécrire le code hex (pas pendant que l'utilisateur le tape).
    fn sync_color_picker_preview(&self, update_hex: bool) {
        let (h, s, v) = (
            self.ui.get_color_picker_hue(),
            self.ui.get_color_picker_sat(),
            self.ui.get_color_picker_val(),
        );
        let a = (self.ui.get_color_picker_alpha().clamp(0.0, 1.0) * 255.0).round() as u8;
        let (r, g, b) = crate::color::hsv_to_rgb(h, s, v);
        let (hr, hg, hb) = crate::color::hsv_to_rgb(h, 1.0, 1.0);
        self.ui.set_color_picker_hue_color(brush_from_rgb(hr, hg, hb));
        self.ui.set_slot_color_picker_preview(slint::Brush::from(
            slint::Color::from_argb_u8(a, r, g, b),
        ));
        if update_hex {
            self.ui
                .set_color_picker_hex(crate::color::rgba_to_hex(r, g, b, a).into());
        }
    }

    fn color_picker_hex_entered(&self, text: &str) {
        if let Some((r, g, b, a)) = crate::color::hex_to_rgba(text) {
            self.set_color_picker_rgba(r, g, b, a);
        }
    }

    fn apply_slot_color_from_picker(&self) {
        let (h, s, v) = (
            self.ui.get_color_picker_hue(),
            self.ui.get_color_picker_sat(),
            self.ui.get_color_picker_val(),
        );
        let a = (self.ui.get_color_picker_alpha().clamp(0.0, 1.0) * 255.0).round() as u8;
        let (r, g, b) = crate::color::hsv_to_rgb(h, s, v);
        self.ui
            .set_slot_editor_color(crate::color::rgba_to_hex(r, g, b, a).into());
        self.sync_slot_editor_color_preview();
        self.ui.set_show_slot_color_picker(false);
    }

    /// Catalogue d'icônes et palette de couleurs (chargés une fois au démarrage).
    fn init_pickers(&self) {
        let icons: Vec<crate::IconItem> = crate::icons::ICON_IDS
            .iter()
            .map(|id| crate::IconItem {
                id: (*id).into(),
                icon: load_icon(&self.paths.data, id).unwrap_or_default(),
            })
            .collect();
        self.ui.set_icon_catalog(ModelRc::new(VecModel::from(icons)));
        let swatches: Vec<crate::Swatch> = crate::color::PALETTE
            .iter()
            .map(|h| crate::Swatch {
                hex: (*h).into(),
                color: parse_hex(h).unwrap_or_default(),
            })
            .collect();
        self.ui.set_color_palette(ModelRc::new(VecModel::from(swatches)));
    }

    fn sync_slot_editor_icon_preview(&self) {
        let id = self.ui.get_slot_editor_icon().to_string();
        let img = if id.trim().is_empty() {
            slint::Image::default()
        } else {
            load_icon(&self.paths.data, &id).unwrap_or_default()
        };
        self.ui.set_slot_editor_icon_preview(img);
    }

    fn sync_slot_editor_photo_preview(&self) {
        let img = self
            .slot_editor_custom_image
            .borrow()
            .as_ref()
            .and_then(|f| load_slot_photo(&self.paths, f))
            .unwrap_or_default();
        self.ui.set_slot_editor_photo_preview(img);
    }

    fn import_slot_image_from_dialog(&self) -> Result<()> {
        let file = rfd::FileDialog::new()
            .set_title(crate::i18n::rfd_slot_image())
            .add_filter(
                "Images",
                &["png", "jpg", "jpeg", "gif", "webp", "bmp", "PNG", "JPG", "GIF"],
            )
            .pick_file();
        let Some(path) = file else {
            return Ok(());
        };
        let name = import_slot_image_from_file(&self.paths, &path)?;
        *self.slot_editor_custom_image.borrow_mut() = Some(name);
        self.ui.set_slot_editor_appearance("image".into());
        self.sync_slot_editor_photo_preview();
        self.set_status(SharedString::from(
            "Image importee — cliquez Sauver pour l appliquer sur la touche",
        ));
        Ok(())
    }

    fn import_slot_image_from_url_field(self: &Rc<Self>, url: &str) -> Result<()> {
        let paths = self.paths.clone();
        let url = url.to_string();
        self.set_status(SharedString::from(crate::i18n::tr("Downloading the image…", "Téléchargement de l'image…")));
        self.run_in_background(
            move || import_slot_image_from_url(&paths, &url, None),
            |app, res| match res {
                Ok(name) => {
                    // L'éditeur a pu être fermé pendant le téléchargement.
                    if !app.ui.get_show_slot_editor() {
                        return;
                    }
                    *app.slot_editor_custom_image.borrow_mut() = Some(name);
                    app.ui.set_slot_editor_appearance("image".into());
                    app.ui.set_slot_editor_image_url("".into());
                    app.sync_slot_editor_photo_preview();
                    app.set_status(SharedString::from(crate::i18n::tr(
                        "Image downloaded — click Save to apply it to the key",
                        "Image téléchargée — cliquez Sauver pour l'appliquer à la touche",
                    )));
                }
                Err(e) => app.show_error(format!("{e:#}")),
            },
        );
        Ok(())
    }

    fn clear_slot_editor_custom_image(&self) {
        *self.slot_editor_custom_image.borrow_mut() = None;
        self.ui.set_slot_editor_image_url("".into());
        self.sync_slot_editor_photo_preview();
        self.set_status(SharedString::from("Image retirée (Sauver pour confirmer)"));
    }

    fn editor_sound_id(&self) -> Result<Option<i64>> {
        Ok(*self.slot_editor_selected_sound_id.borrow())
    }

    fn preview_editor_sound(&self) -> Result<()> {
        let Some(sid) = self.editor_sound_id()? else {
            self.set_status(SharedString::from(
                "Choisissez un son via Bibliothèque",
            ));
            return Ok(());
        };
        let sound = self.repo.get_sound(sid)?;
        self.play_sound(&sound, 1.0, &sound.title)
    }

    fn parse_editor_alarm_minutes(&self) -> Option<i32> {
        let text = self.ui.get_slot_editor_alarm_minutes_text().to_string();
        if let Ok(v) = text.trim().parse::<i32>() {
            if v > 0 && v <= 24 * 60 {
                return Some(v);
            }
        }
        let m = self.ui.get_slot_editor_alarm_minutes();
        if m > 0 { Some(m) } else { None }
    }

    fn toggle_alarm_armed(&self, slot: &Slot) -> Result<()> {
        let mut updated = slot.clone();
        if updated.alarm_armed {
            updated.alarm_armed = false;
            updated.alarm_armed_at_ms = None;
        } else {
            if updated.sound_id.is_none() {
                return Ok(());
            }
            if is_timer_mode(&updated.alarm_mode) {
                let mins = updated.alarm_minutes.unwrap_or(0);
                if mins <= 0 {
                    return Ok(());
                }
                updated.alarm_armed = true;
                updated.alarm_armed_at_ms = Some(now_ms());
            } else {
                let has_time = updated
                    .alarm_time
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .is_some();
                if !has_time {
                    return Ok(());
                }
                updated.alarm_armed = true;
                updated.alarm_armed_at_ms = None;
            }
        }
        self.repo.upsert_slot(&updated)?;
        self.refresh_grid()?;
        Ok(())
    }

    fn disarm_timer_slot(&self, slot: &Slot) {
        let mut updated = slot.clone();
        updated.alarm_armed = false;
        updated.alarm_armed_at_ms = None;
        let _ = self.repo.upsert_slot(&updated);
        let _ = self.refresh_grid();
    }

    fn overlay_window_size(modal_w: u32, modal_h: u32) -> (u32, u32) {
        (
            modal_w.max(COMPACT_WINDOW_W) + 28,
            modal_h + 52,
        )
    }

    fn resize_window_for_overlay(&self, modal_w: u32, modal_h: u32) {
        let (need_w, need_h) = Self::overlay_window_size(modal_w, modal_h);
        let (w, h) = self.current_window_logical_size();
        if self.window_size_before_overlay.borrow().is_none() {
            *self.window_size_before_overlay.borrow_mut() = Some((w, h));
        }
        if w != need_w || h != need_h {
            self.apply_window_logical_size(need_w, need_h);
        }
    }

    fn restore_compact_window_after_overlay(&self) {
        self.window_size_before_overlay.borrow_mut().take();
        self.apply_compact_window_size();
    }

    /// Taille de la fenêtre principale calculée pour la grille choisie (touches de 72 px),
    /// bornée pour rester à l'écran : au-delà, les touches rétrécissent.
    fn apply_compact_window_size(&self) {
        let (w, h) = compact_window_size(crate::navigation::grid());
        self.apply_window_logical_size(w, h);
    }

    /// Lit la disposition de la grille dans les réglages et l'applique.
    fn load_grid_layout(&self) {
        let get = |k: &str| self.repo.get_setting(k).ok().flatten();
        let num = |k: &str, d: i32| get(k).and_then(|v| v.trim().parse().ok()).unwrap_or(d);
        let flag = |k: &str| get(k).map(|v| matches!(v.trim(), "1" | "true")).unwrap_or(true);
        let layout = crate::navigation::GridLayout::new(
            num("grid_rows", 3),
            num("grid_cols", 5),
            flag("show_home_key"),
            flag("show_back_key"),
        );
        crate::navigation::set_grid(layout);
        self.ui.set_grid_rows(layout.rows);
        self.ui.set_grid_cols(layout.cols);
        self.ui.set_settings_grid_rows(layout.rows);
        self.ui.set_settings_grid_cols(layout.cols);
        self.ui.set_settings_show_home(layout.show_home);
        self.ui.set_settings_show_back(layout.show_back);
    }

    /// Enregistre et applique la disposition choisie dans le panneau (si elle a changé).
    fn apply_grid_settings(&self) -> Result<()> {
        let layout = crate::navigation::GridLayout::new(
            self.ui.get_settings_grid_rows(),
            self.ui.get_settings_grid_cols(),
            self.ui.get_settings_show_home(),
            self.ui.get_settings_show_back(),
        );
        if layout == crate::navigation::grid() {
            return Ok(());
        }
        let b = |v: bool| if v { "1" } else { "0" };
        self.repo.set_setting("grid_rows", &layout.rows.to_string())?;
        self.repo.set_setting("grid_cols", &layout.cols.to_string())?;
        self.repo.set_setting("show_home_key", b(layout.show_home))?;
        self.repo.set_setting("show_back_key", b(layout.show_back))?;
        crate::navigation::set_grid(layout);
        self.ui.set_grid_rows(layout.rows);
        self.ui.set_grid_cols(layout.cols);
        self.refresh_grid()
    }

    fn apply_native_window_chrome(&self) {
        let weak = self.ui.as_weak();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            #[cfg(windows)]
            apply_windows_rounded_corners(&ui.window());
        });
    }

    fn populate_settings_ui(&self) {
        let policy = self
            .repo
            .get_setting("audio_policy")
            .ok()
            .flatten()
            .unwrap_or_else(|| "stop_previous".into());
        let max_ch = self
            .repo
            .get_setting("max_channels")
            .ok()
            .flatten()
            .unwrap_or_else(|| "3".into());
        let lufs = self
            .repo
            .get_setting("normalize_target_lufs")
            .ok()
            .flatten()
            .unwrap_or_else(|| "-16".into());
        let cap_max = self
            .repo
            .capture_max_duration_ms()
            .unwrap_or(60_000)
            / 1000;
        self.ui.set_settings_policy(policy.into());
        self.ui
            .set_settings_max_channels(SharedString::from(max_ch));
        self.ui.set_settings_lufs(SharedString::from(lufs));
        self.ui
            .set_settings_capture_max_s(SharedString::from(cap_max.to_string()));
        self.ui
            .set_settings_always_on_top(self.always_on_top_enabled());
        self.populate_output_devices_ui();
        self.load_grid_shortcuts_setting();
        self.load_shell_path_settings_ui();
        self.refresh_backup_ui();
        self.load_obs_settings_ui();
        let lang = self
            .repo
            .get_setting("ui_language")
            .ok()
            .flatten()
            .unwrap_or_else(|| "en".into());
        self.ui
            .set_settings_language(SharedString::from(crate::i18n::Lang::from_setting(&lang).as_setting()));
    }

    fn load_settings_ui(self: &Rc<Self>) {
        self.populate_settings_ui();
        self.ui.set_settings_section("audio".into());
        self.open_utility_modal(UtilityModal::Settings);
        self.refresh_ytdlp_version();
    }

    /// Lit la version de yt-dlp en arrière-plan (affichée dans Réglages → Avancé).
    fn refresh_ytdlp_version(self: &Rc<Self>) {
        let base = self.paths.base.clone();
        self.run_in_background(
            move || {
                let exe = crate::external_tools::resolve_yt_dlp(&base).context("yt-dlp absent")?;
                let mut cmd = std::process::Command::new(exe);
                cmd.arg("--version");
                crate::external_tools::configure_subprocess(&mut cmd);
                let out = cmd.output()?;
                Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
            },
            |app, res| {
                app.ui
                    .set_settings_ytdlp_version(res.unwrap_or_default().into());
            },
        );
    }

    /// Met yt-dlp à jour en arrière-plan (YouTube change souvent sa protection).
    fn update_ytdlp(self: &Rc<Self>) {
        self.ui.set_settings_ytdlp_updating(true);
        let base = self.paths.base.clone();
        self.run_in_background(
            move || crate::pipeline::update_yt_dlp(&base),
            |app, res| {
                app.ui.set_settings_ytdlp_updating(false);
                match res {
                    Ok(v) => {
                        app.ui.set_settings_ytdlp_version(v.clone().into());
                        app.set_status(SharedString::from(crate::i18n::tr(
                            &format!("yt-dlp is up to date (version {v})"),
                            &format!("yt-dlp est à jour (version {v})"),
                        )));
                    }
                    Err(e) => app.show_error(format!("{e:#}")),
                }
            },
        );
    }

    /// Liste des sorties de diffusion (index 0 = défaut système) + sélection mémorisée.
    fn populate_output_devices_ui(&self) {
        let saved = self
            .repo
            .get_setting("output_device")
            .ok()
            .flatten()
            .unwrap_or_default();
        let devices = crate::audio::engine::list_output_devices();
        let mut items: Vec<SharedString> = vec![SharedString::from(crate::i18n::tr(
            "System default",
            "Défaut du système",
        ))];
        items.extend(devices.iter().map(|d| SharedString::from(d.as_str())));
        let mut index = 0;
        if !saved.trim().is_empty() {
            index = match devices.iter().position(|d| d == &saved) {
                Some(i) => i as i32 + 1,
                None => {
                    items.push(SharedString::from(format!(
                        "{saved} ({})",
                        crate::i18n::tr("not connected", "non connecté")
                    )));
                    items.len() as i32 - 1
                }
            };
        }
        // Deuxième sortie : « Aucune » en premier, puis les mêmes sorties.
        let second_saved = self.repo.get_setting("second_output_device").ok().flatten().unwrap_or_default();
        let mut second_items: Vec<SharedString> =
            vec![SharedString::from(crate::i18n::tr("None", "Aucune"))];
        second_items.extend(devices.iter().map(|d| SharedString::from(d.as_str())));
        let second_index = devices
            .iter()
            .position(|d| !second_saved.is_empty() && d == &second_saved)
            .map(|i| i as i32 + 1)
            .unwrap_or(0);
        self.ui
            .set_settings_second_outputs(ModelRc::new(VecModel::from(second_items)));
        self.ui.set_settings_second_output_index(second_index);
        self.ui.set_settings_second_volume(self.second_output_volume());
        *self.output_device_choices.borrow_mut() = devices;
        self.ui
            .set_settings_output_devices(ModelRc::new(VecModel::from(items)));
        self.ui.set_settings_output_device_index(index);
    }

    fn second_output_volume(&self) -> f32 {
        self.repo
            .get_setting("second_output_volume")
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0)
    }

    /// Ouvre (ou ferme) la deuxième sortie selon les réglages enregistrés.
    fn apply_second_output(&self) {
        let main = self.repo.get_setting("output_device").ok().flatten().unwrap_or_default();
        let second = self.repo.get_setting("second_output_device").ok().flatten().unwrap_or_default();
        let warning = self
            .audio
            .lock()
            .ok()
            .and_then(|mut a| a.set_second_output(&second, &main, self.second_output_volume()));
        if let Some(w) = warning {
            self.show_error(crate::i18n::tr(
                &format!("Second output: {w}"),
                &format!("Deuxième sortie : {w}"),
            ));
        }
    }

    /// Enregistre le choix de la deuxième sortie et son volume ; rouvre la sortie si elle a changé.
    fn save_second_output_setting(&self) -> Result<()> {
        let index = self.ui.get_settings_second_output_index();
        let choices = self.output_device_choices.borrow().clone();
        let name = if index <= 0 {
            String::new()
        } else {
            choices.get(index as usize - 1).cloned().unwrap_or_default()
        };
        let vol = self.ui.get_settings_second_volume().clamp(0.0, 1.0);
        if (vol - self.second_output_volume()).abs() > 0.001 {
            self.repo.set_setting("second_output_volume", &vol.to_string())?;
            if let Ok(mut a) = self.audio.lock() {
                a.set_second_volume(vol);
            }
        }
        let current = self.repo.get_setting("second_output_device")?.unwrap_or_default();
        if current != name {
            self.repo.set_setting("second_output_device", &name)?;
            self.apply_second_output();
        }
        Ok(())
    }

    /// Applique la sortie choisie dans les réglages si elle a changé.
    fn save_output_device_setting(&self) -> Result<()> {
        let index = self.ui.get_settings_output_device_index();
        let choices = self.output_device_choices.borrow().clone();
        let name = if index <= 0 {
            String::new()
        } else {
            match choices.get(index as usize - 1) {
                Some(n) => n.clone(),
                None => return Ok(()), // entrée « non connecté » : inchangé
            }
        };
        let current = self.repo.get_setting("output_device")?.unwrap_or_default();
        if current == name {
            return Ok(());
        }
        self.repo.set_setting("output_device", &name)?;
        let warning = self
            .audio
            .lock()
            .map_err(|_| anyhow::anyhow!("moteur audio verrouillé"))?
            .set_output_device(&name)?;
        if let Some(w) = warning {
            self.show_error(crate::i18n::tr(
                &format!("Audio output: {w}"),
                &format!("Sortie audio : {w}"),
            ));
        }
        // La deuxième sortie est ignorée si elle devient identique à la principale.
        self.apply_second_output();
        Ok(())
    }

    fn shell_paths_from_settings(&self) -> crate::script::ShellPaths {
        crate::script::ShellPaths {
            powershell: self.repo.get_setting("shell_path_powershell").ok().flatten(),
            cmd: self.repo.get_setting("shell_path_cmd").ok().flatten(),
            bash: self.repo.get_setting("shell_path_bash").ok().flatten(),
            python: self.repo.get_setting("shell_path_python").ok().flatten(),
        }
    }

    fn load_shell_path_settings_ui(&self) {
        self.ui.set_settings_shell_powershell(
            self.repo
                .get_setting("shell_path_powershell")
                .ok()
                .flatten()
                .unwrap_or_default()
                .into(),
        );
        self.ui.set_settings_shell_cmd(
            self.repo
                .get_setting("shell_path_cmd")
                .ok()
                .flatten()
                .unwrap_or_default()
                .into(),
        );
        self.ui.set_settings_shell_bash(
            self.repo
                .get_setting("shell_path_bash")
                .ok()
                .flatten()
                .unwrap_or_default()
                .into(),
        );
        self.ui.set_settings_shell_python(
            self.repo
                .get_setting("shell_path_python")
                .ok()
                .flatten()
                .unwrap_or_default()
                .into(),
        );
    }

    fn save_shell_path_settings(&self) -> Result<()> {
        self.repo.set_setting(
            "shell_path_powershell",
            &self.ui.get_settings_shell_powershell().to_string(),
        )?;
        self.repo
            .set_setting("shell_path_cmd", &self.ui.get_settings_shell_cmd().to_string())?;
        self.repo
            .set_setting("shell_path_bash", &self.ui.get_settings_shell_bash().to_string())?;
        self.repo.set_setting(
            "shell_path_python",
            &self.ui.get_settings_shell_python().to_string(),
        )?;
        Ok(())
    }

    fn browse_script_file(&self) -> Result<()> {
        let file = rfd::FileDialog::new()
            .set_title(crate::i18n::rfd_pick_script())
            .add_filter(
                "Scripts",
                &[
                    "ps1", "bat", "cmd", "sh", "py", "pyw", "exe", "PS1", "BAT", "CMD", "SH",
                    "PY",
                ],
            )
            .pick_file();
        let Some(path) = file else {
            return Ok(());
        };
        self.ui
            .set_slot_editor_script(path.display().to_string().into());
        let shell = crate::script::infer_shell_from_path(&path);
        self.ui
            .set_slot_editor_script_shell(SharedString::from(shell.as_str()));
        Ok(())
    }

    fn restore_window_size(&self) -> Result<()> {
        self.apply_compact_window_size();
        Ok(())
    }

    fn save_window_size(&self) -> Result<()> {
        let window = self.ui.window();
        let scale = window.scale_factor();
        let size = window.size();
        let w = ((size.width as f32) / scale).round().max(480.0) as u32;
        self.repo.set_setting("window_width", &w.to_string())?;
        self.repo
            .set_setting("window_height", &COMPACT_WINDOW_H.to_string())?;
        Ok(())
    }

    fn start_alarm_poll(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let timer = Timer::default();
        timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
            let Some(app) = weak.upgrade() else {
                return;
            };
            app.poll_alarms();
        });
        *self.alarm_poll.borrow_mut() = Some(timer);
    }

    fn poll_alarms(&self) {
        self.alarm_tracker.borrow_mut().reset_if_new_day();
        let Ok(slots) = self.repo.list_alarm_slots() else {
            return;
        };
        for slot in slots {
            if is_timer_mode(&slot.alarm_mode) {
                if self.alarm_tracker.borrow_mut().should_fire_timer(&slot) {
                    self.trigger_alarm(&slot);
                    self.disarm_timer_slot(&slot);
                }
            } else if let Some(ref hm) = slot.alarm_time {
                if slot.alarm_armed
                    && self
                        .alarm_tracker
                        .borrow_mut()
                        .should_fire_clock(&slot, hm)
                {
                    self.trigger_alarm(&slot);
                }
            }
        }
    }

    fn trigger_alarm(&self, slot: &Slot) {
        let label = slot
            .label
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Alarme".into());
        let time = if is_timer_mode(&slot.alarm_mode) {
            format!(
                "⏱ {} min",
                slot.alarm_minutes
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "?".into())
            )
        } else {
            slot.alarm_time.clone().unwrap_or_default()
        };
        self.ui.set_alarm_popup_label(label.into());
        self.ui.set_alarm_popup_time(time.clone().into());
        self.ui.set_show_alarm_popup(true);
        self.ui.set_window_always_on_top(true);
        let _ = self.ui.window().show();

        if let Some(sid) = slot.sound_id {
            if let Ok(sound) = self.repo.get_sound(sid) {
                let title = slot.label.clone().unwrap_or_else(|| sound.title.clone());
                let _ = self.play_sound(&sound, slot.slot_volume, &title);
            }
        }
        self.set_status(SharedString::from(format!("Alarme {time}")));
    }

    fn dismiss_alarm_popup(&self) {
        self.ui.set_show_alarm_popup(false);
        self.apply_always_on_top_setting();
        self.audio.lock().unwrap().stop_all();
    }

    fn always_on_top_enabled(&self) -> bool {
        self.repo
            .get_setting("always_on_top")
            .ok()
            .flatten()
            .map(|v| parse_bool_setting(&v))
            .unwrap_or(false)
    }

    fn apply_always_on_top_setting(&self) {
        self.apply_always_on_top(self.always_on_top_enabled());
    }

    fn apply_always_on_top(&self, enabled: bool) {
        self.ui.set_window_always_on_top(enabled);
    }

    fn test_alarm_from_editor(&self) -> Result<()> {
        let Some((row, col)) = *self.editing_slot.borrow() else {
            return Ok(());
        };
        let page_id = self.nav.borrow().current();
        let label = self.ui.get_slot_editor_label().to_string();
        let mode = self.ui.get_slot_editor_alarm_mode().to_string();
        let (alarm_time, alarm_minutes) = if is_timer_mode(&mode) {
            let Some(mins) = self.parse_editor_alarm_minutes() else {
                self.set_status(SharedString::from("Durée invalide"));
                return Ok(());
            };
            (None, Some(mins))
        } else {
            let h = self.ui.get_slot_editor_alarm_hour_index();
            let m = self.ui.get_slot_editor_alarm_minute_index();
            let Some(hm) = alarm_time_from_indices(h, m) else {
                self.set_status(SharedString::from("Heure invalide"));
                return Ok(());
            };
            (Some(hm), None)
        };
        let sound_id = self.editor_sound_id()?;
        let slot = Slot {
            page_id,
            row,
            col,
            kind: SlotKind::Alarm,
            label: if label.is_empty() {
                Some("Test alarme".into())
            } else {
                Some(label)
            },
            image_path: None,
            slot_appearance: "color".to_string(),
            sound_id,
            child_page_id: None,
            slot_volume: 1.0,
            color_hex: None,
            script_command: None,
            script_shell: None,
            alarm_time,
            alarm_mode: mode,
            alarm_minutes,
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
        };
        self.trigger_alarm(&slot);
        Ok(())
    }
}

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

#[cfg(windows)]
fn apply_windows_rounded_corners(window: &slint::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let _ = window.with_winit_window(|winit_win| {
        let Ok(handle) = winit_win.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get() as *mut core::ffi::c_void;
        unsafe {
            const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
            const DWMWCP_ROUND: u32 = 2;
            let preference = DWMWCP_ROUND;
            let _ = windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &preference as *const u32 as *const _,
                core::mem::size_of::<u32>() as u32,
            );
        }
    });
}

fn wire_window_chrome(app: Rc<Application>) {
    let a = app.clone();
    app.ui.on_window_quit(move || {
        let _ = a.ui.window().hide();
        slint::quit_event_loop().ok();
    });

    let a = app.clone();
    app.ui.on_window_drag(move || {
        let win = a.ui.window();
        let _ = win.with_winit_window(|winit_win| winit_win.drag_window());
    });
}
