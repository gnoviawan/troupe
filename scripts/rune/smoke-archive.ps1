# Starts an unpacked nightly Rune archive on Windows on a fresh data dir and proves it runs: the
# app starts its own troupe-server, that server answers /health, and the window is on screen.
# The live driver is Unix-only, so the frame is a screen capture. Linux and macOS use
# smoke-archive.sh.
#   pwsh scripts/rune/smoke-archive.ps1 <unpacked archive dir> <png path> [expected version]
param(
  [Parameter(Mandatory)][string]$Dir,
  [Parameter(Mandatory)][string]$Png,
  [string]$Version = ''
)
$ErrorActionPreference = 'Stop'

$Dir = (Resolve-Path -LiteralPath $Dir).Path
$Png = [System.IO.Path]::GetFullPath($Png)
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("troupe-rune-smoke-" + [guid]::NewGuid())
$data = Join-Path $tmp 'data'
New-Item -ItemType Directory -Force -Path $data | Out-Null

$archiveVersion = (Get-Content -Raw (Join-Path $Dir 'VERSION')).Trim()
$serverVersionLine = (& (Join-Path $Dir 'troupe-server.exe') --version) -join ' '
Write-Output "VERSION: $archiveVersion"
Write-Output "troupe-server --version: $serverVersionLine"

# The archive, the version it was dispatched for and the server inside it must
# agree: a mismatch means the handoff would fetch a different Rune than this
# archive carries (S080 C1).
$expected = if ($Version) { $Version } else { $archiveVersion }
if ($archiveVersion -ne $expected) {
  throw "the archive's VERSION is $archiveVersion, expected $expected"
}
$serverVersion = ($serverVersionLine -split '\s+')[1]
if ($serverVersion -ne $expected) {
  throw "troupe-server reports $serverVersion, expected $expected"
}

$env:TROUPE_RUNE_DATA_DIR = $data
$app = Start-Process -FilePath (Join-Path $Dir 'troupe-rune.exe') -PassThru `
  -RedirectStandardOutput (Join-Path $tmp 'app.out') -RedirectStandardError (Join-Path $tmp 'app.err')

function Fail([string]$why) {
  Write-Output "--- app output"
  Get-Content -ErrorAction SilentlyContinue (Join-Path $tmp 'app.out'), (Join-Path $tmp 'app.err')
  Get-ChildItem -Recurse -Filter '*.log' $data -ErrorAction SilentlyContinue | ForEach-Object {
    Write-Output "--- $($_.FullName)"
    Get-Content -Tail 60 $_.FullName
  }
  throw $why
}

try {
  # The launcher writes last-port once its server answers.
  $portFile = Join-Path $data 'troupe-rune\last-port'
  $port = $null
  for ($i = 0; $i -lt 120; $i++) {
    if ($app.HasExited) { Fail "troupe-rune exited early (code $($app.ExitCode))" }
    if ((Test-Path $portFile) -and (Get-Item $portFile).Length -gt 0) {
      $port = (Get-Content -Raw $portFile).Trim()
      break
    }
    Start-Sleep -Seconds 1
  }
  if (-not $port) { Fail 'troupe-rune never started its troupe-server' }
  $health = Invoke-WebRequest -UseBasicParsing "http://127.0.0.1:$port/health"
  if ($health.StatusCode -ne 200) { Fail "the server on $port answered $($health.StatusCode)" }
  Write-Output "server /health on ${port}: $($health.Content)"

  $settle = if ($env:SMOKE_SETTLE_SECONDS) { [int]$env:SMOKE_SETTLE_SECONDS } else { 20 }
  Start-Sleep -Seconds $settle
  $app.Refresh()
  if ($app.HasExited) { Fail "troupe-rune exited during the smoke run (code $($app.ExitCode))" }
  if ($app.MainWindowHandle -eq [IntPtr]::Zero) { Fail 'troupe-rune has no main window' }
  Write-Output "window: '$($app.MainWindowTitle)'"

  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bitmap = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height
  $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
  $graphics.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
  $bitmap.Save($Png, [System.Drawing.Imaging.ImageFormat]::Png)
  $graphics.Dispose()
  $bitmap.Dispose()
  Write-Output "frame: $Png"
}
finally {
  if (-not $app.HasExited) { Stop-Process -Id $app.Id -Force }
  Get-Process -Name troupe-server -ErrorAction SilentlyContinue |
    # Read Path once: a server exiting with the app can drop it between two reads.
    Where-Object { $path = $_.Path; $path -and $path.StartsWith($Dir) } |
    Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep -Seconds 2
  Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $tmp
}
