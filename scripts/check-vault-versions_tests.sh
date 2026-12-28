#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT
test_repo="$tmp_dir/project"
mkdir -p "$test_repo/scripts"
cp "$repo_root/scripts/check-vault-versions.sh" "$test_repo/scripts/"

write_lock() {
    local path="$1"
    shift
    : > "$path"
    while (($#)); do
        printf '[[package]]\nname = "%s"\nversion = "%s"\n\n' "$1" "$2" >> "$path"
        shift 2
    done
}

assert_status() {
    local expected="$1"
    shift
    local output status
    set +e
    output="$("$@" 2>&1)"
    status=$?
    set -e
    if [[ "$status" -ne "$expected" ]]; then
        printf 'expected exit %s, got %s:\n%s\n' "$expected" "$status" "$output" >&2
        return 1
    fi
    printf '%s\n' "$output"
}

vault_lock="$tmp_dir/vault.lock"
brain_lock="$test_repo/Cargo.lock"
checker="$test_repo/scripts/check-vault-versions.sh"

write_lock "$vault_lock" shared 1.0.0
write_lock "$brain_lock" shared 1.0.0
assert_status 0 "$checker" "$vault_lock"

write_lock "$brain_lock" shared 2.0.0
assert_status 1 "$checker" "$vault_lock" | grep -F 'shared: haex-brain locks 2.0.0'

write_lock "$vault_lock" shared 1.0.0
write_lock "$brain_lock" brain-only 1.0.0 brain-only 2.0.0
assert_status 1 "$checker" "$vault_lock" | grep -F 'brain-only: haex-brain locks multiple versions absent from haex-vault'

rm "$brain_lock"
assert_status 2 "$checker" "$vault_lock" | grep -F 'cannot read workspace lockfile'

: > "$brain_lock"
printf 'name = "incomplete"\n' > "$vault_lock"
assert_status 2 "$checker" "$vault_lock" | grep -F 'no parseable packages in vault lockfile'

write_lock "$vault_lock" shared 1.0.0
write_lock "$brain_lock" shared 1.0.0
printf '[[package]]\nname = "unfinished"\n' >> "$brain_lock"
assert_status 2 "$checker" "$vault_lock" | grep -F 'cannot parse workspace lockfile'

write_lock "$brain_lock" shared 1.0.0
printf '[[package]\n' >> "$vault_lock"
assert_status 2 "$checker" "$vault_lock" | grep -F 'cannot parse vault lockfile'

printf '[[package]]\nversion="2.0.0"\nname="shared"\n' > "$vault_lock"
assert_status 1 "$checker" "$vault_lock" | grep -F 'shared: haex-brain locks 1.0.0'

rm "$vault_lock"
assert_status 2 "$checker" "$vault_lock" | grep -F 'no readable locked packages'

write_lock "$vault_lock" shared 1.0.0 shared 2.0.0
write_lock "$brain_lock" shared 2.0.0 shared 1.0.0 local 1.0.0
assert_status 0 "$checker" "$vault_lock"
