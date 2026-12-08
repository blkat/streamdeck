//! Touches Application : applis installées (comme le menu Démarrer), lancement,
//! icône de l'appli, et fenêtre déjà ouverte ramenée au premier plan.
//!
//! Une cible est ce que Windows sait ouvrir :
//! - `shell:AppsFolder\<id>` : une appli du menu Démarrer (classique ou Microsoft Store) ;
//!   le lien ne casse pas quand l'appli se met à jour ;
//! - le chemin d'un programme, d'un raccourci (.lnk), d'un fichier ou d'un dossier ;
//! - une adresse web.

use anyhow::{bail, Result};

pub const APPS_FOLDER_PREFIX: &str = "shell:AppsFolder\\";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    pub target: String,
    /// Outil de Windows ou de développeur (masqué par défaut dans la liste).
    pub system: bool,
}

/// Nom lisible d'une cible saisie ou déposée (« Discord », « Documents », « youtube.com »).
pub fn display_name(target: &str) -> String {
    let t = target.trim();
    if let Some(rest) = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")) {
        let host = rest.split('/').next().unwrap_or(rest);
        return host.trim_start_matches("www.").to_string();
    }
    let p = std::path::Path::new(t);
    p.file_stem()
        .or_else(|| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| t.to_string())
}

/// Entrées du menu Démarrer à ne jamais proposer : désinstalleurs, aides, liens web,
/// doublons 32 bits…
fn is_noise(name: &str, id: &str) -> bool {
    let n = name.to_lowercase();
    let i = id.to_lowercase();
    const WORDS: &[&str] = &[
        "uninstall", "désinstaller", "desinstaller", "readme", "lisez-moi", "release notes",
        "documentation", "manual", "manuel", "web site", "website", "faq", "sample",
        "reset preferences",
    ];
    WORDS.iter().any(|w| n.contains(w))
        || [".url", ".txt", ".chm", ".pdf", ".htm", ".html", ".ini", ".log"]
            .iter()
            .any(|e| i.ends_with(e))
        || i.starts_with("http://")
        || i.starts_with("https://")
        // SysWOW64 : versions 32 bits en double des outils de Windows.
        || i.starts_with("{d65231b0-b2f1-4857-a4ce-a8e7c6ea7d27}")
}

/// Outils de Windows et de développeur : utiles à peu de monde, donc masqués par défaut.
/// `path` est le programme visé quand on le connaît.
fn is_system_tool(name: &str, id: &str, path: Option<&str>) -> bool {
    let n = name.to_lowercase();
    let i = id.to_lowercase();
    if let Some(p) = path.map(|p| p.to_lowercase().replace('/', "\\")) {
        let windows_dir = std::env::var("SystemRoot")
            .unwrap_or_else(|_| r"C:\Windows".into())
            .to_lowercase();
        let file = p.rsplit('\\').next().unwrap_or(&p);
        // Outils de Windows qu'on garde quand même : ce sont des raccourcis courants.
        const KEEP: &[&str] = &["cmd.exe", "powershell.exe", "taskmgr.exe", "explorer.exe", "notepad.exe"];
        if p.starts_with(&format!("{windows_dir}\\")) && !KEEP.contains(&file) {
            return true;
        }
        if p.ends_with(".msc") {
            return true;
        }
    }
    const DEV: &[&str] = &[
        "command prompt for vs", "developer powershell", "native tools", "cross tools",
        "application verifier", "software development kit", "app cert kit", "debuggable package",
        "powershell ise", "pre-boot manager", "preboot manager",
    ];
    const SYSTEM_IDS: &[&str] = &[
        "microsoftwindows.client.", "microsoft.gethelp_", "microsoft.windowsfeedbackhub_",
        "microsoft.windows.administrativetools", "microsoft.windows.shell.rundialog",
        "microsoft.office.setlang", "microsoft.office.spreadsheetcompare",
    ];
    DEV.iter().any(|w| n.contains(w)) || SYSTEM_IDS.iter().any(|w| i.starts_with(w))
}

#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
pub fn list_installed_apps() -> Result<Vec<InstalledApp>> {
    Ok(Vec::new())
}
#[cfg(not(windows))]
pub fn launch(target: &str) -> Result<()> {
    std::process::Command::new("xdg-open").arg(target).spawn()?;
    Ok(())
}
#[cfg(not(windows))]
pub fn extract_icon_png(_target: &str) -> Result<Vec<u8>> {
    bail!("non disponible")
}
#[cfg(not(windows))]
pub fn focus_existing_window(_target: &str, _name: &str) -> bool {
    false
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use windows::core::{Interface, BOOL, GUID, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, SIZE};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath};
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, IPersistFile,
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VK_MENU,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    use windows::Win32::UI::Shell::{
        IEnumShellItems, IShellItem, IShellItem2, IShellItemImageFactory, IShellLinkW, SHCreateItemFromParsingName,
        SHGetKnownFolderItem, SHGetKnownFolderPath, ShellExecuteW, ShellLink, BHID_EnumItems,
        FOLDERID_AppsFolder, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
        SIIGBF, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SLGP_RAWPATH,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumChildWindows, EnumWindows, GetClassNameW, GetWindow, GetWindowLongW,
        GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_OWNER, SW_RESTORE, SW_SHOWNORMAL,
        WS_EX_TOOLWINDOW,
    };

    /// COM initialisé pour le thread courant le temps d'un appel.
    struct Com(bool);
    impl Com {
        fn init() -> Self {
            Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
        }
    }
    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    unsafe fn take_pwstr(p: PWSTR) -> String {
        let s = unsafe { p.to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
        s
    }

    /// Applis du menu Démarrer (dossier « Applications » de Windows), triées par nom.
    pub fn list_installed_apps() -> Result<Vec<InstalledApp>> {
        let _com = Com::init();
        let mut apps = Vec::new();
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let items: IEnumShellItems = folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)?;
            loop {
                let mut batch: [Option<IShellItem>; 32] = Default::default();
                let mut fetched = 0u32;
                if items.Next(&mut batch, Some(&mut fetched)).is_err() && fetched == 0 {
                    break;
                }
                if fetched == 0 {
                    break;
                }
                for item in batch.iter().take(fetched as usize).flatten() {
                    let (Ok(name), Ok(id)) = (
                        item.GetDisplayName(SIGDN_NORMALDISPLAY),
                        item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING),
                    ) else {
                        continue;
                    };
                    let (name, id) = (take_pwstr(name), take_pwstr(id));
                    if name.trim().is_empty() || id.is_empty() || is_noise(&name, &id) {
                        continue;
                    }
                    let known = resolve_known_folder_path(&id);
                    // Appli désinstallée dont l'entrée est restée dans le menu Démarrer.
                    if known.as_deref().is_some_and(|p| !std::path::Path::new(p).exists()) {
                        continue;
                    }
                    let path = known.or_else(|| link_target(item));
                    let system = is_system_tool(&name, &id, path.as_deref());
                    apps.push(InstalledApp {
                        name,
                        target: format!("{APPS_FOLDER_PREFIX}{id}"),
                        system,
                    });
                }
            }
        }
        apps.sort_by_key(|a| a.name.to_lowercase());
        apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name) && a.target == b.target);
        Ok(apps)
    }

    /// Ouvre la cible comme un double-clic dans l'Explorateur.
    pub fn launch(target: &str) -> Result<()> {
        let target = target.trim();
        if target.is_empty() {
            bail!(crate::i18n::tr("No application chosen.", "Aucune application choisie."));
        }
        let _com = Com::init();
        let r = unsafe {
            ShellExecuteW(
                None,
                &HSTRING::from("open"),
                &HSTRING::from(target),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if r.0 as isize <= 32 {
            bail!(crate::i18n::tr(
                &format!("Windows could not open « {target} » (it may have been uninstalled or moved)."),
                &format!("Windows n'a pas pu ouvrir « {target} » (désinstallé ou déplacé ?)."),
            ));
        }
        Ok(())
    }

    /// Icône de la cible en PNG (rognée, 128 px max), comme dans le menu Démarrer.
    pub fn extract_icon_png(target: &str) -> Result<Vec<u8>> {
        let _com = Com::init();
        let (w, h, mut px) = unsafe {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(target.trim()), None::<&IBindCtx>)?;
            let hbmp = factory.GetImage(
                SIZE { cx: 256, cy: 256 },
                SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0),
            )?;
            let obj = HGDIOBJ(hbmp.0);
            let mut bm = BITMAP::default();
            GetObjectW(obj, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut c_void));
            let (w, h) = (bm.bmWidth.max(1), bm.bmHeight.abs().max(1));
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut px = vec![0u8; (w * h * 4) as usize];
            let dc = CreateCompatibleDC(None);
            let lines = GetDIBits(dc, hbmp, 0, h as u32, Some(px.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(obj);
            if lines == 0 {
                bail!("icône illisible");
            }
            (w as u32, h as u32, px)
        };
        // BGRA prémultiplié → RGBA.
        let has_alpha = px.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
        for p in px.as_chunks_mut::<4>().0.iter_mut() {
            p.swap(0, 2);
            if !has_alpha {
                p[3] = 255;
            } else if p[3] > 0 && p[3] < 255 {
                let a = p[3] as u32;
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        let img = image::RgbaImage::from_raw(w, h, px).ok_or_else(|| anyhow::anyhow!("icône illisible"))?;
        png_trimmed(img)
    }

    /// Rogne les bords transparents (Windows centre les petites icônes dans un grand carré)
    /// puis ramène à 128 px au plus.
    fn png_trimmed(img: image::RgbaImage) -> Result<Vec<u8>> {
        let (w, h) = img.dimensions();
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for (x, y, p) in img.enumerate_pixels() {
            if p[3] > 8 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        if x1 < x0 || y1 < y0 {
            bail!("icône vide");
        }
        let side = (x1 - x0 + 1).max(y1 - y0 + 1);
        // Carré centré sur le contenu.
        let mut square = image::RgbaImage::new(side, side);
        let ox = (side - (x1 - x0 + 1)) / 2;
        let oy = (side - (y1 - y0 + 1)) / 2;
        for y in y0..=y1 {
            for x in x0..=x1 {
                square.put_pixel(x - x0 + ox, y - y0 + oy, *img.get_pixel(x, y));
            }
        }
        let out = if side > 128 {
            image::imageops::resize(&square, 128, 128, image::imageops::FilterType::Lanczos3)
        } else if side < 64 {
            image::imageops::resize(&square, 96, 96, image::imageops::FilterType::CatmullRom)
        } else {
            square
        };
        let mut bytes = Vec::new();
        out.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)?;
        Ok(bytes)
    }

    // ------------------------------------------------------------ fenêtre déjà ouverte

    /// Ce qui permet de reconnaître les fenêtres de l'appli.
    #[derive(Default, Debug)]
    struct Identity {
        exe: Option<String>,
        aumid: Option<String>,
        /// Nom de l'appli normalisé (« googlechrome »), dernier recours.
        name: String,
    }

    fn norm(s: &str) -> String {
        s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
    }

    fn exe_stem(path: &str) -> String {
        std::path::Path::new(path)
            .file_stem()
            .map(|s| norm(&s.to_string_lossy()))
            .unwrap_or_default()
    }

    fn is_exe(p: &str) -> bool {
        p.to_ascii_lowercase().ends_with(".exe")
    }

    /// `{GUID}\dossier\appli.exe` (forme des applis classiques du menu Démarrer) → chemin réel.
    /// Programme visé par une entrée « raccourci » du menu Démarrer (outils d'administration…).
    fn link_target(item: &IShellItem) -> Option<String> {
        let item2: IShellItem2 = item.cast().ok()?;
        let p = unsafe { item2.GetString(&PKEY_Link_TargetParsingPath) }.ok()?;
        let s = unsafe { take_pwstr(p) };
        (!s.is_empty()).then_some(s)
    }

    fn resolve_known_folder_path(id: &str) -> Option<String> {
        let rest = id.strip_prefix('{')?;
        let (guid, tail) = rest.split_once('}')?;
        let guid = GUID::try_from(guid).ok()?;
        let base = unsafe { SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None) }.ok()?;
        let base = unsafe { take_pwstr(base) };
        Some(format!("{base}{tail}"))
    }

    /// Programme et identifiant d'appli d'un raccourci .lnk.
    fn resolve_shortcut(path: &str) -> (Option<String>, Option<String>) {
        unsafe {
            let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else {
                return (None, None);
            };
            let Ok(file) = link.cast::<IPersistFile>() else { return (None, None) };
            if file.Load(&HSTRING::from(path), STGM_READ).is_err() {
                return (None, None);
            }
            let mut buf = [0u16; 1024];
            let exe = link
                .GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .ok()
                .map(|_| String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)]))
                .filter(|p| is_exe(p))
                .map(|p| expand_env(&p));
            let aumid = link
                .cast::<IPropertyStore>()
                .ok()
                .and_then(|s| s.GetValue(&PKEY_AppUserModel_ID).ok())
                .and_then(|v| PropVariantToStringAlloc(&v).ok())
                .map(|p| take_pwstr(p))
                .filter(|s| !s.is_empty());
            (exe, aumid)
        }
    }

    fn expand_env(p: &str) -> String {
        let mut out = p.to_string();
        while let Some(start) = out.find('%') {
            let Some(len) = out[start + 1..].find('%') else { break };
            let var = &out[start + 1..start + 1 + len];
            let val = std::env::var(var).unwrap_or_default();
            out.replace_range(start..start + len + 2, &val);
            if val.is_empty() {
                break;
            }
        }
        out
    }

    fn identity(target: &str, name: &str) -> Identity {
        let t = target.trim();
        let mut id = Identity { name: norm(name), ..Default::default() };
        if let Some(app_id) = t.strip_prefix(APPS_FOLDER_PREFIX) {
            if let Some(path) = resolve_known_folder_path(app_id) {
                if is_exe(&path) {
                    id.exe = Some(path);
                }
            } else if app_id.len() > 2 && app_id.as_bytes()[1] == b':' {
                if is_exe(app_id) {
                    id.exe = Some(app_id.to_string());
                }
            } else {
                id.aumid = Some(app_id.to_string());
            }
        } else if is_exe(t) {
            id.exe = Some(t.to_string());
        } else if t.to_ascii_lowercase().ends_with(".lnk") {
            let (exe, aumid) = resolve_shortcut(t);
            id.exe = exe;
            id.aumid = aumid;
        }
        // Lanceurs (Discord, Teams…) : le programme du raccourci n'est pas celui des fenêtres.
        if id.exe.as_deref().is_some_and(|e| {
            matches!(exe_stem(e).as_str(), "update" | "launcher" | "squirrel")
        }) {
            id.exe = None;
        }
        id
    }

    fn process_info(pid: u32) -> (Option<String>, Option<String>) {
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return (None, None);
            };
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let path = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
                .ok()
                .map(|_| String::from_utf16_lossy(&buf[..len as usize]));
            let mut abuf = [0u16; 512];
            let mut alen = abuf.len() as u32;
            let aumid = (GetApplicationUserModelId(h, &mut alen, Some(PWSTR(abuf.as_mut_ptr()))).0 == 0)
                .then(|| String::from_utf16_lossy(&abuf[..alen.saturating_sub(1) as usize]));
            let _ = CloseHandle(h);
            (path, aumid)
        }
    }

    fn window_aumid(hwnd: HWND) -> Option<String> {
        unsafe {
            let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
            let v = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
            let s = take_pwstr(PropVariantToStringAlloc(&v).ok()?);
            (!s.is_empty()).then_some(s)
        }
    }

    fn class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    struct Search<'a> {
        id: &'a Identity,
        own_pid: u32,
        found: Option<HWND>,
        child_aumid: Option<String>,
    }

    fn matches(id: &Identity, hwnd: HWND, pid: u32) -> bool {
        let (path, proc_aumid) = process_info(pid);
        if let (Some(exe), Some(path)) = (&id.exe, &path) {
            if exe.eq_ignore_ascii_case(path) {
                return true;
            }
        }
        if let Some(aumid) = &id.aumid {
            if proc_aumid.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(aumid))
                || window_aumid(hwnd).is_some_and(|a| a.eq_ignore_ascii_case(aumid))
            {
                return true;
            }
        }
        // Dernier recours : le nom de l'appli correspond au nom du programme (« Discord » ↔ Discord.exe).
        if let Some(path) = &path {
            let stem = exe_stem(path);
            let generic = ["explorer", "applicationframehost", "svchost", "cmd", "conhost", "java", "javaw", "python", "pythonw"];
            if stem.len() >= 4 && !generic.contains(&stem.as_str()) && !id.name.is_empty()
                && id.exe.is_none() && (id.name == stem || id.name.starts_with(&stem) || id.name.ends_with(&stem)) {
                    return true;
                }
        }
        false
    }

    unsafe extern "system" fn child_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let s = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if let (_, Some(a)) = process_info(pid) {
            s.child_aumid = Some(a);
            return BOOL(0);
        }
        BOOL(1)
    }

    unsafe extern "system" fn top_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let s = unsafe { &mut *(lparam.0 as *mut Search) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool()
                || GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid())
                || GetWindowTextLengthW(hwnd) == 0
                || (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0) != 0
            {
                return BOOL(1);
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut c_void, 4).is_ok()
                && cloaked != 0
            {
                return BOOL(1);
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == s.own_pid {
                return BOOL(1);
            }
            // Applis du Store : la fenêtre appartient à ApplicationFrameHost, le contenu à l'appli.
            if class_name(hwnd) == "ApplicationFrameWindow" {
                if let Some(aumid) = &s.id.aumid {
                    s.child_aumid = None;
                    let _ = EnumChildWindows(Some(hwnd), Some(child_cb), LPARAM(s as *mut Search as isize));
                    if s.child_aumid.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(aumid)) {
                        s.found = Some(hwnd);
                        return BOOL(0);
                    }
                }
                return BOOL(1);
            }
            if matches(s.id, hwnd, pid) {
                s.found = Some(hwnd);
                return BOOL(0);
            }
        }
        BOOL(1)
    }

    /// Si l'appli a déjà une fenêtre ouverte, la ramène devant et renvoie `true`.
    pub fn focus_existing_window(target: &str, name: &str) -> bool {
        let _com = Com::init();
        let id = identity(target, name);
        if id.exe.is_none() && id.aumid.is_none() && id.name.is_empty() {
            return false;
        }
        let mut search = Search { id: &id, own_pid: std::process::id(), found: None, child_aumid: None };
        unsafe {
            let _ = EnumWindows(Some(top_cb), LPARAM(&mut search as *mut Search as isize));
        }
        let Some(hwnd) = search.found else { return false };
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            if !SetForegroundWindow(hwnd).as_bool() {
                // Windows n'autorise le premier plan qu'après une action clavier : Alt simulé.
                keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_EXTENDEDKEY, 0);
                keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP, 0);
                let _ = SetForegroundWindow(hwnd);
            }
        }
        true
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn lists_start_menu_apps() {
            let apps = list_installed_apps().unwrap();
            assert!(!apps.is_empty(), "au moins une appli dans le menu Démarrer");
            assert!(apps.iter().all(|a| a.target.starts_with(APPS_FOLDER_PREFIX)));
            if std::env::var("SHOW_APPS").is_ok() {
                for a in &apps {
                    println!("{}\t{}", if a.system { "SYS" } else { "   " }, a.name);
                }
            }
        }

        #[test]
        fn extracts_an_icon() {
            let png = extract_icon_png(r"C:\Windows\System32\notepad.exe").unwrap();
            let img = image::load_from_memory(&png).unwrap();
            assert!(img.width() >= 64 && img.width() <= 128);
        }

        #[test]
        fn known_folder_ids_resolve_to_paths() {
            // {1AC14E77-…} = System32
            let p = resolve_known_folder_path(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe").unwrap();
            assert!(p.to_lowercase().ends_with(r"system32\notepad.exe"), "{p}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_names() {
        assert_eq!(display_name(r"C:\Users\x\Desktop\Discord.lnk"), "Discord");
        assert_eq!(display_name("https://www.youtube.com/watch?v=1"), "youtube.com");
        assert_eq!(display_name(r"D:\Musique"), "Musique");
    }

    #[test]
    fn noise_is_filtered() {
        assert!(is_noise("Uninstall Foo", "x"));
        assert!(is_noise("Site web", "https://example.com"));
        assert!(!is_noise("Discord", "com.squirrel.Discord.Discord"));
        assert!(is_noise("PuTTY Manual", "{G}/PuTTY/putty.chm"));
        assert!(is_noise("Windows PowerShell (x86)", "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}/p.exe"));
    }

    #[test]
    fn system_tools_are_flagged() {
        let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let in_win = |f: &str| format!(r"{win}\System32\{f}");
        let sys = |n: &str, id: &str, p: Option<&str>| is_system_tool(n, id, p);
        assert!(sys("Accès vocal", "{G}", Some(&in_win("voiceaccess.exe"))));
        assert!(sys("Services", "{G}", Some(&in_win("services.msc"))));
        assert!(sys("x86_x64 Cross Tools Command Prompt for VS 2022", "Microsoft.AutoGenerated.{9}", None));
        assert!(sys("Actions par clic", "MicrosoftWindows.Client.CoreAI_cw5n1h2txyewy!ClickToDoApp", None));
        assert!(!sys("Invite de commandes", "{G}", Some(&in_win("cmd.exe"))));
        assert!(!sys("Discord", "com.squirrel.Discord.Discord", None));
        assert!(!sys("Audacity", "{G}", Some(r"C:\Program Files\Audacity\Audacity.exe")));
    }
}
