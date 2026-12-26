# Contract: Host Ports

What the crates need from the program that embeds them. haex-vault is the only host (owner decision 2026-12-19, research R17). The crates depend on these traits only; no vault type appears in them. Their own tests use the fakes of `brain_core::ports_fakes` and a haex-crdt database opened with the test signer.

| Port | Purpose | Operations (names are fixed, signatures at implementation) | haex-vault implementation |
|---|---|---|---|
| `Db` | The haex-crdt database with the migrations of `brain-store` applied | `Transactions` (read and write closures) and `Query` in `brain-store::db` (R17); brain code opens no transaction itself | `VaultDb` implements `Transactions`; writes to synchronized tables are CRDT-tracked and notify sync, while `_no_sync` writes remain device-local and are neither rewritten nor tracked; the migration is applied by the vault's own migration mechanism from the SQL files shipped here |
| `BlobPort` | Content-addressed files of full copies (FR-096) only, local to the device | put (bytes → sha256), get, exists, delete | Files under `brain/` of the vault folder, path built only through `VaultPaths`; the adapter writes files only, while `brain-store` records their presence in `blob_location_no_sync`; synchronised across devices only if the user creates a sync rule |
| `PdfTextPort` | Text, extractor version and, where known, page boundaries from a PDF (FR-052) | extract(bytes) → text + extractor_version + page boundaries (optional) | `files/extract/pdf.rs` (`pdf-extract` on `lopdf`), extended to return its version |
| `FetchPort` | Retrieve a web page, a file, or a file of a repository at an exact revision | fetch(locator) → bytes + metadata; list revisions; fetch file at revision (repository, revision, path) → bytes + metadata | The vault's networking; allowed only when the active profile grants network access (FR-028) |
| `ModelPort` | One structured request to a language model | complete(request) → text + `ModelIdentity`; the request holds fixed instructions and, apart from them, the framed data | `llm` and `model_jobs`; identity read from the loaded model and, later, the adapter |
| `ClockPort` | Current time | now() | System clock |
| `PermitPort` | Whether a source is permitted for this project (FR-028) | is_permitted(locator) | Vault-wide setting; the project is the vault (spec Assumptions) |
| `ActorPort` | Who is calling and what they may do (FR-090, FR-091) | resolve(caller) → `Actor` + granted level (`off`, `read`, `read_propose`) | Agent profile rights group `knowledge`; the vault's own agents and the user resolve to their own levels |

## Rules

1. Every port call that leaves the process (`FetchPort`, `ModelPort`) is made by `brain-run` or `brain-sources`, never by `brain-core`. Shared port traits live in `brain-core::ports`; `ModelPort` is defined and used by `brain-run` only. `brain-kb` has no model port, which is how the knowledge base stays independent of any model (FR-088).
2. `ModelPort` results are always wrapped by the recording layer (FR-043). Recorded-output replay serves stored outputs and forbids live calls; comparison-model replay explicitly calls the selected model through the port and stores a separate result.
3. `PermitPort` is checked by `brain-sources` before any `FetchPort` call, for every caller of the crates. The vault's profile grant is a second, independent check.
4. Ports return typed errors; a failed fetch or model call never produces a partial claim.
5. Fetched bytes and extracted text stay in memory for the intake or re-check that fetched them and are discarded afterwards; only a full copy is written, and only through `BlobPort` (FR-006, FR-096).
6. The host supplies no domain decisions. If a port implementation needs logic beyond translating a call, that logic belongs in a crate.
