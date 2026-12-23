# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# Sourced by dev/release-check and dev/check: one step at a time, each logged and recorded with its result and its
# seconds. The caller sets $run (the folder of this run; logs go to $run/logs/) and $results (its results.tsv).
# shellcheck shell=bash disable=SC2154
say() { printf '%s  %s\n' "$(date +%H:%M:%S)" "$*"; }
record() { # stage name status seconds log [note]
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" "$5" "${6:-}" >> "$results"
  say "$(printf '%-8s %-24s %-7s %5ss' "$1" "$2" "$3" "$4")${6:+  $6}"
}
step() { # stage name command…: runs it, logs it, records pass/fail
  local stage=$1 name=$2; shift 2
  local log="$run/logs/$stage-$name.log" start=$SECONDS
  "$@" > "$log" 2>&1 < /dev/null
  local rc=$?
  record "$stage" "$name" "$([ $rc = 0 ] && echo pass || echo FAIL)" $((SECONDS - start)) "$log" "$([ $rc = 0 ] || echo "exit $rc: $(grep -v '^\s*$' "$log" | tail -1 | cut -c1-140)")"
}
