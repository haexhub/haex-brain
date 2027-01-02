# Integration with haex-vault

Work that belongs to the vault repository is tracked here from the start. The vault side
holds no domain logic; it embeds the crates of this workspace and supplies what they need.

## Migrations

The vault feeds the numbered migrations of `brain_store::migrate::shared_migrations()` into its
haex-crdt migration engine; its ledger `haex_app_migrations_no_sync` is the only one (task T066).
brain keeps no ledger of its own (T063v, research R17).

haex-crdt sets three conditions on these files (task T141l): it runs a migration one statement at
a time, split at its statement-breakpoint marker lines; it parses every CREATE TABLE, and its
parser knows no GLOB operator, so hex checks use the `glob()` function; and it opens a database
only when every synchronised table is keyed by one `NOT NULL` column that is no foreign key, so
tables identified by other columns carry an `id` derived from them. `brain-store` tests the
shared migrations with haex-crdt's own migration engine and triggers, at the tag the vault uses,
in `crates/brain-store/tests/crdt_engine_tests.rs`.

haex-crdt applies the rows of another device in the order of the table names, with
`triggers_enabled` set to '0' in `haex_crdt_configs_no_sync`. A trigger of brain that looks at a
row of another table holds only while that setting is not '0' (migration 0008), because the other
row may come later in the same sync; `crates/brain-store/tests/replica_removal_tests.rs` tests it
with two databases.

The host calls `history_removal::apply_pending_removals` at every start and after every sync. It
deletes the local files of removed content, and the rows of a removed source that another device
wrote before it knew of the removal and that arrive behind it.

Device-local `_no_sync` tables carry a hard foreign key to `known_devices` (ADR-0018), with one
exception: `claim_fts_no_sync` is an FTS5 virtual table, which cannot carry a foreign key. Its
device scope is a code-side check instead: every write in `crates/brain-store/src/fts.rs` first
checks `vault_device_uuid` against `known_devices`.

The prose index of Story 10, `page_fts_no_sync`, is the same kind of exception: an FTS5 virtual table with a code-side device check in `crates/brain-store/src/page_fts.rs`. The vault also adds the built-in wiki app (a launcher entry like the other system apps, with its own spec), renders page text with its existing `marked` plus sanitising, registers the `brain_page_*` tools, and adds `pulldown-cmark` to its dependency tree in the version `brain-core` uses (FR-100).

## Ports

The crates need these ports from the program that embeds them; the vault implements them over
its own modules and holds no domain logic. Source of truth:
[host-ports.md](../specs/001-knowledge-grounded-experts/contracts/host-ports.md). The traits
live in `brain-core::ports`, except `ModelPort`, which belongs to `brain-run` alone. The vault is
the only host; the crates' own tests use the fakes of `brain_core::ports_fakes` and a haex-crdt
database opened with the test signer.

| Port | Purpose | Operations | haex-vault implementation |
|---|---|---|---|
| `Db` | The haex-crdt database with the migrations of `brain-store` applied | `Transactions` (read and write closures) and `Query` in `brain-store::db` (T063v); brain code opens no transaction itself | `VaultDb` implements `Transactions`; writes to synchronized tables are CRDT-tracked and notify sync, while `_no_sync` writes remain device-local and are neither rewritten nor tracked; the migration is applied by the vault's own migration mechanism from the numbered SQL files shipped here |
| `BlobPort` | Content-addressed files of full copies (FR-096) only, local to the device; nothing else is written through it | put (bytes to sha256), get, exists, delete | Files under `brain/` of the vault folder, path built only through `VaultPaths`; the adapter writes files only, while `brain-store` records their presence in `blob_location_no_sync`; synchronised across devices only if the user creates a sync rule |
| `PdfTextPort` | Text, extractor version and, where known, page boundaries from a PDF (FR-052) | extract(bytes) to text, extractor_version and page boundaries (optional: byte offset of each page start in the text) | A brain entry point next to `files/extract/pdf.rs` that calls `brain_sources::pdf_port::extract_pdf_text` (T064) |
| `FetchPort` | Retrieve a web page, a file, or a file of a repository at an exact revision | fetch(locator) to bytes and metadata; list revisions; fetch file at revision (repository, exact commit id, path) to bytes and metadata | The vault's networking; allowed only when the active profile grants network access (FR-028) |
| `ModelPort` | One structured request to a language model | complete(request) to text and `ModelIdentity` | `llm` and `model_jobs`; identity read from the loaded model and, later, the adapter |
| `ClockPort` | Current time | now() | System clock |
| `PermitPort` | Whether a source is permitted for this project (FR-028) | is_permitted(locator) | Vault-wide setting; the project is the vault (spec Assumptions) |
| `ActorPort` | Who is calling and what they may do (FR-090, FR-091) | resolve(caller) to `Actor` and granted level (`off`, `read`, `read_propose`) | Agent profile rights group `knowledge`; the vault's own agents and the user resolve to their own levels |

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

### Permitted sources and suggestions (FR-113, FR-114)

`brain_sources::permit::SettingsPermit` reads the entries of `Settings.permitted_sources` as
address patterns (`brain_sources::pattern::AddressPattern`). When the user adds an entry, the host
MUST check it with `AddressPattern::parse` and show the error: a malformed entry permits nothing
and would otherwise be listed as if it did. `brain_sources::catalog::Catalog::builtin()` holds the
suggested sources by topic and serialises for the view; adding one is adding its `address` to the
settings. The host keeps no catalog and no matching rule of its own. A source without a rating is
rated by the publisher kind of the suggestion that covers it.

## Chat tools

The vault serves the facade of `brain-kb` as native actions of its action catalog (ADR 0011,
`src/lib/actions/brainActions.ts`, executor in `src-tauri/src/brain/tools.rs`; task T068), to its
built-in agent only until the rights group `knowledge` below exists:

| Scope | Tools | Runs as |
|---|---|---|
| `knowledge.read` | `brain_ask`, `brain_search`, `brain_where_from`, `brain_verify`, `brain_disagreements`, `brain_viewpoints` | the assistant |
| `knowledge.propose` | `brain_propose`, `brain_proposals` | the assistant |
| `knowledge.user` | `brain_add_page`, `brain_rate_source`, `brain_keep_full_copy`, `brain_decide` | the user, asked for every call in every permission mode (`NativeExecutor::always_asking_action_ids()`) |

`brain_verify` fetches and records. When the rights group `knowledge` exists, it belongs to
`read_propose`: an agent at level `read` causes no fetch and no write, and `brain_ask` gives it an
expired claim with its warning.

Every write goes through the vault's `Transactions`, so haex-crdt stamps and signs it. A fetch
needs both the brain's `PermitPort` and the browser rights group of the built-in agent's profile
(host-ports rule 3); a source refused by either is reported as not permitted, a local file needs
no browser grant but still needs an exact permitted source and permission to record. Answers are the views of `brain_kb::json` (T063w), the list of `brain_proposals`
included (T063y). Every answer counts as foreign content for the conversation.
Every quoted source carries its license in `source.license` (`known` with the name, or
`unknown`). For an agent other than the assistant, a quote whose source has a known license that
forbids quotation comes without its text and its evidence excerpt text, with a `withheld`
statement instead. A claim's content that repeats words of such a quote or excerpt is left out
too, with `content_withheld`. The vault passes the caller's `Actor`; the claim card it puts into a
`brain_propose` answer must come from `where_from`, which applies these rules, because
`brain_kb::view::claim_view` does not. Reads
by agents are not recorded; the proposals of an agent carry its name and level.
The content of a free-text claim names who holds it: `content.position` with `holder` and
`given_on`, or `null` for a fact without a holder; a structured value has its own `position`.
No tool removes content permanently: that is the owner action of T068a.

## Knowledge rights group

The vault splits the group into three rights of an agent profile instead of one level:
`knowledge.read`, `knowledge.propose` and `knowledge.user` (the user's decisions, asked for on
every call). Its own assistant uses them. An agent over the vault's MCP server, a subscription agent
in the chat included, is offered the read and propose tools its profile gives and never the user's
decisions; it runs under its own id, with its own browser rights and without a model's help (T132).
Proposing needs the right to change in `knowledge.propose`, re-checking a quote that right and the
right to change in `knowledge.read`, listing its own proposals the right to read in
`knowledge.propose`. A checked proposal of such an agent stays pending until T189.

## Size of whole-text page versions (T173)

Measured with `crates/brain-store/tests/page_text_measure_tests.rs` (`cargo test -p brain-store
--test page_text_measure_tests -- --ignored --nocapture`) on two haex-crdt databases. Every
version carries a metadata block of three properties, two links and a tag, so each write adds
8 derived rows. "To a second device" is every column change of the synchronised tables as haex-crdt
scans it, in its JSON form, before signature, framing and compression of the transport.

| Page | Versions | Version texts | To a second device | One more edit |
|---|---|---|---|---|
| 10 KiB | 300 | 3.1 MiB | 11,111 column changes, 6.8 MiB (2.2 times the texts) | 37 changes, 23 KiB |
| 255 KiB (the bound of FR-108) | 20 | 5.0 MiB | 751 column changes, 5.3 MiB (1.1 times the texts) | 37 changes, 272 KiB |
| 1 KiB (first run, same derived rows) | 300 | 0.35 MiB | 11,111 column changes, 4.1 MiB (11.7 times the texts) | 37 changes, 13 KiB |

- A version costs its text plus about 12 KiB of rows and change bookkeeping for the 8 derived rows
  of these pages (37 column changes at about 340 bytes). The rows matter for small pages and vanish
  for large ones; they grow with the number of links, tags and properties in a version.
- The bound of 256 KiB stays: one edit of a page at the bound costs 272 KiB to synchronise, and the
  cost is linear in the number of versions, not in the size of the page.
- What grows a wiki is the number of versions, so the editor makes one version per editing session
  (spec, Session 2026-12-23). A wiki of 1,000 pages with 20 versions of 10 KiB each is about
  450 MiB to send once as JSON (23 KiB times 20,000); this is an extrapolation of the table.
- Not measured: compression on the transport, the signature per change, the size of the SQLite
  file with its CRDT columns, and the time to apply the changes on the receiving device.
- Thinning of old versions is not decided. It would change FR-101 and SC-042 and waits for the
  transport figures; nothing here makes it necessary now.

## Wiki pages (Story 10)

What the brain crates provide for pages with prose; the JSON views (T169) and the vault tasks
(T170 to T172) are tracked in `specs/001-knowledge-grounded-experts/tasks.md`.

- `brain-core::page_text`: `parse` reads a text into links, claim references, tags, properties
  and statements, and refuses raw HTML, a text over 256 KiB and a nested property. Property
  values stay plain text and flat; the key `type` has no meaning of its own (FR-112).
- `brain-store`: page versions are immutable whole texts with parents; the heads are the versions
  no other version names as parent, and more than one head is a conflict. Links, claim
  references, tags and properties are rows derived from each version on save. The graph queries
  read the heads only: `backlinks`, `unlinked_mentions`, `pages_by_tag`, `pages_by_property`,
  `tags_in_use` and `properties_in_use` (each with its number of pages) and `graph_edges`. A link to a page that does not exist yet is no graph edge.
- `brain-store::page_fts`: a device-local prose index over the head texts, a rebuildable cache.
  `save_page_text` and `merge_page_text` update it for the page they write. **The vault calls
  `page_fts::reindex_page` for every page whose versions arrived by synchronisation, and
  `page_fts::rebuild` for a device without the index.** Without that, prose written on another
  device is not found.
- `brain-kb`: `open_page`, `page_history`, `save_page_text` and `merge_page_text` (user and
  assistant write, an agent at level `read` only reads), `find_pages` (tag, property, terms,
  expert), and `ask_with_prose` and `search_with_prose`, which keep the claim hits of `ask` and
  `search` and list prose apart from them. When only prose matched, the gaps say "only the
  owner's own text matched". No model takes part.

- Renaming and the trash (FR-115, FR-116): `brain-kb::page_state` has `rename_page`, `trash_page`,
  `restore_page` and `trashed_pages`, the user's own actions, and `0015_page_name_and_trash.sql`
  holds their tables `page_name` and `page_trash`. `page.title` is the title a page was created
  with; **read titles through `wiki_repo`, never from that column.** An earlier title keeps
  leading to its page, so no text is rewritten. The claims of a page in the trash rest:
  `Claim::resting` is set when they are read, `is_live` is false, and no search, answer or
  contradiction check uses them. No index has to be rebuilt when a page is renamed, trashed or
  restored, here or on another device. The JSON of a page carries `trashed`, that of a claim
  `resting`.

Left for later, none of it built: templates and nested folders; database views with a schema of
page types; attached files; block references; whiteboards; journal pages, namespaces, tag pages,
queries in the text and PDF marking (spec, Session 2026-12-23). The vault wiki app is its own
specification in the vault repository (T172).

## Knowledge pilot and search measurements

Start with the [two-file Vault walkthrough](../evals/vault-pilot/README.md).
The [automated evaluation sets](../evals/sets/README.md) cover the corresponding
intake and retrieval behavior. The offline test uses a scripted fetch of the
project's credibility rules and two temporary databases. The reader retains the
original quote, excerpt and version when the author flags the changed source
and the reader catches up.

### Search over 20,000 claims (T136)

Run `cargo test --workspace --test search_measure_tests -- --ignored --nocapture`.
The measurement checks result counts and one origin per result. Timing is diagnostic.

Linux on a Core i7-12800HX, unoptimized test build with debug info disabled,
workspace tests running concurrently. Each row covers seven calls to
`brain_kb::read::search` with a term restricted to Physik after a local index
rebuild (3.36 s). Each call includes loading the evidence. The 20,000 distinct
free-text positions share one page and one source version.

| Hits | Median (ms) | Maximum (ms) |
| ---: | ---: | ---: |
| 0 | 1.47 | 15.27 |
| 1 | 3.90 | 29.77 |
| 20 | 19.82 | 28.37 |
| 200 | 166.92 | 179.43 |
| 2,000 | 1,743.24 | 2,329.02 |

The working target of less than one second held through 200 hits in this run.
Returning 2,000 complete results missed it. Profile loading claims and their
origins before changing how many results a caller receives. These numbers
exclude chat, model inference, serialization and the Vault UI.

The same test copies 1,000 claims to a second haex-crdt database, then scans
all rows again at 20,000 to apply the remaining changes. It rebuilds the
device-local index and checks a new claim and its origin after each transfer.
The timer covers local scan and apply with the test signer. Index rebuilds,
transport and network latency are outside the timer.
