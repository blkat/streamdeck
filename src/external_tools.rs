use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Sous-processus sans fenêtre console (Windows) et sans entrée stdin.
pub fn configure_subprocess(cmd: &mut Command) {
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
}

const FFMPEG_DIR: &str = "tools/ffmpeg";
const YTDLP_DIR: &str = "tools/yt-dlp";

/// Chemins embarqués puis PATH système (`where` / `which`).
pub fn resolve_ffmpeg(base: &Path) -> Option<PathBuf> {
    bundled_tool(base, FFMPEG_DIR, "ffmpeg").or_else(|| resolve_on_path("ffmpeg"))
}

/// Durée d'un fichier ou d'une adresse web, lue par ffmpeg (ligne « Duration: » de son en-tête).
/// Remplace ffprobe : un programme de 100 Mo de moins à distribuer.
pub fn media_duration_secs(ffmpeg: &Path, input: &str) -> anyhow::Result<f64> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-i", input]);
    configure_subprocess(&mut cmd);
    // Sans fichier de sortie, ffmpeg s'arrête en erreur après avoir décrit l'entrée : normal.
    let output = cmd.output()?;
    parse_ffmpeg_duration(&String::from_utf8_lossy(&output.stderr)).ok_or_else(|| {
        anyhow::anyhow!(crate::i18n::tr("Audio duration not found", "Durée audio introuvable"))
    })
}

/// « Duration: 00:01:23.45, start: … » → 83.45 s (`N/A` ou durée nulle : `None`).
pub fn parse_ffmpeg_duration(text: &str) -> Option<f64> {
    let rest = text.split("Duration:").nth(1)?.trim_start();
    let stamp = rest.split([',', '\n', '\r']).next()?.trim();
    let mut secs = 0.0;
    for part in stamp.split(':') {
        secs = secs * 60.0 + part.parse::<f64>().ok()?;
    }
    (secs > 0.0).then_some(secs)
}

pub fn resolve_yt_dlp(base: &Path) -> Option<PathBuf> {
    bundled_tool(base, YTDLP_DIR, "yt-dlp").or_else(|| resolve_on_path("yt-dlp"))
}

/// Dossier contenant ffmpeg pour `--ffmpeg-location` de yt-dlp.
pub fn ffmpeg_location_dir(base: &Path) -> Option<PathBuf> {
    resolve_ffmpeg(base)
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .filter(|d| d.is_dir())
}

pub fn has_ffmpeg(base: &Path) -> bool {
    resolve_ffmpeg(base).is_some()
}

pub fn has_yt_dlp(base: &Path) -> bool {
    resolve_yt_dlp(base).is_some()
}

pub fn tool_status_message(base: &Path) -> String {
    let ffmpeg = match resolve_ffmpeg(base) {
        Some(p) => format!("ffmpeg: OK ({})", short_tool_label(base, &p)),
        None => "ffmpeg: absent — installez tools/ffmpeg".to_string(),
    };
    let yt = match resolve_yt_dlp(base) {
        Some(p) => format!("yt-dlp: OK ({})", short_tool_label(base, &p)),
        None => "yt-dlp: absent (optionnel, tools/yt-dlp)".to_string(),
    };
    format!("{ffmpeg} | {yt}")
}

fn bundled_tool(base: &Path, subdir: &str, stem: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let names = [format!("{stem}.exe"), stem.to_string()];
    #[cfg(not(windows))]
    let names = [stem.to_string()];
    for name in names {
        let path = base.join(subdir).join(&name);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn resolve_on_path(name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let output = Command::new("where").arg(name).output().ok()?;
        if !output.status.success() {
            return None;
        }
        first_line_path(&String::from_utf8_lossy(&output.stdout))
    }
    #[cfg(not(windows))]
    {
        let output = Command::new("which").arg(name).output().ok()?;
        if !output.status.success() {
            return None;
        }
        first_line_path(&String::from_utf8_lossy(&output.stdout))
    }
}

fn first_line_path(stdout: &str) -> Option<PathBuf> {
    stdout
        .lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn short_tool_label(base: &Path, path: &Path) -> String {
    path.strip_prefix(base)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| {
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_duration_is_parsed() {
        let header = "Input #0, wav, from 'a.wav':\n  Duration: 00:01:23.45, bitrate: 1411 kb/s\n";
        assert_eq!(parse_ffmpeg_duration(header), Some(83.45));
        assert_eq!(parse_ffmpeg_duration("  Duration: 01:00:00.00, start"), Some(3600.0));
        assert_eq!(parse_ffmpeg_duration("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(parse_ffmpeg_duration("no header"), None);
    }

    #[test]
    fn duration_of_a_real_file_with_bundled_ffmpeg() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let Some(ffmpeg) = resolve_ffmpeg(root) else { return };
        let video = root.join("web").join("keepawake.mp4");
        let d = media_duration_secs(&ffmpeg, video.to_str().unwrap()).unwrap();
        assert!((d - 4.0).abs() < 0.2, "{d}");
    }
}
