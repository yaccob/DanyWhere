; Files earlier Windows packages put into the program's folder and today's
; package doesn't bring any more. Neither an update nor the uninstaller of
; today's package would take them away otherwise: the template deletes only
; what its own package brings, and leaves the folder when it isn't empty.
;
; src-tauri/nsis/installer.nsi calls the macro at an install (only where a
; DanyWhere was in the folder before) and at an uninstall, each time after the
; app is closed and before any folder is removed. Tauri includes this file
; through bundle.windows.nsis.installerHooks in src-tauri/tauri.conf.json.
;
; Exact names, never a pattern, a folder with its content or a path outside
; $INSTDIR: in a portable installation the person's data lies beside the
; program, in Data\. A file in use stays where it is and the installation
; goes on: Delete without /REBOOTOK only sets the error flag, which the macro
; clears again.
;
; The next file that leaves the package: add the file list of the last release
; that had it to src-tauri/nsis/released-files.json (`7z l` of its setup.exe),
; and its path here under that version. `bun scripts/windows-old-files.test.ts`
; fails until this list is exactly what the released packages held and
; today's package doesn't.

!macro DANYWHERE_DELETE_OLD_FILES
  ; transcribe.cpp, the speech engine up to 0.9.10 (x64 packages from 0.8.0
  ; to 0.9.10; the ARM64 packages linked it statically). vcomp140.dll is
  ; Microsoft's OpenMP runtime, which only ggml needed: no program or library
  ; of 0.10.1 names it, and build.rs no longer stages it.
  Delete "$INSTDIR\transcribe.dll"
  Delete "$INSTDIR\ggml.dll"
  Delete "$INSTDIR\ggml-base.dll"
  Delete "$INSTDIR\ggml-cpu-alderlake.dll"
  Delete "$INSTDIR\ggml-cpu-cannonlake.dll"
  Delete "$INSTDIR\ggml-cpu-cascadelake.dll"
  Delete "$INSTDIR\ggml-cpu-haswell.dll"
  Delete "$INSTDIR\ggml-cpu-icelake.dll"
  Delete "$INSTDIR\ggml-cpu-sandybridge.dll"
  Delete "$INSTDIR\ggml-cpu-skylakex.dll"
  Delete "$INSTDIR\ggml-cpu-sse42.dll"
  Delete "$INSTDIR\ggml-cpu-x64.dll"
  Delete "$INSTDIR\ggml-vulkan.dll"
  Delete "$INSTDIR\vcomp140.dll"

  ; transcribe.cpp's voice activity detector, up to 0.9.10 (x64 and ARM64).
  Delete "$INSTDIR\resources\models\silero-vad-v6.2-F32.gguf"
  RMDir "$INSTDIR\resources\models"

  ; Up to 0.10.1: the tray's colored pictures under Handy's name, and a
  ; settings file left from Handy that nothing read.
  Delete "$INSTDIR\resources\handy.png"
  Delete "$INSTDIR\resources\handy_manual.png"
  Delete "$INSTDIR\resources\handy_manual_warning.png"
  Delete "$INSTDIR\resources\handy_warning.png"
  Delete "$INSTDIR\resources\default_settings.json"

  ClearErrors
!macroend
