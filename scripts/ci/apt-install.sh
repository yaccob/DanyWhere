#!/usr/bin/env bash
# Installs system packages with apt on a Linux runner without letting a slow mirror keep the job waiting, for the steps
# that install the build's packages in .github/workflows/build.yml and .github/workflows/test.yml.
#
#   apt-install.sh <package>[=<version>] ...
#
# Why: the x64 runners read their mirrors from /etc/apt/apt-mirrors.txt, one per line with a priority, the mirror of
# the runner's region or cloud first. On 2026-12-08 such first mirrors crawled: the download of the build's packages,
# half a minute as a rule, stood for 30 and 43 minutes until someone cancelled the run, and took two to five minutes
# in jobs that passed. A step has no time limit of its own, and apt's time limit per connection did not always strike.
#
# What it does:
#   1. Fetches the package lists and the packages (apt-get update, then apt-get install --download-only), both together
#      under one time limit by the clock. Stopping apt there is safe: nothing is installed yet, and what was downloaded
#      stays in apt's cache.
#   2. Tries once more when that did not work.
#      - The time was up: without the mirror of the first priority, if the mirror list has more than one. The same
#        mirror would crawl again. The list stays that way for the job's later steps.
#      - apt-get failed by itself, such as a package its archive answers with 404: with the mirror list untouched. That
#        is no slow mirror, and leaving one out would only take a working mirror away.
#      - A source of the runner image that is no Ubuntu archive failed to be read (packages.microsoft.com answered 403
#        and apt-get update gave up): that source's file in sources.list.d is turned off, since none of our packages
#        comes from it, and the attempt is made again.
#   3. Installs from apt's cache (apt-get install), without a time limit: it needs no network, and stopping dpkg half
#      way would leave packages half installed. Its exit code is the script's.
# When the second attempt fails too, the step fails and says which of the two it was: after a time limit a job started
# again usually gets another runner and with it another mirror; after an error of apt-get its messages say what to do.
#
# The ARM runners have a mirror list too, but their apt sources name ports.ubuntu.com and never read it. The script
# looks whether the sources fetch through the list ("mirror+file:<the list>") and leaves a mirror out only then: on a
# runner that does not, the time limit and the second attempt are all it does.
#
# Environment, for trials and for the tests (scripts/ci/apt-install.test.ts):
#   APT_INSTALL_ATTEMPT_SECONDS  the time limit of one attempt's fetching, default 180
#   APT_INSTALL_MIRROR_LIST      the mirror list, default /etc/apt/apt-mirrors.txt
#   APT_INSTALL_SOURCES_DIR      the folder with apt's sources.list and sources.list.d, default /etc/apt
set -euo pipefail

# An image that runs as root, as a build container does, has no sudo: then the
# commands run as they are.
if ! command -v sudo >/dev/null 2>&1; then sudo() { "$@"; }; fi

if [ $# -lt 1 ]; then
  echo "usage: $0 <package>[=<version>] ..." >&2
  exit 2
fi

fetch_log=$(mktemp)
trap 'rm -f "$fetch_log"' EXIT
limit=${APT_INSTALL_ATTEMPT_SECONDS:-180}
mirror_list=${APT_INSTALL_MIRROR_LIST:-/etc/apt/apt-mirrors.txt}
sources_dir=${APT_INSTALL_SOURCES_DIR:-/etc/apt}

# The package lists and the packages, both under the one time limit. timeout ends the whole group it started, apt-get
# included, and exits with 124 when the time was up (137 when it had to kill what did not end).
fetch() {
  : > "$fetch_log"
  sudo timeout -k 10 "$limit" sh -c 'apt-get update && apt-get install -y --download-only "$@"' apt-install "$@" 2>&1 | tee -a "$fetch_log"
}

# Turns off the sources of apt's sources.list.d that the last fetch failed to read ("Failed to fetch <url>" or "The
# repository '<url> ...' is no longer signed") and that no package of ours comes from, such as packages.microsoft.com,
# which GitHub's runner image lists and which answered 403 on 2026-12-21. A file is turned off by a name apt ignores.
# Prints the files; prints nothing, and changes nothing, when no source of that folder is to blame (the Ubuntu archive
# among them: its failures are never a reason to go without it).
turn_off_failing_sources() {
  local host file turned=0
  for host in $(grep -E "^(E|W): (Failed to fetch|The repository) " "$fetch_log" \
    | grep -oE "https?://[^/ ']+" | sed -E 's#^https?://##' | sort -u); do
    case "$host" in *ubuntu.com | *ubuntu.com:*) continue ;; esac
    for file in "$sources_dir"/sources.list.d/*.list "$sources_dir"/sources.list.d/*.sources; do
      [ -f "$file" ] || continue
      if grep -q -F "$host" "$file" && ! grep -q -F "mirror+file:" "$file"; then
        sudo mv "$file" "$file.apt-install-off"
        echo "apt-install: turned off $file: its source $host failed and no package of ours comes from it"
        turned=1
      fi
    done
  done
  return $((1 - turned))
}

# Whether an exit code of fetch means that the time was up.
timed_out() {
  [ "$1" -eq 124 ] || [ "$1" -eq 137 ]
}

# Whether apt fetches through the mirror list at all: its sources then name it as "mirror+file:<the list>".
uses_mirror_list() {
  grep -rqs -F "mirror+file:$mirror_list" "$sources_dir/sources.list" "$sources_dir/sources.list.d"
}

# The mirror apt asks first: the entry with the lowest "priority:<n>", or the first entry when none names a priority.
# Prints nothing when there is no list.
first_mirror() {
  [ -f "$mirror_list" ] || return 0
  awk '
    /^[[:space:]]*(#|$)/ { next }
    {
      priority = 1000000
      for (i = 2; i <= NF; i++) if ($i ~ /^priority:[0-9]+$/) { split($i, part, ":"); priority = part[2] + 0 }
      if (best == "" || priority < lowest) { best = $1; lowest = priority }
    }
    END { if (best != "") print best }
  ' "$mirror_list"
}

# How many mirrors the list names.
mirror_count() {
  [ -f "$mirror_list" ] || { echo 0; return 0; }
  awk '!/^[[:space:]]*(#|$)/ { count++ } END { print count + 0 }' "$mirror_list"
}

show_mirror_list() {
  if [ -f "$mirror_list" ]; then
    echo "apt-install: $mirror_list $1:"
    sed 's/^/apt-install:   /' "$mirror_list"
  else
    echo "apt-install: no mirror list at $mirror_list"
  fi
}

# Writes the list again without the given mirror.
leave_out() {
  local mirror=$1 rest
  rest=$(mktemp)
  awk -v mirror="$mirror" '$1 != mirror' "$mirror_list" > "$rest"
  sudo cp "$rest" "$mirror_list"
  rm -f "$rest"
}

echo "apt-install: attempt 1 of 2, at most ${limit} s for the package lists and the download"
status=0
fetch "$@" || status=$?

if [ "$status" -ne 0 ]; then
  if timed_out "$status"; then
    echo "apt-install: attempt 1 was stopped after ${limit} s"
    if ! uses_mirror_list; then
      echo "apt-install: attempt 2 of 2, with the same sources: apt on this runner does not fetch through $mirror_list"
    else
      show_mirror_list "as it was"
      slow=$(first_mirror)
      if [ -n "$slow" ] && [ "$(mirror_count)" -gt 1 ]; then
        leave_out "$slow"
        echo "apt-install: attempt 2 of 2, without the mirror $slow"
        show_mirror_list "for attempt 2"
      else
        echo "apt-install: attempt 2 of 2, with the same mirrors: there is no other one to turn to"
      fi
    fi
  else
    echo "apt-install: attempt 1 failed with exit code $status: apt-get gave up by itself, its messages are above"
    if turn_off_failing_sources; then
      echo "apt-install: attempt 2 of 2, without the sources turned off above"
    else
      echo "apt-install: attempt 2 of 2, with the mirror list untouched"
    fi
  fi
  status=0
  fetch "$@" || status=$?
  if [ "$status" -ne 0 ]; then
    if timed_out "$status"; then
      echo "apt-install: attempt 2 was stopped after ${limit} s too" >&2
      echo "apt-install: the packages could not be fetched in time. Start the job again: a new runner usually gets another mirror." >&2
    else
      echo "apt-install: attempt 2 failed too, with exit code $status" >&2
      echo "apt-install: apt-get could not fetch the packages; its messages above say why. Starting the job again helps only once the archive answers differently." >&2
    fi
    exit 1
  fi
fi

sudo apt-get install -y "$@"
