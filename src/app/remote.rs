//! Télécommande téléphone : démarrage du serveur, réponses au téléphone, section Réglages → Téléphone.

#[allow(unused_imports)]
use super::*;
use crate::i18n::tr;
use crate::remote::{net, RemoteServer, UiRequest, DEFAULT_PORT};
use serde_json::json;
use std::sync::atomic::Ordering;

const REMOTE_ENABLED: &str = "remote_enabled";
const REMOTE_PORT: &str = "remote_port";
const REMOTE_TOKEN: &str = "remote_token";
/// Taille d'un module du QR code, en pixels de l'image.
const QR_SCALE: usize = 6;

impl Application {
    /// Au démarrage : relance la télécommande si elle était activée.
    pub(super) fn init_remote(self: &Rc<Self>) {
        if self.remote_enabled_setting() {
            self.start_remote();
        }
        self.sync_remote_ui();
    }

    fn remote_enabled_setting(&self) -> bool {
        self.repo
            .get_setting(REMOTE_ENABLED)
            .ok()
            .flatten()
            .is_some_and(|v| parse_bool_setting(&v))
    }

    fn remote_port_setting(&self) -> u16 {
        self.repo
            .get_setting(REMOTE_PORT)
            .ok()
            .flatten()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(DEFAULT_PORT)
    }

    /// Clé secrète du QR code, créée à la première utilisation.
    fn remote_token(&self) -> String {
        if let Some(t) = self.repo.get_setting(REMOTE_TOKEN).ok().flatten().filter(|t| t.len() >= 16) {
            return t;
        }
        let t = crate::remote::new_token();
        self.report(self.repo.set_setting(REMOTE_TOKEN, &t));
        t
    }

    fn start_remote(self: &Rc<Self>) {
        self.stop_remote();
        let port = self.remote_port_setting();
        match RemoteServer::start(
            port,
            self.remote_token(),
            self.remote_version.clone(),
            self.paths.images.clone(),
        ) {
            Ok((server, rx)) => {
                *self.remote.borrow_mut() = Some(server);
                self.ui.set_settings_remote_error(SharedString::new());
                let weak = Rc::downgrade(self);
                let mut tick = 0u32;
                let timer = Timer::default();
                timer.start(TimerMode::Repeated, Duration::from_millis(40), move || {
                    let Some(app) = weak.upgrade() else { return };
                    while let Ok(req) = rx.try_recv() {
                        app.answer_remote(req);
                    }
                    // Toutes les 2 s : connexions du PC et téléphones connectés.
                    tick = tick.wrapping_add(1);
                    if tick.is_multiple_of(50) && app.ui.get_show_settings() {
                        app.refresh_remote_status();
                    }
                });
                *self.remote_poll.borrow_mut() = Some(timer);
            }
            Err(e) => {
                tracing::warn!("télécommande : port {port} : {e:#}");
                self.ui.set_settings_remote_error(SharedString::from(tr(
                    &format!("Port {port} is not available (used by another program?). Choose another port below."),
                    &format!("Le port {port} n'est pas disponible (utilisé par un autre programme ?). Choisissez un autre port ci-dessous."),
                )));
            }
        }
    }

    fn stop_remote(&self) {
        self.remote_poll.borrow_mut().take();
        self.remote.borrow_mut().take();
    }

    // ---------------------------------------------------------------- réponses au téléphone

    fn answer_remote(&self, req: UiRequest) {
        match req {
            UiRequest::State { page, reply } => {
                let _ = reply.send(self.remote_state_json(page));
            }
            UiRequest::Press { page, row, col, reply } => {
                let _ = reply.send(self.remote_press(page, row, col));
            }
            UiRequest::StopAll { reply } => {
                self.stop_audio();
                let _ = reply.send(json!({"ok": true}).to_string());
            }
        }
    }

    /// La page appartient-elle au profil actif ? (on remonte les dossiers jusqu'à la racine)
    fn page_in_profile(&self, page: i64, root: i64) -> bool {
        let mut id = page;
        for _ in 0..64 {
            if id == root {
                return true;
            }
            match self.repo.get_page(id).ok().and_then(|p| p.parent_id) {
                Some(parent) => id = parent,
                None => return false,
            }
        }
        false
    }

    fn remote_state_json(&self, page: Option<i64>) -> String {
        let root = self.root_id.get();
        let page_id = page.filter(|p| self.page_in_profile(*p, root)).unwrap_or(root);
        let at_root = page_id == root;
        let slots = self.repo.list_slots(page_id).unwrap_or_default();
        let name = if at_root {
            crate::i18n::root_page_name().to_string()
        } else {
            self.repo.get_page(page_id).map(|p| p.name).unwrap_or_default()
        };
        let grid = crate::navigation::grid();
        json!({
            "v": self.remote_version.load(Ordering::Relaxed),
            "lang": crate::i18n::current().as_setting(),
            "root": root,
            "page": page_id,
            "name": name,
            "rows": grid.rows,
            "cols": grid.cols,
            "keys": grid_model::remote_keys(&slots, at_root, &self.sound_titles(&slots)),
        })
        .to_string()
    }

    fn remote_press(&self, page: i64, row: i32, col: i32) -> String {
        let root = self.root_id.get();
        if !self.page_in_profile(page, root) {
            return json!({"ok": false, "reload": true}).to_string();
        }
        let slots = self.repo.list_slots(page).unwrap_or_default();
        let Some(slot) = slots.iter().find(|s| s.row == row && s.col == col) else {
            return json!({"ok": true}).to_string();
        };
        if let (SlotKind::Folder, Some(child)) = (slot.kind, slot.child_page_id) {
            return json!({"ok": true, "open": child}).to_string();
        }
        match self.activate_slot(slot) {
            Ok(()) => json!({"ok": true}).to_string(),
            Err(e) => {
                let msg = format!("{e:#}");
                self.show_error(msg.clone());
                json!({"ok": false, "error": msg}).to_string()
            }
        }
    }

    // ---------------------------------------------------------------- réglages

    /// Remplit la section Téléphone des réglages.
    pub(super) fn sync_remote_ui(&self) {
        self.ui.set_settings_remote_enabled(self.remote_enabled_setting());
        self.ui
            .set_settings_remote_port(SharedString::from(self.remote_port_setting().to_string()));
        self.refresh_remote_status();
    }

    /// Connexions disponibles, QR code et téléphones connectés.
    pub(super) fn refresh_remote_status(&self) {
        let running = self.remote.borrow().as_ref().map(|s| s.port);
        self.ui.set_settings_remote_running(running.is_some());
        let Some(port) = running else {
            self.ui.set_settings_remote_clients(SharedString::new());
            return;
        };

        // Connexions : on garde la connexion choisie si elle existe toujours.
        let links = net::list_links();
        if links != *self.remote_links.borrow() {
            let previous = usize::try_from(self.ui.get_settings_remote_link_index())
                .ok()
                .and_then(|i| self.remote_links.borrow().get(i).cloned());
            let index = previous
                .and_then(|p| links.iter().position(|l| *l == p))
                .unwrap_or(0);
            let labels: Vec<SharedString> = links.iter().map(|l| l.label().into()).collect();
            self.ui.set_settings_remote_links(ModelRc::new(VecModel::from(labels)));
            self.ui.set_settings_remote_link_index(index as i32);
            *self.remote_links.borrow_mut() = links;
        }
        self.update_remote_qr(port);

        let clients = self.remote.borrow().as_ref().map(|s| s.connected_clients()).unwrap_or_default();
        let text = match clients.len() {
            0 => tr("No phone connected", "Aucun téléphone connecté"),
            1 => tr(&format!("1 phone connected ({})", clients[0]), &format!("1 téléphone connecté ({})", clients[0])),
            n => tr(&format!("{n} phones connected"), &format!("{n} téléphones connectés")),
        };
        self.ui.set_settings_remote_clients(text.into());
    }

    fn update_remote_qr(&self, port: u16) {
        let index = usize::try_from(self.ui.get_settings_remote_link_index()).unwrap_or(0);
        let url = self
            .remote_links
            .borrow()
            .get(index)
            .map(|l| crate::remote::url_for(l.ip, port, &self.remote_token()))
            .unwrap_or_default();
        if url == self.ui.get_settings_remote_url().as_str() {
            return;
        }
        self.ui.set_settings_remote_url(url.as_str().into());
        self.ui.set_settings_remote_qr(qr_image(&url).unwrap_or_default());
    }

    /// Interrupteur de la section Téléphone (appelé à chaque enregistrement des réglages).
    pub(super) fn apply_remote_settings(&self) -> Result<()> {
        let wanted = self.ui.get_settings_remote_enabled();
        if wanted == self.remote_enabled_setting() {
            return Ok(());
        }
        self.repo.set_setting(REMOTE_ENABLED, if wanted { "1" } else { "0" })?;
        match (wanted, self.rc()) {
            (true, Some(app)) => app.start_remote(),
            _ => {
                self.stop_remote();
                self.ui.set_settings_remote_error(SharedString::new());
            }
        }
        self.refresh_remote_status();
        Ok(())
    }

    pub(super) fn remote_apply_port(self: &Rc<Self>) {
        let text = self.ui.get_settings_remote_port();
        let Some(port) = text.trim().parse::<u16>().ok().filter(|p| *p >= 1024) else {
            self.show_error(tr(
                "Port: enter a number between 1024 and 65535.",
                "Port : indiquez un nombre entre 1024 et 65535.",
            ));
            return;
        };
        self.report(self.repo.set_setting(REMOTE_PORT, &port.to_string()));
        if self.remote_enabled_setting() {
            self.start_remote();
        }
        self.refresh_remote_status();
        self.set_status(SharedString::from(tr(
            &format!("Port {port} saved"),
            &format!("Port {port} enregistré"),
        )));
    }

    /// Nouvelle clé : les QR codes déjà scannés ne fonctionnent plus.
    pub(super) fn remote_revoke(&self) {
        let token = crate::remote::new_token();
        self.report(self.repo.set_setting(REMOTE_TOKEN, &token));
        if let Some(s) = self.remote.borrow().as_ref() {
            s.set_token(token);
        }
        self.refresh_remote_status();
        self.set_status(SharedString::from(tr(
            "Access revoked: phones must scan the new QR code",
            "Accès révoqué : les téléphones doivent scanner le nouveau QR code",
        )));
    }

    pub(super) fn remote_pick_link(&self, index: i32) {
        self.ui.set_settings_remote_link_index(index);
        if let Some(port) = self.remote.borrow().as_ref().map(|s| s.port) {
            self.update_remote_qr(port);
        }
    }

    /// À appeler quand la grille change : les téléphones rechargent la page.
    pub(super) fn notify_remote(&self) {
        self.remote_version.fetch_add(1, Ordering::Relaxed);
    }
}

fn qr_image(text: &str) -> Option<slint::Image> {
    if text.is_empty() {
        return None;
    }
    let (size, modules) = crate::remote::qr_matrix(text)?;
    let px = size * QR_SCALE;
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(px as u32, px as u32);
    let pixels = buf.make_mut_slice();
    for y in 0..px {
        for x in 0..px {
            let dark = modules[(y / QR_SCALE) * size + x / QR_SCALE];
            let v = if dark { 0 } else { 255 };
            pixels[y * px + x] = slint::Rgba8Pixel { r: v, g: v, b: v, a: 255 };
        }
    }
    Some(slint::Image::from_rgba8(buf))
}
