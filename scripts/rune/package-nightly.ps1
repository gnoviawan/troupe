# Packs the nightly Rune archive on Windows (Linux and macOS use package-nightly.sh).
#
#   pwsh scripts/rune/package-nightly.ps1 <version> <troupe-rune.exe> <troupe-server.exe> <out dir>
#     -> <out dir>\troupe-rune-<version>-windows-x64.zip holding troupe-rune.exe,
#        troupe-server.exe and VERSION at its root.
#
# Prints the archive's path. Signing is the caller's step (`tauri signer sign`).
param(
  [Parameter(Mandatory)][string]$Version,
  [Parameter(Mandatory)][string]$Desktop,
  [Parameter(Mandatory)][string]$Server,
  [Parameter(Mandatory)][string]$Out
)
$ErrorActionPreference = 'Stop'

if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$') {
  throw "not a semver version: $Version"
}
foreach ($bin in @($Desktop, $Server)) {
  if (-not (Test-Path -LiteralPath $bin -PathType Leaf) -or (Get-Item -LiteralPath $bin).Length -eq 0) {
    throw "missing binary: $bin"
  }
}

$stage = Join-Path ([System.IO.Path]::GetTempPath()) ("troupe-rune-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $stage | Out-Null
try {
  Copy-Item -LiteralPath $Desktop -Destination (Join-Path $stage 'troupe-rune.exe')
  Copy-Item -LiteralPath $Server -Destination (Join-Path $stage 'troupe-server.exe')
  [System.IO.File]::WriteAllText((Join-Path $stage 'VERSION'), "$Version`n")
  New-Item -ItemType Directory -Force -Path $Out | Out-Null
  $archive = Join-Path (Resolve-Path -LiteralPath $Out) "troupe-rune-$Version-windows-x64.zip"
  if (Test-Path -LiteralPath $archive) { Remove-Item -LiteralPath $archive }
  Compress-Archive -Path (Join-Path $stage 'troupe-rune.exe'), (Join-Path $stage 'troupe-server.exe'), (Join-Path $stage 'VERSION') -DestinationPath $archive
}
finally {
  Remove-Item -Recurse -Force -LiteralPath $stage
}

Write-Output $archive
