#!/usr/bin/env bash
# Inside the container (docker/linux.sh): the committed state of the
# repository mounted at /repo, cloned into the volume /work, then
# benches/run.sh against the PostgreSQL of the container.
#
#   measure.sh <name of the result directory>
set -euo pipefail
NAME="${1:?Aufruf: measure.sh <name>}"
git config --global --add safe.directory '*'
if [ -d /work/mesa/.git ]; then
  git -C /work/mesa fetch -q /repo HEAD
  git -C /work/mesa checkout -q --detach FETCH_HEAD
else
  git clone -q /repo /work/mesa
fi
echo "Commit: $(git -C /work/mesa rev-parse HEAD)"
until pg_isready -q -h /var/run/postgresql; do sleep 1; done
export PG="host=/var/run/postgresql user=postgres dbname=postgres"
rm -rf "/work/results/$NAME"
bash /work/mesa/benches/run.sh "/work/results/$NAME"
