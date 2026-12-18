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
schreiben_add_todo schreiben_set_done schreiben_rename_todo schreiben_delete_todo"
TOLERANCE="1.03"

count() { # <series> <calls> -> instructions of the whole run
  valgrind --tool=cachegrind --cache-sim=no --cachegrind-out-file=/dev/null \
    "$BIN" --size tiny --dir "$DIR" --series "$1" --calls "$2" 2>&1 > /dev/null \
    | sed -n 's/.*I *refs: *\([0-9,]*\).*/\1/p' | tr -d ,
}

failed=0
printf 'series\tinstructions_per_call\tbaseline\n'
for s in $SERIES; do
  one="$(count "$s" "$CALLS")"
  two="$(count "$s" $((2 * CALLS)))"
  per=$(( (two - one) / (CALLS + CALLS / 10) ))
  base="$(awk -F'\t' -v s="$s" '$1 == s { print $2 }' "$BASELINE" 2> /dev/null || true)"
  printf '%s\t%s\t%s\n' "$s" "$per" "${base:-–}"
  # In GitHub Actions also as an annotation: readable via the API without
  # access to the job log, so the baseline can be taken from it.
  if [ -n "${GITHUB_ACTIONS:-}" ]; then
    echo "::notice title=instructions $s::$s $per (Grundlinie ${base:--})"
  fi
  if [ "$MODE" = check ] && [ -n "$base" ]; then
    if awk -v p="$per" -v b="$base" -v t="$TOLERANCE" 'BEGIN { exit !(p > b * t) }'; then
      echo "instructions.sh: $s braucht $per Befehle je Aufruf, Grundlinie $base (mehr als 3 % darüber)" >&2
      failed=1
    fi
  fi
done
exit "$failed"
