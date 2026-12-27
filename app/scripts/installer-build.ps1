<#
.SYNOPSIS
  Baut den NSIS-Installer von VICA (Marke agentic3).

.DESCRIPTION
  Ruft tauri build --bundles nsis auf, mit installer.conf.json als Zusatz zu tauri.conf.json. tauri.conf.json selbst
  bleibt bei bundle.active = false, damit cargo build --release wie bisher nur die EXE baut.

  Zielordner ist target\installer, die EXE in target\release bleibt unberührt. Der Installer liegt danach in
  target\installer\release\bundle\nsis\VICA_<version>_x64-setup.exe, mit -Ziel zusätzlich als Kopie dort.
  Er installiert für den angemeldeten Benutzer nach %LOCALAPPDATA%\VICA\VICA.exe, ohne Adminrechte.

  Den Cargo-Ordner (CARGO_HOME, sonst %USERPROFILE%\.cargo) ersetzt der Bau in der EXE durch "cargo"
  (--remap-path-prefix), so steht kein Kontoname des Baurechners darin.

  Die Umgebung der aufrufenden Sitzung bleibt unverändert: Jede Variable, die das Skript setzt oder entfernt,
  bekommt am Ende ihren alten Wert zurück, auch nach einem Fehler.

  Datei in UTF-8 mit BOM speichern (PowerShell 5.1 liest sie sonst als ANSI).

.EXAMPLE
  .\scripts\installer-build.ps1 -TauriCli ..\node_modules\@tauri-apps\cli\tauri.js
#>
param(
  # Pfad zu @tauri-apps\cli\tauri.js (Version 2.11.x). Leer = Umgebungsvariable TAURI_CLI_JS, sonst die CLI aus
  # node_modules im App-Ordner.
  [string]$TauriCli = '',
  # Ordner, in den der fertige Installer zusätzlich kopiert wird. Eine vorhandene Datei gleichen Namens wird nicht
  # überschrieben.
  [string]$Ziel = ''
)
$ErrorActionPreference = 'Stop'
$App = Split-Path -Parent $PSScriptRoot
$Conf = Join-Path $App 'installer.conf.json'
if (-not (Test-Path $Conf)) { throw "Installer-Konfiguration fehlt: $Conf" }

if (-not $TauriCli) {
  $TauriCli = @($env:TAURI_CLI_JS, (Join-Path $App 'node_modules\@tauri-apps\cli\tauri.js')) |
    Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}
if (-not $TauriCli -or -not (Test-Path $TauriCli)) {
  throw 'Tauri-CLI nicht gefunden. Mit -TauriCli <pfad zu @tauri-apps\cli\tauri.js> angeben oder TAURI_CLI_JS setzen (Version 2.11.x, npm-Paket @tauri-apps/cli).'
}
if ($Ziel -and -not (Test-Path $Ziel -PathType Container)) { throw "Zielordner fehlt: $Ziel" }

# Diese Variablen setzt oder entfernt das Skript. Am Ende bekommen sie ihren alten Wert zurück.
$Merken = 'CARGO_TARGET_DIR', 'CARGO_ENCODED_RUSTFLAGS', 'TAURI_APP_PATH', 'TAURI_FRONTEND_PATH', 'TAURI_CONFIG', 'APP_BRAND'
$Vorher = @{}
foreach ($n in $Merken) { $Vorher[$n] = [Environment]::GetEnvironmentVariable($n, 'Process') }

try {
  $Target = Join-Path $App 'target\installer'
  $env:CARGO_TARGET_DIR = $Target
  # Die CLI sucht das Projekt sonst im Arbeitsordner. TAURI_CONFIG setzt sie selbst aus --config.
  $env:TAURI_APP_PATH = $App
  $env:TAURI_FRONTEND_PATH = $App
  Remove-Item Env:\TAURI_CONFIG, Env:\APP_BRAND -ErrorAction SilentlyContinue
  $CargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
  # CARGO_ENCODED_RUSTFLAGS statt RUSTFLAGS, weil Profilpfade Leerzeichen enthalten können
  $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$CargoHome=cargo"

  $start = Get-Date
  $argv = @($TauriCli, 'build', '--ci', '--config', $Conf, '--bundles', 'nsis', '--', '--locked')
  Write-Host "> node $($argv -join ' ')"
  # Fehler zählen nur über den Exit-Code. stderr (Fortschritt von cargo) wird als normaler Text ausgegeben,
  # sonst bricht PowerShell 5.1 bei der ersten stderr-Zeile ab.
  $vorherEap = $ErrorActionPreference
  $ErrorActionPreference = 'Continue'
  try {
    & node @argv 2>&1 | ForEach-Object { if ($_ -is [System.Management.Automation.ErrorRecord]) { $_.Exception.Message } else { "$_" } }
    $code = $LASTEXITCODE
  } finally {
    $ErrorActionPreference = $vorherEap
  }
  if ($code -ne 0) { throw "tauri build ist gescheitert (Exit-Code $code)" }

  $setup = Get-ChildItem (Join-Path $Target 'release\bundle\nsis') -Filter '*-setup.exe' |
    Where-Object { $_.LastWriteTime -ge $start } | Sort-Object LastWriteTime -Descending | Select-Object -First 1
  if (-not $setup) { throw "Kein neuer Installer in $Target\release\bundle\nsis" }

  $v = $setup.VersionInfo
  Write-Host 'Installer:'
  Write-Host ("  {0}" -f $setup.FullName)
  Write-Host ("  {0:N0} Bytes | {1} | Version {2}" -f $setup.Length, $v.ProductName, $v.ProductVersion)
  Write-Host ("  SHA-256 {0}" -f (Get-FileHash $setup.FullName -Algorithm SHA256).Hash)

  if ($Ziel) {
    $kopie = Join-Path $Ziel $setup.Name
    if (Test-Path $kopie) { throw "Im Zielordner liegt schon $($setup.Name). Nicht überschrieben." }
    Copy-Item $setup.FullName $kopie
    Write-Host "Kopie: $kopie"
  }
} finally {
  foreach ($n in $Merken) { [Environment]::SetEnvironmentVariable($n, $Vorher[$n], 'Process') }
}
