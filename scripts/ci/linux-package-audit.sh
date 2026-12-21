#!/usr/bin/env bash
# Audits the Linux packages a build made: what each deb, rpm and AppImage holds, where, and that the program and
# its helpers start out of it. The step "Audit Linux package runtime contents" of .github/workflows/build.yml runs
# it, and so does a build machine outside GitHub that builds the release's Linux packages, so that both check the
# same. It changes nothing in the packages.
#
#   scripts/ci/linux-package-audit.sh
#
# Its values come from the environment:
#   BIN               the program's name (danywhere)                                                       required
#   LIBDIR            the folder under /usr/lib the packages put the app's own files in (DanyWhere)            required
#   APP_VERSION       the version the packages must carry (the AppImage's X-AppImage-Version, the server)     required
#   BUNDLE_DIR        the folder with deb/, rpm/ and appimage/; else src-tauri/target/<PROFILE>/bundle,
#   PROFILE           relative to the checkout                                                      one of them
#   EXPECTED_COMMIT   the commit every program must name in its --version; else the checkout's HEAD. A build
#                     machine's checkout is a snapshot whose own HEAD is no commit of DanyWhere's, so it says it
#   LLM_HOST, LIVE_HOST, SERVER   true when the build put that helper into the packages (default false)
#   LIVE_HOST_SPEECH  true: the live preview's model also recognizes a recording out of each package, and the app
#                     out of each deb and AppImage (needs scripts/ci/live-host-speech-fetch.sh first; default false)
#   SPEECH_PLATFORM, SPEECH_EXPECT   for that check: a label for its reports, and the words the recording holds
#   RUNNER_TEMP       where the speech check's model and recording lie (live-host-speech/); else a new folder
#
# It needs xvfb-run (installed with apt-get when missing), readelf, dpkg-deb for a deb, rpm, rpm2cpio and cpio for an rpm.
# Exit code: 0 every package passed, 1 one failed or there was none, 2 a value is missing.
set -euo pipefail

# An image that runs as root, as a build container does, has no sudo: then the
# commands run as they are.
if ! command -v sudo >/dev/null 2>&1; then sudo() { "$@"; }; fi

workspace=$(cd "$(dirname "$0")/../.." && pwd)
# The packages that passed, for the last line, which is the verdict: the release's gate for the packages a build
# machine outside GitHub builds reads it, as a person does.
passed="" temp="" own_temp=0 nl=$'\n'
finish() {
  local code=$?
  [ "$own_temp" = 0 ] || rm -rf "$temp"
  if [ "$code" = 0 ]; then
    local count
    count=$(printf '%s' "$passed" | grep -c . || true)
    local noun=packages
    [ "$count" != 1 ] || noun=package
    echo "RESULT linux-package-audit: passed, $count $noun ($(printf '%s' "$passed" | paste -s -d, - | sed 's/,/, /g'))"
  else
    echo "RESULT linux-package-audit: FAILED (exit $code), passed before: $(if [ -n "$passed" ]; then printf '%s' "$passed" | paste -s -d, - | sed 's/,/, /g'; else echo none; fi)"
  fi
  exit "$code"
}
trap finish EXIT
pass() { passed="${passed}${passed:+$nl}$1"; }

missing=()
for name in BIN LIBDIR APP_VERSION; do
  [ -n "${!name:-}" ] || missing+=("$name")
done
[ -n "${BUNDLE_DIR:-}${PROFILE:-}" ] || missing+=("BUNDLE_DIR or PROFILE")
if [ "${#missing[@]}" -gt 0 ]; then
  for name in "${missing[@]}"; do echo "linux-package-audit.sh: $name is not set" >&2; done
  exit 2
fi
LLM_HOST=${LLM_HOST:-false}
LIVE_HOST=${LIVE_HOST:-false}
SERVER=${SERVER:-false}
LIVE_HOST_SPEECH=${LIVE_HOST_SPEECH:-false}
SPEECH_PLATFORM=${SPEECH_PLATFORM:-linux}
SPEECH_EXPECT=${SPEECH_EXPECT:-}
BUNDLE_DIR=${BUNDLE_DIR:-src-tauri/target/${PROFILE:-}/bundle}
EXPECTED_COMMIT=${EXPECTED_COMMIT:-$(git -C "$workspace" rev-parse HEAD)}
if [ -n "${RUNNER_TEMP:-}" ]; then
  temp=$RUNNER_TEMP
else
  temp=$(mktemp -d)
  own_temp=1
fi

if ! compgen -G "${BUNDLE_DIR}/deb/*.deb" > /dev/null && ! compgen -G "${BUNDLE_DIR}/rpm/*.rpm" > /dev/null &&
  ! compgen -G "${BUNDLE_DIR}/appimage/*.AppImage" > /dev/null; then
  echo "ERROR: no deb, rpm or AppImage in ${BUNDLE_DIR}: nothing to audit" >&2
  exit 1
fi

# The runtime smoke test launches the packaged danywhere binary, which links
# GTK (via tao) even for the headless --list-devices path and therefore
# needs a display to start. CI runners are headless, so provide a virtual
# X server via xvfb-run.
if ! command -v xvfb-run >/dev/null 2>&1; then
  sudo apt-get update
  sudo apt-get install -y xvfb
fi

# The folder of the app's data is named after it.
APP_IDENTIFIER="$(grep -o '"identifier": "[^"]*"' "$workspace/src-tauri/tauri.conf.json" | cut -d'"' -f4)"

require_pattern() {
  local listing="$1"
  local pattern="$2"
  local label="$3"
  if ! grep -Eq "$pattern" "$listing"; then
    echo "ERROR: missing ${label} (${pattern}) in ${listing}" >&2
    cat "$listing" >&2
    exit 1
  fi
}

require_path() {
  local path="$1"
  local label="$2"
  if [ ! -e "$path" ]; then
    echo "ERROR: missing ${label}: ${path}" >&2
    find "$(dirname "$path")" -maxdepth 2 -type f 2>/dev/null >&2 || true
    exit 1
  fi
}

# No library of transcribe.cpp or ggml: DanyWhere recognizes speech in its
# helper danywhere-live-host alone, and one that is there came out of a
# build folder from before.
forbid_leftovers() {
  local listing="$1"
  local label="$2"
  if grep -Eq '/lib(transcribe|ggml)[^/]*\.so' "$listing"; then
    echo "ERROR: ${label} still brings transcribe.cpp's libraries:" >&2
    grep -E '/lib(transcribe|ggml)[^/]*\.so' "$listing" >&2
    exit 1
  fi
}

# The package's own programs carry OpenSSL themselves: none may need
# libssl or libcrypto from the system at its start (Fedora 45 ships
# OpenSSL 4 only). The program by name, so that a file readelf can't read
# fails, and every ELF file in the app's own folder: the server, the
# helpers. Only what a file names as NEEDED is read: a library a program
# opens itself while it runs (dlopen, as .NET's helpers do for OpenSSL
# where they use it) isn't seen here.
own_openssl() {
  local root="$1"
  local label="$2"
  local own=("${root}/usr/bin/${BIN}")
  [ ! -d "${root}/usr/lib/${LIBDIR}" ] || own+=("${root}/usr/lib/${LIBDIR}")
  bash "${workspace}/scripts/ci/linux-system-openssl-check.sh" "${own[@]}"
  echo "${label} needs no OpenSSL of the system"
}

smoke_binary() {
  local root="$1"
  local label="$2"
  # Run under a virtual X server: danywhere initializes GTK on startup even
  # on the headless --list-devices path, which fails without a display. Out
  # of an unpacked package it doesn't find the speech helper, which it looks
  # for where the package is installed; the helper has checks of its own.
  DANYWHERE_NO_GTK_LAYER_SHELL=1 \
  LD_LIBRARY_PATH="${root}/usr/lib${LD_LIBRARY_PATH:+:${LD_LIBRARY_PATH}}" \
    xvfb-run -a "${root}/usr/bin/${BIN}" --list-devices 2>&1
  echo "${label} --list-devices smoke passed"

  # Every package names the commit it was built from (build_info.rs).
  local version_output
  version_output=$(LD_LIBRARY_PATH="${root}/usr/lib${LD_LIBRARY_PATH:+:${LD_LIBRARY_PATH}}" \
    xvfb-run -a "${root}/usr/bin/${BIN}" --version 2>&1)
  if [[ "$version_output" != *"(commit ${EXPECTED_COMMIT})"* ]]; then
    echo "ERROR: ${label} --version does not name commit ${EXPECTED_COMMIT}: ${version_output}" >&2
    exit 1
  fi
  echo "${label} --version names commit ${EXPECTED_COMMIT}"
}

# The lists of common words lie in <resources>/resources/common-words
# (resources: /usr/lib/<LIBDIR>), as the source tree has them: the app
# and danywhere-server read them there at run time.
common_words() {
  bash "${workspace}/scripts/ci/common-words-check.sh" "$1/usr/lib/${LIBDIR}/resources/common-words" "$2"
}

# danywhere-llm-host sits at <resources>/danywhere-llm-host/, where
# local_llm::engine looks (resources: /usr/lib/<LIBDIR>), executable,
# and starts: --version loads the .NET runtime (or the Native AOT
# program) and Sharplight. --recommend lists the devices (Vulkan,
# the CPU) and judges made-up candidates, as the app's model offer
# asks it (local_llm::recommend); it loads and downloads nothing.
llm_host_smoke() {
  local dir="$1"
  local label="$2"
  if [ ! -x "${dir}/danywhere-llm-host" ]; then
    echo "ERROR: ${label}: ${dir}/danywhere-llm-host is missing or not executable" >&2
    ls -la "$dir" >&2 || true
    exit 1
  fi
  "${dir}/danywhere-llm-host" --version
  echo "${label} danywhere-llm-host --version smoke passed"
  bash "${workspace}/scripts/ci/llm-host-recommend-smoke.sh" "${dir}/danywhere-llm-host" "$label"
}

# danywhere-live-host sits at <resources>/danywhere-live-host/, where
# app_managers::live_host_locations looks (resources:
# /usr/lib/<LIBDIR>), in a folder of its own beside
# danywhere-llm-host's, with its own shader compiler library. --info
# starts it, names the Sharplight build it was compiled with (the
# commit src-live-host/sharplight.lock pins) and lists the devices;
# it loads and downloads nothing.
live_host_smoke() {
  bash "${workspace}/scripts/ci/live-host-info-smoke.sh" "$1" "$2"
  if [ "$LIVE_HOST_SPEECH" = true ]; then
    live_host_speech "$1" "$2"
  fi
}

# On request (the input live-host-speech-check): the helper out of
# the package loads the live preview's model and gets a recording
# at a microphone's pace, the way the app sends it. "auto" is what
# the app asks for; "cpu" beside it shows what the CPU alone does
# where "auto" takes something else (Mesa's software renderer, on a
# runner), and "vulkan" by name may fail and then says why "auto"
# went past it. What "auto" and "cpu" take must give the words and
# keep up with the audio. A failure is noted and fails the step at
# its end, so that every package is still checked.
live_host_speech() {
  local speech="${temp}/live-host-speech"
  python3 "${workspace}/scripts/ci/live-host-speech-check.py" \
    --helper "$1/danywhere-live-host" \
    --model "${speech}/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf" \
    --wav "${speech}/jfk.wav" \
    --providers auto,cpu,vulkan --may-fail vulkan --must-keep-up --language en --expect "$SPEECH_EXPECT" \
    --label "${SPEECH_PLATFORM}, out of the $2" \
    --work "${speech}/work-$2" \
    --report "${workspace}/live-host-speech-report/${SPEECH_PLATFORM}-$2.json" ||
    touch "${speech}/failed"
}

# danywhere-server lies in the resource folder itself
# (/usr/lib/<LIBDIR>/danywhere-server), may be run and starts from
# the package: it names the app's version, and by itself it does
# nothing (scripts/ci/server-smoke.sh). Nothing in the app looks
# for it.
server_smoke() {
  bash "${workspace}/scripts/ci/server-smoke.sh" "$1" "$2" "$APP_VERSION"
}

# On request too (the same input): the app itself recognizes that
# recording, without a window, in the helper it finds among its own
# resources (scripts/ci/app-transcribe-check.py). The app must be where its package puts it for that: the program out
# of an unpacked deb looks for its resources in /usr/lib/<LIBDIR>,
# not beside itself. So the deb is installed for the check and the
# AppImage is started as a user starts it. The model goes into the
# models folder of the app's data for the runs. A failure is noted
# like the helper's.
app_transcribe() {
  local speech="${temp}/live-host-speech"
  DANYWHERE_NO_GTK_LAYER_SHELL=1 \
    python3 "${workspace}/scripts/ci/app-transcribe-check.py" \
    --app "$1" --run-with "xvfb-run -a" \
    --wav "${speech}/jfk.wav" \
    --model-file "${speech}/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf" \
    --models-dir "${XDG_DATA_HOME:-$HOME/.local/share}/${APP_IDENTIFIER}/models" \
    --expect "$SPEECH_EXPECT" \
    --label "${SPEECH_PLATFORM}, the app out of the $2" \
    --report "${workspace}/live-host-speech-report/${SPEECH_PLATFORM}-$2-app.json" ||
    touch "${speech}/failed"
}

# What each package weighs, for comparing builds.
package_size() {
  echo "package size: $(basename "$1") $(wc -c < "$1" | tr -d ' ') bytes"
}

if compgen -G "${BUNDLE_DIR}/deb/*.deb" > /dev/null; then
  for deb in "${BUNDLE_DIR}"/deb/*.deb; do
    echo "Auditing deb package: ${deb}"
    package_size "$deb"
    depends="$(dpkg-deb -f "$deb" Depends)"
    # grep reads the value from a here-string, not from a pipe: under
    # pipefail a printf that still writes when grep has its match and
    # quits fails the pipeline, and the check said the entry was missing.
    # OpenSSL is built into the programs (scripts/ci/linux-system-openssl-check.sh):
    # a dependency on the system's would keep the package off a system
    # with another OpenSSL for nothing.
    if grep -Eq '(^|[,|])[[:space:]]*lib(ssl|crypto)' <<< "$depends"; then
      echo "ERROR: ${deb} depends on the system's OpenSSL, which its programs carry themselves: remove it from bundle.linux.deb.depends. Depends: ${depends}" >&2
      exit 1
    fi
    # Sharplight loads libvulkan.so.1 by itself when a helper starts.
    # Without it the helpers compute on the CPU without a word, and on
    # a lean Ubuntu 22.04 no other dependency pulls it in.
    if ! grep -Eq '(^|,)[[:space:]]*libvulkan1[[:space:]]*(,|$)' <<< "$depends"; then
      echo "ERROR: ${deb} must declare 'libvulkan1' in bundle.linux.deb.depends: the helpers need libvulkan.so.1 for a graphics card. Depends: ${depends}" >&2
      exit 1
    fi
    listing="$(mktemp)"
    dpkg-deb -c "$deb" > "$listing"
    require_pattern "$listing" "usr/bin/${BIN}\$" "${BIN} binary"
    forbid_leftovers "$listing" deb
    # The app's own libs must stay out of the ldconfig-scanned /usr/lib
    # (issue #1639): they belong in /usr/lib/<LIBDIR> only. `[^/]+`
    # excludes that folder, so only direct hits match.
    if grep -Eq 'usr/lib/[^/]+\.so' "$listing"; then
      echo "ERROR: libraries installed directly into /usr/lib (issue #1639):" >&2
      grep -E 'usr/lib/[^/]+\.so' "$listing" >&2
      exit 1
    fi
    root="$(mktemp -d)"
    dpkg-deb -x "$deb" "$root"
    own_openssl "$root" "deb"
    smoke_binary "$root" "deb"
    common_words "$root" "deb"
    if [ "$LLM_HOST" = true ]; then
      require_pattern "$listing" "usr/lib/${LIBDIR}/danywhere-llm-host/danywhere-llm-host\$" "danywhere-llm-host"
      llm_host_smoke "$root/usr/lib/${LIBDIR}/danywhere-llm-host" "deb"
    fi
    if [ "$LIVE_HOST" = true ]; then
      require_pattern "$listing" "usr/lib/${LIBDIR}/danywhere-live-host/danywhere-live-host\$" "danywhere-live-host"
      live_host_smoke "$root/usr/lib/${LIBDIR}/danywhere-live-host" "deb"
      # apt installs the package with what it depends on, as a
      # user's `apt install ./<package>.deb` does, and removes it
      # again: an installed /usr/lib/<LIBDIR> must not stand in for
      # what a package audited after this one lacks.
      if [ "$LIVE_HOST_SPEECH" = true ]; then
        package="$(dpkg-deb -f "$deb" Package)"
        if sudo env DEBIAN_FRONTEND=noninteractive timeout 600 apt-get install -y "$(realpath "$deb")"; then
          app_transcribe "/usr/bin/${BIN}" "deb"
          sudo env DEBIAN_FRONTEND=noninteractive timeout 600 apt-get remove -y "$package"
        else
          echo "ERROR: apt-get could not install ${deb}" >&2
          touch "${temp}/live-host-speech/failed"
        fi
      fi
    fi
    if [ "$SERVER" = true ]; then
      require_pattern "$listing" "usr/lib/${LIBDIR}/danywhere-server\$" "danywhere-server"
      server_smoke "$root/usr/lib/${LIBDIR}/danywhere-server" "deb"
    fi
    rm -rf "$root" "$listing"
    pass "deb $(basename "$deb")"
  done
fi

if compgen -G "${BUNDLE_DIR}/rpm/*.rpm" > /dev/null; then
  if ! command -v rpm >/dev/null 2>&1; then
    sudo apt-get update
    sudo apt-get install -y rpm
  fi
  for rpm_pkg in "${BUNDLE_DIR}"/rpm/*.rpm; do
    echo "Auditing rpm package: ${rpm_pkg}"
    package_size "$rpm_pkg"
    listing="$(mktemp)"
    rpm -qpl "$rpm_pkg" > "$listing"
    require_pattern "$listing" "/usr/bin/${BIN}\$" "${BIN} binary"
    forbid_leftovers "$listing" rpm
    # Same /usr/lib pollution guard as the deb audit (issue #1639).
    if grep -Eq 'usr/lib/[^/]+\.so' "$listing"; then
      echo "ERROR: libraries installed directly into /usr/lib (issue #1639):" >&2
      grep -E 'usr/lib/[^/]+\.so' "$listing" >&2
      exit 1
    fi
    requires="$(rpm -qpR "$rpm_pkg")"
    if grep -Eq '^[[:space:]]*(lib(ssl|crypto)|openssl)' <<< "$requires"; then
      echo "ERROR: ${rpm_pkg} requires the system's OpenSSL, which its programs carry themselves: remove it from bundle.linux.rpm.depends. Requires: ${requires}" >&2
      exit 1
    fi
    root="$(mktemp -d)"
    # rpm2cpio of rpm 4.18 (Ubuntu 24.04) writes the whole archive
    # and then exits 1 without a message, which pipefail turned into
    # a silent failure (2026-12-04). cpio's status and the checks
    # below decide.
    rpm2cpio "$rpm_pkg" > "$root.cpio" || echo "rpm2cpio exited $? (ignored; cpio and the checks below decide)"
    (cd "$root" && cpio -idm --quiet < "$root.cpio")
    rm -f "$root.cpio"
    own_openssl "$root" "rpm"
    common_words "$root" "rpm"
    if [ "$LLM_HOST" = true ] || [ "$LIVE_HOST" = true ] || [ "$SERVER" = true ]; then
      if [ "$LLM_HOST" = true ]; then
        require_pattern "$listing" "/usr/lib/${LIBDIR}/danywhere-llm-host/danywhere-llm-host\$" "danywhere-llm-host"
        llm_host_smoke "$root/usr/lib/${LIBDIR}/danywhere-llm-host" "rpm"
      fi
      if [ "$LIVE_HOST" = true ]; then
        require_pattern "$listing" "/usr/lib/${LIBDIR}/danywhere-live-host/danywhere-live-host\$" "danywhere-live-host"
        live_host_smoke "$root/usr/lib/${LIBDIR}/danywhere-live-host" "rpm"
      fi
      if [ "$SERVER" = true ]; then
        require_pattern "$listing" "/usr/lib/${LIBDIR}/danywhere-server\$" "danywhere-server"
        server_smoke "$root/usr/lib/${LIBDIR}/danywhere-server" "rpm"
      fi
    fi
    rm -rf "$root" "$listing"
    pass "rpm $(basename "$rpm_pkg")"
  done
fi

if compgen -G "${BUNDLE_DIR}/appimage/*.AppImage" > /dev/null; then
  for appimage in "${BUNDLE_DIR}"/appimage/*.AppImage; do
    echo "Auditing AppImage package: ${appimage}"
    package_size "$appimage"
    workdir="$(mktemp -d)"
    cp "$appimage" "${workdir}/Handy.AppImage"
    chmod +x "${workdir}/Handy.AppImage"
    (
      cd "$workdir"
      ./Handy.AppImage --appimage-extract >/dev/null
      require_path "squashfs-root/usr/bin/${BIN}" "AppImage ${BIN} binary"
      # Gear Lever and other integration tools consume the root entry;
      # appimagetool does not update the copy under usr/share/applications.
      desktop_file="$(find squashfs-root -maxdepth 1 -type f -name '*.desktop' -print -quit)"
      require_path "$desktop_file" "AppImage desktop metadata"
      if ! grep -Fqx "X-AppImage-Version=${APP_VERSION}" "$desktop_file"; then
        echo "ERROR: AppImage version metadata is missing or incorrect:" >&2
        grep -E '^X-AppImage-Version=' "$desktop_file" >&2 || true
        exit 1
      fi
      find squashfs-root > appimage-listing
      forbid_leftovers appimage-listing AppImage

      # These libraries mediate access to the host graphics stack.
      # Shipping build-host copies ahead of the system versions can
      # break Vulkan ICD or Mesa loading on newer distributions.
      for pattern in \
        'libvulkan.so*' \
        'libwayland-client.so*'; do
        forbidden="$(find squashfs-root/usr -name "$pattern" -print -quit)"
        if [ -n "$forbidden" ]; then
          echo "ERROR: AppImage bundles host graphics loader: $forbidden" >&2
          exit 1
        fi
      done

      # The image still brings libssl and libcrypto of its own in
      # usr/lib, for system libraries it carries that need them
      # (libkrb5-3, libshout3); the programs don't.
      own_openssl "$(pwd)/squashfs-root" "AppImage"
      smoke_binary "$(pwd)/squashfs-root" "AppImage"
      common_words "$(pwd)/squashfs-root" "AppImage"
      if [ "$LLM_HOST" = true ]; then
        llm_host_smoke "squashfs-root/usr/lib/${LIBDIR}/danywhere-llm-host" "AppImage"
      fi
      if [ "$LIVE_HOST" = true ]; then
        # Mesa's software driver stands in for a graphics card: out of
        # the AppImage the helper must reach it through the system's
        # Vulkan loader, or every user's card would be passed over in
        # silence.
        vulkan_icd="$(find /usr/share/vulkan/icd.d -type f -name 'lvp_icd*.json' -print -quit)"
        if [ -z "$vulkan_icd" ]; then
          echo "ERROR: Mesa software Vulkan ICD is unavailable for the AppImage audit" >&2
          exit 1
        fi
        export VK_ICD_FILENAMES="$vulkan_icd" LIVE_HOST_GPU_DRIVER=true
        live_host_smoke "$(pwd)/squashfs-root/usr/lib/${LIBDIR}/danywhere-live-host" "AppImage"
        # The AppImage itself, started as on a system without
        # FUSE: its runtime unpacks it and starts the program with
        # the AppImage's environment.
        if [ "$LIVE_HOST_SPEECH" = true ]; then
          export APPIMAGE_EXTRACT_AND_RUN=1
          app_transcribe "$(pwd)/Handy.AppImage" "AppImage"
        fi
      fi
      # Inside the image the program is reached only once the image
      # is unpacked or mounted; started from there it finds the
      # image's libraries one folder up.
      if [ "$SERVER" = true ]; then
        server_smoke "$(pwd)/squashfs-root/usr/lib/${LIBDIR}/danywhere-server" "AppImage"
      fi
    )
    rm -rf "$workdir"
    pass "AppImage $(basename "$appimage")"
  done
fi

if [ -e "${temp}/live-host-speech/failed" ]; then
  echo "ERROR: the speech check of danywhere-live-host or of the app failed for at least one package (see above)" >&2
  exit 1
fi
