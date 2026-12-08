# Starts the program danywhere-server.exe from where a package put it, and says what it is: the checks of
# scripts/ci/server-smoke.sh for Windows. The Windows package audit in .github/workflows/build.yml calls it; a script
# of its own, because that step's inline script is near the length GitHub allows for one.
#
#   scripts/ci/server-smoke.ps1 -Program <exe> -Label <label> -Version <version>
#
# The program must name <version> with --version (the app's version: a package never carries a server of another
# release), and do nothing by itself: without arguments it only says how it is called, and asked to listen without a
# configuration it refuses. Nothing here opens a port, loads a model or reads a key.
param(
  [Parameter(Mandatory = $true)][string]$Program,
  [Parameter(Mandatory = $true)][string]$Label,
  [Parameter(Mandatory = $true)][string]$Version
)
$ErrorActionPreference = 'Stop'

if (-not (Test-Path $Program -PathType Leaf)) {
  throw "$Label danywhere-server: $Program is missing"
}
$bytes = (Get-Item $Program).Length

$named = (& $Program --version | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $named -ne "danywhere-server $Version") {
  throw "$Label danywhere-server: --version says '$named' (exit $LASTEXITCODE), expected 'danywhere-server $Version'"
}

$usage = (& $Program | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or -not $usage.StartsWith("usage:")) {
  throw "$Label danywhere-server: called without arguments it does not say how it is called (exit $LASTEXITCODE): $usage"
}

& $Program --listen 127.0.0.1:0 2>$null | Out-Null
if ($LASTEXITCODE -ne 2) {
  throw "$Label danywhere-server: --listen without --config ended with $LASTEXITCODE, expected 2: it must not serve without a configuration"
}

Write-Host "$Label danywhere-server: $bytes bytes, '$named'; without arguments it names its usage, without a configuration it does not listen"
