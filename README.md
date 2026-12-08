# Streamdeck

« Stream Deck » logiciel pour Windows : une grille de touches qui jouent des sons, ouvrent
des applis, lancent des scripts, pilotent OBS. Interface en anglais ou en français.

Stack : Rust · Slint · SQLite · binaire `sd-rs`.

![Streamdeck](docs/screenshot.png)

## Fonctionnalités

- Grille de taille libre, sous-menus, glisser-déposer des touches et des fichiers
- Touches : Son, Dossier, Script, Alarme / minuteur, Application, OBS, raccourci clavier,
  touches multimédia, texte à taper, texte à l'écran, multi-actions ; état en direct sur les
  touches (minuteur, scène, micro, live, enregistrement OBS)
- Sons : volume, boucle, fondus, mode de répétition ; double sortie audio
- Bibliothèques de sons et d'images ; enregistrement (micro ou son du PC), découpe,
  import depuis une adresse web (yt-dlp)
- Couleurs avec transparence, icônes SVG, images
- Raccourcis clavier de grille et raccourcis globaux
- Profils (touches et réglages propres à chaque profil)
- Télécommande téléphone : le téléphone affiche la grille dans son navigateur (QR code), en Wi-Fi,
  partage de connexion ou câble USB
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
   tools/yt-dlp/yt-dlp.exe     https://github.com/yt-dlp/yt-dlp/releases
   ```

   ffmpeg sert à convertir, normaliser le volume et découper ; yt-dlp à récupérer le son
   d'une adresse web (YouTube…). Sans eux, l'appli démarre mais ces fonctions sont limitées.

## Lancer et tester

```powershell
cargo run              # lance l'appli
cargo test --release   # tests (dont : chaque texte de l'interface a sa traduction française)
```

Avant chaque envoi sur GitHub, lancer ici l'analyse du code et les tests (pas de vérification
automatique côté GitHub) :

```powershell
cargo clippy --all-targets -- -D warnings
cargo test --release
```

En développement, les données (base, sons, images) restent à la racine du projet grâce au
fichier `portable.txt` (non versionné). `scripts\reset-user-data.ps1` repart d'un deck vierge.

| Dossier | Contenu |
|---------|---------|
| `src/` | Code Rust (`app/` : la fenêtre et ses actions) |
| `ui/` | Interface Slint, icônes |
| `web/` | Page du téléphone (intégrée au programme) |
| `migrations/` | Schéma de la base (intégré au programme) |
| `lang/` | Traductions françaises (`.po`) ; l'anglais est la langue des sources `@tr` |
| `scripts/` | Préparation des versions à distribuer, remise à zéro des données |

## Distribuer

1. Fermer Streamdeck s'il tourne (sinon `sd-rs.exe` est verrouillé et la compilation échoue).
2. Pour une nouvelle version, changer `version = "..."` dans `Cargo.toml` : les deux fichiers
   portent ce numéro.
3. Dans PowerShell, depuis le dossier du projet :

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\prepare-release.ps1
```

Le script compile, puis produit le `.zip` et l'installateur dans `dist\` (une à deux minutes,
jusqu'au message « Termine »). Les fichiers précédents sont remplacés. `-ExecutionPolicy Bypass`
évite le refus de Windows de lancer un `.ps1`, pour ce lancement seulement. Ajouter `-SkipBuild`
à la fin pour ne pas recompiler.

Il faut Inno Setup 6 pour l'installateur (`winget install JRSoftware.InnoSetup`) ; sans lui,
seul le `.zip` est produit.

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
