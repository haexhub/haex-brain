#!/usr/bin/env bash
# FR-100: every crate this workspace locks that haex-vault also locks must be locked in at least
# one of the vault's versions, so embedding the brain crates adds no second version to the vault.
#
#   scripts/check-vault-versions.sh [VAULT_CARGO_LOCK]
#
# Without an argument the lock on haex-vault's main branch is fetched; a local path works offline.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
url="https://raw.githubusercontent.com/haex-space/haex-vault/main/src-tauri/Cargo.lock"

vault_lock="${1:-}"
if [[ -z "$vault_lock" ]]; then
    vault_lock="$(mktemp)"
    trap 'rm -f "$vault_lock"' EXIT
    curl -fsSL "$url" -o "$vault_lock"
fi
if ! grep -qs '^name = ' "$vault_lock"; then
    echo "no locked packages in $vault_lock" >&2
    exit 2
fi

# One "name version" line per locked package.
packages() { awk -F'"' '$1 == "name = " { name = $2 } $1 == "version = " { print name, $2 }' "$1"; }

awk '
    FNR == NR { vault[$1] = vault[$1] " " $2; next }
    { brain[$1] = brain[$1] " " $2 }
    END {
        for (name in brain) {
            if (!(name in vault)) continue
            shared = 0
            count = split(brain[name], versions, " ")
            for (i = 1; i <= count; i++) if (index(vault[name] " ", " " versions[i] " ")) shared = 1
            if (!shared) { print name ": haex-brain locks" brain[name] ", haex-vault locks" vault[name]; failed = 1 }
        }
        exit failed
    }
' <(packages "$vault_lock") <(packages "$root/Cargo.lock") | sort
