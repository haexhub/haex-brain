# Integration with haex-vault

Work that belongs to the vault repository is tracked here from the start. The vault side
holds no domain logic; it embeds the crates of this workspace and supplies what they need.

## Migrations

## Ports

The crates need these ports from the program that embeds them; the vault implements them over
its own modules and holds no domain logic. Source of truth:
[host-ports.md](../specs/001-knowledge-grounded-experts/contracts/host-ports.md). The traits
live in `brain-core::ports`, except `ModelPort`, which belongs to `brain-run` alone.

| Port | Purpose | Operations | haex-vault implementation | CLI implementation |
|---|---|---|---|---|
| `Db` | A SQLite connection with the migrations of `brain-store` applied | open, transaction, run migration | The vault database connection, CRDT-tracked; the migration is applied by the vault's own migration mechanism from the numbered SQL files shipped here | Plain SQLite file; the CLI first applies `cli_known_devices.sql`, a minimal `known_devices` stub, so the shared SQL files carry the same foreign keys as in the vault |
| `BlobPort` | Content-addressed files for archived sources, local to the device | put (bytes to sha256), get, exists, delete | Files under `brain/` of the vault folder, path built only through `VaultPaths`; presence recorded in a `_no_sync` table; synchronised across devices only if the user creates a sync rule | Directory chosen by argument |
| `PdfTextPort` | Text and extractor version from a PDF (FR-052) | extract(bytes) to text and extractor_version | `files/extract/pdf.rs` (`pdf-extract` on `lopdf`), extended to return its version | The same two crates at the vault's versions |
| `FetchPort` | Retrieve a web page, a file or a repository revision | fetch(locator) to bytes and metadata; list revisions | The vault's networking; allowed only when the active profile grants network access (FR-028) | `reqwest` and `gix` |
| `ModelPort` | One structured request to a language model | complete(request) to text and `ModelIdentity` | `llm` and `model_jobs`; identity read from the loaded model and, later, the adapter | OpenAI-compatible endpoint; scripted fake in tests |
| `ClockPort` | Current time | now() | System clock | System clock; fixed clock in tests |
| `PermitPort` | Whether a source is permitted for this project (FR-028) | is_permitted(locator) | Project setting stored in the vault | Config file argument |
| `ActorPort` | Who is calling and what they may do (FR-090, FR-091) | resolve(caller) to `Actor` and granted level (`off`, `read`, `read_propose`) | Agent profile rights group `knowledge`; the vault's own agents and the user resolve to their own levels | Fixed actor from the command line |

Rules that bind every implementation:

1. Calls that leave the process (`FetchPort`, `ModelPort`) are made by `brain-run` or
   `brain-sources`, never by `brain-core`; `brain-kb` has no model port.
2. `ModelPort` results are always wrapped by the recording layer (FR-043).
3. `PermitPort` is checked by `brain-sources` before any `FetchPort` call; the vault's profile
   grant is a second, independent check.
4. Ports return typed errors; a failed fetch or model call never produces a partial claim.
5. The host supplies no domain decisions; logic beyond translating a call belongs in a crate.

## Chat tools

## Knowledge rights group

## Open items
