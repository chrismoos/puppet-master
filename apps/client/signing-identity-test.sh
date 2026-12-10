#!/bin/sh
# Checks which identity signing-identity.sh picks from `security find-identity` output.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
identities='  1) 1111111111111111111111111111111111111111 "Apple Development: Dev Person (XYZ9876543)"
  2) 2222222222222222222222222222222222222222 "Apple Development: Dev Person (ABCDE12345)"
  3) 3333333333333333333333333333333333333333 "Developer ID Application: Example Co (ABCDE12345)"
     3 valid identities found'
check() {
    got=$(printf '%s\n' "$identities" | "$here/signing-identity.sh" "$1")
    [ "$got" = "$2" ] || { printf 'team %s: expected "%s", got "%s"\n' "$1" "$2" "$got" >&2; exit 1; }
}
check ABCDE12345 3333333333333333333333333333333333333333
check XYZ9876543 1111111111111111111111111111111111111111
check NOPE000000 ''
printf '%s\n' 'signing identity selection ok'
