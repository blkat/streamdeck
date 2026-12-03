# Streamdeck

« Stream Deck » logiciel pour Windows : une grille de touches qui jouent des sons, ouvrent
des applis, lancent des scripts, pilotent OBS. Interface en anglais ou en français.

Stack : Rust · Slint · SQLite · binaire `sd-rs`.

![Streamdeck](docs/screenshot.png)

## Fonctionnalités

- Grille de taille libre, sous-menus, glisser-déposer des touches et des fichiers
- Touches : Son, Dossier, Script, Alarme / minuteur, Application, OBS
- Sons : volume, boucle, fondus, mode de répétition ; double sortie audio
- Bibliothèques de sons et d'images ; enregistrement (micro ou son du PC), découpe,
  import depuis une adresse web (yt-dlp)
- Couleurs avec transparence, icônes SVG, images
- Raccourcis clavier de grille et raccourcis globaux
- Profils (touches et réglages propres à chaque profil)
- Export / import du deck (`.sdeck`), copie de sécurité quotidienne

Mode d'emploi : [GUIDE.md](GUIDE.md).

## Développement

Prérequis : Rust, MSVC Build Tools (C++), ffmpeg dans `tools/ffmpeg/` → [INSTALL.md](INSTALL.md)

```powershell
cargo run              # lance l'appli (données à la racine du projet, grâce à portable.txt)
cargo test --release   # tests
```

| Dossier | Contenu |
|---------|---------|
| `src/` | Code Rust (`app/` : la fenêtre et ses actions) |
| `ui/` | Interface Slint, icônes |
| `migrations/` | Schéma de la base (intégré au programme) |
| `lang/` | Traductions françaises (`.po`) |
| `tools/` | ffmpeg et yt-dlp (non versionnés) |
| `scripts/` | Préparation des versions à distribuer |

## ffmpeg et yt-dlp

L'appli cherche d'abord `tools/`, puis le PATH. Installation : [tools/README.md](tools/README.md).

| Outil | Rôle | Requis ? |
|-------|------|----------|
| **ffmpeg** (+ ffprobe) | Conversion audio, normalisation du volume, découpe, formes d'onde | Fortement recommandé |
| **yt-dlp** | Son depuis une adresse web (YouTube…) | Optionnel |

## Distribution

Installateur `.exe` et version portable `.zip` : [PACKAGING.md](PACKAGING.md).
Licences : [THIRD_PARTY.md](THIRD_PARTY.md).
