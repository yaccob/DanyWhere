#!/usr/bin/env bash
# Watches the Windows runner while the update try-out installs (.github/workflows/update-try.yml): every 20 s one line
# with the time (UTC), free memory, the processor's load, how many processes run (all, DanyWhere's, msiexec's,
# WebView2's), whether Windows waits for a restart (PendingFileRenameOperations, or a Windows Installer that is still
# at work) and how many logs of Windows Installer in the temporary folders asked for one (msiexec's 3010 or 1641, a file
# in use left for the restart: scripts/update-try-run.ts, `restartAskedIn`), appended to <file> and printed. The MSI's
# step lost the runner twice without a line of its log; a restart of the machine loses it so. So on GitHub a restart
# Windows comes to wait for during the watch is also said as an annotation as it comes, which reaches the run's page
# apart from the log: once when PendingFileRenameOperations appears, once each time the logs asking for one grow.
#
#   update-try-watch.sh <file> <minutes>
#
# It ends by itself after <minutes>. Elsewhere than on Windows it notes the time and the load only. For its test
# (scripts/ci/update-try-watch.test.ts): UPDATE_TRY_WATCH_LOOK names a command that gives the line in place of the
# look at Windows, UPDATE_TRY_WATCH_EVERY the seconds between looks, UPDATE_TRY_WATCH_LOOKS ends after that many.
set -uo pipefail

if [ "$#" -ne 2 ]; then
  echo "Usage: update-try-watch.sh <file> <minutes>" >&2
  exit 2
fi
file="$1"
minutes="$2"
every="${UPDATE_TRY_WATCH_EVERY:-20}"
looks_at_most="${UPDATE_TRY_WATCH_LOOKS:-0}"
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
    $asks = "returning (3010|1641)\b|190[23]\..*(reboot|restart)|requires a (system )?restart|initiated a (system )?restart|ReplacedInUseFiles = 1"
    $restarts = @(@($env:TEMP, (Join-Path $env:WINDIR "Temp")) | Select-Object -Unique | ForEach-Object {
      Get-ChildItem -Path $_ -Filter "MSI*.LOG" -File -ErrorAction SilentlyContinue } |
      Where-Object { Select-String -Path $_.FullName -Pattern $asks -List -Quiet -ErrorAction SilentlyContinue }).Count
    "{0} free_mb={1} cpu={2}% processes={3} danywhere={4} msiexec={5} webview2={6} pending_renames={7} installer_in_progress={8} restart_logs={9}" -f `
      (Get-Date).ToUniversalTime().ToString("HH:mm:ss"), [int]($os.FreePhysicalMemory / 1024), $cpu, $p.Count, `
      @($p | Where-Object { $_.Name -eq "danywhere" }).Count, @($p | Where-Object { $_.Name -eq "msiexec" }).Count, `
      @($p | Where-Object { $_.Name -eq "msedgewebview2" }).Count, $renames, $installer, $restarts
  ' 2>&1 | tr -d '\r'
}

# The value of `name=` in a line, "" where it has none.
field() {
  local name="$1" line="$2"
  [[ " $line " =~ \ $name=([^ ]*)\  ]] && echo "${BASH_REMATCH[1]}"
}

warn() {
  if [ "${GITHUB_ACTIONS:-}" = "true" ]; then
    echo "::warning title=update try-out%3A the runner::$1"
  fi
}

end=$((SECONDS + minutes * 60))
looks=0
renames_before=""
restarts_before=""
while [ "$SECONDS" -lt "$end" ]; do
  if [ -n "${UPDATE_TRY_WATCH_LOOK:-}" ]; then
    line="$($UPDATE_TRY_WATCH_LOOK)"
  else
    case "$(uname -s)" in
      MINGW* | MSYS* | CYGWIN*) line="$(state_windows)" ;;
      *) line="$(date -u +%H:%M:%S) $(uptime)" ;;
    esac
  fi
  echo "watch: $line" | tee -a "$file"
  # What the first look finds was there before the watch: only a change counts.
  renames="$(field pending_renames "$line")"
  restarts="$(field restart_logs "$line")"
  if [ -n "$renames_before" ] && [ "$renames" = "True" ] && [ "$renames_before" != "True" ]; then
    warn "Windows waits for a restart now (PendingFileRenameOperations): $line"
  fi
  if [[ "$restarts" =~ ^[0-9]+$ && "$restarts_before" =~ ^[0-9]+$ ]] && [ "$restarts" -gt "$restarts_before" ]; then
    warn "a log of Windows Installer asked for a restart: $line"
  fi
  [ -n "$renames" ] && renames_before="$renames"
  [ -n "$restarts" ] && restarts_before="$restarts"
  looks=$((looks + 1))
  if [ "$looks_at_most" -gt 0 ] && [ "$looks" -ge "$looks_at_most" ]; then break; fi
  sleep "$every"
done
