//! Taille et chrome de la fenêtre, fenêtres utilitaires (modales), toujours au premier plan.

#[allow(unused_imports)]
use super::*;

impl Application {
    pub(super) fn utility_modal_size(modal: UtilityModal) -> (u32, u32) {
        match modal {
            UtilityModal::Settings => (PANEL_W, PANEL_H),
            UtilityModal::Library => (PANEL_W, PANEL_H),
            UtilityModal::ImageLibrary => (IMAGE_LIBRARY_MODAL_W, IMAGE_LIBRARY_MODAL_H),
            UtilityModal::Capture => (PANEL_W, PANEL_H),
            UtilityModal::ClipEditor => (PANEL_W, PANEL_H),
            UtilityModal::UrlClip => (PANEL_W, PANEL_H),
        }
    }

    pub(super) fn show_utility_modal(&self, modal: UtilityModal) {
        match modal {
            UtilityModal::Settings => self.ui.set_show_settings(true),
            UtilityModal::Library => self.ui.set_show_library(true),
            UtilityModal::ImageLibrary => self.ui.set_show_image_library(true),
            UtilityModal::Capture => self.ui.set_show_capture(true),
            UtilityModal::ClipEditor => self.ui.set_show_clip_editor(true),
            UtilityModal::UrlClip => self.ui.set_show_url_clip(true),
        }
    }

    pub(super) fn hide_utility_modal(&self, modal: UtilityModal) {
        match modal {
            UtilityModal::Settings => self.ui.set_show_settings(false),
            UtilityModal::Library => self.ui.set_show_library(false),
            UtilityModal::ImageLibrary => self.ui.set_show_image_library(false),
            UtilityModal::Capture => self.ui.set_show_capture(false),
            UtilityModal::ClipEditor => self.ui.set_show_clip_editor(false),
            UtilityModal::UrlClip => self.ui.set_show_url_clip(false),
        }
    }

    pub(super) fn top_utility_modal(&self) -> Option<UtilityModal> {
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

    pub(super) fn open_utility_modal(&self, modal: UtilityModal) {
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

    pub(super) fn close_utility_modal(&self, modal: UtilityModal) {
        self.hide_utility_modal(modal);
        if let Some(prev) = self.modal_back_stack.borrow_mut().pop() {
            let (w, h) = Self::utility_modal_size(prev);
            self.resize_window_for_overlay(w, h);
            self.show_utility_modal(prev);
        } else {
            self.restore_compact_window_after_overlay();
        }
    }

    pub(super) fn current_window_logical_size(&self) -> (u32, u32) {
        let window = self.ui.window();
        let scale = window.scale_factor();
        let size = window.size();
        let w = ((size.width as f32) / scale).round().max(480.0) as u32;
        let h = ((size.height as f32) / scale).round().max(420.0) as u32;
        (w, h)
    }

    pub(super) fn apply_window_logical_size(&self, w: u32, h: u32) {
        let window = self.ui.window();
        let scale = window.scale_factor();
        window.set_size(slint::PhysicalSize::new(
            (w as f32 * scale).round() as u32,
            (h as f32 * scale).round() as u32,
        ));
    }

    pub(super) fn overlay_window_size(modal_w: u32, modal_h: u32) -> (u32, u32) {
        (
            modal_w.max(COMPACT_WINDOW_W) + 28,
            modal_h + 52,
        )
    }

    pub(super) fn resize_window_for_overlay(&self, modal_w: u32, modal_h: u32) {
        let (need_w, need_h) = Self::overlay_window_size(modal_w, modal_h);
        let (w, h) = self.current_window_logical_size();
        if self.window_size_before_overlay.borrow().is_none() {
            *self.window_size_before_overlay.borrow_mut() = Some((w, h));
        }
        if w != need_w || h != need_h {
            self.apply_window_logical_size(need_w, need_h);
        }
    }

    pub(super) fn restore_compact_window_after_overlay(&self) {
        self.window_size_before_overlay.borrow_mut().take();
        self.apply_compact_window_size();
    }

    /// Taille de la fenêtre principale calculée pour la grille choisie (touches de 72 px),
    /// bornée pour rester à l'écran : au-delà, les touches rétrécissent. Plus large quand
    /// l'éditeur de touche est ouvert (panneau à droite, assez haut pour ses listes).
    pub(super) fn apply_compact_window_size(&self) {
        let (mut w, mut h) = compact_window_size(crate::navigation::grid());
        if self.ui.get_show_slot_editor() {
            w += SLOT_EDITOR_W;
            h = h.max(SLOT_EDITOR_MIN_H);
        }
        self.apply_window_logical_size(w, h);
    }

    /// Lit la disposition de la grille dans les réglages et l'applique.
    pub(super) fn load_grid_layout(&self) {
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
        let unnamed = grid_model::UnnamedLabel::from_setting(
            &get(grid_model::UnnamedLabel::SETTING).unwrap_or_default(),
        );
        grid_model::set_unnamed_label(unnamed);
        self.ui.set_settings_unnamed_label(unnamed.index());
    }

    /// Enregistre et applique la disposition choisie dans le panneau (si elle a changé).
    pub(super) fn apply_grid_settings(&self) -> Result<()> {
        let layout = crate::navigation::GridLayout::new(
            self.ui.get_settings_grid_rows(),
            self.ui.get_settings_grid_cols(),
            self.ui.get_settings_show_home(),
            self.ui.get_settings_show_back(),
        );
        let unnamed = grid_model::UnnamedLabel::from_index(self.ui.get_settings_unnamed_label());
        let unnamed_changed = unnamed != grid_model::unnamed_label();
        if unnamed_changed {
            self.repo.set_setting(grid_model::UnnamedLabel::SETTING, unnamed.as_setting())?;
            grid_model::set_unnamed_label(unnamed);
        }
        if layout == crate::navigation::grid() {
            return if unnamed_changed { self.refresh_grid() } else { Ok(()) };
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

    pub(super) fn apply_native_window_chrome(&self) {
        let weak = self.ui.as_weak();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            #[cfg(windows)]
            apply_windows_rounded_corners(ui.window());
        });
    }

    pub(super) fn restore_window_size(&self) -> Result<()> {
        self.apply_compact_window_size();
        Ok(())
    }

    pub(super) fn save_window_size(&self) -> Result<()> {
        let window = self.ui.window();
        let scale = window.scale_factor();
        let size = window.size();
        let w = ((size.width as f32) / scale).round().max(480.0) as u32;
        self.repo.set_setting("window_width", &w.to_string())?;
        self.repo
            .set_setting("window_height", &COMPACT_WINDOW_H.to_string())?;
        Ok(())
    }

    pub(super) fn always_on_top_enabled(&self) -> bool {
        self.repo
            .get_setting("always_on_top")
            .ok()
            .flatten()
            .map(|v| parse_bool_setting(&v))
            .unwrap_or(false)
    }

    pub(super) fn apply_always_on_top_setting(&self) {
        self.apply_always_on_top(self.always_on_top_enabled());
    }

    pub(super) fn apply_always_on_top(&self, enabled: bool) {
        self.ui.set_window_always_on_top(enabled);
    }
}

#[cfg(windows)]
pub(super) fn apply_windows_rounded_corners(window: &slint::Window) {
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

pub(super) fn wire_window_chrome(app: Rc<Application>) {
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

