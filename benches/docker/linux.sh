#!/usr/bin/env bash
# The measurement under Linux (ADR 0016), started from the repository root
# on the host (Git Bash on Windows, or any shell with Docker):
#
#   benches/docker/linux.sh [name]
#
# Builds the image, starts PostgreSQL in a container with the volume
# `mesa-bench`, measures the committed state (HEAD) and copies the results
# to benches/results/<name> (default: <datum>-linux). The container is
# removed at the end; the volume keeps the build and the data for the next
# run (`docker volume rm mesa-bench` removes it). SIZE, RUNS, BENCH_ARGS,
# LOAD_ARGS, WRITE, WRITE_ARGS, PGB_WARMUP, PGB_SECS and PGB_CLIENTS are
# passed on to run.sh; with WRITE=1 (default) it also measures the writes
# of the Schreibhypothese against PostgreSQL (ADR 0023). MEMORY limits the
# container (e.g. 4g; default: no limit), CARGO_BUILD_JOBS its builds.
set -euo pipefail
export MSYS_NO_PATHCONV=1
NAME="${1:-$(date +%F)-linux}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HOST_ROOT="$ROOT"
if pwd -W > /dev/null 2>&1; then HOST_ROOT="$(cd "$ROOT" && pwd -W)"; fi
IMAGE=mesa-bench:s6
CONTAINER=mesa-bench

docker build -t "$IMAGE" "$HOST_ROOT/benches/docker"
docker volume create mesa-bench > /dev/null
docker rm -f -v "$CONTAINER" > /dev/null 2>&1 || true
memory=()
if [ -n "${MEMORY:-}" ]; then memory=(--memory "$MEMORY" --memory-swap "$MEMORY"); fi
docker run -d --name "$CONTAINER" --shm-size=1g "${memory[@]}" \
  -e POSTGRES_HOST_AUTH_METHOD=trust \
  -v "$HOST_ROOT:/repo:ro" -v mesa-bench:/work "$IMAGE" > /dev/null
trap 'docker rm -f -v "$CONTAINER" > /dev/null 2>&1 || true' EXIT

docker exec -e SIZE -e RUNS -e BENCH_ARGS -e LOAD_ARGS -e WRITE -e WRITE_ARGS -e CARGO_BUILD_JOBS \
  -e PGB_WARMUP -e PGB_SECS -e PGB_CLIENTS \
  "$CONTAINER" bash /repo/benches/docker/measure.sh "$NAME"
{
  echo "Image: $IMAGE $(docker image inspect --format '{{.Id}}' "$IMAGE")"
  echo "Basis: postgres:19-trixie@$(docker buildx imagetools inspect postgres:19-trixie --format '{{.Manifest.Digest}}')"
  echo "Docker: $(docker version --format 'Server {{.Server.Version}}, Kernel {{.Server.KernelVersion}}')"
  docker info --format 'VM: {{.NCPU}} CPUs, {{.MemTotal}} Bytes RAM, {{.OperatingSystem}}'
  # The host under the VM (Windows): power plan and mains power.
  if command -v powershell.exe > /dev/null; then
    powershell.exe -NoProfile -Command \
      "\$c = Get-CimInstance Win32_Processor; \$o = Get-CimInstance Win32_OperatingSystem; \
       'Host-CPU: ' + \$c.Name + ' (' + \$c.NumberOfCores + ' Kerne, ' + \$c.NumberOfLogicalProcessors + ' Threads)'; \
       'Host-OS: ' + \$o.Caption + ' ' + \$o.Version; \
       'Host-Energieschema: ' + (powercfg /getactivescheme); \
       \$b = Get-CimInstance Win32_Battery; \
       'Host-Akku: ' + \$b.EstimatedChargeRemaining + ' %, BatteryStatus ' + \$b.BatteryStatus + ' (2 = am Netz)'" | tr -d '\r'
  fi
} > "/tmp/mesa-bench-docker.txt"
mkdir -p "$ROOT/benches/results"
rm -rf "$ROOT/benches/results/$NAME"
docker cp "$CONTAINER:/work/results/$NAME" "$HOST_ROOT/benches/results/$NAME"
cat /tmp/mesa-bench-docker.txt >> "$ROOT/benches/results/$NAME/env.txt"
rm -f /tmp/mesa-bench-docker.txt
echo "Ergebnisse: benches/results/$NAME"
