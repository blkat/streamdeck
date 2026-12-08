//! Touche Écran : affiche un texte par-dessus tout l'écran, sans fond (lettres avec un contour
//! sombre pour rester lisibles), pendant quelques secondes. La fenêtre est transparente aux
//! clics et ne prend pas le clavier : on continue à jouer ou à travailler dessous.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Réglage d'une touche Écran, enregistré en JSON dans la colonne `action`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySpec {
    pub text: String,
    /// Durée d'affichage, en secondes.
    pub secs: u32,
    /// `top` | `center` | `bottom`
    pub pos: String,
    /// `s` | `m` | `l`
    pub size: String,
    /// Couleur des lettres (`#rrggbb`).
    pub color: String,
}

impl Default for OverlaySpec {
    fn default() -> Self {
        Self { text: String::new(), secs: 5, pos: "center".into(), size: "m".into(), color: "#ffffff".into() }
    }
}

impl OverlaySpec {
    pub fn parse(json: Option<&str>) -> Self {
        json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Numéro de l'affichage en cours : un nouvel affichage (ou [`hide`]) fait disparaître le précédent.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Affiche le texte (en arrière-plan) ; remplace le texte déjà affiché.
pub fn show(spec: &OverlaySpec) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let spec = spec.clone();
    std::thread::spawn(move || {
        if let Err(e) = win::run(&spec, generation) {
            tracing::warn!("texte à l'écran : {e:#}");
        }
    });
}

/// Fait disparaître le texte affiché.
pub fn hide() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

fn is_current(generation: u64) -> bool {
    GENERATION.load(Ordering::SeqCst) == generation
}

/// Polices du système, chargées une fois (la première lecture prend un moment).
fn fonts() -> Arc<resvg::usvg::fontdb::Database> {
    static DB: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = resvg::usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Coupe le texte en lignes d'au plus `max` caractères (aux espaces quand c'est possible).
fn wrap_lines(text: &str, max: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.lines() {
        let mut line = String::new();
        for word in para.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > max {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

/// Dessine le texte sur fond transparent, sur toute la largeur de l'écran.
/// Renvoie l'image (RGBA prémultiplié) et sa position verticale à l'écran.
pub fn render(spec: &OverlaySpec, screen_w: u32, screen_h: u32) -> Result<(resvg::tiny_skia::Pixmap, i32)> {
    let scale = screen_h as f32 / 1080.0;
    let font = match spec.size.as_str() {
        "s" => 40.0,
        "l" => 96.0,
        _ => 64.0,
    } * scale;
    let max_chars = ((screen_w as f32 * 0.9) / (font * 0.55)).max(8.0) as usize;
    let lines = wrap_lines(&spec.text, max_chars);
    if lines.is_empty() {
        anyhow::bail!("texte vide");
    }
    let line_h = font * 1.25;
    let pad = font * 0.4;
    let height = (lines.len() as f32 * line_h + pad * 2.0).ceil() as u32;
    let color = crate::color::hex_to_rgba(&spec.color)
        .map(|(r, g, b, _)| format!("#{r:02x}{g:02x}{b:02x}"))
        .unwrap_or_else(|| "#ffffff".into());
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{screen_w}" height="{height}"><g font-family="Segoe UI, Arial, sans-serif" font-weight="700" font-size="{font}" text-anchor="middle" fill="{color}" stroke="#000000" stroke-opacity="0.85" stroke-width="{stroke}" stroke-linejoin="round" paint-order="stroke">"##,
        stroke = (font * 0.14).max(2.0),
    );
    for (i, line) in lines.iter().enumerate() {
        let y = pad + i as f32 * line_h + font;
        svg.push_str(&format!(r#"<text x="{}" y="{y}">{}</text>"#, screen_w / 2, xml_escape(line)));
    }
    svg.push_str("</g></svg>");

    let opt = resvg::usvg::Options { fontdb: fonts(), ..Default::default() };
    let tree = resvg::usvg::Tree::from_str(&svg, &opt).context("dessin du texte")?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(screen_w, height).context("image du texte")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::identity(), &mut pixmap.as_mut());

    let y = match spec.pos.as_str() {
        "top" => (screen_h as f32 * 0.08) as i32,
        "bottom" => (screen_h as f32 * 0.88) as i32 - height as i32,
        _ => (screen_h as i32 - height as i32) / 2,
    };
    Ok((pixmap, y.max(0)))
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
        AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetSystemMetrics,
        PeekMessageW, RegisterClassW, ShowWindow, TranslateMessage, UpdateLayeredWindow, MSG,
        PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    const FADE: Duration = Duration::from_millis(300);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn wndproc(h: HWND, m: u32, w: usize, l: isize) -> isize {
        DefWindowProcW(h, m, w, l)
    }

    pub fn run(spec: &OverlaySpec, generation: u64) -> Result<()> {
        let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let (pixmap, y) = render(spec, sw.max(320) as u32, sh.max(240) as u32)?;
        if !is_current(generation) {
            return Ok(());
        }
        let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
        unsafe {
            let class = wide("StreamdeckOverlay");
            let inst = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: inst,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            // Déjà enregistrée au deuxième affichage : sans conséquence.
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                y,
                w,
                h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                inst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                anyhow::bail!("fenêtre du texte non créée");
            }

            // Image BGRA prémultipliée (ce qu'attend Windows), de haut en bas.
            let screen = GetDC(std::ptr::null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if !bits.is_null() {
                let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
                for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(pixmap.data().as_chunks::<4>().0) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = s[3];
                }
            }
            let old = SelectObject(mem, bmp);
            let update = |alpha: u8| {
                let pos = POINT { x: 0, y };
                let size = SIZE { cx: w, cy: h };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: alpha,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(hwnd, screen, &pos, &size, mem, &src, 0, &blend, ULW_ALPHA);
            };
            update(255);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);

            let shown = Instant::now();
            let total = Duration::from_secs(spec.secs.clamp(1, 600) as u64);
            let mut msg: MSG = std::mem::zeroed();
            loop {
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let elapsed = shown.elapsed();
                if elapsed >= total || !is_current(generation) {
                    break;
                }
                // Fondu de sortie.
                let left = total - elapsed;
                if left < FADE {
                    update((255.0 * left.as_secs_f32() / FADE.as_secs_f32()) as u8);
                }
                std::thread::sleep(Duration::from_millis(16));
            }

            DestroyWindow(hwnd);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod win {
    use super::*;
    pub fn run(_spec: &OverlaySpec, _generation: u64) -> Result<()> {
        anyhow::bail!("non disponible sur ce système")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_wrap_at_spaces() {
        assert_eq!(wrap_lines("un deux trois quatre", 9), vec!["un deux", "trois", "quatre"]);
        assert_eq!(wrap_lines("a\nb\n\n", 20), vec!["a", "b"]);
    }

    #[test]
    fn spec_round_trip_and_rendering() {
        let spec = OverlaySpec { text: "Je reviens <vite> !".into(), pos: "bottom".into(), ..Default::default() };
        assert_eq!(OverlaySpec::parse(Some(&spec.to_json())), spec);
        assert_eq!(OverlaySpec::parse(None), OverlaySpec::default());

        let (pixmap, y) = render(&spec, 1920, 1080).unwrap();
        assert_eq!(pixmap.width(), 1920);
        assert!(y > 540, "en bas de l'écran");
        let opaque = pixmap.data().as_chunks::<4>().0.iter().filter(|p| p[3] == 255).count();
        assert!(opaque > 1000, "le texte est dessiné ({opaque} points)");
        // Coins transparents : pas de fond.
        assert_eq!(pixmap.data()[3], 0);
        assert!(render(&OverlaySpec::default(), 1920, 1080).is_err(), "texte vide");
    }
}
