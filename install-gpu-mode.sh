#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
runner=(sudo)
if [[ ${1:-} == --polkit ]]; then runner=(pkexec --disable-internal-agent); fi
source=$PWD/gpu/jiaolong-gpu-mode
digest=$(sha256sum -- "$source")
"${runner[@]}" /usr/bin/bash -s -- "$source" "${digest%% *}" <<'ROOT'
set -euo pipefail
target=/usr/local/sbin/jiaolong-gpu-mode
stage=$(mktemp -- /usr/local/sbin/.jiaolong-gpu-mode.XXXXXX)
trap 'if [[ -e "$stage" ]]; then unlink -- "$stage"; fi' EXIT
install -m 0755 -- "$1" "$stage"
printf '%s  %s\n' "$2" "$stage" | sha256sum -c --status
"$stage" plan hybrid
mv -T -- "$stage" "$target"
printf '%s\n' "$target"
ROOT
