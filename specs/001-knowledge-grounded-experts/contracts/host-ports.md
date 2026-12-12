# Contract: Host Ports

What the crates need from the program that embeds them. Two hosts exist: haex-vault (the real one) and `brain-cli` (development, evals, seeding). The crates depend on these traits only; no vault type appears in them.

| Port | Purpose | Operations (names are fixed, signatures at implementation) | haex-vault implementation | CLI implementation |
|---|---|---|---|---|
| `Db` | A SQLite connection with the migrations of `brain-store` applied | open, transaction, run migration | The vault database connection, CRDT-tracked; the migration is applied by the vault's own migration mechanism from the SQL files shipped here | Plain SQLite file |
| `BlobPort` | Content-addressed files for archived sources | put (bytes → sha256), get, exists, delete | Files under `brain/` of the vault folder, path built only through `VaultPaths` | Directory chosen by argument |
| `FetchPort` | Retrieve a web page, a file or a repository revision | fetch(locator) → bytes + metadata; list revisions | The vault's networking; allowed only when the active profile grants network access (FR-028) | `reqwest` and `gix` |
| `ModelPort` | One structured request to a language model | complete(request) → text + `ModelIdentity` | `llm` and `model_jobs`; identity read from the loaded model and, later, the adapter | OpenAI-compatible endpoint; scripted fake in tests |
| `ClockPort` | Current time | now() | System clock | System clock; fixed clock in tests |
| `PermitPort` | Whether a source is permitted for this project (FR-028) | is_permitted(locator) | Project setting stored in the vault | Config file argument |

## Rules

1. Every port call that leaves the process (`FetchPort`, `ModelPort`) is made by `brain-run` or `brain-sources`, never by `brain-core`.
2. `ModelPort` results are always wrapped by the recording layer (FR-043); in replay mode a live call is an error.
3. `PermitPort` is checked by `brain-sources` before any `FetchPort` call, so the CLI obeys the same rule as the vault. The vault's profile grant is a second, independent check.
4. Ports return typed errors; a failed fetch or model call never produces a partial claim.
5. The host supplies no domain decisions. If a port implementation needs logic beyond translating a call, that logic belongs in a crate.
