#!/usr/bin/env bash
set -u

export FORGE_PORT="${FORGE_PORT:-8080}"
export FORGE_ENV="${FORGE_ENV:-development}"
export FORGE_DATABASE_URL="${FORGE_DATABASE_URL:-sqlite://forge.db?mode=rwc}"
export FORGE_DEV_API_TOKEN="${FORGE_DEV_API_TOKEN:-forge-dev-local}"
export FORGE_API_URL="${FORGE_API_URL:-http://localhost:${FORGE_PORT}}"
export FORGE_API_TOKEN="${FORGE_API_TOKEN:-${FORGE_DEV_API_TOKEN}}"

cargo run -p forge-server &
server_pid=$!

cleanup() {
  kill "$server_pid" 2>/dev/null || true
  wait "$server_pid" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

echo "Waiting for Forge API at http://127.0.0.1:${FORGE_PORT}/health..."
ready=0
for _ in {1..120}; do
  if curl --fail --silent --max-time 1 "http://127.0.0.1:${FORGE_PORT}/health" >/dev/null; then
    if ! auth_response=$(curl --silent --show-error --max-time 1 \
      -H "authorization: Bearer ${FORGE_API_TOKEN}" \
      --write-out $'\n%{http_code}' \
      "http://127.0.0.1:${FORGE_PORT}/api/v1/auth/whoami"); then
      echo "Could not verify dashboard credentials with the Forge API." >&2
      exit 1
    fi
    auth_status="${auth_response##*$'\n'}"
    auth_body="${auth_response%$'\n'*}"
    if [[ "$auth_status" == "200" ]]; then
      ready=1
      break
    elif [[ "$auth_status" == "401" ]]; then
      echo "Forge API rejected FORGE_API_TOKEN. Set it to the development token configured for the server." >&2
      exit 1
    else
      echo "Forge API credential check returned HTTP ${auth_status}: ${auth_body}" >&2
      exit 1
    fi
  fi
  if ! kill -0 "$server_pid" 2>/dev/null; then
    wait "$server_pid"
    status=$?
    echo "Forge API exited before becoming healthy. See the server error above." >&2
    exit "$status"
  fi
  sleep 1
done

if [[ "$ready" -ne 1 ]]; then
  echo "Forge API did not become healthy within 120 seconds; dashboard was not started." >&2
  exit 1
fi

pnpm --filter @forge/web dev
status=$?
exit "$status"
