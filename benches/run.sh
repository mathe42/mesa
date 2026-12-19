#!/usr/bin/env bash
# The measurement of S6 (ADR 0016), on Linux (in the container, see
# docker/linux.sh) and in Git Bash on Windows.
#
#   benches/run.sh <ergebnisverzeichnis>
#
# Environment:
#   SIZE        full (default) or tiny
#   RUNS        number of full runs (default 3)
#   PG          conninfo of PostgreSQL; empty: without PostgreSQL and pgbench
#   BENCH_ARGS  extra arguments for criterion (trial runs: shorter times)
#   LOAD_ARGS   extra arguments for bench-load
#   WRITE       1 (default): also bench-load --write (Schreibhypothese, ADR
#               0023), once as built and once with --group-max 1 (each
#               transaction its own commit, as before O7); 0: without
#   WRITE_ARGS  extra arguments for both bench-load --write runs
#   PGB_WARMUP  seconds of pgbench warm-up (default 5), PGB_SECS (default 10)
#   PGB_CLIENTS clients for pgbench (default "1 4 8")
#
# Builds Mesa and the release server, prepares the data set, checks that
# all systems return the same rows, records the environment, then runs
# criterion, bench-load, bench-load --write and pgbench RUNS times and
# writes summary.md.
set -euo pipefail

OUT="${1:?Aufruf: benches/run.sh <ergebnisverzeichnis>}"
SIZE="${SIZE:-full}"
RUNS="${RUNS:-3}"
PG="${PG:-}"
BENCH_ARGS="${BENCH_ARGS:-}"
LOAD_ARGS="${LOAD_ARGS:-}"
WRITE="${WRITE:-1}"
WRITE_ARGS="${WRITE_ARGS:-}"
PGB_WARMUP="${PGB_WARMUP:-5}"
PGB_SECS="${PGB_SECS:-10}"
PGB_CLIENTS="${PGB_CLIENTS:-1 4 8}"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
EXE=""
WINDOWS=0
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) EXE=".exe"; WINDOWS=1 ;;
esac
mkdir -p "$OUT"
# On Windows the form C:/..., so the comma-separated lists for
# bench-summary reach it unchanged (Git Bash converts only single paths).
OUT="$(cd "$OUT" && { pwd -W 2> /dev/null || pwd; })"
cd "$ROOT"
BIN="$ROOT/target/release"
pgopt=()
if [ -n "$PG" ]; then pgopt=(--pg "$PG"); fi

echo "== Bauen"
cargo build --release -q -p mesa-cli
"$BIN/mesa$EXE" build examples/todo --release
(cd benches && cargo build --release -q --bins --benches)

echo "== Daten und Gleichheitsprüfung"
"$BIN/bench-prepare$EXE" --size "$SIZE" "${pgopt[@]}"
"$BIN/bench-check$EXE" --size "$SIZE" "${pgopt[@]}" | tee "$OUT/check.txt"

echo "== Umgebung"
{
  echo "Zeit (UTC): $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "Commit: $(git rev-parse HEAD)"
  if [ -n "$(git status --porcelain)" ]; then
    echo "Arbeitsbaum: NICHT sauber"
    git status --porcelain
  else
    echo "Arbeitsbaum: sauber"
  fi
  echo "System: $(uname -a)"
  if [ "$WINDOWS" = 1 ]; then
    powershell.exe -NoProfile -Command \
      "\$c = Get-CimInstance Win32_Processor; \$o = Get-CimInstance Win32_OperatingSystem; \
       'CPU: ' + \$c.Name + ' (' + \$c.NumberOfCores + ' Kerne, ' + \$c.NumberOfLogicalProcessors + ' Threads)'; \
       'OS: ' + \$o.Caption + ' ' + \$o.Version; \
       'RAM: ' + [math]::Round(\$o.TotalVisibleMemorySize / 1MB, 1) + ' GiB'; \
       'Energieschema: ' + (powercfg /getactivescheme); \
       \$b = Get-CimInstance Win32_Battery; \
       'Akku: ' + \$b.EstimatedChargeRemaining + ' %, BatteryStatus ' + \$b.BatteryStatus + ' (2 = am Netz)'" | tr -d '\r'
  else
    echo "CPU: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2- | sed 's/^ //') ($(nproc) logische CPUs)"
    echo "RAM: $(awk '/MemTotal/ {printf "%.1f GiB", $2 / 1048576}' /proc/meminfo)"
    if [ -f /etc/os-release ]; then echo "OS: $(. /etc/os-release && echo "$PRETTY_NAME")"; fi
  fi
  rustc -Vv
  echo "Crates (Cargo.lock):"
  for c in heed lmdb-master-sys rusqlite libsqlite3-sys postgres tokio-postgres criterion; do
    for lock in Cargo.lock benches/Cargo.lock; do
      v="$(grep -A1 "^name = \"$c\"$" "$lock" | sed -n 's/^version = "\(.*\)"/\1/p' | head -1 || true)"
      if [ -n "$v" ]; then echo "  $c $v"; break; fi
    done
  done
  if [ -n "$PG" ]; then
    echo "PostgreSQL-Einstellungen:"
    for s in server_version fsync synchronous_commit shared_buffers effective_cache_size work_mem jit plan_cache_mode max_connections; do
      echo "  $s = $(psql "$PG" -Atc "SHOW $s")"
    done
    pgbench --version
  fi
} > "$OUT/env.txt"
cat "$OUT/env.txt"

# pgbench: one line in the format of bench-load (without percentiles).
pgbench_case() {
  local case="$1" table="$2" clients="$3" nkeys out
  nkeys="$(psql "$PG" -Atc "SELECT count(*) FROM bench_keys_$table")"
  local script="$ROOT/benches/pgbench/$case.sql"
  pgbench -n -M prepared -c "$clients" -j "$clients" -T "$PGB_WARMUP" -D nkeys="$nkeys" \
    -f "$script" "$PG" > /dev/null
  out="$(pgbench -n -M prepared -c "$clients" -j "$clients" -T "$PGB_SECS" -D nkeys="$nkeys" \
    -f "$script" "$PG")"
  echo "$out" >&2
  local calls tps
  calls="$(echo "$out" | sed -n 's/^number of transactions actually processed: \([0-9]*\).*/\1/p')"
  tps="$(echo "$out" | sed -n 's/^tps = \([0-9.]*\).*/\1/p')"
  printf 'pgbench\t%s\t%s\t%s\t%s\t%s\t\t\n' "$case" "$clients" "$calls" "$PGB_SECS" "$tps"
}

crit=()
loads=()
writes=()
for i in $(seq 1 "$RUNS"); do
  R="$OUT/run$i"
  mkdir -p "$R"
  echo "== Lauf $i von $RUNS: criterion"
  rm -rf "$ROOT/target/criterion"
  # shellcheck disable=SC2086
  (cd benches && MESA_BENCH_SIZE="$SIZE" MESA_BENCH_PG="$PG" \
    cargo bench -q --bench read -- $BENCH_ARGS) 2>&1 | tee "$R/criterion.txt"
  (cd "$ROOT/target/criterion" && find . -path '*/new/estimates.json' | while read -r f; do
    mkdir -p "$R/criterion/$(dirname "$f")"
    cp "$f" "$R/criterion/$f"
  done)
  crit+=("$R/criterion")

  echo "== Lauf $i von $RUNS: bench-load"
  # shellcheck disable=SC2086
  "$BIN/bench-load$EXE" --size "$SIZE" "${pgopt[@]}" $LOAD_ARGS | tee "$R/load.tsv"
  loads+=("$R/load.tsv")

  if [ "$WRITE" = 1 ]; then
    # On fresh copies of the data; PostgreSQL only with $PG (Unix socket).
    echo "== Lauf $i von $RUNS: bench-load --write"
    # shellcheck disable=SC2086
    "$BIN/bench-load$EXE" --write --size "$SIZE" "${pgopt[@]}" $WRITE_ARGS | tee "$R/write.tsv"
    echo "== Lauf $i von $RUNS: bench-load --write --group-max 1"
    # shellcheck disable=SC2086
    "$BIN/bench-load$EXE" --write --group-max 1 --systems mesa_socket,mesa_inproc \
      --size "$SIZE" $WRITE_ARGS | tee "$R/write-g1.tsv"
    writes+=("$R/write.tsv" "$R/write-g1.tsv")
  fi

  if [ -n "$PG" ]; then
    echo "== Lauf $i von $RUNS: pgbench"
    {
      for c in $PGB_CLIENTS; do pgbench_case get_todo todo "$c"; done
      for c in $PGB_CLIENTS; do pgbench_case open_todos_klein small "$c"; done
      for c in $PGB_CLIENTS; do pgbench_case open_todos_gross large "$c"; done
    } 2> "$R/pgbench.txt" | tee "$R/pgbench.tsv"
    loads+=("$R/pgbench.tsv")
  fi
done

join() { local IFS=,; echo "$*"; }
writeopt=()
if [ "${#writes[@]}" -gt 0 ]; then writeopt=(--write "$(join "${writes[@]}")"); fi
"$BIN/bench-summary$EXE" --criterion "$(join "${crit[@]}")" --load "$(join "${loads[@]}")" \
  "${writeopt[@]}" | tee "$OUT/summary.md"
echo "== fertig: $OUT"
