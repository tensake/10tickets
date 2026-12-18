#!/usr/bin/env bash
# Smoke-test an image with the same restrictions as Compose and disposable data.
set -euo pipefail
image=${1:?Pass a local container image}
version=${2:?Pass the expected app version}

container=$(docker run --detach --read-only --cap-drop ALL \
    --security-opt no-new-privileges --publish 127.0.0.1::7310 \
    --env TEN_ORIGIN=http://127.0.0.1:7310 --volume /data "$image")
trap 'docker rm --force --volumes "$container" >/dev/null' EXIT
address=$(docker port "$container" 7310/tcp)
get() {
    curl --fail --silent --show-error --max-time 2 \
        --header 'Host: 127.0.0.1:7310' "http://$address$1"
}
for attempt in {1..30}; do
    if health=$(get /health 2>/dev/null); then break; fi
    sleep 1
done
if [[ -z "$health" ]]; then
    docker logs "$container" >&2
    exit 1
fi
jq --exit-status --arg version "$version" '.ok == true and .version == $version' <<< "$health"
docker exec "$container" sh -ec 'test "$(id -u)" -eq 10001 && test -s /data/setup.key'
get /snow.js | python3 -c 'import sys; assert "window.tenSnow" in sys.stdin.read()'
get /tickets_bg.wasm | python3 -c 'import sys; assert sys.stdin.buffer.read().startswith(b"\0asm")'
