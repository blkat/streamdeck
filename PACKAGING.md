# Distribution

Deux versions, préparées par une seule commande :

| Fichier (dans `dist\`) | Pour qui | Programme | Données (base, sons, images, réglages) |
|---|---|---|---|
| `Streamdeck-<version>-installation.exe` | installation sur un PC | `%LOCALAPPDATA%\Programs\Streamdeck` | `%APPDATA%\Streamdeck` |
| `Streamdeck-<version>-portable.zip` | clé USB, sans installation | le dossier décompressé | le même dossier (`portable.txt`) |

L'installateur ne demande pas de droits administrateur. Il crée un raccourci dans le menu
Démarrer (et sur le bureau si on coche la case) et une entrée dans Paramètres Windows →
Applications pour désinstaller. La désinstallation propose de supprimer aussi les données
(non par défaut) : une réinstallation ou une nouvelle version retrouve le deck.

Les fichiers ne sont pas signés : Windows affiche « Windows a protégé votre ordinateur »
au premier lancement → « Informations complémentaires » → « Exécuter quand même ».

## Préparer les deux versions

Prérequis : ffmpeg (et yt-dlp) dans `tools/` — [tools/README.md](tools/README.md) ;
Inno Setup 6 pour l'installateur (`winget install JRSoftware.InnoSetup`).

```powershell
.\scripts\prepare-release.ps1
.\scripts\prepare-release.ps1 -SkipBuild   # sans recompiler
```

La version vient de `Cargo.toml`. Sans Inno Setup, seul le `.zip` est produit.
L'installateur est décrit dans [scripts/streamdeck-installer.iss](scripts/streamdeck-installer.iss).

## Notes

- Les outils de `tools/` passent avant ceux du PATH.
- Licences : [THIRD_PARTY.md](THIRD_PARTY.md).

| Symptôme | Action |
|----------|--------|
| `ffmpeg: absent` | Vérifier `tools/ffmpeg/` |
| Clip URL échoue | Ajouter yt-dlp + ffmpeg |
| Données au mauvais endroit | Données dans `%APPDATA%\Streamdeck`, sauf si `soundboard.db` ou `portable.txt` est à côté du .exe (mode portable). Forcer un dossier : variable `STREAMDECK_DATA_DIR`. Réglages → Profils et sauvegarde affiche le dossier utilisé. |
