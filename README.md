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

Mode d'emploi (livré avec l'appli) : [GUIDE.md](GUIDE.md).

## Installer l'environnement de développement

1. **Rust** : `winget install Rustlang.Rustup`, puis rouvrir le terminal.
2. **Build Tools C++** (MSVC, nécessaires à Slint) :
   [Build Tools 2022](https://visualstudio.microsoft.com/visual-cpp-build-tools/), charge
   « Développement Desktop en C++ ».
3. **ffmpeg et yt-dlp** dans `tools/` (non versionnés, l'appli les cherche là puis dans le PATH) :

   ```
   tools/ffmpeg/ffmpeg.exe     https://www.gyan.dev/ffmpeg/builds/ (ffmpeg-release-essentials.zip, dossier bin/)
   tools/ffmpeg/ffprobe.exe
   tools/yt-dlp/yt-dlp.exe     https://github.com/yt-dlp/yt-dlp/releases
   ```

   ffmpeg sert à convertir, normaliser le volume et découper ; yt-dlp à récupérer le son
   d'une adresse web (YouTube…). Sans eux, l'appli démarre mais ces fonctions sont limitées.

## Lancer et tester

```powershell
cargo run              # lance l'appli
cargo test --release   # tests (dont : chaque texte de l'interface a sa traduction française)
```

En développement, les données (base, sons, images) restent à la racine du projet grâce au
fichier `portable.txt` (non versionné). `scripts\reset-user-data.ps1` repart d'un deck vierge.

| Dossier | Contenu |
|---------|---------|
| `src/` | Code Rust (`app/` : la fenêtre et ses actions) |
| `ui/` | Interface Slint, icônes |
| `migrations/` | Schéma de la base (intégré au programme) |
| `lang/` | Traductions françaises (`.po`) ; l'anglais est la langue des sources `@tr` |
| `scripts/` | Préparation des versions à distribuer, remise à zéro des données |

## Distribuer

```powershell
.\scripts\prepare-release.ps1              # compile puis prépare dist\
.\scripts\prepare-release.ps1 -SkipBuild   # sans recompiler
```

La version vient de `Cargo.toml`. Il faut Inno Setup 6 pour l'installateur
(`winget install JRSoftware.InnoSetup`) ; sans lui, seul le `.zip` est produit.

| Fichier (dans `dist\`) | Programme | Données (base, sons, images, réglages) |
|---|---|---|
| `Streamdeck-<version>-installation.exe` | `%LOCALAPPDATA%\Programs\Streamdeck` | `%APPDATA%\Streamdeck` |
| `Streamdeck-<version>-portable.zip` | le dossier décompressé | le même dossier (`portable.txt`) |

- L'installateur ne demande pas de droits administrateur : raccourci dans le menu Démarrer
  (et sur le bureau en option), désinstallation depuis Paramètres Windows, qui propose de
  supprimer aussi les données (non par défaut). Script : `scripts/streamdeck-installer.iss`.
- Les deux contiennent `sd-rs.exe`, `tools/`, `GUIDE.md` et `THIRD_PARTY.md`.
- Ils ne sont pas signés : Windows affiche « Windows a protégé votre ordinateur » →
  « Informations complémentaires » → « Exécuter quand même ».
- Forcer un autre dossier de données : variable d'environnement `STREAMDECK_DATA_DIR`.

Licences des composants tiers : [THIRD_PARTY.md](THIRD_PARTY.md).
