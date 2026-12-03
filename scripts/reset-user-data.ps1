# Repart d'un deck vierge : supprime la base (touches, profils, réglages), les sons,
# les images, les sauvegardes et les journaux. IRREVERSIBLE (exportez d'abord le deck
# si besoin : Réglages -> Sauvegarde).
#
# Usage :
#   .\scripts\reset-user-data.ps1                  # données du projet (cargo run)
#   .\scripts\reset-user-data.ps1 -Target appdata  # données de la version installee
#
# Fermez sd-rs.exe avant.

param(
    [ValidateSet("project", "appdata")]
    [string]$Target = "project"
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$Dir = if ($Target -eq "appdata") { Join-Path $env:APPDATA "Streamdeck" } else { $Root }

if (Get-Process sd-rs -ErrorAction SilentlyContinue) {
    throw "sd-rs.exe est ouvert : fermez-le d'abord."
}
Write-Host "Nettoyage : $Dir"

Get-ChildItem -LiteralPath $Dir -Filter "soundboard.db*" -File -ErrorAction SilentlyContinue |
    Remove-Item -Force
foreach ($sub in @("assets\sounds", "assets\images", "backups", "logs", "temp")) {
    $p = Join-Path $Dir $sub
    if (Test-Path $p) {
        Get-ChildItem -LiteralPath $p -Force | Where-Object { $_.Name -ne ".gitkeep" } |
            Remove-Item -Recurse -Force
        Write-Host "  - $sub vide"
    }
}
Write-Host "Termine : au prochain lancement, un deck vierge est cree."
