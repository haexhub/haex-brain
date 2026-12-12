#!/usr/bin/env bash
# Structural rules of the workspace. Exits non-zero when any rule is violated.
#
#   1. brain-core depends on no I/O crate (tokio, reqwest, rusqlite, gix, rquickjs).
#   2. brain-kb depends neither on brain-run nor on a model crate.
#   3. No hand-written source file exceeds 500 lines.
#   4. No production file holds an inline `#[cfg(test)] mod x { ... }` body; a
#      registration line `mod x_tests;` is allowed.
#
# Rules 1 and 2 read `cargo metadata` and follow the whole dependency graph,
# not only direct dependencies.

set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

metadata_file="$(mktemp)"
trap 'rm -f "$metadata_file"' EXIT
cargo metadata --format-version 1 >"$metadata_file"

python3 - "$metadata_file" "$root" <<'PY'
import json
import re
import subprocess
import sys
from pathlib import Path

metadata_path, root = sys.argv[1], Path(sys.argv[2])

MAX_LINES = 500
IO_CRATES = {"tokio", "reqwest", "rusqlite", "gix", "rquickjs"}
MODEL_CRATES = {
    "llama-cpp-2", "llama-cpp-sys-2", "candle-core", "candle-nn", "candle-transformers",
    "mistralrs", "ort", "tch", "burn", "async-openai", "ollama-rs", "rig-core", "genai", "llm",
}
SOURCE_SUFFIXES = {".rs", ".sh", ".py", ".js", ".ts"}
# Tool-owned or generated locations are not hand-maintained.
EXCLUDED_PREFIXES = (".specify/", ".spaex/", ".claude/", ".code-checks/", ".review-state/",
                     "graphify-out/", "target/")
EXCLUDED_PARTS = ("/tests/fixtures/",)

violations = []


def fail(message):
    violations.append(message)


with open(metadata_path, encoding="utf-8") as handle:
    metadata = json.load(handle)

packages = {p["id"]: p["name"] for p in metadata["packages"]}
ids_by_name = {}
for package_id, name in packages.items():
    ids_by_name.setdefault(name, []).append(package_id)
graph = {node["id"]: [d["pkg"] for d in node["deps"]] for node in metadata["resolve"]["nodes"]}


def reachable_names(crate):
    """Names of all crates reachable from a workspace crate, with one path each."""
    start = next(i for i in ids_by_name[crate] if i in metadata["workspace_members"])
    found = {}
    stack = [(start, [crate])]
    while stack:
        current, path = stack.pop()
        for dep in graph.get(current, []):
            name = packages[dep]
            if name not in found:
                found[name] = path + [name]
                stack.append((dep, path + [name]))
    return found


# Rule 1: brain-core is free of I/O crates.
for name, path in reachable_names("brain-core").items():
    if name in IO_CRATES:
        fail(f"rule 1: brain-core depends on I/O crate '{name}' ({' -> '.join(path)})")

# Rule 2: brain-kb has no brain-run and no model crate.
for name, path in reachable_names("brain-kb").items():
    if name == "brain-run" or name in MODEL_CRATES:
        fail(f"rule 2: brain-kb depends on '{name}' ({' -> '.join(path)})")

# Files under version control plus new files not yet ignored.
listing = subprocess.run(
    ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],
    cwd=root, check=True, capture_output=True,
).stdout.decode().split("\0")
files = [
    f for f in listing
    if f and (root / f).is_file()
    and Path(f).suffix in SOURCE_SUFFIXES
    and not f.startswith(EXCLUDED_PREFIXES)
    and not any(part in "/" + f for part in EXCLUDED_PARTS)
]

# Rule 3: file length.
for f in files:
    with open(root / f, "rb") as handle:
        count = sum(1 for _ in handle)
    if count > MAX_LINES:
        fail(f"rule 3: {f} has {count} lines (limit {MAX_LINES})")


def is_test_file(path):
    p = Path(path)
    return "tests" in p.parts or p.stem == "tests" or p.stem.endswith("_tests")


# Rule 4: no inline test module body in a production file.
inline_test_mod = re.compile(
    r"#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{"
)
for f in files:
    if not f.endswith(".rs") or is_test_file(f):
        continue
    text = (root / f).read_text(encoding="utf-8")
    for match in inline_test_mod.finditer(text):
        line = text.count("\n", 0, match.start()) + 1
        fail(f"rule 4: {f}:{line} has an inline test module; move it to a *_tests.rs file")

if violations:
    for message in violations:
        print(f"FAIL: {message}", file=sys.stderr)
    sys.exit(1)
print("check-structure: all rules satisfied")
PY
