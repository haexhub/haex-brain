# Integration with haex-vault

Work that belongs to the vault repository is tracked here from the start. The vault side
holds no domain logic; it embeds the crates of this workspace and supplies what they need.

## Migrations

The vault feeds the numbered migrations of `brain_store::migrate::shared_migrations()` into its
haex-crdt migration engine; its ledger `haex_app_migrations_no_sync` is authoritative there, and
brain's own ledger `brain_schema_migrations` exists only in the CLI (task T066).

haex-crdt sets three conditions on these files (task T141l): it runs a migration one statement at
a time, split at its statement-breakpoint marker lines; it parses every CREATE TABLE, and its
parser knows no GLOB operator, so hex checks use the `glob()` function; and it opens a database
only when every synchronised table is keyed by one `NOT NULL` column that is no foreign key, so
tables identified by other columns carry an `id` derived from them. `brain-store` tests the
shared migrations with haex-crdt's own migration engine and triggers, at the tag the vault uses,
in `crates/brain-store/tests/crdt_engine_tests.rs`.

Device-local `_no_sync` tables carry a hard foreign key to `known_devices` (ADR-0018), with one
exception: `claim_fts_no_sync` is an FTS5 virtual table, which cannot carry a foreign key. Its
device scope is a code-side check instead: every write in `crates/brain-store/src/fts.rs` first
checks `vault_device_uuid` against `known_devices`.

## Ports

The crates need these ports from the program that embeds them; the vault implements them over
its own modules and holds no domain logic. Source of truth:
[host-ports.md](../specs/001-knowledge-grounded-experts/contracts/host-ports.md). The traits
live in `brain-core::ports`, except `ModelPort`, which belongs to `brain-run` alone.

| Port | Purpose | Operations | haex-vault implementation | CLI implementation |
|---|---|---|---|---|
| `Db` | A SQLite connection with the migrations of `brain-store` applied | open, transaction, run migration | The vault database connection, CRDT-tracked; the migration is applied by the vault's own migration mechanism from the numbered SQL files shipped here | Plain SQLite file; the CLI first applies `cli_known_devices.sql`, a minimal `known_devices` stub, so the shared SQL files carry the same foreign keys as in the vault |
| `BlobPort` | Content-addressed files of full copies (FR-096) only, local to the device; nothing else is written through it | put (bytes to sha256), get, exists, delete | Files under `brain/` of the vault folder, path built only through `VaultPaths`; the adapter writes files only, while `brain-store` records their presence in `blob_location_no_sync`; synchronised across devices only if the user creates a sync rule | Directory chosen by argument |
| `PdfTextPort` | Text, extractor version and, where known, page boundaries from a PDF (FR-052) | extract(bytes) to text, extractor_version and page boundaries (optional: byte offset of each page start in the text) | A brain entry point next to `files/extract/pdf.rs` that calls `brain_sources::pdf_port::extract_pdf_text` (T064) | `NativePdfText`, which calls the same function (T063n) |
| `FetchPort` | Retrieve a web page, a file, or a file of a repository at an exact revision | fetch(locator) to bytes and metadata; list revisions; fetch file at revision (repository, exact commit id, path) to bytes and metadata | The vault's networking; allowed only when the active profile grants network access (FR-028) | `reqwest` and `gix` |
| `ModelPort` | One structured request to a language model | complete(request) to text and `ModelIdentity` | `llm` and `model_jobs`; identity read from the loaded model and, later, the adapter | OpenAI-compatible endpoint; scripted fake in tests |
| `ClockPort` | Current time | now() | System clock | System clock; fixed clock in tests |
| `PermitPort` | Whether a source is permitted for this project (FR-028) | is_permitted(locator) | Vault-wide setting; the project is the vault (spec Assumptions) | Config file argument |
| `ActorPort` | Who is calling and what they may do (FR-090, FR-091) | resolve(caller) to `Actor` and granted level (`off`, `read`, `read_propose`) | Agent profile rights group `knowledge`; the vault's own agents and the user resolve to their own levels | Fixed actor from the command line |

Rules that bind every implementation:

1. Calls that leave the process (`FetchPort`, `ModelPort`) are made by `brain-run` or
   `brain-sources`, never by `brain-core`; `brain-kb` has no model port.
2. `ModelPort` results are always wrapped by the recording layer (FR-043).
3. `PermitPort` is checked by `brain-sources` before any `FetchPort` call; the vault's profile
   grant is a second, independent check.
4. Ports return typed errors; a failed fetch or model call never produces a partial claim.
5. Fetched bytes and extracted text stay in memory for the intake or re-check that fetched them
   and are discarded afterwards; only a full copy is written, and only through `BlobPort`
   (FR-006, FR-096).
6. The host supplies no domain decisions; logic beyond translating a call belongs in a crate.

## Chat tools

## Knowledge rights group

## Open items
