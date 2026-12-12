# Research: Knowledge-Grounded Multi-Expert Assistant

Decisions that the plan rests on. Confidence tags: **[Certain]** read or verified in code or documents, **[Likely]** strong inference, **[Guessing]** to be settled by a spike before the dependent work starts. Open items are collected at the end.

## R1: Language and crate layout

- **Decision**: Rust, as a workspace of five crates: `brain-core` (pure), `brain-store`, `brain-sources`, `brain-run`, `brain-cli`.
- **Rationale**: The owner wants haex-brain inside haex-vault, whose core is Rust. A pure core crate can be tested without a vault, run deterministically in evals, and reused by the CLI. [Certain: vault `src-tauri` is Rust, 500 LoC rule and test-file separation apply.]
- **Alternatives**: Python (first choice before the vault decision; cannot be embedded in the vault core; kept for offline training tooling only). One big crate (rejected: no enforceable purity boundary). WASM extension (rejected, R2).

## R2: Core module of haex-vault, not an extension

- **Decision**: Brain is a core module of haex-vault (`src-tauri/src/brain/`), a thin layer over the crates through ports. No WASM extension.
- **Rationale**: [Certain] The WASM backend of an extension calls host methods from `BACKEND_METHODS` only, which excludes network, files and models by design (`bridge/backend_methods.rs`). The frame of an extension can reach them with permission, but needs an open window, while research, rechecks and upkeep run without one. [Certain] `model_jobs` give extensions 1 to 4 steps with a model chosen by the host; brain needs the exact model and adapter identity in every record and replay of recorded outputs. [Certain] `llm` has no LoRA support (no match for "lora" in `llm`, `chat`, `model_jobs`), so adapter loading is core work in a later milestone.
- **Alternatives**: Extension with iframe frame and WASM backend (rejected for the reasons above; its sandbox and signed distribution benefit third-party add-ons, not a core feature of a single owner). Developing directly in haex-vault (possible; rejected for now to keep spec, tests and evals independent; reversible because the vault layer holds no logic).

## R3: Storage

- **Decision**: Wiki, sources metadata, runs and evaluation tasks in tables of the vault database, shipped as plain SQL migrations from `brain-store`. Archived source versions (original file, extracted text) as content-addressed files under `brain/` in the vault folder. The full-text index is a device-local, rebuildable table, not synchronised.
- **Rationale**: [Certain] Vault data is one encrypted SQLite file synchronised through haex-crdt; device-local data follows ADR-0001. Content addressing (sha256) makes duplicate archives impossible and the identifier verifiable. A derived index must not be replicated or it would conflict with itself and bloat the sync.
- **Alternatives**: Private Git repository (earlier idea; dropped because the vault gives encryption, sync and history of its own). Reusing `agent_memory` pages (rejected: no verified quotes, different semantics; only the `[[Title]]` link convention is adopted). Vector database (not needed in this milestone, R10).
- **Open**: Whether `file_sync` replicates the `brain/` subfolder across devices or only the database does; if files do not sync, other devices hold claims whose archived source is absent and must show "archive not on this device" (see Open items).

## R4: Identifiers and CRDT fit

- **Decision**: Stable portable identifiers: random UUID for claims, pages, frames and sources (carried in packages as `origin_id`); content-derived identifiers for source versions (sha256 of the archived bytes) and quotes (source version + normalised span). History tables are append-only; a revision points to its parent revision (a DAG), never to a running number. Status columns (for example "retired") are the only mutable cells.
- **Rationale**: [Likely] haex-crdt resolves per column by hybrid logical clock. Immutable rows with unique ids merge without conflict; running revision numbers would collide when two devices write concurrently. Integrity is never taken from the synced data: quote checks and validations are recomputed by deterministic code when a row is integrated or used.
- **Alternatives**: Sequence numbers (collide); one JSON document per page (loses column-level merge, makes history removal harder).

## R5: Permanent removal from history (FR-061) in a synchronised vault

- **Decision**: Removal is a deletion of the history rows and files plus a row in a `removed_content` table (id, kind, date, reason) so every reference shows "removed". Acceptance requires a test across two replicas.
- **Rationale**: [Certain] haex-crdt keeps a delete log of deleted rows with retention pruning (`crdt/cleanup`), so row deletions propagate. [Guessing] Whether deleted column values persist anywhere (delete log payload, sync park, backups, removed or offline devices) is not shown by what was read; the vault's own removal doc states that a removed device keeps its data. Therefore the guarantee will be stated honestly: gone from every device that syncs, not from copies outside the vault's control.
- **Alternatives**: Encrypt per-claim and drop the key (stronger, heavier; kept as a fallback if the test shows residue).

## R6: Source acquisition

- **Decision**: `brain-sources` offers a `FetchPort`-based archiver for web pages, local text files and git repositories (exact revision as version, FR-053), with permission per source (FR-028) and the source's access rules (FR-074). Native implementation: `reqwest` and `gix` (no shelling out to `git`). In the vault the port runs through the vault's networking so that profile grants apply.
- **Rationale**: [Likely] Pure-Rust git avoids requiring a git binary on the user's machine and keeps revision handling testable. The permission check lives in our code, not only in the host, so the CLI obeys it too.
- **Alternatives**: Shelling out to `git` and `curl` (simpler, brittle across platforms). Browser-driven fetching via the vault's agent browser (heavier; only for pages that need scripts, out of scope).

## R7: PDF text extraction

- **Decision**: Choose between `pdf-extract`/`lopdf` and a bundled `pdfium` binding in a one-day spike on a fixed set of five representative PDFs (a standard, a paper with formulas, a two-column article, a German document, a scan). Keep the original file together with the extracted text (FR-052); fail clearly when no usable text exists.
- **Rationale**: [Guessing] Pure-Rust crates are easier to ship but extract multi-column text and formulas worse than pdfium. The choice changes only `brain-sources/pdf.rs`.
- **Alternatives**: OCR (out of scope: scans are unsupported).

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
- **Open**: Whether FTS5 is available in the vault's SQLCipher build; if not, a plain inverted index table is the fallback.

## R11: Languages and numbers

- **Decision**: Per-language rules (number formats, units, negation, hedges, controlled-vocabulary surface forms) as TOML data under `data/vocab/{de,en}`; code reads them, it does not hard-code language. Units use a dimension-vector table of our own with conversion factors from the data files.
- **Rationale**: Spec requires German wiki and English and German sources first, with more languages added later without code changes. Dimensional analysis is small and needs exact control for unit and tolerance checks (SC on mixed conventions).
- **Alternatives**: A general unit crate (not checked here; may replace the table if it covers the data we need without losing control over tolerance semantics).

## R12: Orchestration inside the vault's orchestrator

- **Decision**: Brain exposes `brain_solve` as one tool. Inside it, `route` selects experts for parts of the task, `split` produces parts, each part is produced with the model through the port, `combine` compares frames and assembles. The vault orchestrator of spec 068 stays above it and treats the call as a task step.
- **Rationale**: [Certain] The vault orchestrator already dispatches tasks to executors and keeps approval power with the user; a second orchestrator would duplicate that. The user sees one assistant and configures nothing per expert; experts are data (wiki, checks), not profiles. [Certain] Agent profiles in the vault are rights profiles, one active per vault, unrelated to experts.
- **Alternatives**: Experts as separate agents (rejected: matches neither the owner's goal of one system nor the vault's one-active-profile model).

## R13: Preparing later training

- **Decision**: In this milestone: `ModelIdentity` in every record (FR-083), an export of verified runs as JSON Lines with provenance and license marks (FR-084), replay and comparison across model or adapter versions (FR-085), and promotion as a recorded user action (FR-086). Training itself (rejection-sampling fine-tuning on verified trajectories, one LoRA adapter per domain, gated by the eval comparison) is a later milestone in Python tooling outside the vault, on the laptop (small adapters) or the H100 cluster.
- **Rationale**: Verified runs are the natural training signal: the checks decide, not a model. Training examples teach handling of knowledge; facts stay in the wiki (FR-087), so a stale fact never lives in weights.
- **Open for that milestone**: [Guessing] Adapter loading in `llama-cpp-2` and how adapters are identified, selected per turn and hashed into the identity.

## R14: First seeding slices (spec: "chosen during planning")

- **Decision**: Order for Story 7: (1) NIST CODATA constants and SI definitions for physics and mathematics constants; (2) the ECMAScript specification and MDN web documentation for JavaScript; (3) Wikidata slices for structured facts (units, constants, dated events); (4) Wikipedia only in limited slices after the quote and license machinery is proven.
- **Rationale**: Authoritative, well-structured sources first, as the spec assumes. [Likely] Wikidata is CC0 and MDN text is share-alike licensed; both must be re-verified against the live license text at acquisition time, and the license status in the wiki records what was actually found, not what is remembered here.
- **Alternatives**: Wikipedia first (large, mixed quality, share-alike obligations).

## Open items to settle before or during implementation

1. Does `file_sync` replicate `brain/` files between a user's devices, or must the archive travel another way? (R3)
2. Does permanent removal leave residue in the CRDT delete log or park tables? Two-replica test required. (R5)
3. Is FTS5 available in the vault's database build? (R10)
4. PDF extraction crate by spike. (R7)
5. Whether a core module may fetch directly or must go through the vault's provider and grant layer. (Reuse addendum)
6. Adapter loading in the vault's llama.cpp binding (later milestone). (R13)
