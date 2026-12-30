#!/usr/bin/env bash
# Linux host, matching Docker architecture. Run from any directory.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
compiler=${KUMIR_COMPILER:-"$root/target/release/kumir3-compiler"}
image=${KUMIR_IMAGE:-kumir-progress:local}
work=$(mktemp -d)
container=
cleanup() {
    if [[ -n "$container" ]]; then docker rm -fv "$container" >/dev/null; fi
    rm -rf -- "$work"
}
trap cleanup EXIT
if [[ -z "${KUMIR_COMPILER:-}" || ! -x "$compiler" ]]; then
    if [[ -n "${KUMIR_COMPILER:-}" ]]; then echo "Нет компилятора $compiler" >&2; exit 1; fi
    (cd "$root" && cargo build --release --locked -p kumir3-compiler)
fi
"$compiler" "$here/api.kum" -o "$work/api"
cp "$here/index.html" "$work/"
docker build -t "$image" -f "$here/Dockerfile" "$work"
if [[ ${1:-} == --test ]]; then
    container=$(docker run -d --read-only --cap-drop=ALL --security-opt=no-new-privileges \
        -v /data -p 127.0.0.1::8080 "$image")
    for phase in write verify; do
        port=$(docker port "$container" 8080/tcp | head -n1)
        python3 "$here/test_container.py" "${port##*:}" "$phase" || {
            docker logs "$container"
            exit 1
        }
        if [[ $phase == write ]]; then docker restart -t 2 "$container" >/dev/null; fi
    done
fi
