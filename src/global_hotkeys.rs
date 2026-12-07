//! Raccourcis globaux : déclenchent les touches du deck même quand l'app est en arrière-plan.
//!
//! Windows : `RegisterHotKey` dans un fil dédié qui a sa propre file de messages.
//! Le fil reçoit `WM_HOTKEY` et le transmet à l'interface par un canal ; on lui envoie
//! la nouvelle liste de raccourcis avec un message `WM_APP` (changement de page, réglages…).
//!
//! Un raccourci global exige des touches de modification (Ctrl, Alt, Maj) : sans elles,
//! taper la lettre dans n'importe quelle application déclencherait le deck.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Identifiant réservé au raccourci « Stop tout ».
pub const STOP_ALL_ID: i32 = 9_999;

/// Touches de modification proposées. Ctrl+Alt correspond à AltGr sur un clavier français
/// (€, @, #…) : on le déconseille et on propose Ctrl+Alt+Maj par défaut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifiers {
    CtrlAltShift,
    CtrlShift,
    CtrlAlt,
    AltShift,
}

impl Modifiers {
    pub fn from_setting(s: &str) -> Self {
        match s.trim() {
            "ctrl_shift" => Self::CtrlShift,
            "ctrl_alt" => Self::CtrlAlt,
            "alt_shift" => Self::AltShift,
            _ => Self::CtrlAltShift,
        }
    }

    pub fn as_setting(self) -> &'static str {
        match self {
            Self::CtrlAltShift => "ctrl_alt_shift",
            Self::CtrlShift => "ctrl_shift",
            Self::CtrlAlt => "ctrl_alt",
            Self::AltShift => "alt_shift",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CtrlAltShift => "Ctrl+Alt+Maj",
            Self::CtrlShift => "Ctrl+Maj",
            Self::CtrlAlt => "Ctrl+Alt",
            Self::AltShift => "Alt+Maj",
        }
    }

    #[cfg(windows)]
    fn win_flags(self) -> u32 {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT};
        match self {
            Self::CtrlAltShift => MOD_CONTROL | MOD_ALT | MOD_SHIFT,
            Self::CtrlShift => MOD_CONTROL | MOD_SHIFT,
            Self::CtrlAlt => MOD_CONTROL | MOD_ALT,
            Self::AltShift => MOD_ALT | MOD_SHIFT,
        }
    }
}

/// Un raccourci à enregistrer : `id` revient tel quel quand il est déclenché.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub id: i32,
    /// Code de touche physique au format winit (`KeyQ`, `Digit1`, `F5`, `Space`…).
    pub key_code: String,
}

/// Code de balayage (position physique) d'une touche, au format winit.
pub fn scan_code(key_code: &str) -> Option<u32> {
    // Rangées de lettres (noms QWERTY des positions physiques) et leur premier code.
    const LETTER_ROWS: [(&str, u32); 3] = [("QWERTYUIOP", 0x10), ("ASDFGHJKL", 0x1E), ("ZXCVBNM", 0x2C)];
    if let Some(l) = key_code.strip_prefix("Key") {
        let c = l.chars().next().filter(|_| l.len() == 1)?;
        return LETTER_ROWS
            .iter()
            .find_map(|(row, first)| row.find(c).map(|i| first + i as u32));
    }
    if let Some(d) = key_code.strip_prefix("Digit") {
        let n: u32 = d.parse().ok()?;
        return Some(if n == 0 { 0x0B } else { 0x01 + n });
    }
    if let Some(f) = key_code.strip_prefix('F') {
        let n: u32 = f.parse().ok()?;
        return match n {
            1..=10 => Some(0x3A + n),
            11 => Some(0x57),
            12 => Some(0x58),
            _ => None,
        };
    }
    match key_code {
        "Semicolon" => Some(0x27),
        "Comma" => Some(0x33),
        "Period" => Some(0x34),
        "Slash" => Some(0x35),
        "Space" => Some(0x39),
        _ => None,
    }
}

/// Fil de raccourcis globaux. Le déposer désenregistre tout.
/// Raccourcis à enregistrer, transmis au thread qui les écoute.
type PendingBindings = Arc<Mutex<Option<(Modifiers, Vec<Binding>)>>>;

pub struct GlobalHotkeys {
    #[allow(dead_code)]
    thread_id: u32,
    pending: PendingBindings,
    /// Raccourcis déclenchés (id).
    pub triggered: Receiver<i32>,
    /// Après chaque mise à jour : nombre de raccourcis refusés (déjà pris ailleurs).
    pub failures: Receiver<usize>,
}

impl GlobalHotkeys {
    #[cfg(windows)]
    pub fn start() -> Option<Self> {
        let (tx_hit, rx_hit) = channel::<i32>();
        let (tx_fail, rx_fail) = channel::<usize>();
        let (tx_id, rx_id) = channel::<u32>();
        let pending: PendingBindings = Arc::new(Mutex::new(None));
        let pending_t = pending.clone();
        std::thread::Builder::new()
            .name("global-hotkeys".into())
            .spawn(move || hotkey_thread(pending_t, tx_hit, tx_fail, tx_id))
            .ok()?;
        let thread_id = rx_id.recv().ok()?;
        Some(Self { thread_id, pending, triggered: rx_hit, failures: rx_fail })
    }

    #[cfg(not(windows))]
    pub fn start() -> Option<Self> {
        None
    }

    /// Remplace tous les raccourcis enregistrés (liste vide = tout désactiver).
    pub fn set(&self, modifiers: Modifiers, bindings: Vec<Binding>) {
        if let Ok(mut p) = self.pending.lock() {
            *p = Some((modifiers, bindings));
        }
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
            PostThreadMessageW(self.thread_id, WM_APP + 1, 0, 0);
        }
    }
}

impl Drop for GlobalHotkeys {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
    }
}

#[cfg(windows)]
fn hotkey_thread(
    pending: PendingBindings,
    tx_hit: Sender<i32>,
    tx_fail: Sender<usize>,
    tx_id: Sender<u32>,
) {
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, RegisterHotKey, UnregisterHotKey, MAPVK_VSC_TO_VK, MOD_NOREPEAT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, PeekMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY,
    };

    let mut registered: Vec<i32> = Vec::new();
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        // Crée la file de messages du fil avant d'annoncer qu'il est prêt.
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        let _ = tx_id.send(GetCurrentThreadId());

        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY {
                let _ = tx_hit.send(msg.wParam as i32);
            } else if msg.message == WM_APP + 1 {
                let next = pending.lock().ok().and_then(|mut p| p.take());
                let Some((mods, bindings)) = next else { continue };
                for id in registered.drain(..) {
                    UnregisterHotKey(std::ptr::null_mut(), id);
                }
                let mut failed = 0;
                for b in bindings {
                    let Some(sc) = scan_code(&b.key_code) else { continue };
                    // Disposition du clavier actuelle : position physique → touche virtuelle.
                    let vk = MapVirtualKeyW(sc, MAPVK_VSC_TO_VK);
                    if vk == 0 {
                        continue;
                    }
                    if RegisterHotKey(std::ptr::null_mut(), b.id, mods.win_flags() | MOD_NOREPEAT, vk) != 0 {
                        registered.push(b.id);
                    } else {
                        failed += 1;
                    }
                }
                let _ = tx_fail.send(failed);
            }
        }
        for id in registered {
            UnregisterHotKey(std::ptr::null_mut(), id);
        }
    }
}

#[cfg(not(windows))]
#[allow(dead_code)]
fn hotkey_thread(
    _: PendingBindings,
    _: Sender<i32>,
    _: Sender<usize>,
    _: Sender<u32>,
) {
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_codes_follow_physical_positions() {
        assert_eq!(scan_code("KeyQ"), Some(0x10)); // « A » en AZERTY
        assert_eq!(scan_code("KeyP"), Some(0x19));
        assert_eq!(scan_code("KeyA"), Some(0x1E)); // « Q » en AZERTY
        assert_eq!(scan_code("KeyZ"), Some(0x2C)); // « W » en AZERTY
        assert_eq!(scan_code("Semicolon"), Some(0x27));
        assert_eq!(scan_code("Digit1"), Some(0x02));
        assert_eq!(scan_code("Digit0"), Some(0x0B));
        assert_eq!(scan_code("F1"), Some(0x3B));
        assert_eq!(scan_code("F12"), Some(0x58));
        assert_eq!(scan_code("Space"), Some(0x39));
        assert_eq!(scan_code("Unknown"), None);
    }

    #[test]
    fn modifiers_round_trip() {
        for m in [Modifiers::CtrlAltShift, Modifiers::CtrlShift, Modifiers::CtrlAlt, Modifiers::AltShift] {
            assert_eq!(Modifiers::from_setting(m.as_setting()), m);
        }
        assert_eq!(Modifiers::from_setting(""), Modifiers::CtrlAltShift);
    }

    #[cfg(windows)]
    #[test]
    fn registers_and_releases_hotkeys() {
        let hk = GlobalHotkeys::start().expect("fil de raccourcis");
        hk.set(Modifiers::CtrlAltShift, vec![Binding { id: 1, key_code: "F9".into() }]);
        let failed = hk.failures.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(failed, 0, "Ctrl+Alt+Maj+F9 devrait être libre");
        hk.set(Modifiers::CtrlAltShift, vec![]);
        assert_eq!(hk.failures.recv_timeout(std::time::Duration::from_secs(2)).unwrap(), 0);
    }
}
