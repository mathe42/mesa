#!/usr/bin/env bash
# A/B comparison of two states in one session (ADR 0017), in Git Bash on
# Windows or on Linux, without PostgreSQL:
#
#   benches/ab.sh <alter-commit> <ergebnisverzeichnis>
#
# The new side is the committed state (HEAD, clean working tree). The old
# side is <alter-commit>, unpacked under target/ab/old with the benches/ of
# HEAD, built without the feature `spin`; so both sides run the same
# harness. Each side prepares the same data set with its own code, because
# the storage format may differ (ADR 0020). RUNS times, alternating which
# side goes first: criterion (mesa_socket, mesa_inproc, sqlite), bench-load
# (the new side also with mesa_socket_nospin) and the write series of
# bench-stages (WRITE_CALLS transactions each, on a fresh copy). At the end
# bench-compare writes compare.md.
#
# The numbers are comparisons between the two states in the same session,
# on the machine as it is (load and power plan in env.txt), not the
# measurement of the 25x goal.
#
# OLD_SPIN=1: the old state has the spin of O1 (ADR 0017); it is built
# with the feature `spin` and measured with mesa_socket_nospin too.
# The new side also measures mesa_shm and mesa_shm_nospin (ADR 0022). An
# old state without shared memory needs OLD_FEATURES without `shm`, e.g.
# OLD_FEATURES="--no-default-features --features spin,slot".
#
# Environment: RUNS (3), SIZE (full), OLD_SPIN, BENCH_ARGS (criterion, default
# "--warm-up-time 2 --measurement-time 4"), LOAD_ARGS (bench-load, default
# "--warmup 3 --secs 6"), WRITE_CALLS (2000).
set -euo pipefail

OLD="${1:?Aufruf: benches/ab.sh <alter-commit> <ergebnisverzeichnis>}"
OUT="${2:?Aufruf: benches/ab.sh <alter-commit> <ergebnisverzeichnis>}"
RUNS="${RUNS:-3}"
SIZE="${SIZE:-full}"
BENCH_ARGS="${BENCH_ARGS:---warm-up-time 2 --measurement-time 4}"
LOAD_ARGS="${LOAD_ARGS:---warmup 3 --secs 6}"
WRITE_CALLS="${WRITE_CALLS:-2000}"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
EXE=""
WINDOWS=0
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) EXE=".exe"; WINDOWS=1 ;;
esac
cd "$ROOT"
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
  echo "ab.sh: der Arbeitsbaum ist nicht sauber; gemessen wird nur Eingechecktes" >&2
  exit 1
fi
mkdir -p "$OUT"
OUT="$(cd "$OUT" && { pwd -W 2> /dev/null || pwd; })"
NEW_COMMIT="$(git rev-parse HEAD)"
OLD_COMMIT="$(git rev-parse "$OLD")"
OLD_ROOT="$ROOT/target/ab/old"

echo "== Alter Stand $OLD_COMMIT nach $OLD_ROOT"
rm -rf "$OLD_ROOT"
mkdir -p "$OLD_ROOT"
git archive "$OLD_COMMIT" | tar -x -C "$OLD_ROOT"
# OLD_HARNESS=old: the old side keeps its own benches/, for a change of
# the harness's API (ADR 0021: the trait Exchange). The default measures
# both sides with the harness of HEAD.
if [ "${OLD_HARNESS:-new}" = new ]; then
  rm -rf "$OLD_ROOT/benches"
  git archive HEAD benches | tar -x -C "$OLD_ROOT"
  # A state before O4 has no crates/mesa-shm: the harness of HEAD then
  # loses its optional dependency on it, and the feature `shm` stays off
  # (ADR 0022).
  if [ ! -d "$OLD_ROOT/crates/mesa-shm" ]; then
    sed -i -e '/^mesa-shm = /d' -e 's/^shm = \["dep:mesa-shm"\]/shm = []/' \
      "$OLD_ROOT/benches/Cargo.toml"
  fi
fi

build() { # <root> <features of benches>
  (cd "$1" && cargo build --release -q -p mesa-cli \
    && "./target/release/mesa$EXE" build examples/todo --release \
    && cd benches && cargo build --release -q --bins --benches $2)
}
echo "== Bauen: alt"
# OLD_FEATURES overrides both, e.g. "--no-default-features --features spin"
# for a state with the spin of O1 but before the read slot (ADR 0019).
if [ -z "${OLD_FEATURES+x}" ]; then
  OLD_FEATURES="--no-default-features"
  if [ "${OLD_SPIN:-}" = 1 ]; then OLD_FEATURES=""; fi
fi
OLD_HAS_SPIN=0
case " $OLD_FEATURES " in *spin*) OLD_HAS_SPIN=1 ;; esac
if [ -z "$OLD_FEATURES" ]; then OLD_HAS_SPIN=1; fi
build "$OLD_ROOT" "$OLD_FEATURES"
echo "== Bauen: neu"
build "$ROOT" ""

echo "== Daten"
# Each side prepares its own copy with its own code: the storage format
# may differ between the states (ADR 0020). The content is the same.
"$ROOT/target/release/bench-prepare$EXE" --size "$SIZE"
DATA_B="$ROOT/target/bench/$SIZE"
DATA_A="$ROOT/target/bench/ab-old-$SIZE"
"$OLD_ROOT/target/release/bench-prepare$EXE" --size "$SIZE" --dir "$DATA_A"
if [ "$WINDOWS" = 1 ]; then
  DATA_A="$(cd "$DATA_A" && pwd -W)"
  DATA_B="$(cd "$DATA_B" && pwd -W)"
fi

# The state of the machine: power plan, mains power, load and clock.
machine() {
  echo "Zeit (UTC): $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  if [ "$WINDOWS" = 1 ]; then
    powershell.exe -NoProfile -Command \
      "\$l = 1..5 | ForEach-Object { (Get-CimInstance Win32_Processor).LoadPercentage; Start-Sleep -Milliseconds 800 }; \
       'Grundlast (CPU-Auslastung, 5 Proben): ' + ((\$l | ForEach-Object { [string]\$_ + ' %' }) -join ', '); \
       \$p = Get-CimInstance Win32_PerfFormattedData_Counters_ProcessorInformation -Filter \"Name='_Total'\"; \
       'Takt: ' + \$p.PercentProcessorPerformance + ' % des Nenntakts'; \
       'Energieschema: ' + (powercfg /getactivescheme); \
       \$b = Get-CimInstance Win32_Battery; \
       'Akku: ' + \$b.EstimatedChargeRemaining + ' %, BatteryStatus ' + \$b.BatteryStatus + ' (2 = am Netz)'; \
       \$a = Get-Process | Select-Object Id, Name, CPU; Start-Sleep -Seconds 3; \
       \$z = Get-Process | Select-Object Id, Name, CPU; \
       'Prozesse mit der meisten CPU-Zeit in 3 s: ' + ((\$z | ForEach-Object { \$i = \$_.Id; \$o = (\$a | Where-Object Id -eq \$i).CPU; \
         [pscustomobject]@{ Name = \$_.Name; D = \$_.CPU - \$o } } | Where-Object D -gt 0 | Sort-Object D -Descending | \
         Select-Object -First 5 | ForEach-Object { \$_.Name + ' ' + [math]::Round(\$_.D, 2) + ' s' }) -join ', ')" \
      | tr -d '\r'
  else
    echo "Grundlast (loadavg): $(cat /proc/loadavg)"
    if [ -r /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor ]; then
      echo "Governor: $(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor)"
    fi
  fi
}

{
  echo "A/B-Vergleich (ADR 0017): nur Vergleichswerte, keine Aussage zum 25x-Ziel"
  if [ "$OLD_HAS_SPIN" = 1 ]; then
    echo "Alt: $OLD_COMMIT (benches/ von neu, Features: ${OLD_FEATURES:-Standard})"
  else
    echo "Alt: $OLD_COMMIT (benches/ von neu, Features: $OLD_FEATURES)"
  fi
  echo "Neu: $NEW_COMMIT"
  echo "Messgeschirr des alten Stands: ${OLD_HARNESS:-new}"
  echo "Läufe: $RUNS, abwechselnd; criterion: $BENCH_ARGS; bench-load: $LOAD_ARGS"
  echo "System: $(uname -a)"
  if [ "$WINDOWS" = 1 ]; then
    powershell.exe -NoProfile -Command \
      "\$c = Get-CimInstance Win32_Processor; \$o = Get-CimInstance Win32_OperatingSystem; \
       'CPU: ' + \$c.Name + ' (' + \$c.NumberOfCores + ' Kerne, ' + \$c.NumberOfLogicalProcessors + ' Threads)'; \
       'OS: ' + \$o.Caption + ' ' + \$o.Version; \
       'RAM: ' + [math]::Round(\$o.TotalVisibleMemorySize / 1MB, 1) + ' GiB'" | tr -d '\r'
  else
    echo "CPU: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2- | sed 's/^ //') ($(nproc) logische CPUs)"
  fi
  rustc -V
  echo "== Vor dem ersten Lauf"
  machine
} > "$OUT/env.txt"
cat "$OUT/env.txt"

measure() { # <side: a|b> <root> <run>
  local side="$1" root="$2" i="$3" systems="mesa_socket,mesa_inproc,sqlite"
  if [ "$side" = b ] || [ "$OLD_HAS_SPIN" = 1 ]; then
    systems="mesa_socket,mesa_socket_nospin,mesa_inproc,sqlite"
  fi
  if [ "$side" = b ]; then
    systems="mesa_socket,mesa_socket_nospin,mesa_shm,mesa_shm_nospin,mesa_shm_200,mesa_inproc,sqlite"
  fi
  local R="$OUT/$side/run$i" DATA="$DATA_B"
  if [ "$side" = a ]; then DATA="$DATA_A"; fi
  mkdir -p "$R"
  echo "== Lauf $i, Seite $side: criterion"
  rm -rf "$root/target/criterion"
  # shellcheck disable=SC2086
  (cd "$root/benches" && MESA_BENCH_SIZE="$SIZE" MESA_BENCH_DIR="$DATA" MESA_BENCH_PG="" \
    cargo bench -q --bench read $([ "$side" = a ] && echo "$OLD_FEATURES") -- $BENCH_ARGS) \
    2>&1 | tee "$R/criterion.txt"
  (cd "$root/target/criterion" && find . -path '*/new/estimates.json' | while read -r f; do
    mkdir -p "$R/criterion/$(dirname "$f")"
    cp "$f" "$R/criterion/$f"
  done)
  echo "== Lauf $i, Seite $side: bench-load"
  # shellcheck disable=SC2086
  "$root/target/release/bench-load$EXE" --size "$SIZE" --dir "$DATA" --systems "$systems" $LOAD_ARGS \
    | tee "$R/load.tsv"
  echo "== Lauf $i, Seite $side: Schreiben (bench-stages)"
  "$root/target/release/bench-stages$EXE" --size "$SIZE" --dir "$DATA" --calls "$WRITE_CALLS" \
    --series schreiben_add_todo,schreiben_set_done,schreiben_rename_todo,schreiben_delete_todo \
    | tee "$R/write.tsv"
}

for i in $(seq 1 "$RUNS"); do
  { echo "== Vor Lauf $i"; machine; } | tee -a "$OUT/env.txt"
  if [ $((i % 2)) = 1 ]; then
    measure a "$OLD_ROOT" "$i"; measure b "$ROOT" "$i"
  else
    measure b "$ROOT" "$i"; measure a "$OLD_ROOT" "$i"
  fi
done
{ echo "== Nach dem letzten Lauf"; machine; } | tee -a "$OUT/env.txt"

"$ROOT/target/release/bench-compare$EXE" --dir "$OUT" | tee "$OUT/compare.md"
echo "== fertig: $OUT"
