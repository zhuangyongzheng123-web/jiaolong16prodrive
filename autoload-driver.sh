#!/usr/bin/env bash
# Configure boot-time insertion of the installed module without unloading it.
set -euo pipefail
action=${1:-}
case "$action" in
    enable|disable) ;;
    *) printf '用法：%s enable|disable [--polkit]\n' "$0" >&2; exit 2 ;;
esac
case "${2:-}" in
    '') runner=(sudo) ;;
    --polkit) runner=(pkexec --disable-internal-agent) ;;
    *) exit 2 ;;
esac
[[ $# -le 2 ]]
"${runner[@]}" /usr/bin/bash -s -- "$action" <<'ROOT'
set -euo pipefail
load=/etc/modules-load.d/jiaolong-lab.conf
conf=/etc/modprobe.d/jiaolong-lab.conf
header='# Managed by Jiaolong Lab autoload-driver.sh'
params=(camera_control charge_control fan_test fn_lock_control keyboard_control profile_control rgb_control rgb_effect_control wmi_monitor)
own_file() {
    [[ -f $1 && ! -L $1 && $(stat -c %u -- "$1") == 0 &&
       $(head -n 1 -- "$1") == "$header" ]]
}
if [[ $1 == disable ]]; then
    for path in "$load" "$conf"; do
        if [[ -e $path || -L $path ]]; then
            own_file "$path" || { printf '保留独立配置 %s\n' "$path" >&2; exit 1; }
        fi
    done
    for path in "$load" "$conf"; do
        if [[ -f $path ]]; then unlink -- "$path"; fi
    done
    printf '已关闭开机加载，当前会话中的模块保持连接。\n'
    exit 0
fi
id=/sys/class/dmi/id
[[ $(< "$id/sys_vendor") == MECHREVO ]]
[[ $(< "$id/product_name") == 'JIAOLONG Series' ]]
[[ $(< "$id/product_family") == HPT_FP8 ]]
[[ $(< "$id/board_name") == 'JIAOLONG Series-XxHP45xx-B2' ]]
[[ $(< "$id/bios_version") == N.1.10MRO17 ]]
[[ $(< "$id/ec_firmware_release") == 1.33 ]]
module=jiaolong_ro
sysmod=/sys/module/$module
release=$(uname -r)
installed=$(modinfo -F filename "$module")
[[ $installed == "/lib/modules/$release/extra/$module.ko" ||
   $installed == "/usr/lib/modules/$release/extra/$module.ko" ||
   $installed == "/lib/modules/$release/updates/dkms/$module.ko"* ||
   $installed == "/usr/lib/modules/$release/updates/dkms/$module.ko"* ]]
[[ -f $installed && ! -L $installed && $(stat -c %u -- "$installed") == 0 ]]
version=$(modinfo -F version "$installed")
[[ $version == 0.12 || $version == 0.13 ]]
[[ $(< "$sysmod/version") == "$version" ]]
[[ $(modinfo -F srcversion "$installed") == "$(< "$sysmod/srcversion")" ]]
options="options $module"
for name in "${params[@]}"; do
    value=$(< "$sysmod/parameters/$name")
    case "$value" in Y) value=1 ;; N) value=0 ;; *) exit 1 ;; esac
    if [[ $name == fn_lock_control || $name == wmi_monitor ]]; then [[ $value == 1 ]]; fi
    options+=" $name=$value"
done
for path in "$load" "$conf"; do
    if [[ -e $path || -L $path ]]; then
        own_file "$path" || { printf '已有独立配置 %s，未覆盖。\n' "$path" >&2; exit 1; }
    fi
done
new_conf=0
new_load=0
stage_load=
stage_conf=
cleanup() {
    local status=$?
    if (( status )); then
        if (( new_load )); then unlink -- "$load"; fi
        if (( new_conf )); then unlink -- "$conf"; fi
    fi
    if [[ -n $stage_load ]]; then unlink -- "$stage_load"; fi
    if [[ -n $stage_conf ]]; then unlink -- "$stage_conf"; fi
}
trap cleanup EXIT
stage_conf=$(mktemp -- "${conf%/*}/.jiaolong-lab.XXXXXX")
stage_load=$(mktemp -- "${load%/*}/.jiaolong-lab.XXXXXX")
printf '%s\n%s\n' "$header" "$options" > "$stage_conf"
printf '%s\n%s\n' "$header" "$module" > "$stage_load"
chmod 0644 "$stage_conf" "$stage_load"

if [[ -f $conf ]]; then cmp -- "$stage_conf" "$conf"; else ln -- "$stage_conf" "$conf"; new_conf=1; fi
plan=$(modprobe --show-depends --ignore-install "$module")
line=$(printf '%s\n' "$plan" | grep -F "insmod $installed ")
for option in ${options#options "$module" }; do
    [[ " $line " == *" $option "* ]]
done
if [[ -f $load ]]; then cmp -- "$stage_load" "$load"; else ln -- "$stage_load" "$load"; new_load=1; fi
/usr/lib/systemd/systemd-modules-load "$load"
printf '开机加载配置已启用。当前模块未卸载，原有参数已保留。\n%s\n%s\n' "$load" "$conf"
ROOT
