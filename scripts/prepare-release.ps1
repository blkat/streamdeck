# Prépare les deux versions à distribuer, dans dist\ :
#   - Streamdeck-<version>-installation.exe : installateur (si Inno Setup 6 est installé) ;
#   - Streamdeck-<version>-portable.zip     : version portable (données à côté du programme).
#
# Usage :
#   .\scripts\prepare-release.ps1              # compile puis assemble
#   .\scripts\prepare-release.ps1 -SkipBuild   # réutilise target\release\sd-rs.exe
#
# La version vient de Cargo.toml. Inno Setup : winget install JRSoftware.InnoSetup

param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$DistRoot = Join-Path $Root "dist"
$Stage = Join-Path $DistRoot "Streamdeck"
$ReleaseExe = Join-Path $Root "target\release\sd-rs.exe"
Set-Location $Root

# --- Version (Cargo.toml, section [package]) ---
$Version = $null
foreach ($line in Get-Content -LiteralPath (Join-Path $Root "Cargo.toml")) {
    if ($line -match '^\s*version\s*=\s*"(.+)"\s*$') { $Version = $Matches[1]; break }
}
if (-not $Version) { throw "Version introuvable dans Cargo.toml" }
Write-Host "Version $Version"

if (-not $SkipBuild) {
    Write-Host "Compilation release..."
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "Echec de la compilation" }
}
if (-not (Test-Path $ReleaseExe)) { throw "Binaire introuvable : $ReleaseExe" }

# --- Dossier commun : programme + outils + documentation (aucune donnée) ---
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Path $Stage -Force | Out-Null
Copy-Item $ReleaseExe (Join-Path $Stage "sd-rs.exe")
Set-Content -LiteralPath (Join-Path $Stage "VERSION.txt") -Value $Version -Encoding UTF8

foreach ($tool in @("tools\ffmpeg\ffmpeg.exe", "tools\yt-dlp\yt-dlp.exe")) {
    $src = Join-Path $Root $tool
    if (Test-Path $src) {
        $dest = Join-Path $Stage $tool
        New-Item -ItemType Directory -Path (Split-Path $dest -Parent) -Force | Out-Null
        Copy-Item $src $dest
        Write-Host "OK : $tool"
    } else {
        Write-Warning "MANQUANT : $tool (voir README.md)"
    }
}
# Licence de ffmpeg (GPL v3) et version exacte livrée, à côté du programme
$FfmpegExe = Join-Path $Stage "tools\ffmpeg\ffmpeg.exe"
if (Test-Path $FfmpegExe) {
    Copy-Item (Join-Path $Root "docs\ffmpeg-LICENSE-GPL-3.0.txt") (Join-Path $Stage "tools\ffmpeg\LICENSE.txt")
    (& $FfmpegExe -hide_banner -version | Select-Object -First 1) |
        Set-Content -LiteralPath (Join-Path $Stage "tools\ffmpeg\VERSION.txt") -Encoding UTF8
}
foreach ($f in @("GUIDE.md", "THIRD_PARTY.md")) {
    $src = Join-Path $Root $f
    if (Test-Path $src) { Copy-Item $src (Join-Path $Stage $f) }
}

# --- Version portable : même contenu + portable.txt (données à côté du programme) ---
$PortableName = "Streamdeck-$Version-portable"
$PortableDir = Join-Path $DistRoot $PortableName
$PortableZip = Join-Path $DistRoot "$PortableName.zip"
if (Test-Path $PortableDir) { Remove-Item -Recurse -Force $PortableDir }
if (Test-Path $PortableZip) { Remove-Item -Force $PortableZip }
Copy-Item $Stage $PortableDir -Recurse
Set-Content -LiteralPath (Join-Path $PortableDir "portable.txt") -Encoding UTF8 -Value @(
    "Version portable de Streamdeck.",
    "Tant que ce fichier est present, les sons, images et reglages sont ranges dans ce dossier",
    "(et pas dans %APPDATA%\Streamdeck). Copiez le dossier entier pour emporter votre deck."
)
Compress-Archive -Path $PortableDir -DestinationPath $PortableZip
Remove-Item -Recurse -Force $PortableDir
Write-Host "OK : $PortableZip"

# --- Installateur (Inno Setup 6) ---
$Iscc = @(
    (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
    (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
    (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $Iscc) {
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { $Iscc = $cmd.Source }
}
if ($Iscc) {
    & $Iscc "/Q" "/DMyAppVersion=$Version" (Join-Path $Root "scripts\streamdeck-installer.iss")
    if ($LASTEXITCODE -ne 0) { throw "Echec d'Inno Setup" }
    Write-Host "OK : $(Join-Path $DistRoot "Streamdeck-$Version-installation.exe")"
} else {
    Write-Warning "Inno Setup 6 absent : pas d'installateur (winget install JRSoftware.InnoSetup)"
}

# Le dossier intermédiaire n'est plus utile : il ne reste que les deux fichiers à distribuer.
Remove-Item -Recurse -Force $Stage

Write-Host ""
Write-Host "Termine. Fichiers dans $DistRoot"
