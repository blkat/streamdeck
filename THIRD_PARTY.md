# Composants tiers

Obligations de licence si redistribution avec les binaires de `tools/`.

## ffmpeg

- https://ffmpeg.org/ · build Windows « essentials » : https://www.gyan.dev/ffmpeg/builds/
- Licence de ce build : **GPL v3** (compilé avec `--enable-gpl --enable-version3`).
- Livré dans `tools/ffmpeg/` avec `LICENSE.txt` (texte de la GPL v3) et `VERSION.txt`
  (version exacte). Code source : https://ffmpeg.org/download.html et
  https://github.com/GyanD/codexffmpeg (build utilisé).
- Streamdeck lance ffmpeg comme un programme séparé ; il n'est pas intégré au code.

## yt-dlp (optionnel)

- https://github.com/yt-dlp/yt-dlp — Unlicense

## Dépendances Rust

```powershell
cargo license
```

## Icônes

Vérifier les licences des SVG dans `ui/icons/` avant redistribution commerciale.

`ui/icons/ui/` et `ui/icons/keys/` (icônes de l’interface et des touches) : dessinées dans le style de [Tabler Icons](https://tabler.io/icons) (MIT, © Paweł Kuna) ; le tracé de `settings.svg` en est repris.

---

Document informatif, non juridique.
