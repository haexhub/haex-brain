# Research: Knowledge-Grounded Multi-Expert Assistant

Decisions that the plan rests on. Confidence tags: **[Certain]** read or verified in code or documents, **[Likely]** strong inference, **[Guessing]** to be settled by a spike before the dependent work starts. Open items are collected at the end.

## R1: Language and crate layout

- **Decision**: Rust, as a workspace of six crates: `brain-core` (pure), `brain-store`, `brain-sources`, `brain-kb` (model-free facade, R15), `brain-run`, `brain-cli`.
- **Rationale**: The owner wants haex-brain inside haex-vault, whose core is Rust. A pure core crate can be tested without a vault, run deterministically in evals, and reused by the CLI. [Certain: vault `src-tauri` is Rust, 500 LoC rule and test-file separation apply.]
- **Alternatives**: Python (first choice before the vault decision; cannot be embedded in the vault core; kept for offline training tooling only). One big crate (rejected: no enforceable purity boundary). WASM extension (rejected, R2).

## R2: Core module of haex-vault, not an extension

- **Decision**: Brain is a core module of haex-vault (`src-tauri/src/brain/`), a thin layer over the crates through ports. No WASM extension.
- **Rationale**: [Certain] The WASM backend of an extension calls host methods from `BACKEND_METHODS` only, which excludes network, files and models by design (`bridge/backend_methods.rs`). The frame of an extension can reach them with permission, but needs an open window, while research, rechecks and upkeep run without one. [Certain] `model_jobs` give extensions 1 to 4 steps with a model chosen by the host; brain needs the exact model and adapter identity in every record and replay of recorded outputs. [Certain] `llm` has no LoRA support (no match for "lora" in `llm`, `chat`, `model_jobs`), so adapter loading is core work in a later milestone. [Certain] Migrations of extensions refuse `CREATE VIRTUAL TABLE` (test `forbidden_migration_statements_refuse_the_whole_migration`), so an extension could not even build the full-text index that R10 needs. Owner confirmed that only extensions need separate permissions; a core module may use network, files and models directly.
- **Alternatives**: Extension with iframe frame and WASM backend (rejected for the reasons above; its sandbox and signed distribution benefit third-party add-ons, not a core feature of a single owner). Developing directly in haex-vault (possible; rejected for now to keep spec, tests and evals independent; reversible because the vault layer holds no logic).

## R3: Storage and devices

- **Decision**: Wiki text, source metadata, quotes, runs and evaluation tasks in tables of the vault database, shipped as plain SQL migrations from `brain-store`; these synchronise across the user's devices (small: text only). Archived source files (original and extracted text) are content-addressed (sha256) and are stored under `brain/` in the vault folder; they are not synchronised automatically. Which files a device currently holds and the full-text index are recorded in its local `_no_sync` tables with `vault_device_uuid` (ADR-0018 pattern); a synchronized location report records the last check from each device. A stale or missing report means the holder is unknown; a report is fresh for 30 days by default (setting), because a deleted file or a lost device would otherwise still be shown as holder for far too long, and each device re-reports whenever it opens the vault. A user who wants files on several devices creates the vault's own sync rules.
- **Rationale**: [Certain] The vault runs on desktop and phones; synchronising every archive would fill a phone (owner's point). [Certain] ADR-0018 already defines device-local tables with a hard foreign key to `known_devices` for data that must not sync, and `file_sync` rules run per device. Content addressing makes duplicate archives impossible and the identifier verifiable.
- **Consequence for the spec**: A claim must stay usable on a device without the archive. The quote text, source reference, fingerprint and retrieval details live in the synchronised claim data. The UI and tools show a last confirmed holder only while its report is fresh; otherwise they say the archive location is unknown, and never claim local verification that did not happen (FR-093). This milestone does not retrieve the archive on demand from another device. Quote verification results are stored with where and when they were obtained, so the check can be re-run wherever the archive exists. If all devices holding an archive are lost, the original source copy is gone while quote and fingerprint remain; backups or a sync rule are the user's mitigation.
- **Alternatives**: Synchronising all archives (rejected: phones). Private Git repository (dropped: the vault provides encryption, sync and history). Reusing `agent_memory` pages (rejected: no verified quotes; only the `[[Title]]` link convention is adopted). Vector database (not needed, R10).
- **Possible later**: Fetching an archive on demand from the device that holds it via the vault's file access between devices (ADR-0015). [Guessing] Not read in detail; a later feature, not needed for this milestone.

## R4: Identifiers and CRDT fit

- **Decision**: Stable portable identifiers: random UUID for claims, pages, frames and sources (carried in packages as `origin_id`); source-version identifiers derive from source identity plus the archived-byte hash, while the hash alone deduplicates blob storage; quote identifiers derive from source version plus normalized span, with a many-to-many claim-to-quote relation. Because `source_id` is random per wiki, ids differ between users holding the same document; cross-wiki matching uses the archive hash, normalised locator and normalised span (FR-082). Thus identical bytes from different sources keep separate retrieval provenance, and multiple claims can cite the same span. History tables are append-only; a revision points to its parent revision (a DAG), never to a running number. Status columns (for example "retired") are the only mutable cells.
- **Rationale**: [Likely] haex-crdt resolves per column by hybrid logical clock. Immutable rows with unique ids merge without conflict; running revision numbers would collide when two devices write concurrently. Integrity is never taken from the synced data: quote checks and validations are recomputed by deterministic code when a row is integrated or used.
- **Alternatives**: Sequence numbers (collide); one JSON document per page (loses column-level merge, makes history removal harder).

## R5: Permanent removal from history (FR-061) in a synchronised vault

- **Decision**: Removal is a deletion of the history rows and files plus a row in a `removed_content` table (id, kind, date, reason) so every reference shows "removed". Acceptance requires a test across two replicas, including one that was offline.
- **Rationale**: [Certain] haex-crdt keeps delete markers and prunes them after `DELETE_MARKER_RETENTION_DAYS` = **90** days (`storage/maintenance.rs`; the owner remembered 30). [Certain] A device that was away longer than that gets a snapshot resync instead of resurrecting the row (`sync/resync.rs`), which removes rows the sender no longer has. [Likely] After the retention window no trace remains in the delete log. Whether deleted column values persist in the parked inbound changes, in backups or on removed devices is not shown by what was read; the vault's own device-removal text says a removed device keeps its data. The guarantee will therefore be worded as: gone from every device that syncs, delayed until markers are pruned, not from copies outside the vault's control. Archived files are device-local, so a removal must also delete the file on every device that holds it; devices that hold a file the user removed elsewhere keep it until they apply the removal (the removal row propagates and each device deletes its own copy).
- **Alternatives**: Encrypt per claim and drop the key (stronger, heavier; fallback if the test shows residue).

## R6: Source acquisition

- **Decision**: `brain-sources` offers a `FetchPort`-based archiver for web pages, local text files and git repositories (exact revision as version, FR-053), with permission per source (FR-028) and the source's access rules (FR-074). Native implementation: `reqwest` and `gix` (no shelling out to `git`). In the vault the port runs through the vault's networking so that profile grants apply.
- **Rationale**: [Likely] Pure-Rust git avoids requiring a git binary on the user's machine and keeps revision handling testable. The permission check lives in our code, not only in the host, so the CLI obeys it too.
- **Alternatives**: Shelling out to `git` and `curl` (simpler, brittle across platforms). Browser-driven fetching via the vault's agent browser (heavier; only for pages that need scripts, out of scope).

## R7: PDF text extraction

- **Decision**: Reuse what haex-vault already has: `files/extract/pdf.rs` built on `pdf-extract` 0.12 and `lopdf` 0.42, including its handling of the text operators `'` and `"`. `brain-sources` defines a `PdfTextPort`; the vault implements it with that function, extended to return an extractor version. The CLI depends on the same two crates, at the vault's versions.
- **Rationale**: [Certain] The vault has it (spec 044 US6). One extractor means one behaviour for quote checks wherever the text is produced. Keeping the original PDF next to the extracted text (FR-052) stays as planned.
- **Alternatives**: A separate PDF library (rejected: two behaviours for the same file). Moving the vault's extractor into a shared crate used by both repositories (candidate if the CLI copy grows beyond a call; decide when it hurts). OCR (out of scope).
- **Check at implementation**: Whether the extractor reproduces the formulas and multi-column text of a small fixed set of PDFs well enough for the quote check; where it does not, the claim stays unverifiable for that source and says so.

## R8: Running generated JavaScript for checks (Story 4)

- **Decision**: Run the produced code headlessly in QuickJS through `rquickjs`, with an instruction budget, memory limit and time limit, and no host access. Checks call exported pure functions (state update, energy, invariants) and compare against reference values with tolerances defined with the task.
- **Rationale**: [Likely] Deterministic, sandboxed, no dependence on Node being installed, and embedded in the process; physics simulations are numeric, so a DOM-less run is enough to check conserved quantities and known values. Rendering is not verified; the report states that (FR on unverified parts).
- **Alternatives**: Node subprocess with permission flags (most faithful to real use, not guaranteed to exist, weaker isolation). Browser engine via the vault's agent browser (heavy, flaky). Boa (pure Rust, slower and less complete). Fall back to Node only for tasks that need it, behind the same runner interface.

## R9: Model access, recording and replay

- **Decision**: `brain-run` defines `ModelPort` (structured request in, text out, plus `ModelIdentity`). A recording wrapper stores every output with identity, settings and input fingerprint (FR-043, FR-083); in replay mode it serves stored outputs and refuses live calls. The vault implements the port on `llm` and `model_jobs`; the CLI implements it against an OpenAI-compatible local endpoint (llama.cpp server) and a scripted fake for tests.
- **Rationale**: [Certain] The vault already owns model loading, one loaded local model at a time, and routes by turn (ADR-0021, ADR-0023). Brain does not load models. Recording at the port makes replay identical in the vault and the CLI.
- **Alternatives**: Calling llama.cpp directly from brain (duplicates the vault's engine and breaks the single-loaded-model rule).

## R10: Search

- **Decision**: Deterministic retrieval: structured lookup by subject and property for structured claims, SQLite FTS5 for free text, and link traversal of wiki pages. Ordering is a pure function in `brain-core::search_rank` (relevance, credibility, freshness, stable tie-break by id) and every result set includes the other side of any disagreement (spec requirement). No embeddings in this milestone.
- **Rationale**: [Likely] Most claims of this milestone's domains are structurable, so exact lookups cover them; embeddings need a model and break reproducibility. They can be added later behind the same function.
- **Alternatives**: Vector search now (non-deterministic across model versions; deferred).
- **Verified**: [Certain] The vault links `libsqlite3-sys` 0.38.2 with `bundled-sqlcipher-vendored-openssl` (via haex-crdt), whose build enables `SQLITE_ENABLE_FTS5`. The index is a device-local `_no_sync` virtual table, rebuilt from the synchronised claims. A build test in the vault will confirm it.

## R11: Languages and numbers

- **Decision**: Per-language rules (number formats, units, negation, hedges, controlled-vocabulary surface forms) as TOML data under `data/vocab/{de,en}`; code reads them, it does not hard-code language. Units use a dimension-vector table of our own with conversion factors from the data files.
- **Rationale**: Spec requires German wiki and English and German sources first, with more languages added later without code changes. Dimensional analysis is small and needs exact control for unit and tolerance checks (SC on mixed conventions).
- **Alternatives**: A general unit crate (not checked here; may replace the table if it covers the data we need without losing control over tolerance semantics).

## R12: Orchestration inside the vault's orchestrator

- **Decision**: Brain exposes `brain_solve` as one tool. Inside it, `route` selects experts for parts of the task, `split` produces parts, each part is produced with the model through the port, `combine` compares frames and assembles. The vault orchestrator of spec 068 stays above it and treats the call as a task step.
- **Rationale**: [Certain] The vault orchestrator already dispatches tasks to executors and keeps approval power with the user; a second orchestrator would duplicate that. The user sees one assistant and configures nothing per expert; experts are data (wiki, checks), not profiles. [Certain] Agent profiles in the vault are rights profiles, one active per vault, unrelated to experts.
- **Alternatives**: Experts as separate agents (rejected: matches neither the owner's goal of one system nor the vault's one-active-profile model).

## R13: Preparing later training

- **Decision**: In this milestone: `ModelIdentity` in every record (FR-083), an export of verified runs as JSON Lines with provenance and license marks (FR-084), replay and comparison across model identities available through the host (and adapter versions where supported) (FR-085), and promotion as a recorded user action (FR-086). Training itself (rejection-sampling fine-tuning on verified trajectories, one LoRA adapter per domain, gated by the eval comparison) is a later milestone in Python tooling outside the vault, on the laptop (small adapters) or the H100 cluster.
- **Rationale**: Verified runs are the natural training signal: the checks decide, not a model. Training examples teach handling of knowledge; facts stay in the wiki (FR-087), so a stale fact never lives in weights.
- **Open for that milestone**: [Guessing] Adapter loading in `llama-cpp-2` and how adapters are identified, selected per turn and hashed into the identity.

## R14: First seeding slices (spec: "chosen during planning")

- **Decision**: Order for Story 7: (1) NIST CODATA constants and SI definitions for physics and mathematics constants; (2) the ECMAScript specification and MDN web documentation for JavaScript; (3) Wikidata slices for structured facts (units, constants, dated events); (4) Wikipedia only in limited slices after the quote and license machinery is proven.
- **Rationale**: Authoritative, well-structured sources first, as the spec assumes. [Likely] Wikidata is CC0 and MDN text is share-alike licensed; both must be re-verified against the live license text at acquisition time, and the license status in the wiki records what was actually found, not what is remembered here.
- **Alternatives**: Wikipedia first (large, mixed quality, share-alike obligations).

## R15: Knowledge base independent of the model; use by other agents

- **Decision**: `brain-kb` is a facade over `brain-core`, `brain-store` and `brain-sources` with **no dependency on any model or on `brain-run`**. It offers reading (ask, search, show origin, disagreements) and proposing, each call carrying an `Actor`. The assistant's own model and the model-driven helpers (reading free text into structure, wording, conflict candidates, solving tasks) live in `brain-run` and call `brain-kb` like any other client. Other agents use the same interface through the vault's MCP server and the vault's own agents (`contracts/knowledge-access.md`). Access is a new rights group `knowledge` in agent profiles (off, read, read and propose), off by default.
- **Rationale**: [Certain] The owner asked for it. [Certain] The vault already routes external agents through `mcp_server` with per-profile grants (ADR-0005) and has the pattern of a rights group (`memory`, ADR-0029). That ADR deliberately closes the memory to external agents because pages steer later conversations; the same reasoning applies to the wiki, whose content comes from third-party sources, so results are marked as quoted data (FR-092) and read access is a separate grant. Proposals from other agents enter intake as unrated proposals attributed to them (FR-091), never integrated directly.
- **Alternatives**: Exposing only the assistant's tools (rejected: couples access to one model). Opening the wiki to external agents with write access (rejected: bypasses intake).

## Open items to settle before or during implementation

1. Quote verification on a device without the archive: exact wording of the states shown to the user (FR-093); on-demand retrieval from the holding device is a later option (R3).
2. Two-replica removal test including an offline device, and what the parked inbound changes retain (R5).
3. Confirm FTS5 with a build test in the vault (R10).
4. PDF extraction quality on the fixed fixture set; shared crate if the CLI copy grows (R7).
5. Adapter loading in the vault's llama.cpp binding (later milestone) (R13).
6. Design of the `knowledge` rights group and its UI in the vault's profile pages (R15); belongs to the vault pull requests.
