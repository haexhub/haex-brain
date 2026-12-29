#!/usr/bin/env bash
# FR-100: a shared crate may only use versions already locked by haex-vault.
# A brain-only crate may have one version. Requires Python 3.11+ for tomllib.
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
if [[ ! -r "$vault_lock" ]]; then
    echo "no readable locked packages in $vault_lock" >&2
    exit 2
fi
if [[ ! -r "$root/Cargo.lock" ]]; then
    echo "cannot read workspace lockfile: $root/Cargo.lock" >&2
    exit 2
fi

if ! python3 -c 'import tomllib' >/dev/null 2>&1; then
    echo "Python 3.11 or newer is required to parse Cargo.lock files" >&2
    exit 2
fi

python3 - "$vault_lock" "$root/Cargo.lock" <<'PY'
import sys
import tomllib

vault: dict[str, set[str]] = {}
brain: dict[str, set[str]] = {}
for label, path, versions in (("vault", sys.argv[1], vault), ("workspace", sys.argv[2], brain)):
    try:
        with open(path, "rb") as lock:
            packages = tomllib.load(lock).get("package", [])
        if not isinstance(packages, list) or not packages:
            print(f"no parseable packages in {label} lockfile: {path}", file=sys.stderr)
            sys.exit(2)
        for package in packages:
            name, version = package["name"], package["version"]
            if not all(
                isinstance(s, str) and s and not any(c.isspace() for c in s)
                for s in (name, version)
            ):
                raise ValueError("invalid package name or version")
            versions.setdefault(name, set()).add(version)
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"cannot parse {label} lockfile: {path}: {error}", file=sys.stderr)
        sys.exit(2)

failed = False
for name, locked in sorted(brain.items()):
    if name in vault:
        for version in sorted(locked - vault[name]):
            print(f"{name}: haex-brain locks {version}, haex-vault locks {' '.join(sorted(vault[name]))}")
            failed = True
    elif len(locked) > 1:
        print(f"{name}: haex-brain locks multiple versions absent from haex-vault: {' '.join(sorted(locked))}")
        failed = True
sys.exit(int(failed))
PY
