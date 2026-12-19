#!/usr/bin/env bash
# Instructions per call of the in-process series of bench-stages, counted
# by Valgrind (cachegrind without cache simulation), on Linux (ADR 0017).
# Instruction counts do not depend on the load of the machine, so CI can
# compare them with the baseline in benches/baseline/instructions.tsv.
#
#   benches/instructions.sh <prepared tiny data set> [check]
#
# Each series runs twice, with CALLS and 2*CALLS calls (CALLS a multiple
# of 10, default 200); the difference, divided by the extra calls
# (including the warm-up of a tenth), is the cost of one call without the
# start of the program. Prints `series instructions_per_call`.
#
# With `check`, a series that needs more than 3 % over its baseline fails
# the run. A series without a baseline value is only reported. The
# baseline changes only in commits of its own, with a reason and the
# approval of the user (ADR 0017, E9).
set -euo pipefail
DIR="${1:?Aufruf: benches/instructions.sh <datenverzeichnis> [check]}"
MODE="${2:-}"
CALLS="${CALLS:-200}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/target/release/bench-stages"
BASELINE="$ROOT/benches/baseline/instructions.tsv"
SERIES="direkt_get_todo direkt_open_todos_klein direkt_open_todos_gross leer_im_prozess \
im_prozess_get_todo im_prozess_open_todos_klein im_prozess_open_todos_gross \
server_get_todo server_open_todos_klein server_open_todos_gross \
verbindung_get_todo verbindung_open_todos_klein verbindung_open_todos_gross \
kanal_leer kanal_get_todo \
schreiben_add_todo schreiben_set_done schreiben_rename_todo schreiben_delete_todo"
TOLERANCE="1.03"
# glibc's malloc for the counted runs only. Its default makes the counts
# depend on the layout of the heap, and that depends on things outside the
# measured code: the length of the paths (checkout directory, `--dir`) and
# every allocation before the measurement. `direkt_open_todos_gross`
# (500 rows, a string each) then jumps by about 12 %: where the result
# vector cannot grow in place, every call copies it and consolidates the
# fastbins (malloc_consolidate). O4 moved the layout in CI into that case
# (553 479 instead of 492 867); in a container with other paths the same
# binary counted 492 983. With a large top pad the heap starts big enough
# that the vector always grows in place: the counts of old and new state,
# in four different layouts, all lie within 0.05 % of 492 900.
# Not the CPU: under Valgrind glibc sees the CPUID of Valgrind's own
# model CPU, the same on every host, and so picks the same memcpy and the
# same cache thresholds everywhere.
TUNABLES="glibc.malloc.top_pad=67108864"

count() { # <series> <calls> -> instructions of the whole run
  GLIBC_TUNABLES="$TUNABLES" valgrind --tool=cachegrind --cache-sim=no --cachegrind-out-file=/dev/null \
    "$BIN" --size tiny --dir "$DIR" --series "$1" --calls "$2" 2>&1 > /dev/null \
    | sed -n 's/.*I *refs: *\([0-9,]*\).*/\1/p' | tr -d ,
}

failed=0
report=""
table=""
printf 'series\tinstructions_per_call\tbaseline\n'
for s in $SERIES; do
  one="$(count "$s" "$CALLS")"
  two="$(count "$s" $((2 * CALLS)))"
  per=$(( (two - one) / (CALLS + CALLS / 10) ))
  base="$(awk -F'\t' -v s="$s" '$1 == s { print $2 }' "$BASELINE" 2> /dev/null || true)"
  printf '%s\t%s\t%s\n' "$s" "$per" "${base:-–}"
  report="${report}${s} ${per} (Grundlinie ${base:--})%0A"
  table="${table}| ${s} | ${per} | ${base:--} |"$'\n'
  if [ "$MODE" = check ] && [ -n "$base" ]; then
    if awk -v p="$per" -v b="$base" -v t="$TOLERANCE" 'BEGIN { exit !(p > b * t) }'; then
      echo "instructions.sh: $s braucht $per Befehle je Aufruf, Grundlinie $base (mehr als 3 % darüber)" >&2
      failed=1
    fi
  fi
done
# In GitHub Actions also as one annotation, readable via the API without
# access to the job log, so the baseline can be taken from it. One for all
# series: GitHub shows at most ten annotations of a kind per step
# (ADR 0021). And as a table in the summary of the run.
if [ -n "${GITHUB_ACTIONS:-}" ]; then
  # The machine and the C library the counts come from, and the tunables
  # of glibc they were counted with: a jump of the counts can then be told
  # apart from a change of the runner.
  cpu="$(sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo 2> /dev/null | head -1)"
  vg="$(valgrind --version 2> /dev/null)"
  libc="$(ldd --version 2> /dev/null | head -1)"
  echo "::notice title=instructions-umgebung::CPU ${cpu:-unbekannt}; ${vg:-valgrind ?}; ${libc:-glibc ?}; GLIBC_TUNABLES=${TUNABLES}"
  echo "::notice title=instructions::${report}"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    {
      echo "| Reihe | Befehle je Aufruf | Grundlinie |"
      echo "| --- | ---: | ---: |"
      printf '%s' "$table"
    } >> "$GITHUB_STEP_SUMMARY"
  fi
fi
exit "$failed"
