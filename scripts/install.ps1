# koshr installer for Windows x86_64.
#
#   irm https://github.com/startr-trade/koshr/releases/latest/download/install.ps1 | iex
#
# Parameters (defaults from KOSHR_VERSION, KOSHR_INSTALL_DIR, KOSHR_BASE_URL):
#   -Version     the release to install, e.g. 0.2.0 or v0.2.0 (default: the latest release)
#   -InstallDir  where koshr.exe goes (default: $env:LOCALAPPDATA\koshr\bin)
#   -BaseUrl     releases are downloaded from <BaseUrl>/v<version>/<asset>
#                (default: https://github.com/startr-trade/koshr/releases/download; a file:// folder works too)
# The archive's SHA-256 is checked before it is unpacked; on a mismatch nothing is installed.
param(
  [string]$Version = $env:KOSHR_VERSION,
  [string]$InstallDir = $(if ($env:KOSHR_INSTALL_DIR) { $env:KOSHR_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'koshr\bin' }),
  [string]$BaseUrl = $(if ($env:KOSHR_BASE_URL) { $env:KOSHR_BASE_URL } else { 'https://github.com/startr-trade/koshr/releases/download' })
)
$ErrorActionPreference = 'Stop'
$Target = 'x86_64-pc-windows-msvc'

function Fail([string]$Msg) { [Console]::Error.WriteLine("koshr install: $Msg"); exit 1 }

if (-not [Environment]::Is64BitOperatingSystem -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
  Fail "no koshr release for this machine ($env:PROCESSOR_ARCHITECTURE): see https://github.com/startr-trade/koshr/releases"
}

$Tmp = Join-Path ([IO.Path]::GetTempPath()) ("koshr-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $Tmp | Out-Null

try {
  $local = $BaseUrl.StartsWith('file://')
  if (-not $Version) {
    if ($local) { Fail 'set -Version with a file:// -BaseUrl' }
    $latest = ($BaseUrl -replace '/download$', '') + '/latest'
    $r = Invoke-WebRequest -Uri $latest -UseBasicParsing
    $final = if ($r.BaseResponse.ResponseUri) { $r.BaseResponse.ResponseUri.AbsoluteUri } else { $r.BaseResponse.RequestMessage.RequestUri.AbsoluteUri }
    $Version = $final.TrimEnd('/').Split('/')[-1]
  }
  $Version = $Version.TrimStart('v')
  if ($Version -notmatch '^\d+\.\d+\.\d+') { Fail "`"$Version`" is not a koshr release version: pass -Version such as 0.2.0" }
  $Name = "koshr-$Version-$Target"
  $Asset = "$Name.zip"
  $Url = "$BaseUrl/v$Version"

  function Fetch([string]$File, [string]$Dest) {
    if ($local) {
      Copy-Item -LiteralPath (Join-Path $BaseUrl.Substring(7) "v$Version\$File") -Destination $Dest
    } else {
      if (-not $Url.StartsWith('https://')) { Fail "only https downloads are allowed: $Url" }
      Invoke-WebRequest -Uri "$Url/$File" -OutFile $Dest -UseBasicParsing
    }
  }

  $zip = Join-Path $Tmp $Asset
  Fetch $Asset $zip
  Fetch "$Asset.sha256" "$zip.sha256"
  $expected = ((Get-Content -LiteralPath "$zip.sha256" -TotalCount 1) -split '\s+')[0].ToLower()
  if (-not $expected) { Fail "$Asset.sha256 is empty" }

  # Nothing is unpacked or installed unless this passes.
  $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLower()
  if ($actual -ne $expected) {
    [Console]::Error.WriteLine("koshr install: checksum mismatch for ${Asset}: the release says $expected, the download is $actual; nothing was installed")
    exit 1
  }

  $x = Join-Path $Tmp 'x'
  Expand-Archive -LiteralPath $zip -DestinationPath $x
  $exe = Join-Path $x "$Name\koshr.exe"
  if (-not (Test-Path $exe)) { Fail "$Asset does not contain koshr.exe" }
  New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
  Copy-Item -LiteralPath $exe -Destination (Join-Path $InstallDir 'koshr.exe') -Force
  if ($env:GITHUB_PATH) { Add-Content -Path $env:GITHUB_PATH -Value $InstallDir }
  Write-Host "koshr install: koshr $Version in $InstallDir"
  if (-not (($env:PATH -split ';') -contains $InstallDir)) {
    Write-Host "koshr install: $InstallDir is not on your PATH; add it in your user environment variables."
  }
} finally {
  if (Test-Path $Tmp) { Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue }
}
