use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Nom du dossier de données dans `%APPDATA%`.
pub const APP_DIR_NAME: &str = "Streamdeck";

#[derive(Clone, Debug)]
pub struct AppPaths {
    /// Dossier du programme : outils (`tools/`), migrations.
    pub base: PathBuf,
    /// Dossier des données de l'utilisateur : base, sons, images, sauvegardes.
    pub data: PathBuf,
    pub db: PathBuf,
    pub sounds: PathBuf,
    pub images: PathBuf,
    pub logs: PathBuf,
    pub temp: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self> {
        let start = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .or_else(|| std::env::current_dir().ok())
            .context("cannot resolve executable or current directory")?;

        let base = find_data_root(&start).unwrap_or(start);
        let data = choose_data_dir(&base);
        let paths = Self::with_data(base, data);
        paths.ensure_dirs()?;
        Ok(paths)
    }

    pub fn with_data(base: PathBuf, data: PathBuf) -> Self {
        Self {
            db: data.join("soundboard.db"),
            sounds: data.join("assets").join("sounds"),
            images: data.join("assets").join("images"),
            logs: data.join("logs"),
            temp: data.join("temp"),
            base,
            data,
        }
    }

    /// Données rangées à côté du programme (mode portable) plutôt que dans `%APPDATA%`.
    pub fn is_portable(&self) -> bool {
        self.data == self.base
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        for d in [&self.sounds, &self.images, &self.logs, &self.temp] {
            std::fs::create_dir_all(d)
                .with_context(|| format!("create dir {}", d.display()))?;
        }
        Ok(())
    }

    pub fn sound_file(&self, name: &str) -> PathBuf {
        self.sounds.join(name)
    }

    pub fn image_file(&self, name: &str) -> PathBuf {
        self.images.join(name)
    }
}

/// Où ranger les données :
/// 1. `STREAMDECK_DATA_DIR` si défini ;
/// 2. à côté du programme s'il y a déjà une base (installations existantes, inchangées)
///    ou un fichier `portable.txt` (clé USB…) ;
/// 3. sinon `%APPDATA%\Streamdeck` : les données survivent à une réinstallation.
fn choose_data_dir(base: &Path) -> PathBuf {
    if let Some(dir) = std::env::var_os("STREAMDECK_DATA_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    if base.join("soundboard.db").exists() || base.join("portable.txt").exists() {
        return base.to_path_buf();
    }
    match dirs::data_dir() {
        Some(d) => d.join(APP_DIR_NAME),
        None => base.to_path_buf(),
    }
}

/// Remonte l'arborescence jusqu'à trouver le dossier projet (migrations/ ou assets/).
fn find_data_root(start: &Path) -> Option<PathBuf> {
    let mut dir = start.to_path_buf();
    for _ in 0..12 {
        if dir.join("migrations").join("001_init.sql").exists()
            || dir.join("Cargo.toml").exists() && dir.join("assets").exists()
        {
            return Some(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}
