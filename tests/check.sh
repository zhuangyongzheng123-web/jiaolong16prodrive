#!/bin/bash
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cc -Wall -Werror tests/test_decode.c -o "$tmp/check"
"$tmp/check"
if test -f acpi/DSDT.dsl; then
  grep -q 'Method (ECRR, 1,' acpi/DSDT.dsl
  grep -A1 'Offset (0x7B9)' acpi/DSDT.dsl | grep -Eq 'CGLM, +7'
  grep -A4 'Offset (0x751)' acpi/DSDT.dsl | grep -Eq 'TBME, +1'
  grep -A4 'Offset (0x751)' acpi/DSDT.dsl | grep -Eq 'UFME, +1'
  grep -A1 'Offset (0x7D0)' acpi/DSDT.dsl | grep -Eq 'DBD1, +8'
  grep -A5 'Method (_Q91,' acpi/DSDT.dsl | grep -q 'WEBC = Zero'
  grep -A5 'Method (_Q92,' acpi/DSDT.dsl | grep -q 'WEBC = One'
fi
if grep -Ei '0x7d0|DEVICE_ATTR_WO|outb\(|ec_write' driver/jiaolong_ro.c; then exit 1; fi
test "$(grep -c 'acpi_evaluate_integer(' driver/jiaolong_ro.c)" = 2
grep -q 'acpi_evaluate_integer(data->handle, "ECRR"' driver/jiaolong_ro.c
test "$(grep -c 'acpi_evaluate_object(' driver/jiaolong_ro.c)" = 2
grep -q 'acpi_evaluate_object(data->handle, "ECRW"' driver/jiaolong_ro.c
test "$(grep -c '^static DEVICE_ATTR_RW(' driver/jiaolong_ro.c)" = 7
echo 'Decode and source checks OK'
