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
