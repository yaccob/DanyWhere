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
# refusal last and with its error output discarded: every check passed for both packages, the line below was
# printed, and the step then ended with exit code 1 and no message. Why it was 1 was not found out. What is known:
# the helpers' checks in the same step also expect a program to end with 2, start it this way, and the step was
# green without this script. A start this way leaves PowerShell's $LASTEXITCODE and $? alone, and it has a time
# limit, which the call operator had not.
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

# A diagnosis for the question above, to be taken out once it is answered: what PowerShell holds as the last native
# exit code when this script returns. Never fails the audit.
$last = Get-Variable -Name LASTEXITCODE -Scope Global -ValueOnly -ErrorAction SilentlyContinue
Write-Host "$Label danywhere-server: on return, PowerShell's last native exit code is '$last'"
