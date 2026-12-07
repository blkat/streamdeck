use crate::paths::AppPaths;
use anyhow::{bail, Context, Result};
use image::imageops::FilterType;
use image::ImageFormat;
use slint::Image;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Taille cible (px) — touches de 72 px et aperçu de 96 px, nets jusqu'à un écran à 250 %.
pub const SLOT_IMAGE_PX: u32 = 256;

/// Taille maximale téléchargée (une photo d'appareil fait souvent 10 à 20 Mo).
const MAX_IMAGE_BYTES: u64 = 30 * 1024 * 1024;

/// Préfixe des icônes d'applications extraites (touches Application).
pub const APP_ICON_PREFIX: &str = "app-icon-";

pub fn is_image_appearance(appearance: &str) -> bool {
    appearance == "image"
}

/// Nom de fichier image (`discord.png`) plutôt qu'identifiant d'icône du catalogue (`music`).
pub fn is_image_file_name(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg"
            )
        })
}

pub fn slot_photo_path(paths: &AppPaths, filename: &str) -> PathBuf {
    paths.image_file(filename)
}

pub fn load_slot_photo(paths: &AppPaths, filename: &str) -> Option<Image> {
    load_slot_photo_at_base(&paths.data, filename)
}

pub fn load_slot_photo_at_base(base: &Path, filename: &str) -> Option<Image> {
    let path = base.join("assets").join("images").join(filename);
    if path.is_file() {
        Image::load_from_path(&path).ok()
    } else {
        None
    }
}

pub fn import_slot_image_from_file(paths: &AppPaths, source: &Path) -> Result<String> {
    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg") {
        bail!(
            "{}",
            crate::i18n::tr(
                "Unsupported format — use PNG, JPG, GIF, WebP or SVG.",
                "Format non pris en charge — utilisez PNG, JPG, GIF, WebP ou SVG.",
            )
        );
    }
    let bytes = std::fs::read(source).with_context(|| format!("lecture {}", source.display()))?;
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.trim().is_empty());
    save_slot_image_bytes(paths, &bytes, stem.as_deref())
}

const HTTP_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36";

/// Nettoie une URL collée depuis le presse-papiers (espaces, guillemets typographiques).
pub fn normalize_image_url(url: &str) -> String {
    url.trim()
        .trim_matches(|c: char| {
            c.is_whitespace() || c == '"' || c == '\'' || c == '\u{201c}' || c == '\u{201d}'
        })
        .to_string()
}

/// Ajuste les URL CDN (Unsplash, etc.) pour obtenir JPEG/PNG plutôt qu'AVIF.
pub fn adjust_image_url_for_download(url: &str) -> String {
    let lower = url.to_ascii_lowercase();
    if !lower.contains("unsplash.com") {
        return url.to_string();
    }
    let mut out = url.to_string();
    if !out.contains("fm=") {
        let sep = if out.contains('?') { '&' } else { '?' };
        out.push_str(&format!("{sep}fm=jpg"));
    }
    out
}

pub fn import_slot_image_from_url(
    paths: &AppPaths,
    url: &str,
    custom_name: Option<&str>,
) -> Result<String> {
    let url = normalize_image_url(url);
    if url.is_empty() {
        bail!("{}", crate::i18n::tr("Paste an image link first.", "Collez d'abord un lien d'image."));
    }
    if !url.starts_with("http://") && !url.starts_with("https://") {
        bail!(
            "{}",
            crate::i18n::tr(
                "This isn't a web link (it must start with http:// or https://). For a file on your PC, use « File ».",
                "Ce n'est pas un lien web (il doit commencer par http:// ou https://). Pour un fichier du PC, utilisez « Fichier ».",
            )
        );
    }
    let url = adjust_image_url_for_download(&url);
    let bytes = download_image_bytes(&url)?;
    let stem = custom_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(sanitize_image_stem)
        .or_else(|| stem_from_url(&url));
    save_slot_image_bytes(paths, &bytes, stem.as_deref())
}

fn download_image_bytes(url: &str) -> Result<Vec<u8>> {
    let lower = url.to_ascii_lowercase();
    let mut req = ureq::get(url)
        .set("User-Agent", HTTP_USER_AGENT)
        // Ne pas demander AVIF en priorité — le crate `image` ne le décode pas.
        .set("Accept", "image/jpeg,image/png,image/gif,image/webp,*/*;q=0.5");
    if lower.contains("unsplash.com") {
        req = req.set("Referer", "https://unsplash.com/");
    }
    let response = req.call().map_err(|e| match e {
        ureq::Error::Status(404 | 410, _) => anyhow::anyhow!(
            "{}",
            crate::i18n::tr(
                "No image at this address (error 404). Check the link.",
                "Aucune image à cette adresse (erreur 404). Vérifiez le lien.",
            )
        ),
        ureq::Error::Status(401 | 403, _) => anyhow::anyhow!(
            "{}",
            crate::i18n::tr(
                "This site refuses the download (error 403). Save the image on your PC, then use « File ».",
                "Ce site refuse le téléchargement (erreur 403). Enregistrez l'image sur votre PC puis utilisez « Fichier ».",
            )
        ),
        ureq::Error::Status(code, _) => anyhow::anyhow!(
            "{}",
            crate::i18n::tr(
                &format!("The site answered with error {code}."),
                &format!("Le site a répondu par une erreur {code}."),
            )
        ),
        ureq::Error::Transport(t) => anyhow::anyhow!(
            "{} ({t})",
            crate::i18n::tr(
                "Can't reach the site — check your connection and the link.",
                "Impossible de joindre le site — vérifiez votre connexion et le lien.",
            )
        ),
    })?;
    // Lecture plafonnée : on ne charge jamais plus que la limite en mémoire.
    let mut bytes = Vec::new();
    std::io::copy(
        &mut std::io::Read::take(response.into_reader(), MAX_IMAGE_BYTES + 1),
        &mut bytes,
    )
    .context("lecture réponse HTTP")?;
    if bytes.is_empty() {
        bail!("{}", crate::i18n::tr("The site sent an empty file.", "Le site a renvoyé un fichier vide."));
    }
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        bail!(
            "{}",
            crate::i18n::tr("Image too large (max 30 MB).", "Image trop volumineuse (30 Mo max.).")
        );
    }
    if !looks_like_svg(&bytes) && looks_like_html(&bytes) {
        bail!(
            "{}",
            crate::i18n::tr(
                "This link opens a web page, not an image. Right-click the image → « Copy image address » and paste that link.",
                "Ce lien ouvre une page web, pas une image. Clic droit sur l'image → « Copier l'adresse de l'image », puis collez ce lien.",
            )
        );
    }
    Ok(bytes)
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    let text = String::from_utf8_lossy(head).to_ascii_lowercase();
    let t = text.trim_start_matches('\u{feff}').trim_start();
    t.starts_with("<svg") || ((t.starts_with("<?xml") || t.starts_with("<!doctype svg")) && text.contains("<svg"))
}

/// Rend un SVG dans un carré transparent, sans le rogner (logos, icônes).
fn render_svg(bytes: &[u8], size: u32) -> Result<image::DynamicImage> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default())
        .context("SVG illisible")?;
    let svg = tree.size();
    let scale = (size as f32 / svg.width()).min(size as f32 / svg.height());
    let mut pixmap = tiny_skia::Pixmap::new(size, size).context("pixmap SVG")?;
    let dx = (size as f32 - svg.width() * scale) / 2.0;
    let dy = (size as f32 - svg.height() * scale) / 2.0;
    let transform = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // tiny-skia stocke des couleurs prémultipliées par l'alpha.
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    let buf = image::RgbaImage::from_raw(size, size, rgba).context("image SVG")?;
    Ok(image::DynamicImage::ImageRgba8(buf))
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let head: Vec<u8> = bytes
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .take(32)
        .collect();
    head.starts_with(b"<!")
        || head.starts_with(b"<html")
        || head.starts_with(b"<HTML")
        || head.starts_with(b"<?xml")
            && bytes
                .windows(5)
                .any(|w| w.eq_ignore_ascii_case(b"<html"))
}

fn save_slot_image_bytes(
    paths: &AppPaths,
    bytes: &[u8],
    preferred_stem: Option<&str>,
) -> Result<String> {
    let resized = if looks_like_svg(bytes) {
        render_svg(bytes, SLOT_IMAGE_PX)?
    } else {
        if let Ok(ImageFormat::Avif) = image::guess_format(bytes) {
            bail!(
                "{}",
                crate::i18n::tr(
                    "AVIF images aren't supported. Save the image as PNG or JPG, then use « File ».",
                    "Les images AVIF ne sont pas prises en charge. Enregistrez-la en PNG ou JPG puis utilisez « Fichier ».",
                )
            );
        }
        let img = image::load_from_memory(bytes).map_err(|_| {
            anyhow::anyhow!(
                "{}",
                crate::i18n::tr(
                    "This file isn't a readable image (use PNG, JPG, GIF, WebP or SVG).",
                    "Ce fichier n'est pas une image lisible (utilisez PNG, JPG, GIF, WebP ou SVG).",
                )
            )
        })?;
        // Recadrage centré en carré (la touche est carrée), puis réduction rapide
        // avant le filtre fin : une photo de 20 Mpx se traite en une fraction de seconde.
        let side = img.width().min(img.height());
        let square = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
        let square = if side > SLOT_IMAGE_PX * 4 {
            square.thumbnail(SLOT_IMAGE_PX * 4, SLOT_IMAGE_PX * 4)
        } else {
            square
        };
        square.resize_exact(SLOT_IMAGE_PX, SLOT_IMAGE_PX, FilterType::Lanczos3)
    };
    let name = unique_image_filename(paths, preferred_stem);
    let out = paths.image_file(&name);
    resized
        .write_to(&mut std::fs::File::create(&out)?, ImageFormat::Png)
        .with_context(|| format!("écriture {}", out.display()))?;
    Ok(name)
}

fn sanitize_image_stem(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
            out.push(c);
        } else if c == '.' {
            out.push('_');
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        "image".to_string()
    } else {
        trimmed.to_string()
    }
}

fn stem_from_url(url: &str) -> Option<String> {
    let path = url.split('?').next()?.split('#').next()?;
    let file = percent_decode(path.rsplit('/').next()?);
    let file = file.as_str();
    let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
    let clean = sanitize_image_stem(stem);
    if clean == "image" && stem.is_empty() {
        None
    } else {
        Some(clean)
    }
}

/// Décode les %XX d'un segment d'URL (« Rotating_earth_%28large%29 » → « Rotating_earth_(large) »).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn unique_image_filename(paths: &AppPaths, preferred_stem: Option<&str>) -> String {
    let base = preferred_stem
        .map(sanitize_image_stem)
        .filter(|s| s != "image")
        .unwrap_or_else(|| format!("image_{}", &Uuid::new_v4().simple().to_string()[..8]));
    let first = format!("{base}.png");
    if !paths.image_file(&first).exists() {
        return first;
    }
    for n in 2..1000 {
        let candidate = format!("{base}_{n}.png");
        if !paths.image_file(&candidate).exists() {
            return candidate;
        }
    }
    format!("{base}_{}.png", Uuid::new_v4().simple())
}

pub fn delete_slot_image_file(paths: &AppPaths, filename: &str) {
    let path = slot_photo_path(paths, filename);
    let _ = std::fs::remove_file(path);
}

/// Fichiers image stockés dans `assets/images/` (triés par nom).
pub fn list_slot_images(paths: &AppPaths) -> Result<Vec<String>> {
    let dir = &paths.images;
    let mut names = Vec::new();
    if dir.is_dir() {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            // Icônes d'applications extraites automatiquement : pas dans la bibliothèque.
            if lower.starts_with(APP_ICON_PREFIX) {
                continue;
            }
            if lower.ends_with(".png")
                || lower.ends_with(".jpg")
                || lower.ends_with(".jpeg")
                || lower.ends_with(".gif")
                || lower.ends_with(".webp")
                || lower.ends_with(".bmp")
            {
                names.push(name.to_string());
            }
        }
    }
    names.sort();
    Ok(names)
}

pub fn image_library_label(filename: &str) -> String {
    filename
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(filename)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_paths() -> AppPaths {
        let base = tempfile::tempdir().unwrap().keep();
        let paths = AppPaths {
            base: base.clone(),
            data: base.clone(),
            db: base.join("soundboard.db"),
            sounds: base.join("assets").join("sounds"),
            images: base.join("assets").join("images"),
            logs: base.join("logs"),
            temp: base.join("temp"),
        };
        paths.ensure_dirs().unwrap();
        paths
    }

    #[test]
    fn sanitize_stem() {
        assert_eq!(sanitize_image_stem("  Mon Image!  "), "Mon Image");
    }

    #[test]
    fn url_stem_is_percent_decoded() {
        assert_eq!(
            stem_from_url("https://x.org/a/Rotating_earth_%28large%29.gif?x=1").as_deref(),
            Some("Rotating_earth_large")
        );
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("100%"), "100%");
    }

    #[test]
    fn svg_is_detected_and_rendered_square_with_transparency() {
        let svg = br##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="200" height="100" fill="#ff0000"/></svg>"##;
        assert!(looks_like_svg(svg));
        assert!(!looks_like_svg(b"<!DOCTYPE html><html></html>"));
        let img = render_svg(svg, 64).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (64, 64));
        // Rectangle 2:1 centré sans rognage : bandes transparentes en haut et en bas.
        assert_eq!(img.get_pixel(32, 2)[3], 0);
        assert_eq!(img.get_pixel(32, 32).0, [255, 0, 0, 255]);
    }

    #[test]
    fn svg_file_is_saved_as_png() {
        let paths = test_paths();
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="5" fill="#00f"/></svg>"##;
        let name = save_slot_image_bytes(&paths, svg, Some("rond")).unwrap();
        assert_eq!(name, "rond.png");
        let img = image::open(paths.image_file(&name)).unwrap();
        assert_eq!((img.width(), img.height()), (SLOT_IMAGE_PX, SLOT_IMAGE_PX));
    }

    #[test]
    fn download_image_url_png() {
        let paths = test_paths();
        let name = import_slot_image_from_url(&paths, "https://placehold.co/64x64.png", None)
            .unwrap();
        assert!(paths.image_file(&name).is_file());
    }

    #[test]
    fn download_unsplash_cdn_url() {
        let paths = test_paths();
        let url = "https://plus.unsplash.com/premium_photo-1666672388644-2d99f3feb9f1?q=80&w=1470&auto=format&fit=crop&ixlib=rb-4.1.0&ixid=M3wxMjA3fDB8MHxwaG90by1wYWdlfHx8fGVufDB8fHx8fA%3D%3D";
        let name = import_slot_image_from_url(&paths, url, Some("unsplash_test")).unwrap();
        assert!(paths.image_file(&name).is_file());
    }

    #[test]
    fn normalize_strips_quotes() {
        assert_eq!(
            normalize_image_url("  \"https://example.com/a.png\"  "),
            "https://example.com/a.png"
        );
    }

    #[test]
    fn unsplash_url_gets_fm_jpg() {
        let raw = "https://plus.unsplash.com/photo-1?q=80&auto=format";
        let adj = adjust_image_url_for_download(raw);
        assert!(adj.contains("fm=jpg"));
    }
}
