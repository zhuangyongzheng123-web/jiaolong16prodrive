#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
runner=(sudo)
case ${1:-} in
    '') ;;
    --polkit) runner=(pkexec --disable-internal-agent) ;;
    *) exit 2 ;;
esac
"${runner[@]}" /usr/bin/bash -s -- "$PWD/driver" <<'ROOT'
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
module=jiaolong_ro
version=0.13
source_dir=/usr/src/$module-$version
files=(Makefile dkms.conf jiaolong_ro.c decode.h COPYING)
exec 9>/run/lock/jiaolong-dkms.lock
flock 9
current=$(uname -r)
test -r "/lib/modules/$current/build/Makefile"
stage=$(mktemp -d /usr/src/.jiaolong-dkms.XXXXXX)
trap 'rm -rf -- "$stage"' EXIT
for file in "${files[@]}"; do
    install -m 0644 -- "$1/$file" "$stage/$file"
done
if [[ -e $source_dir ]]; then
    for file in "${files[@]}"; do
        cmp -- "$stage/$file" "$source_dir/$file"
    done
else
    chmod 0755 "$stage"
    mv -T -- "$stage" "$source_dir"
fi
if [[ -z $(dkms status -m "$module" -v "$version") ]]; then
    dkms add -m "$module" -v "$version"
fi
for build in /lib/modules/*/build; do
    [[ -r $build/Makefile ]] || continue
    release=${build%/build}
    release=${release##*/}
    dkms autoinstall -m "$module" -v "$version" -k "$release"
    path=$(modinfo -k "$release" -F filename "$module")
    if [[ $path == */extra/jiaolong_ro.ko && $release == "$current" ]]; then
        [[ $(modinfo -F version "$path") == "$version" ]]
        [[ $(modinfo -F srcversion "$path") == $(cat /sys/module/jiaolong_ro/srcversion) ]]
        dkms install -m "$module" -v "$version" -k "$release" --force
        path=$(modinfo -k "$release" -F filename "$module")
    fi
    [[ $path == */updates/dkms/jiaolong_ro.ko* ]]
    [[ $(modinfo -F vermagic "$path") == "$release "* ]]
    [[ $(modinfo -F version "$path") == "$version" ]]
    printf '%s → %s
' "$release" "$path"
done
dkms status -m "$module" -v "$version"
ROOT
