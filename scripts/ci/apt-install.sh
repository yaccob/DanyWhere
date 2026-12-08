#!/usr/bin/env bash
# Installs system packages with apt on a Linux runner without letting a slow mirror keep the job waiting, for the steps
# that install the build's packages in .github/workflows/build.yml and .github/workflows/test.yml.
#
#   apt-install.sh <package>[=<version>] ...
#
# Why: a runner gets the Ubuntu mirror of its region as the first entry of /etc/apt/apt-mirrors.txt. On 2026-12-08 the
# mirrors of two regions crawled: the download of the build's packages, half a minute as a rule, stood for 30 and 43
# minutes until someone cancelled the run, and took over five minutes in a job that passed. A step has no time limit of
# its own, and apt's time limit per connection did not always strike.
#
# What it does:
#   1. Fetches the package lists and the packages (apt-get update, then apt-get install --download-only), both together
#      under one time limit by the clock. Stopping apt there is safe: nothing is installed yet, and what was downloaded
#      stays in apt's cache.
#   2. When that fails or the time is up, tries once more, leaving out the mirror with the first priority if the mirror
#      list has more than one: the same mirror would crawl again. The list stays that way for the job's later steps.
#   3. Installs from apt's cache (apt-get install), without a time limit: it needs no network, and stopping dpkg half
#      way would leave packages half installed. Its exit code is the script's.
# When the second attempt fails too, the step fails and says so: a job started again usually gets another runner and
# with it another mirror.
#
# Environment, for trials and for the tests (scripts/ci/apt-install.test.ts):
#   APT_INSTALL_ATTEMPT_SECONDS  the time limit of one attempt's fetching, default 180
#   APT_INSTALL_MIRROR_LIST      the mirror list, default /etc/apt/apt-mirrors.txt
set -euo pipefail

if [ $# -lt 1 ]; then
  echo "usage: $0 <package>[=<version>] ..." >&2
  exit 2
fi

limit=${APT_INSTALL_ATTEMPT_SECONDS:-180}
mirror_list=${APT_INSTALL_MIRROR_LIST:-/etc/apt/apt-mirrors.txt}

# The package lists and the packages, both under the one time limit. timeout ends the whole group it started, apt-get
# included, and exits with 124 when the time was up.
fetch() {
  sudo timeout -k 10 "$limit" sh -c 'apt-get update && apt-get install -y --download-only "$@"' apt-install "$@"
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
  if [ "$status" -eq 124 ]; then
    echo "apt-install: attempt 1 was stopped after ${limit} s"
  else
    echo "apt-install: attempt 1 failed with exit code $status"
  fi
  show_mirror_list "as it was"
  slow=$(first_mirror)
  if [ -n "$slow" ] && [ "$(mirror_count)" -gt 1 ]; then
    leave_out "$slow"
    echo "apt-install: attempt 2 of 2, without the mirror $slow"
    show_mirror_list "for attempt 2"
  else
    echo "apt-install: attempt 2 of 2, with the same mirrors: there is no other one to turn to"
  fi
  status=0
  fetch "$@" || status=$?
  if [ "$status" -ne 0 ]; then
    if [ "$status" -eq 124 ]; then
      echo "apt-install: attempt 2 was stopped after ${limit} s too" >&2
    else
      echo "apt-install: attempt 2 failed too, with exit code $status" >&2
    fi
    echo "apt-install: the packages could not be fetched. Start the job again: a new runner usually gets another mirror." >&2
    exit 1
  fi
fi

sudo apt-get install -y "$@"
