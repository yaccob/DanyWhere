#!/usr/bin/env bash
# The job summary of the update try-out (.github/workflows/update-try.yml): the time of each step that a step noted in
# <times>, then the table each kind's run wrote (scripts/update-try-run.ts, summary.md under <results>).
#
#   update-try-summary.sh <system> <times> <results>
set -uo pipefail

system="$1"
times="$2"
results="$3"

echo "## Update try-out: $system"
echo
echo "| Step | Time |"
echo "|---|---|"
if [ -f "$times" ]; then cat "$times"; else echo "| (no step finished) | |"; fi
echo
found=0
for file in "$results"/*/summary.md; do
  [ -f "$file" ] || continue
  cat "$file"
  echo
  found=1
done
if [ "$found" -eq 0 ]; then
  echo "No kind finished its run; the logs say why."
fi
# A run that didn't end (its step ran out of time, its process was ended): where it stood, from the lines it noted as
# it went (scripts/update-try-run.ts, progress.log).
for file in "$results"/*/progress.log; do
  [ -f "$file" ] || continue
  [ -f "$(dirname "$file")/summary.md" ] && continue
  echo "### $(basename "$(dirname "$file")"): no end; the last lines it noted"
  echo
  echo '```'
  tail -n 15 "$file"
  echo '```'
  echo
done
# A run that reached its own time limit (--within): the head of what it kept then (at-deadline.txt).
for file in "$results"/*/at-deadline.txt; do
  [ -f "$file" ] || continue
  echo "### $(basename "$(dirname "$file")"): its time limit; the head of at-deadline.txt"
  echo
  echo '```'
  head -n 12 "$file"
  echo '```'
  echo
done
# The runner's state while the MSI installed (scripts/ci/update-try-watch.sh).
if [ -f "$results/windows-watch.log" ]; then
  echo "### The runner while the MSI's step ran, its last lines"
  echo
  echo '```'
  tail -n 6 "$results/windows-watch.log"
  echo '```'
fi
