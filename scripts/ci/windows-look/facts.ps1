# What this runner's desktop has: the system, its programs, UAC, the languages, the sound.
$os = Get-CimInstance Win32_OperatingSystem
"system: $($os.Caption) $($os.Version) $env:PROCESSOR_ARCHITECTURE, user $env:USERNAME, session $((Get-Process -Id $PID).SessionId)"
"UAC EnableLUA: $((Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System').EnableLUA)"
"elevated: $(([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators'))"
foreach ($p in "$env:ProgramFiles\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Google\Chrome\Application\chrome.exe", "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:SystemRoot\System32\notepad.exe") {
  if (Test-Path $p) { "$p $((Get-Item $p).VersionInfo.ProductVersion)" }
}
"apps: $((Get-AppxPackage -ErrorAction SilentlyContinue | Where-Object { -not $_.IsFramework } | ForEach-Object Name) -join ', ')"
"languages: $((Get-WinUserLanguageList | ForEach-Object LanguageTag) -join ', ')"
"sound devices: $((Get-CimInstance Win32_SoundDevice | ForEach-Object Name) -join ', ')"
