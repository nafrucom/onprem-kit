#!/usr/bin/env bash
# Installs and updates a real product under real systemd. Needs Docker: tests/e2e/run.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
docker build -q -t onprem-kit-e2e -f tests/e2e/Dockerfile . >/dev/null
# One machine per scenario, side by side.
scenario() {
  local box
  box=$(docker run -d --rm --privileged --cgroupns=private --tmpfs /run --tmpfs /tmp onprem-kit-e2e)
  trap "docker rm -f $box >/dev/null" EXIT
  for _ in $(seq 30); do docker exec "$box" systemctl is-system-running 2>/dev/null | grep -Eq 'running|degraded' && break; sleep 1; done
  docker exec -i "$box" bash -s "$1" < tests/e2e/checks.sh
}
(scenario lifecycle) & a=$!
(scenario interrupted) & b=$!
status=0
wait "$a" || status=1
wait "$b" || status=1
exit "$status"
