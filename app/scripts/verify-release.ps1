<#
.SYNOPSIS
  Prüft die Windows-Signaturen einer isolierten VICA-Testinstallation.
.DESCRIPTION
  Vorher das signierte Setup in einer frischen Testumgebung installieren.
  Dieses Skript startet keine EXE. Erst wenn Setup, VICA.exe und uninstall.exe
  die Prüfung bestehen, gibt es den SHA-256-Hash des Setups aus.
.PARAMETER Setup
  Pfad zum unveränderten NSIS-Setup der Testinstallation.
.PARAMETER InstallDir
  Ordner mit VICA.exe und uninstall.exe aus genau diesem Setup.
.PARAMETER ExpectedPublisher
  Vollständiger Subject-Wert des erwarteten Signaturzertifikats.
  Vorab unabhängig beim Signaturdienst bestätigen, einschließlich aller Felder.
.EXAMPLE
  .\app\scripts\verify-release.ps1 -Setup '.\VICA_3.0.0_x64-setup.exe' -InstallDir "$env:LOCALAPPDATA\VICA" -ExpectedPublisher $publisher
#>

#requires -Version 5.1
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$Setup,
  [Parameter(Mandatory)][string]$InstallDir,
  [Parameter(Mandatory)][ValidatePattern('\S')][string]$ExpectedPublisher
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Assert-VicaSignature([string]$Path) {
  $signature = Get-AuthenticodeSignature -LiteralPath $Path
  if ($signature.Status -ne 'Valid' -or $signature.SignatureType -ne 'Authenticode') {
    throw "Keine gültige eingebettete Authenticode-Signatur für $Path ($($signature.Status), $($signature.SignatureType))."
  }
  if ($null -eq $signature.TimeStamperCertificate) {
    throw "Zeitstempel fehlt bei $Path."
  }
  if (-not [string]::Equals($signature.SignerCertificate.Subject, $ExpectedPublisher, [StringComparison]::Ordinal)) {
    throw "Unerwarteter Herausgeber bei $Path."
  }
}

$installer = Get-Item -LiteralPath $Setup
if ($installer -isnot [IO.FileInfo] -or $installer.Name -notlike '*-setup.exe') {
  throw "NSIS-Setup (*-setup.exe) erwartet, erhalten wurde $Setup."
}

# Während der Prüfung und der Hash-Berechnung keine Änderungen am Setup zulassen.
$stream = [IO.File]::OpenRead($installer.FullName)
try {
  Assert-VicaSignature $installer.FullName
  Assert-VicaSignature (Join-Path $InstallDir 'VICA.exe')
  Assert-VicaSignature (Join-Path $InstallDir 'uninstall.exe')
  Get-FileHash -LiteralPath $installer.FullName -Algorithm SHA256
} finally {
  $stream.Dispose()
}
