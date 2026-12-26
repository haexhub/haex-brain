#!/usr/bin/env bash
# FR-100: every version this workspace locks of a crate haex-vault also locks must be one of the
# vault's versions, so embedding the brain crates adds no second version to the vault.
#
#   scripts/check-vault-versions.sh [VAULT_CARGO_LOCK]
#
# Without an argument the lock on haex-vault's branch VAULT_REF (default main) is fetched; a local
# path works offline. While both repositories move a shared crate together, CI sets VAULT_REF to the
# vault's branch of that move through the repository variable VAULT_LOCK_REF, until the vault merges it.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
url="https://raw.githubusercontent.com/haex-space/haex-vault/${VAULT_REF:-main}/src-tauri/Cargo.lock"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

vault_lock="${1:-}"
if [[ -z "$vault_lock" ]]; then
    vault_lock="$tmp_dir/vault.lock"
    curl -fsSL --retry 5 --retry-all-errors "$url" -o "$vault_lock"
fi
if [[ ! -r "$vault_lock" ]] || ! grep -qs '^name = ' "$vault_lock"; then
    echo "no readable locked packages in $vault_lock" >&2
    exit 2
fi
if [[ ! -r "$root/Cargo.lock" ]]; then
    echo "cannot read workspace lockfile: $root/Cargo.lock" >&2
    exit 2
fi

# One "name version" line per locked package.
packages() { awk -F'"' '$1 == "name = " { name = $2 } $1 == "version = " { print name, $2 }' "$1"; }
if ! packages "$vault_lock" > "$tmp_dir/vault-packages"; then
    echo "cannot parse vault lockfile: $vault_lock" >&2
    exit 2
fi
if [[ ! -s "$tmp_dir/vault-packages" ]]; then
    echo "no parseable packages in vault lockfile: $vault_lock" >&2
    exit 2
fi
if ! packages "$root/Cargo.lock" > "$tmp_dir/brain-packages"; then
    echo "cannot parse workspace lockfile: $root/Cargo.lock" >&2
    exit 2
fi
if [[ ! -s "$tmp_dir/brain-packages" ]]; then
    echo "no parseable packages in workspace lockfile: $root/Cargo.lock" >&2
    exit 2
fi

awk '
    FNR == NR { vault[$1] = vault[$1] " " $2; next }
    {
        brain[$1] = brain[$1] " " $2
        version_key = $1 SUBSEP $2
        if (!(version_key in brain_versions)) {
            brain_versions[version_key] = 1
            brain_version_count[$1]++
        }
    }
    END {
        for (name in brain) {
            count = split(brain[name], versions, " ")
            if (name in vault) {
                for (i = 1; i <= count; i++) if (!index(vault[name] " ", " " versions[i] " ")) {
                    print name ": haex-brain locks " versions[i] ", haex-vault locks" vault[name]
                    failed = 1
                }
            } else if (brain_version_count[name] > 1) {
                print name ": haex-brain locks multiple versions absent from haex-vault: " substr(brain[name], 2)
                failed = 1
            }
        }
        exit failed
    }
' "$tmp_dir/vault-packages" "$tmp_dir/brain-packages" | sort
