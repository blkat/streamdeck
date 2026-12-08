//! Branchement des callbacks de l'interface sur l'application.

#[allow(unused_imports)]
use super::*;

pub(super) fn wire_callbacks(app: Rc<Application>) {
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
            a.show_error(crate::i18n::tr(&format!("Image: {e:#}"), &format!("Image : {e:#}")));
        }
    });
    let a = app.clone();
    app.ui.on_image_library_add_url(move |url| {
        if let Err(e) = a.image_library_add_url(url.as_str()) {
            a.show_error(crate::i18n::tr(&format!("Image: {e:#}"), &format!("Image : {e:#}")));
        }
    });
    let a = app.clone();
    app.ui.on_image_library_delete(move || {
        a.report(a.image_library_delete());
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
    app.ui.on_settings_remote_apply_port(move || a.remote_apply_port());
    let a = app.clone();
    app.ui.on_settings_remote_revoke(move || a.remote_revoke());
    let a = app.clone();
    app.ui.on_settings_remote_pick_link(move |i| a.remote_pick_link(i));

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
            a.show_error(crate::i18n::tr(&format!("Microphone: {e:#}"), &format!("Micro : {e:#}")));
        }
    });
    let a = app.clone();
    app.ui.on_capture_cancel(move || a.cancel_capture());
    let a = app.clone();
    app.ui.on_capture_save(move || {
        if let Err(e) = a.capture_save() {
            a.show_error(crate::i18n::tr(&format!("Saving: {e:#}"), &format!("Enregistrement : {e:#}")));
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
            a.show_error(crate::i18n::tr(&format!("Clip: {e:#}"), &format!("Extrait : {e:#}")));
        }
    });
    let a = app.clone();
    app.ui.on_clip_export(move || {
        if let Err(e) = a.clip_export() {
            a.show_error(crate::i18n::tr(&format!("Clip: {e:#}"), &format!("Extrait : {e:#}")));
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
            a.show_error(crate::i18n::tr(&format!("URL: {e:#}"), &format!("Adresse web : {e:#}")));
        }
    });
    let a = app.clone();
    app.ui.on_url_extract(move || {
        if let Err(e) = a.url_extract() {
            a.show_error(crate::i18n::tr(&format!("URL: {e:#}"), &format!("Adresse web : {e:#}")));
        }
    });

    let a = app.clone();
    app.ui.on_library_add_file(move || {
        if let Err(e) = a.library_add_file() {
            a.show_error(crate::i18n::tr(&format!("Import failed: {e:#}"), &format!("Import impossible : {e:#}")));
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
            a.show_error(crate::i18n::tr(&format!("Script: {e:#}"), &format!("Script : {e:#}")));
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
    app.ui.on_slot_set_kind_other(move |k| {
        let kind = SlotKind::from_name(&k);
        a.ui.set_slot_editor_kind(k);
        a.ui.set_slot_editor_color(default_color_for_kind(kind).into());
        a.sync_slot_editor_color_preview();
        if kind == SlotKind::Multi {
            a.obs_refresh();
        }
    });
    let a = app.clone();
    app.ui.on_slot_overlay_test(move || a.test_overlay_from_editor());
    let a = app.clone();
    app.ui.on_slot_step_add(move || a.add_editor_step());
    let a = app.clone();
    app.ui.on_slot_step_remove(move |i| a.remove_editor_step(i));
    let a = app.clone();
    app.ui.on_slot_step_move(move |i, d| a.move_editor_step(i, d));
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
            a.show_error(crate::i18n::tr(&format!("Image: {e:#}"), &format!("Image : {e:#}")));
        }
    });
    let a = app.clone();
    app.ui.on_slot_clear_custom_image(move || {
        a.clear_slot_editor_custom_image();
    });
}

