#!/usr/bin/env bash
# Watches the Windows runner while the update try-out installs (.github/workflows/update-try.yml): every 20 s one line
# with the time (UTC), free memory, the processor's load, how many processes run (all, DanyWhere's, msiexec's,
# WebView2's) and whether Windows waits for a restart (PendingFileRenameOperations, or a Windows Installer that is still
# at work), appended to <file> and printed. The MSI's step once lost the runner without a line of its log; this file is
# where the machine's state stands until then.
#
#   update-try-watch.sh <file> <minutes>
#
# It ends by itself after <minutes>. Elsewhere than on Windows it notes the time and the load only.
set -uo pipefail

if [ "$#" -ne 2 ]; then
  echo "Usage: update-try-watch.sh <file> <minutes>" >&2
  exit 2
fi
file="$1"
minutes="$2"
mkdir -p "$(dirname "$file")"

state_windows() {
  # shellcheck disable=SC2016 # PowerShell's own variables
  powershell -NoProfile -Command '
    $os = Get-CimInstance Win32_OperatingSystem
    $cpu = (Get-CimInstance Win32_Processor | Measure-Object LoadPercentage -Average).Average
    $p = Get-Process
    $session = "HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager"
    $renames = [bool](Get-ItemProperty $session -Name PendingFileRenameOperations -ErrorAction SilentlyContinue)
    $installer = Test-Path "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\InProgress"
    "{0} free_mb={1} cpu={2}% processes={3} danywhere={4} msiexec={5} webview2={6} pending_renames={7} installer_in_progress={8}" -f `
      (Get-Date).ToUniversalTime().ToString("HH:mm:ss"), [int]($os.FreePhysicalMemory / 1024), $cpu, $p.Count, `
      @($p | Where-Object { $_.Name -eq "danywhere" }).Count, @($p | Where-Object { $_.Name -eq "msiexec" }).Count, `
      @($p | Where-Object { $_.Name -eq "msedgewebview2" }).Count, $renames, $installer
  ' 2>&1 | tr -d '\r'
}

end=$((SECONDS + minutes * 60))
while [ "$SECONDS" -lt "$end" ]; do
  case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) line="$(state_windows)" ;;
    *) line="$(date -u +%H:%M:%S) $(uptime)" ;;
  esac
  echo "watch: $line" | tee -a "$file"
  sleep 20
done
