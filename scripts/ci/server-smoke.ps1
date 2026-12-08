# Starts the program danywhere-server.exe from where a package put it, and says what it is: the checks of
# scripts/ci/server-smoke.sh for Windows. The Windows package audit in .github/workflows/build.yml calls it; a script
# of its own, because that step's inline script is near the length GitHub allows for one.
#
#   scripts/ci/server-smoke.ps1 -Program <exe> -Label <label> -Version <version>
#
# The program must name <version> with --version (the app's version: a package never carries a server of another
# release), and do nothing by itself: without arguments it only says how it is called, and asked to listen without a
# configuration it refuses. Nothing here opens a port, loads a model or reads a key.
#
# The program is started the way the audit's Invoke-Helper starts the helpers, through System.Diagnostics.Process,
# never with the call operator. In the Build Test of 2026-12-08 (run 48085154917) this script called it with `&`, the
# refusal last: every check passed for both packages, the line below was printed, and the step then ended with exit
# code 1 and no message. The call operator leaves the program's exit code in PowerShell's $LASTEXITCODE, here the 2
# of the refusal this script asks for, and nothing after it in the step ran another program. GitHub ends a step of
# its pwsh shell with `exit $LASTEXITCODE` (workflow syntax, "Exit codes and error action preference"), and pwsh
# -Command turns an exit code other than 0 or 1 into 1 (about_pwsh). Started this way, the program leaves
# $LASTEXITCODE alone: the next run (48094941080) printed 0 for it on this script's return, and the step was green.
# A start this way also has a time limit, which the call operator had not.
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

# The program with these arguments: its exit code and what it wrote. It must end by itself within the limit.
function Invoke-Server {
  param([string[]]$Arguments)
  $psi = [System.Diagnostics.ProcessStartInfo]::new($Program)
  foreach ($argument in $Arguments) { $psi.ArgumentList.Add($argument) }
  $psi.UseShellExecute = $false
  $psi.RedirectStandardOutput = $true
  $psi.RedirectStandardError = $true
  $process = [System.Diagnostics.Process]::Start($psi)
  $stdout = $process.StandardOutput.ReadToEndAsync()
  $stderr = $process.StandardError.ReadToEndAsync()
  if (-not $process.WaitForExit(30000)) {
    $process.Kill($true)
    throw "$Label danywhere-server $($Arguments -join ' ') did not end within 30 s: it must do nothing by itself"
  }
  $process.WaitForExit()
  [pscustomobject]@{
    Code = $process.ExitCode
    Out = $stdout.Result.Trim()
    Err = $stderr.Result.Trim()
  }
}

$named = Invoke-Server -Arguments @("--version")
if ($named.Code -ne 0 -or $named.Out -ne "danywhere-server $Version") {
  throw "$Label danywhere-server: --version says '$($named.Out)' (exit $($named.Code)), expected 'danywhere-server $Version'"
}

$usage = Invoke-Server -Arguments @()
if ($usage.Code -ne 0 -or -not $usage.Out.StartsWith("usage:")) {
  throw "$Label danywhere-server: called without arguments it does not say how it is called (exit $($usage.Code)): $($usage.Out)"
}

$refusal = Invoke-Server -Arguments @("--listen", "127.0.0.1:0")
if ($refusal.Code -ne 2) {
  throw "$Label danywhere-server: --listen without --config ended with $($refusal.Code), expected 2: it must not serve without a configuration"
}

Write-Host "$Label danywhere-server: $bytes bytes, '$($named.Out)'; without arguments it names its usage, without a configuration it does not listen"
