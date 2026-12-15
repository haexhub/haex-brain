# Contract: Host Ports

What the crates need from the program that embeds them. Two hosts exist: haex-vault (the real one) and `brain-cli` (development, evals, seeding). The crates depend on these traits only; no vault type appears in them.

| Port | Purpose | Operations (names are fixed, signatures at implementation) | haex-vault implementation | CLI implementation |
|---|---|---|---|---|
| `Db` | A SQLite connection with the migrations of `brain-store` applied | open, transaction, run migration | The vault database connection, CRDT-tracked; the migration is applied by the vault's own migration mechanism from the SQL files shipped here | Plain SQLite file; the CLI first applies `cli_known_devices.sql`, a minimal `known_devices` stub, so the shared SQL files carry the same foreign keys as in the vault |
| `BlobPort` | Content-addressed files of full copies (FR-096) only, local to the device | put (bytes → sha256), get, exists, delete | Files under `brain/` of the vault folder, path built only through `VaultPaths`; the adapter writes files only, while `brain-store` records their presence in `blob_location_no_sync`; synchronised across devices only if the user creates a sync rule | Directory chosen by argument |
| `PdfTextPort` | Text, extractor version and, where known, page boundaries from a PDF (FR-052) | extract(bytes) → text + extractor_version + page boundaries (optional) | `files/extract/pdf.rs` (`pdf-extract` on `lopdf`), extended to return its version | The same two crates at the vault's versions |
| `FetchPort` | Retrieve a web page, a file, or a file of a repository at an exact revision | fetch(locator) → bytes + metadata; list revisions; fetch file at revision (repository, revision, path) → bytes + metadata | The vault's networking; allowed only when the active profile grants network access (FR-028) | `reqwest` and `gix` |
| `ModelPort` | One structured request to a language model | complete(request) → text + `ModelIdentity` | `llm` and `model_jobs`; identity read from the loaded model and, later, the adapter | OpenAI-compatible endpoint; scripted fake in tests |
| `ClockPort` | Current time | now() | System clock | System clock; fixed clock in tests |
| `PermitPort` | Whether a source is permitted for this project (FR-028) | is_permitted(locator) | Vault-wide setting; the project is the vault (spec Assumptions) | Config file argument |
| `ActorPort` | Who is calling and what they may do (FR-090, FR-091) | resolve(caller) → `Actor` + granted level (`off`, `read`, `read_propose`) | Agent profile rights group `knowledge`; the vault's own agents and the user resolve to their own levels | Fixed actor from the command line |

## Rules

1. Every port call that leaves the process (`FetchPort`, `ModelPort`) is made by `brain-run` or `brain-sources`, never by `brain-core`. Shared port traits live in `brain-core::ports`; `ModelPort` is defined and used by `brain-run` only. `brain-kb` has no model port, which is how the knowledge base stays independent of any model (FR-088).
2. `ModelPort` results are always wrapped by the recording layer (FR-043). Recorded-output replay serves stored outputs and forbids live calls; comparison-model replay explicitly calls the selected model through the port and stores a separate result.
3. `PermitPort` is checked by `brain-sources` before any `FetchPort` call, so the CLI obeys the same rule as the vault. The vault's profile grant is a second, independent check.
4. Ports return typed errors; a failed fetch or model call never produces a partial claim.
5. Fetched bytes and extracted text stay in memory for the intake or re-check that fetched them and are discarded afterwards; only a full copy is written, and only through `BlobPort` (FR-006, FR-096).
6. The host supplies no domain decisions. If a port implementation needs logic beyond translating a call, that logic belongs in a crate.
