//! Touches Clavier et Texte : simule un raccourci clavier, une touche multimédia
//! (lecture / pause, piste suivante, volume…) ou la frappe d'un texte.
//!
//! Les appuis partent vers la fenêtre au premier plan. Quand on clique la touche dans la
//! fenêtre de Streamdeck, c'est elle qui est au premier plan : on rend d'abord la main à la
//! fenêtre utilisée juste avant (suivie par [`note_foreground`]). Les touches multimédia
//! agissent partout (Spotify, Deezer, YouTube dans le navigateur…) : pas besoin de premier plan.

use anyhow::Result;
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};

/// Une touche du clavier : nom enregistré, libellés anglais / français, code Windows (VK).
#[derive(Debug, Clone, PartialEq)]
pub struct KeyName {
    pub token: String,
    pub en: String,
    pub fr: String,
    pub vk: u16,
}

impl KeyName {
    fn new(token: &str, en: &str, fr: &str, vk: u16) -> Self {
        Self { token: token.into(), en: en.into(), fr: fr.into(), vk }
    }

    pub fn label(&self) -> String {
        crate::i18n::tr(&self.en, &self.fr)
    }
}

/// Touches proposées pour un raccourci (lettres, chiffres, F1-F24, touches spéciales).
pub fn keys() -> &'static [KeyName] {
    static KEYS: OnceLock<Vec<KeyName>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let mut v = Vec::new();
        for c in b'A'..=b'Z' {
            let s = (c as char).to_string();
            v.push(KeyName::new(&s, &s, &s, c as u16));
        }
        for c in b'0'..=b'9' {
            let s = (c as char).to_string();
            v.push(KeyName::new(&s, &s, &s, c as u16));
        }
        for n in 1..=24u16 {
            let s = format!("F{n}");
            v.push(KeyName::new(&s, &s, &s, 0x6F + n));
        }
        for (t, en, fr, vk) in [
            ("Enter", "Enter", "Entrée", 0x0D),
            ("Escape", "Escape", "Échap", 0x1B),
            ("Tab", "Tab", "Tab", 0x09),
            ("Space", "Space", "Espace", 0x20),
            ("Backspace", "Backspace", "Retour arrière", 0x08),
            ("Delete", "Delete", "Suppr", 0x2E),
            ("Insert", "Insert", "Inser", 0x2D),
            ("Home", "Home", "Début", 0x24),
            ("End", "End", "Fin", 0x23),
            ("PageUp", "Page Up", "Page préc.", 0x21),
            ("PageDown", "Page Down", "Page suiv.", 0x22),
            ("Left", "Left arrow", "Flèche gauche", 0x25),
            ("Up", "Up arrow", "Flèche haut", 0x26),
            ("Right", "Right arrow", "Flèche droite", 0x27),
            ("Down", "Down arrow", "Flèche bas", 0x28),
            ("PrintScreen", "Print Screen", "Impr. écran", 0x2C),
            ("Pause", "Pause", "Pause", 0x13),
            ("CapsLock", "Caps Lock", "Verr. maj", 0x14),
            ("NumLock", "Num Lock", "Verr. num", 0x90),
            ("ScrollLock", "Scroll Lock", "Arrêt défil", 0x91),
            ("ContextMenu", "Menu key", "Touche menu", 0x5D),
        ] {
            v.push(KeyName::new(t, en, fr, vk));
        }
        v
    })
}

/// Touches multimédia : elles pilotent le lecteur en cours (Spotify, Deezer, YouTube…).
pub fn media_keys() -> &'static [KeyName] {
    static MEDIA: OnceLock<Vec<KeyName>> = OnceLock::new();
    MEDIA.get_or_init(|| {
        vec![
            KeyName::new("MediaPlayPause", "Play / pause", "Lecture / pause", 0xB3),
            KeyName::new("MediaNext", "Next track", "Piste suivante", 0xB0),
            KeyName::new("MediaPrev", "Previous track", "Piste précédente", 0xB1),
            KeyName::new("MediaStop", "Stop playback", "Arrêter la lecture", 0xB2),
            KeyName::new("VolumeUp", "Volume up", "Volume +", 0xAF),
            KeyName::new("VolumeDown", "Volume down", "Volume −", 0xAE),
            KeyName::new("VolumeMute", "Mute / unmute", "Couper / rétablir le son", 0xAD),
        ]
    })
}

fn find_key(token: &str) -> Option<&'static KeyName> {
    keys()
        .iter()
        .chain(media_keys())
        .find(|k| k.token.eq_ignore_ascii_case(token))
}

/// Raccourci : modificateurs + une touche (ou une touche multimédia seule).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Combo {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
    pub key: String,
}

impl Combo {
    /// Lit « Ctrl+Shift+M », « Alt+F4 », « MediaPlayPause »… `None` si la touche est inconnue.
    pub fn parse(s: &str) -> Option<Combo> {
        let mut c = Combo::default();
        for part in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => c.ctrl = true,
                "shift" => c.shift = true,
                "alt" => c.alt = true,
                "win" | "windows" | "super" => c.win = true,
                _ => {
                    if !c.key.is_empty() {
                        return None;
                    }
                    c.key = find_key(part)?.token.clone();
                }
            }
        }
        (!c.key.is_empty()).then_some(c)
    }

    pub fn media(token: &str) -> Combo {
        Combo { key: token.into(), ..Default::default() }
    }

    pub fn is_media(&self) -> bool {
        media_keys().iter().any(|k| k.token == self.key)
    }

    /// Forme enregistrée : « Ctrl+Shift+M ».
    pub fn to_setting(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.is_media() {
            return self.key.clone();
        }
        if self.ctrl { parts.push("Ctrl"); }
        if self.shift { parts.push("Shift"); }
        if self.alt { parts.push("Alt"); }
        if self.win { parts.push("Win"); }
        parts.push(&self.key);
        parts.join("+")
    }

    /// Libellé lisible, dans la langue de l'interface : « Ctrl+Maj+M », « Lecture / pause ».
    pub fn label(&self) -> String {
        let key = find_key(&self.key).map(KeyName::label).unwrap_or_else(|| self.key.clone());
        if self.is_media() {
            return key;
        }
        let mut parts: Vec<String> = Vec::new();
        if self.ctrl { parts.push("Ctrl".into()); }
        if self.shift { parts.push(crate::i18n::tr("Shift", "Maj")); }
        if self.alt { parts.push("Alt".into()); }
        if self.win { parts.push("Win".into()); }
        parts.push(key);
        parts.join("+")
    }
}

/// Ce qu'on demande au fil d'envoi (un seul fil : les appuis partent dans l'ordre).
enum Job {
    Combo(Combo),
    Text(String),
}

fn worker() -> &'static Mutex<Sender<Job>> {
    static TX: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("input".into())
            .spawn(move || {
                for job in rx {
                    let res = match job {
                        Job::Combo(c) => {
                            if !c.is_media() {
                                win::give_focus_back();
                            }
                            win::wait_modifiers_released();
                            win::send_combo(&c)
                        }
                        Job::Text(t) => {
                            win::give_focus_back();
                            win::wait_modifiers_released();
                            win::type_text(&t)
                        }
                    };
                    if let Err(e) = res {
                        tracing::warn!("envoi clavier : {e:#}");
                    }
                }
            })
            .expect("fil clavier");
        Mutex::new(tx)
    })
}

/// Envoie le raccourci (en arrière-plan, dans l'ordre des demandes).
pub fn send_combo(c: &Combo) {
    let _ = worker().lock().unwrap_or_else(|e| e.into_inner()).send(Job::Combo(c.clone()));
}

/// Tape le texte dans la fenêtre au premier plan (en arrière-plan, dans l'ordre des demandes).
pub fn type_text(text: &str) {
    let _ = worker().lock().unwrap_or_else(|e| e.into_inner()).send(Job::Text(text.to_string()));
}

/// Durée approximative de la frappe d'un texte (pour enchaîner la suite d'une multi-action).
pub fn typing_duration_ms(text: &str) -> u64 {
    150 + text.chars().count() as u64 * 4
}

/// À appeler régulièrement : retient la dernière fenêtre au premier plan qui n'est pas Streamdeck.
pub fn note_foreground(own_window: isize) {
    win::note_foreground(own_window);
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD,
        KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
        VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT, VK_TAB,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsWindow, SetForegroundWindow,
    };

    static OWN: AtomicIsize = AtomicIsize::new(0);
    static LAST: AtomicIsize = AtomicIsize::new(0);

    pub fn note_foreground(own: isize) {
        if own != 0 {
            OWN.store(own, Ordering::Relaxed);
        }
        let fg = unsafe { GetForegroundWindow() } as isize;
        if fg != 0 && fg != OWN.load(Ordering::Relaxed) {
            LAST.store(fg, Ordering::Relaxed);
        }
    }

    /// Si Streamdeck est au premier plan (clic sur une touche), rend la main à la fenêtre d'avant.
    pub fn give_focus_back() {
        let own = OWN.load(Ordering::Relaxed);
        let last = LAST.load(Ordering::Relaxed);
        unsafe {
            if own == 0 || GetForegroundWindow() as isize != own || last == 0 {
                return;
            }
            let hwnd = last as *mut core::ffi::c_void;
            if IsWindow(hwnd) == 0 {
                return;
            }
            if SetForegroundWindow(hwnd) == 0 {
                // Windows n'autorise le premier plan qu'après une action clavier : Alt simulé.
                keybd_event(VK_MENU as u8, 0, KEYEVENTF_EXTENDEDKEY, 0);
                keybd_event(VK_MENU as u8, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
                SetForegroundWindow(hwnd);
            }
        }
        // Le temps que la fenêtre reprenne vraiment le clavier.
        std::thread::sleep(Duration::from_millis(120));
    }

    /// Raccourci global (ex. Ctrl+Alt+1) : attendre qu'on ait lâché ses touches, sinon elles
    /// se mélangent à ce qu'on envoie. Au plus une seconde.
    pub fn wait_modifiers_released() {
        let start = Instant::now();
        let held = || unsafe {
            [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
                .iter()
                .any(|vk| (GetAsyncKeyState(*vk as i32) as u16 & 0x8000) != 0)
        };
        while held() && start.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    fn is_extended(vk: u16) -> bool {
        matches!(
            vk,
            0x21..=0x28 | 0x2C | 0x2D | 0x2E | 0x5B | 0x5C | 0x5D | 0x90 | 0xAD..=0xB3
        )
    }

    fn key_input(vk: u16, up: bool) -> INPUT {
        let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
        if is_extended(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn unicode_input(unit: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn send(inputs: &[INPUT]) -> Result<()> {
        let sent = unsafe {
            SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32)
        };
        if sent as usize != inputs.len() {
            anyhow::bail!(
                "Windows a refusé l'envoi des touches (fenêtre d'une appli lancée en administrateur ?)"
            );
        }
        Ok(())
    }

    pub fn send_combo(c: &Combo) -> Result<()> {
        let Some(key) = find_key(&c.key) else {
            anyhow::bail!("touche inconnue : {}", c.key);
        };
        let mut mods: Vec<u16> = Vec::new();
        if c.ctrl { mods.push(VK_CONTROL); }
        if c.shift { mods.push(VK_SHIFT); }
        if c.alt { mods.push(VK_MENU); }
        if c.win { mods.push(VK_LWIN); }
        let mut inputs: Vec<INPUT> = mods.iter().map(|vk| key_input(*vk, false)).collect();
        inputs.push(key_input(key.vk, false));
        inputs.push(key_input(key.vk, true));
        inputs.extend(mods.iter().rev().map(|vk| key_input(*vk, true)));
        send(&inputs)
    }

    pub fn type_text(text: &str) -> Result<()> {
        for ch in text.chars() {
            let inputs: Vec<INPUT> = match ch {
                '\r' => continue,
                '\n' => vec![key_input(VK_RETURN, false), key_input(VK_RETURN, true)],
                '\t' => vec![key_input(VK_TAB, false), key_input(VK_TAB, true)],
                _ => {
                    let mut buf = [0u16; 2];
                    let units = ch.encode_utf16(&mut buf);
                    let mut v: Vec<INPUT> = units.iter().map(|u| unicode_input(*u, false)).collect();
                    v.extend(units.iter().map(|u| unicode_input(*u, true)));
                    v
                }
            };
            send(&inputs)?;
            // Certaines applis perdent des caractères envoyés trop vite.
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod win {
    use super::*;
    pub fn note_foreground(_own: isize) {}
    pub fn give_focus_back() {}
    pub fn wait_modifiers_released() {}
    pub fn send_combo(_c: &Combo) -> Result<()> {
        anyhow::bail!("non disponible sur ce système")
    }
    pub fn type_text(_t: &str) -> Result<()> {
        anyhow::bail!("non disponible sur ce système")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_round_trip() {
        let c = Combo::parse("ctrl + shift+m").unwrap();
        assert!(c.ctrl && c.shift && !c.alt && !c.win);
        assert_eq!(c.key, "M");
        assert_eq!(c.to_setting(), "Ctrl+Shift+M");
        assert_eq!(Combo::parse("Alt+F4").unwrap().to_setting(), "Alt+F4");
        let m = Combo::parse("MediaPlayPause").unwrap();
        assert!(m.is_media());
        assert_eq!(m.to_setting(), "MediaPlayPause");
        assert!(Combo::parse("Ctrl+Nope").is_none());
        assert!(Combo::parse("Ctrl+A+B").is_none());
        assert!(Combo::parse("Ctrl").is_none());
    }
}
