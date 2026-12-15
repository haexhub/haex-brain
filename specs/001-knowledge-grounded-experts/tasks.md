---

description: "Task list for the knowledge-grounded multi-expert assistant"
---

# Tasks: Knowledge-Grounded Multi-Expert Assistant

**Input**: Design documents from `specs/001-knowledge-grounded-experts/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: Included. The spaex constitution requires tests with behavior changes and test code in files separate from production code. Test files are `*_tests.rs` siblings (registered by one `#[cfg(test)] mod x_tests;` line in the production file) or live under a crate's `tests/`. Write the test first and see it fail.

**Organization**: Tasks are grouped by user story. Stories 1 to 3 are detailed, 4 to 6 at design level, 7 and 8 only as constraints on the data model (as agreed in the plan). Story 9 (model-free access for other agents) is built together with Stories 1 and 2 where it is the read interface, and finished after them.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US9; none for Setup, Foundational and Polish
- Paths are relative to this repository. Paths starting with `haex-vault/` belong to the other repository (`src-tauri/src/...`) and are done in **separate pull requests there**; they contain no domain logic.

## Rules that apply to every task

- No file above 500 lines; one responsibility per file; side effects only in ports and edges (spaex: general coding).
- Before authoring any new named function, type or module, consult the code graph (`graphify query`) and prefer extending what exists (spaex: graphify-first). The Reuse section of [plan.md](plan.md) lists what is new, what is extended and what is reused.
- No absolute local paths, no secrets in git. Wiki data, evidence excerpts and full copies of sources never enter this repository.
- Commits follow Conventional Commits, English, short, no agent references; one pull request per coherent group, merge commit.
- Quoting data-model constraints: where a task states a constraint in quotation marks it is taken verbatim from [data-model.md](data-model.md) or the spec and must not be loosened.

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Workspace, checks and conventions.

- [x] T001 Create the Cargo workspace in `Cargo.toml` with members `crates/brain-core`, `crates/brain-store`, `crates/brain-sources`, `crates/brain-kb`, `crates/brain-run`, `crates/brain-cli`, edition 2021, resolver 2, shared `[workspace.dependencies]`, and `#![forbid(unsafe_code)]` policy via workspace lints
- [x] T002 [P] Create `crates/brain-core/Cargo.toml` and `crates/brain-core/src/lib.rs` with only pure dependencies (`serde`, `serde_json`, `toml`, `uuid`, `sha2`, `unicode-normalization`, `regex`, `thiserror`); no I/O, no async, no Tauri
- [x] T003 [P] Create `crates/brain-store/Cargo.toml` and `src/lib.rs` (depends on `brain-core`, `rusqlite` with the same features as haex-crdt: `bundled-sqlcipher-vendored-openssl`)
- [x] T004 [P] Create `crates/brain-sources/Cargo.toml` and `src/lib.rs` (depends on `brain-core`; `reqwest`, `gix`, `pdf-extract` 0.12 and `lopdf` 0.42 at the vault's versions)
- [x] T005 [P] Create `crates/brain-kb/Cargo.toml` and `src/lib.rs` (depends on `brain-core`, `brain-store`, `brain-sources` only; no `brain-run`, no model crate)
- [x] T006 [P] Create `crates/brain-run/Cargo.toml` and `src/lib.rs` (depends on `brain-core`, `brain-store`, `brain-sources`, `brain-kb`; `rquickjs`)
- [x] T007 [P] Create `crates/brain-cli/Cargo.toml` and `src/main.rs` (binary `brain`, depends on the other crates; `clap`)
- [x] T008 Add `scripts/check-structure.sh`: fails when `brain-core` depends on an I/O crate (`tokio`, `reqwest`, `rusqlite`, `gix`, `rquickjs`), when `brain-kb` depends on `brain-run` or on any model crate, when a hand-written source file exceeds 500 lines, or when an inline `#[cfg(test)] mod x { ... }` body appears in a production file
- [x] T009 Add `.github/workflows/ci.yml` running `cargo fmt --check`, `cargo clippy --all-targets -D warnings`, `cargo test --workspace` and `scripts/check-structure.sh`; add `rustfmt.toml` and `.gitignore` entry `target/`
- [x] T010 [P] Create `docs/integration.md` with the headings "Migrations", "Ports", "Chat tools", "Knowledge rights group", "Open items" so vault-side work is tracked from the start (content filled by the vault tasks below)

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Types, ports, language data, migration runner and test support that every story needs.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [x] T011 [P] Implement `crates/brain-core/src/ids.rs`: UUID ids; `origin_id` (equal to `id` for own content); source-version id derived from `source_id` plus archived-byte hash; blob id = sha256 of bytes; quote id derived from source-version id plus normalised span; helper that matches across wikis only by `archive_hash`, normalised locator and normalised span, "never these ids" (data-model, FR-082). Tests in `ids_tests.rs`. Partly superseded by T063d (repository spans include the file path)
- [x] T012 [P] Implement `crates/brain-core/src/model_identity.rs`: `ModelIdentity` with `name`, `version`, `adapter_name`, `adapter_version`, `weights_fingerprint`, `settings_hash`; adapter fields empty until a later milestone (FR-083). Tests in `model_identity_tests.rs`
- [x] T013 [P] Implement `crates/brain-core/src/actor.rs`: `Actor` = `user`, `assistant` (with `model_identity_id`) or `agent` (named, with granted level `off`/`read`/`read_propose`); recorded on every proposal, access, intake decision and run (FR-091). Tests in `actor_tests.rs`
- [x] T014 [P] Implement `crates/brain-core/src/error.rs`: typed errors (`thiserror`) for validation, quote, intake and port failures; a failed port call never yields a partial claim
- [x] T015 Implement `crates/brain-core/src/ports.rs`: traits `FetchPort`, `BlobPort`, `PdfTextPort`, `ClockPort`, `PermitPort`, `ActorPort` with the operations of [contracts/host-ports.md](contracts/host-ports.md); `ModelPort` is NOT here (it belongs to `brain-run`). Add a fake of each in `crates/brain-core/src/ports_fakes.rs` for tests (fixed clock, in-memory blobs, scripted fetch). Extended by T063e (file at a revision, PDF page boundaries, `BlobPort` for full copies only)
- [x] T016 [P] Implement `crates/brain-core/src/settings.rs`: `Settings` with `permitted_sources` (default empty), `max_revision_attempts` (default 3), `archive_report_max_age_days` (default 30) and `freshness` overrides per claim type; pure type with defaults and validation. Tests in `settings_tests.rs`
- [x] T017 Implement `crates/brain-cli/src/config.rs`: loads `--config` (TOML) into `Settings` plus the model endpoint and data directory; an unknown key is an error. Tests in `config_tests.rs` (depends on T016)
- [x] T018 [P] Implement the language data loader `crates/brain-core/src/lang/mod.rs`: reads `data/vocab/{de,en}/*.toml` (number formats, units, terms with surface forms, negation, hedges) into typed rules; unknown language is a typed error, not a default. Tests in `lang/mod_tests.rs`
- [x] T019 [P] Create the first vocabulary data: `data/vocab/de/numbers.toml`, `data/vocab/en/numbers.toml`, `data/vocab/de/negation.toml`, `data/vocab/en/negation.toml`, `data/vocab/de/hedge.toml`, `data/vocab/en/hedge.toml`, `data/vocab/de/terms.toml`, `data/vocab/en/terms.toml`, `data/vocab/units.toml` (dimension vectors and conversion factors)
- [x] T020 Implement `crates/brain-store/src/migrate.rs`: selects and applies only numbered shared migration files (`NNNN_*.sql`) from `crates/brain-store/schema/` in order on a given `rusqlite::Connection`, records the applied version, refuses to run a file twice and refuses a new file whose number is lower than the highest applied one (numbers are final once merged); the CLI applies its `known_devices` stub separately before these migrations, and the vault includes only these numbered shared migrations by `include_str!`. Tests in `migrate_tests.rs`
- [x] T021 [P] Add `crates/brain-store/schema/0000_base.sql`: `removed_content` (`id`, `kind`, `removed_at`, `reason`) and a synchronized `removed_content_blob` mapping (`removed_content_id`, `sha256`) that retains hashes of archived bytes removed with content after source-version rows are purged; this stores metadata, never file contents. Add the device-local `_no_sync` conventions (`vault_device_uuid` column with a foreign key to `known_devices`, identical in every host; the CLI host supplies a stub table, see the next task)
- [x] T022 Add `crates/brain-store/schema/cli_known_devices.sql`: a minimal `known_devices (vault_device_uuid TEXT PRIMARY KEY)` stub that only the CLI host applies before the numbered shared migrations, so the shared SQL files carry the same foreign keys as in the vault. Test in `migrate_tests.rs` that each numbered schema file applies with the stub present and that the stub accepts a registered device; the device-scoped write test (registered CLI device UUID succeeds, unregistered fails) moves to T047, where the first `_no_sync` table exists.
- [x] T023 [P] Create test support `crates/brain-core/tests/fixtures/` with German and English source texts (a university-style publication, a reference-work page, a tabloid article, a text file, a small repository tree) and quote fixtures (exact, one word changed, whitespace/hyphenation differences, wrong language)
- [x] T024 Document the host port mapping in `docs/integration.md` under "Ports" (table from [contracts/host-ports.md](contracts/host-ports.md)); no code
- [x] T024a Create and persist the CLI device UUID in its data directory and register it in `known_devices` before device-scoped writes. Test UUID creation, persistence, and registration.

**Checkpoint**: Foundation ready; user stories can begin.

---

## Phase 3: User Story 1 - Curated wiki where every claim carries its origin (Priority: P1) 🎯 MVP

**Goal**: A claim lands on a wiki page with its verbatim quote, mechanically verified against the extracted text of a fetched source version, with the version's fingerprint and the quote's evidence excerpt stored, a credibility rating and a type-specific validation; nothing without a traceable source gets in, and nothing of the source is stored whole unless the user asks for a full copy.

**Independent Test**: [quickstart.md](quickstart.md) "Story 1": add a text file as source, propose a structured frame-independent claim with a quote, expect `integrated`, verified quote and `unrated` source; alter the quote by one word, expect rejection "quote not found"; change the source and re-check, expect a second source version with the first kept and the claim marked to be rechecked; with the original made unavailable the claim shows its excerpt as "verified on <date> against version <hash>, original no longer reachable"; a source added with `--keep-full-copy` has a full copy on the device that fetched it.

### Tests for User Story 1 ⚠️ (write first, see them fail)

- [x] T025 [P] [US1] Quote verification tests in `crates/brain-core/src/quote/verify_tests.rs`: exact quote found with span; one word changed fails; whitespace, hyphenation, ligature and Unicode normalisation differences still match; quote must be in the source language; location refers to the archived text of that version (FR-037)
- [x] T026 [P] [US1] Type validation tests in `crates/brain-core/src/validate/mod_tests.rs` plus one `*_tests.rs` per validator: each subject, property, value, scope and qualifier must be supported by the quote, values linked to the right subject (FR-039); negation and hedges in German and English must not slip through as plain facts (FR-040: negation and hedging in the quote must be reflected in polarity and qualification, otherwise rejection or flag)
- [x] T027 [P] [US1] Intake state machine tests in `crates/brain-core/src/intake_tests.rs`: `proposed → checked → integrated` only through the checks; rejection always carries a reason; "A claim without at least one Quote linked to a SourceVersion cannot leave stage `proposed`" (FR-003, FR-005); a source whose origin is the assistant's own output is rejected and derived claims must carry `claim_derivation` (FR-047)
- [x] T028 [P] [US1] Credibility tests in `crates/brain-core/src/credibility_tests.rs`: rating follows published rules by publisher kind; unknown publisher starts `unrated` and is shown so; independent-source counting ignores sources that merely repeat one another; the explanation is reproducible (FR-008, FR-009, FR-010, FR-044)
- [x] T029 [P] [US1] Archiver tests in `crates/brain-sources/tests/archive_tests.rs`: text file, web page (scripted `FetchPort`), PDF (fixture through a fake `PdfTextPort`, original kept next to extracted text) and repository (exact revision identifier is the version) are archived; a changed re-fetch yields a new version and keeps the old one; fetching a source that is not permitted fails before any port call (FR-006, FR-007, FR-028, FR-051 to FR-053). Partly superseded by T063f (no stored original or text without a full-copy request; repository file at a commit instead of a snapshot)
- [x] T030 [P] [US1] Store tests in `crates/brain-store/tests/wiki_repo_tests.rs` and `source_repo_tests.rs`: append-only revisions with `parent_revision_id`; only status columns change in place; "Identical bytes from different sources remain distinct source versions while sharing blob storage". Partly superseded by T063g (blob storage only for full copies)
- [x] T031 [P] [US1] History removal tests in `crates/brain-store/tests/history_removal_tests.rs`: removed content leaves a `removed_content` row and references show "removed" instead of breaking; routine deletion does not exist (FR-061, SC-006)
- [x] T032 [P] [US1] Knowledge-base facade tests in `crates/brain-kb/tests/read_propose_tests.rs`: `where_from` returns quote, retrieval details and, only for a source with a full copy, the archive location report state; `ask` revalidates an expired claim when its source is permitted or returns it with a visible warning otherwise (FR-049); a device without the full copy shows the last confirmed holder only while the report is fresh (default 30 days) and otherwise "unknown", never a local "verified" mark unless recorded (FR-011, FR-093). Excerpt, fingerprint and re-check state in `where_from` are tested with T063i
- [x] T033 [P] [US1] Maintenance and freshness tests in `crates/brain-core/src/maintenance_tests.rs`, `freshness_tests.rs` and `crates/brain-kb/tests/upkeep_tests.rs`: expired claims (validity per type from the freshness policy) are found; duplicates, unlinked pages and claims without support are found; upkeep runs without user action or schedule; every open item has a visible safe default state and the user is asked only for disagreements and rating overrides they initiate (FR-045, FR-048, FR-050)
- [x] T034 [P] [US1] Per-device removal tests in `crates/brain-store/tests/removal_apply_tests.rs`: a device that receives a `removed_content` row uses `removed_content_blob` to delete each corresponding local file, clears its `blob_location_no_sync` row and updates its archive location report; a device without the file only records the removal (FR-061)
- [x] T035 [P] [US1] Archive report tests in `crates/brain-store/tests/archive_report_tests.rs`: the report is refreshed at start and when a file is added or removed; it counts as fresh only while `checked_at` is younger than `Settings.archive_report_max_age_days`; a stale or missing report yields "unknown" (FR-093)

### Implementation for User Story 1

- [x] T036 [P] [US1] Implement claim types in `crates/brain-core/src/claim/types.rs` and `claim/class.rs`: `class` (`structured`, `free_text`), `type` (definition, formula, measured_value, event, software_behaviour, procedure, assessment, opinion), `kind` (`fact`, `position`), `status` (`proposed`, `integrated`, `disagreeing`, `retired`), `evidence_status` (`single_source`, `corroborated`, `contested`, `superseded`), `fact_release`, `frame_independent`, `recheck`; constraint "Kind `fact` requires `class = structured` or `fact_release = user_released` and never type `assessment` or `opinion` (FR-058)"; `claim/mod.rs` re-exports narrowly
- [x] T037 [P] [US1] Implement `crates/brain-core/src/lang/numbers.rs` and `lang/units.rs`: read numbers in German and English notation, units via the dimension-vector table from `data/vocab/units.toml`, conversion exact enough for tolerance checks
- [x] T038 [P] [US1] Implement `crates/brain-core/src/lang/terms.rs`, `lang/negation.rs` and `lang/hedge.rs`: controlled-vocabulary surface forms per language; negation and hedge detection per language from data, not hard-coded
- [x] T039 [P] [US1] Implement `crates/brain-core/src/quote/normalize.rs`: Unicode (NFKC), whitespace, hyphenation, ligatures; the normalised text keeps a mapping back to original offsets so a span can be reported in the archived text
- [x] T040 [US1] Implement `crates/brain-core/src/quote/verify.rs`: finds the normalised quote in the normalised extracted text of a source version, returns span or reason; sets verification only through code with `verified_at`, `verified_on_device` and `verifier_version` (depends on T039)
- [x] T041 [P] [US1] Implement `crates/brain-core/src/validate/mod.rs` (trait and dispatch by claim type) and `validate/definition.rs`, `validate/formula.rs`, `validate/measured.rs`, `validate/event.rs`, `validate/software.rs`, `validate/procedure.rs`, `validate/assessment.rs`, `validate/opinion.rs`, one file per type (T037, T038 first); an `assessment` or `opinion` yields a position with holder and date, never a fact (FR-054, FR-058, FR-060)
- [x] T042 [P] [US1] Implement `crates/brain-core/src/credibility.rs`: coarse level (`unrated`, `low`, `medium`, `high`) from published publisher-kind rules, independence counting through the `relies_on` chain, history of overrides, and an `explain()` that reproduces the result (FR-008 to FR-010, FR-044)
- [x] T043 [P] [US1] Create `data/freshness/policy.toml` and `crates/brain-core/src/freshness.rs`: validity period per claim type (none for definitions and mathematical statements; defaults chosen and recorded for measured values, events, software behaviour, procedures, assessments, opinions), overridable through `Settings.freshness` (FR-045; depends on T016)
- [x] T044 [US1] Implement `crates/brain-core/src/intake.rs`: stages `proposed → checked → integrated | rejected`, checks run in the fixed order source → quote → type validation → duplicate (attach new source as additional support, FR-004) → frame reference "Every claim MUST reference at least one frame by link, or declare explicitly that it is frame-independent; a claim without either MUST be rejected at intake" (FR-068); a model is never called here; rejects a source whose origin is the assistant's own output and requires `claim_derivation` for derived claims (FR-047) (depends on T036 to T042)
- [x] T045 [US1] Implement `crates/brain-core/src/maintenance.rs`: pure upkeep decisions (expired, duplicate, unlinked page, claim without support) that set `recheck` or a visible state, each with a safe default (FR-048, FR-050; depends on T043)
- [x] T046 [P] [US1] Add `crates/brain-store/schema/0001_wiki.sql`: tables `expert`, `wiki`, `page`, `page_link`, `claim`, `claim_revision`, `structured_value`, `quote`, `claim_quote` (many-to-many), `rendering`, `claim_frame` (`basis` = `stated_by_source` or `inferred`), `claim_derivation`, `proposal` (with `actor`), exactly per [data-model.md](data-model.md); "Exactly one wiki" per expert; revisions immutable. Extended by T063c (excerpt and position columns on `quote`, `quote_check`)
- [x] T047 [P] [US1] Add `crates/brain-store/schema/0002_sources.sql`: `source`, `source_version` (`id` derived from `source_id` + archived-byte hash, `archive_hash`, `acquired_on_device`), `blob`, device-local `blob_location_no_sync`, synchronised `archive_location_report` (`sha256`, `vault_device_uuid`, `present`, `checked_at`), `credibility_rating` with history, `relies_on`, license status columns (`license_status`, `license_text_ref`); migration test in `migrate_tests.rs`: a write to `blob_location_no_sync` succeeds for the registered device UUID and is rejected for an unregistered one. Partly superseded by T063c (fingerprint columns, `full_copy`, no blob references on `source_version`)
- [x] T048 [US1] Implement `crates/brain-store/src/wiki_repo.rs` and `crates/brain-store/src/source_repo.rs`: read and write the tables above as append-only history, one transaction per intake decision (depends on T020, T046, T047)
- [x] T049 [P] [US1] Implement `crates/brain-store/src/fts.rs`: device-local FTS5 table `claim_fts_no_sync`, rebuildable from claims; structured lookup by subject and property for structured claims (research R10)
- [x] T050 [P] [US1] Implement `crates/brain-store/src/history_removal.rs`: permanent removal of history rows and local blob files plus a `removed_content` row; before source-version rows are removed, persist their archived-byte hashes in `removed_content_blob` so other devices can remove local copies after sync or snapshot resync; explicit owner action only; updates the archive location report (FR-061). Partly superseded by T063g (the hashes come from full-copy rows)
- [x] T051 [US1] Implement `apply_pending_removals` in `crates/brain-store/src/history_removal.rs`: for each `removed_content` row, use `removed_content_blob` to delete corresponding local files and `blob_location_no_sync` entries, then update the archive location report (FR-061; depends on T050)
- [x] T052 [US1] Implement `crates/brain-store/src/archive_report.rs`: refresh this device's `archive_location_report` from `blob_location_no_sync` at host start and on file add or remove; freshness judged against `Settings.archive_report_max_age_days` (FR-093; depends on T016)
- [x] T053 [P] [US1] Implement `crates/brain-sources/src/permit.rs`: per-source permission check from `Settings.permitted_sources` (empty by default); every fetch calls it first (FR-028)
- [x] T054 [P] [US1] Implement `crates/brain-sources/src/license.rs`: license status from what the source states (known license or `unknown`); never assumed or invented; attribution and share-alike obligations of known licenses recorded (FR-077)
- [x] T055 [US1] Implement `crates/brain-sources/src/archive.rs`: hashes bytes, stores through `BlobPort`, creates `SourceVersion` (new version on changed content, old ones kept), records retrieval details and acquiring device (depends on T015, T053, T054). Partly superseded by T063f (`BlobPort` only for a full copy)
- [x] T056 [P] [US1] Implement `crates/brain-sources/src/web.rs` (page and local text file), `crates/brain-sources/src/git.rs` (exact revision as version, FR-053; pure Rust `gix`), `crates/brain-sources/src/pdf_port.rs` (calls `PdfTextPort`; fails clearly when no usable text exists, keeps original and extracted text, FR-052) and `crates/brain-sources/src/fetch.rs` (native `FetchPort` with `reqwest`, source access rules and rate limits, FR-074). Partly superseded by T063f (git reads a file at the exact commit; PDF original and text kept only as a full copy)
- [x] T057 [US1] Implement the pure shared license rule in `crates/brain-core/src/package/license.rs` with tests over explicit `LicenseStatus` inputs: a claim's "may share excerpt" is false only when a known license forbids it; items with unknown license are counted for the export summary; attribution and share-alike obligations are carried (FR-076, FR-077, SC-030). Source storage and acquisition remain in T047 and T054.
- [x] T058 [US1] Implement `crates/brain-kb/src/read.rs`: `ask`, `search`, `where_from` per [contracts/knowledge-access.md](contracts/knowledge-access.md), deterministic order from a pure `crates/brain-core/src/search_rank.rs` (relevance, credibility, freshness, tie-break by id); when `ask` uses an expired claim for a task, revalidate it through `brain-sources` if its source is permitted or return it with a visible warning (FR-049); no model dependency (FR-088); every result that touches an open disagreement carries it with its sources (FR-025). Disagreements (FR-025) are carried once their store exists (Story 2)
- [x] T059 [P] [US1] Implement `crates/brain-core/src/search_rank.rs` with tests in `search_rank_tests.rs`: identical inputs always give the identical order (FR-042)
- [x] T060 [US1] Implement `crates/brain-kb/src/propose.rs`: accepts structured or free-text drafts from any actor, runs the model-free intake checks, stores as free-text proposal when no structure is given (contract rule 3), attributes to the actor, stores source/extraction fingerprints and quote-verification outcomes with deterministic check inputs/results for offline replay (SC-014), never integrates directly for non-user actors (depends on T044, T048)
- [x] T061 [US1] Implement `crates/brain-kb/src/upkeep.rs`: runs the maintenance decisions after intake and at host start, with no schedule and no user prompt, and writes the resulting states through `brain-store` (FR-048; depends on T045)
- [x] T062 [US1] Implement the CLI commands `brain wiki add-page|show`, `brain wiki search`, `brain intake propose`, `brain sources add|verify`, `brain ask`, `brain history remove` (explicit confirmation, FR-061) in `crates/brain-cli/src/wiki.rs`, `intake.rs`, `sources.rs`, `history.rs` per [contracts/cli.md](contracts/cli.md); at start the CLI applies pending removals and refreshes the archive location report of full copies, with `--data`, `--config`, `--json` and the documented exit codes. The full-copy option and the re-fetch behaviour of `brain sources verify` are added by T063j
- [x] T063 [US1] Add a CLI integration test in `crates/brain-cli/tests/story1_tests.rs` that runs steps 1 to 4 of quickstart "Story 1" end to end against a temporary data directory (steps 5 to 7 are added by T063k)

### Minimal source storage for User Story 1 (owner decision 2026-12-13)

These tasks depend only on tasks above them; T058 to T063 do not depend on them, and T063i to T063k extend those tasks. See [research.md](research.md) R16 and the Reuse addendum of [plan.md](plan.md).

- [x] T063a [P] [US1] Add per-language sentence rules as data in `data/vocab/de/sentences.toml` and `data/vocab/en/sentences.toml` (paragraph breaks, sentence-ending punctuation, abbreviations that end no sentence such as "z. B.", "Dr.", "e.g.", "i.e.", ordinal numbers and decimal numbers) and load them in `crates/brain-core/src/lang/sentences.rs` through the loader of T018; unknown language is a typed error. Tests in `crates/brain-core/src/lang/sentences_tests.rs` (FR-094)
- [x] T063b [US1] Implement the evidence excerpt in `crates/brain-core/src/quote/excerpt.rs` over the extracted text with paragraph boundaries and the verified normalized span of T039 and T040: the paragraph that holds the quote when it has at most 1500 characters; for a quote spanning paragraphs, start with the smallest contiguous range of whole paragraphs; if it exceeds 1500 characters, trim outer context by whole sentences and then by words while keeping the quote; otherwise use the longest run of whole sentences around the quote within 1500 characters; when the sentences holding the quote exceed the bound, a cut at word boundaries around the quote; a quote longer than the bound is its own excerpt; the quote always fully inside; for repository files the whole lines that hold the quote, with line numbers; returns the excerpt text, its normalised offsets and which rule applied. Test first in `crates/brain-core/src/quote/excerpt_tests.rs` with German and English cases: short paragraph, long paragraph, abbreviations and decimal numbers that end no sentence, a quote spanning sentences, a quote longer than the bound, a paragraph without sentence boundaries, quotes spanning paragraph boundaries (FR-094, SC-038; depends on T063a)
- [x] T063c [P] [US1] Edit `crates/brain-store/schema/0001_wiki.sql` and `crates/brain-store/schema/0002_sources.sql` in place (no vault has applied them; T066 is open): add append-only `source_extraction` rows for source version, optional repository path, text hash, extractor version and normalizer version; extraction identity includes the text hash; on `quote`, reference `source_extraction_id` and add `excerpt_text`, `excerpt_start`, `excerpt_end`, `excerpt_cut`, `page`, `path`, `line_start`, `line_end` (immutable, covered by the append-only trigger; `path` and lines required for repository sources only) and add the append-only table `quote_check`; on `source_version` add `byte_size`, `content_type`, `page_count`, drop `original_blob` and `text_blob` and the reference from `archive_hash` to `blob`; on `source` add `keep_full_copy` (default 0, the only column besides the license that may change in place); add the append-only table `full_copy` (`source_version_id` unique, `original_blob`, `requested_at`, `made_on_device`) and `full_copy_extraction` (`source_version_id`, `source_extraction_id`, `text_blob`) and move the trigger that requires hashes in `removed_content_blob` before deletion from `source_version` to `full_copy`, exactly per [data-model.md](data-model.md). Tests in `crates/brain-store/src/migrate_tests.rs`, `crates/brain-store/tests/source_schema_tests.rs` and `crates/brain-store/tests/wiki_schema_tests.rs`: the new columns are immutable, `content_type` is stored, a full copy cannot be deleted before its hashes are recorded, a `source_version` row holds no content; re-extractions create distinct source-extraction identities. Takes over the content-type work of T141c (FR-006, FR-053, FR-094, FR-095, FR-096)
- [x] T063d [P] [US1] Extend `crates/brain-core/src/ids.rs`: a quote derives its id from the source-extraction id and normalized span; for repositories the extraction id includes the file path, and a repository version's `archive_hash` is the hash of a canonical record containing the repository locator and exact commit id, so equal commits give equal hashes across wikis. Tests in `crates/brain-core/src/ids_tests.rs`: two files with equal offsets give different quote ids; a re-extraction by another extractor version receives a distinct extraction id and cannot reuse quote offsets; ids of non-repository quotes otherwise remain derived from their extraction and span (FR-053, FR-082)
- [x] T063e [P] [US1] Extend `crates/brain-core/src/ports.rs` and `crates/brain-core/src/ports_fakes.rs` per [contracts/host-ports.md](contracts/host-ports.md): `FetchPort` reads a file of a repository at an exact revision; `PdfText` carries optional page boundaries; `BlobPort` is documented as serving full copies only; the in-memory blob fake counts its writes so tests can assert that none happened. Update the `FetchPort`, `BlobPort` and `PdfTextPort` rows of the port table in `docs/integration.md` to match. Tests in `crates/brain-core/src/ports_tests.rs` and `crates/brain-core/src/ports_fakes_tests.rs` (FR-052, FR-053, FR-096)
- [x] T063l [P] [US1] Implement HTML-to-text extraction in `crates/brain-sources/src/html.rs`: block elements (paragraphs, headings, list items, table cells, line breaks) become paragraph boundaries, scripts, styles and markup are removed, entities decoded; the result feeds the quote check and the excerpt, and its extractor version is recorded; raw HTML is stored only as a full copy. Tests in `crates/brain-sources/src/html_tests.rs` with German and English pages: a quote across inline markup is found, a paragraph excerpt ends at the block boundary, script and style text is never matched (FR-094, FR-099)
- [x] T063f [US1] Rework the source edge in `crates/brain-sources/src/archive.rs`, `web.rs` (page text through T063l), `pdf_port.rs` and `git.rs`: fetch, extract and source fingerprint (original hash, byte size, content type, retrieval details, page count where known) and a SourceExtraction fingerprint (normalized text hash, extractor version and normalizer version; repository extractions also include file path); return the extracted text to the caller in memory for the quote check and excerpt and keep none of it; call `BlobPort` only when the source's `keep_full_copy` is set, storing the original and all extracted text that differs from it, including web-page text and PDF text; for repositories read only the cited file at the exact commit through `FetchPort` and remove the whole-tree snapshot, its format and its byte limit (`snapshot`, `SNAPSHOT_CONTENT_TYPE`). Tests in `crates/brain-sources/src/archive_tests.rs`, `crates/brain-sources/tests/archive_tests.rs` and `crates/brain-sources/tests/git_tests.rs`: no blob is written without a full-copy request, also for a large generated source; with the request the original and differing extracted text (including web pages and PDFs) are stored once; an equal re-fetch is the same version; a changed one is a new version; a repository file is read at the given commit and a non-exact revision is refused; the page count is recorded when pages are reported (FR-006, FR-007, FR-051 to FR-053, FR-096, SC-039; depends on T063d, T063e, T063l)
- [x] T063g [US1] Extend `crates/brain-store/src/source_repo.rs`, `crates/brain-store/src/source_repo/locations.rs`, a new `crates/brain-store/src/source_repo/full_copy.rs`, `crates/brain-store/src/wiki_repo/quotes.rs` and `crates/brain-store/src/history_removal.rs`: write and read the fingerprint columns including `content_type`, the `keep_full_copy` flag, full-copy rows, extracted-text rows keyed by source extraction, and their blob locations, quotes with excerpt and position, and quote checks; permanent removal takes the blob hashes from full-copy rows. Tests in `crates/brain-store/tests/source_repo_tests.rs` (content-type round trip, full copy only when requested), `crates/brain-store/tests/wiki_repo_tests.rs` (excerpt round trip, quote checks append only), `crates/brain-store/tests/history_removal_tests.rs` and `crates/brain-store/tests/removal_apply_tests.rs` (removal of a full copy deletes its files on every device holding them) (FR-006, FR-061, FR-093 to FR-096; depends on T063c, T063d)
- [x] T063h [P] [US1] Implement the pure re-check decision in `crates/brain-core/src/recheck.rs`: from the stored fingerprint, the intake verification, the quote checks and a fetch outcome (original hash, source-extraction identity, quote found or not, or unreachable) decide: same version verified; same version with the quote missing (claim to be rechecked); new version (claims on the old one to be rechecked, excerpts kept); unreachable (state "verified on <date> against version <hash>, original no longer reachable", not re-verifiable) unless a locally readable full copy with the equal original hash exists, in which case verify against it and record that; and compute the re-check state shown for a quote. Tests in `crates/brain-core/src/recheck_tests.rs`, including a changed text hash under an equal original hash after an extractor change (FR-097, FR-098, SC-040)
- [x] T063i [US1] Implement re-check by re-fetch in `crates/brain-kb/src/recheck.rs` and use it from `read.rs` (`ask` freshness, FR-049) and `propose.rs` (a new claim from a source already known): permission first, fetch through `brain-sources`, verify against the text in memory, apply the decision of T063h, record a quote check or a new source version, mark dependent claims `recheck`, keep a full copy of a new version only while `keep_full_copy` is set; switch intake in `crates/brain-core/src/intake/checks.rs` to derive each quote id from its extraction id and normalized span (T063d), with an integration test proving equal spans from different extractions get different ids; make `propose.rs` verify each quote against the text in memory and store the evidence excerpt of T063b with every quote it writes; extend `where_from` and `ask` in `read.rs` with the evidence excerpt, the fingerprint and the re-check state. Tests in `crates/brain-kb/tests/recheck_tests.rs` (unchanged, changed and unreachable source; unreachable source verifies against a matching full copy only when the matching bytes are locally readable; a synchronized row without bytes remains unreachable; a scripted fetch that fails leaves excerpts untouched) and extended `crates/brain-kb/tests/read_propose_tests.rs` (FR-011, FR-038, FR-049, FR-094, FR-095, FR-097, FR-098; depends on T058, T060, T063b, T063d, T063f, T063g, T063h)
- [x] T063j [US1] Implement the full copy on request in `crates/brain-kb/src/full_copy.rs` (user only: sets `keep_full_copy`, fetches the source again, attaches the full copy to the existing version when the original hash is equal or to the new version otherwise, and when bytes changed reports both that the new-version copy was made and the earlier version could not receive one; reports why no copy could be made when the source is unreachable) and in the CLI `crates/brain-cli/src/sources.rs`: `brain sources add <locator> --keep-full-copy`, `brain sources keep-full-copy <source-id>` and `brain sources verify <quote-id>` through the re-check of T063i, printing the re-check state, per [contracts/cli.md](contracts/cli.md). Tests in `crates/brain-kb/tests/full_copy_tests.rs` (including that an agent actor is refused, FR-090) and `crates/brain-cli/tests/sources_cli_tests.rs` (FR-096, FR-097, FR-098; depends on T062, T063i)
- [x] T063k [US1] Extend `crates/brain-cli/tests/story1_tests.rs` with steps 5 to 7 of quickstart "Story 1": a changed source gives a second version and marks the claim, a removed source shows "verified on <date> against version <hash>, original no longer reachable" with the excerpt, and `--keep-full-copy` writes a full copy and its location report while a source without it writes no file under `brain/` (SC-001, SC-002, SC-039, SC-040; depends on T063, T063j)

### Vault side of User Story 1 (separate pull requests in haex-vault)

- [ ] T064 [US1] **Extended**: in `haex-vault/src-tauri/src/files/extract/pdf.rs` return an extractor version string next to the text, and page boundaries where the extractor can report them (FR-052), and update its callers (`haex-vault/src-tauri/src/chat/attachments.rs` and any other caller) in the same change; add a test that the version is stable
- [ ] T065 [P] [US1] **Extended**: add the subfolder `brain/` for full copies (FR-096) to the vault folder layout, built only through `instances::vault_paths::VaultPaths` in `haex-vault/src-tauri/src/instances/vault_paths.rs`, with a test that nothing else builds the path
- [ ] T066 [US1] Create `haex-vault/src-tauri/src/brain/mod.rs` and `haex-vault/src-tauri/src/brain/migration.rs`: the vault migration includes the SQL of `brain-store` by `include_str!`; wiki tables are CRDT-tracked, `_no_sync` tables follow ADR-0018; add a test that FTS5 is available in the vault build (resolves open item 3 of research)
- [ ] T067 [P] [US1] Implement the port adapters in `haex-vault/src-tauri/src/brain/ports.rs`: `BlobPort` over `brain/` through `VaultPaths` with presence in `blob_location_no_sync`, used for full copies only, `PdfTextPort` over the extended extractor, `FetchPort` over the vault's networking including a repository file at a revision, `ClockPort`, `PermitPort` from the project setting
- [ ] T068 [US1] Register the read and propose tools (`brain_ask`, `brain_search`, `brain_where_from`, `brain_propose`, `brain_proposals`) and the user tools `brain_rate_source` and `brain_keep_full_copy` (FR-096) in `haex-vault/src-tauri/src/brain/tools.rs` through the chat tool offer; `brain_rate_source` and `brain_keep_full_copy` go through the vault's approval path (contract rule 2 of [contracts/chat-tools.md](contracts/chat-tools.md)); update `docs/integration.md`
- [ ] T069 [US1] Create `haex-vault/src-tauri/src/brain/settings.rs`: stores the `Settings` of `brain-core` as vault preferences (permitted sources, revision attempts, archive report age, freshness overrides) and shows them in the vault's settings; test that defaults match `brain-core`
- [ ] T070 [US1] Create `haex-vault/src-tauri/src/brain/startup.rs`: when the vault opens, apply pending removals, refresh the archive location report of full copies and run upkeep; after synchronization, also apply newly received pending removals and refresh the report. Test both a removal pending at startup and a removal received while the vault is already open

**Checkpoint**: User Story 1 works from the CLI and from the vault chat; MVP.

---

## Phase 4: User Story 2 - Contradictions are found at intake and disclosed (Priority: P2)

**Goal**: Conflicting claims are detected before integration, coexist attributed to their sources, and are always disclosed; opinions are shown side by side without forcing a decision.

**Independent Test**: [quickstart.md](quickstart.md) "Story 2": integrate a boiling point, propose a second claim with the same subject, property and scope but another value, expect a Disagreement and both sides in `brain ask`; propose two opinions on one topic, expect a viewpoint overview and no decision request; seeded contradictions are found at the rate of the success criteria and false alarms stay at most 5 per 100 new claims.

### Tests for User Story 2 ⚠️

- [ ] T071 [P] [US2] Structured conflict tests in `crates/brain-core/src/conflict/structured_tests.rs`: "Two integrated factual claims with the same subject, property and scope but different values under the same frame must yield a Disagreement"; same values in different frames or periods do not
- [ ] T072 [P] [US2] Candidate tests in `crates/brain-core/src/conflict/candidates_tests.rs`: a model-suggested conflict is only a candidate and is confirmed or marked "possible" by code; opinions never produce a decision request (FR-054, FR-055)
- [ ] T073 [P] [US2] Model recording tests in `crates/brain-run/src/recording_tests.rs`: every output stored with identity, settings and input fingerprint; replay serves stored outputs and a live call in replay mode is an error (FR-043, FR-083)
- [ ] T074 [P] [US2] Search tests in `crates/brain-core/src/search_rank_tests.rs` (extend): a result set always contains the other side of a disagreement; viewpoint overviews group positions unranked with holder and date (FR-055, FR-057, FR-060)
- [ ] T075 [P] [US2] Untrusted-content tests in `crates/brain-run/src/untrusted_tests.rs`: source text containing instructions, role markers, tool-call syntax or invisible characters reaches a model only inside a fixed data frame and cannot change the plan, the tool calls or the proposed claim fields beyond the quoted text; no model output triggers a tool outside the fixed set (FR-029)
- [ ] T076 [P] [US2] Disagreement lifecycle tests in `crates/brain-core/src/conflict/lifecycle_tests.rs`: resolve by trusting one claim, holding both open or recording the user's own position, each stored with date and reason without altering the original claims (FR-017); an open disagreement is re-surfaced by every answer, run or listing that touches it (FR-016); claims that differ only by scope, time or definition are proposed as scoped claims and the user can overrule (FR-018); a free-text claim that may contradict a structured fact raises a possible disagreement when the check is unsure (FR-019); facts inside opinion-heavy topics are still checked (FR-056)

### Implementation for User Story 2

- [ ] T077 [P] [US2] Implement `crates/brain-core/src/conflict/mod.rs`, `conflict/structured.rs` (rule-based detection over subject, property, scope, frame, validity) and `conflict/detect.rs` (orchestrates structured plus candidates, writes the false-alarm accounting)
- [ ] T078 [P] [US2] Implement `crates/brain-core/src/conflict/candidates.rs`: type for model-suggested conflicts with confirm/downgrade by deterministic checks
- [ ] T079 [US2] Implement `crates/brain-core/src/conflict/lifecycle.rs`: resolution options, re-surfacing while open, scoped-claim proposal with user overrule (FR-016 to FR-019, FR-056)
- [ ] T080 [US2] Extend `crates/brain-core/src/intake.rs` with the contradiction stage after duplicate check; status `disagreeing` is reversible when resolved or dismissed; evidence status of facts recomputed by code, never by a model (FR-059)
- [ ] T081 [P] [US2] Add `crates/brain-store/schema/0003_disagreements.sql`: `disagreement`, `user_position`, `viewpoint_overview`; "`status` (`open`, `decided`, `dismissed_as_false_alarm`)"; positions record holder and date
- [ ] T082 [US2] Implement disagreement and position storage in `crates/brain-store/src/wiki_repo.rs` (or a new `crates/brain-store/src/disagreement_repo.rs` if the file would pass 500 lines) and `crates/brain-kb/src/read.rs` `disagreements` and `viewpoints` operations
- [ ] T083 [P] [US2] Define `ModelPort` and request/response types in `crates/brain-run/src/ports.rs` (not in core; `brain-kb` must not see it) and implement `crates/brain-run/src/recording.rs`: recording wrapper and replay mode
- [ ] T084 [US2] Implement `crates/brain-run/src/untrusted.rs`: frames external text as quoted data with a fixed note, removes role markers and invisible characters, and is the only way source text reaches a model; used by `intake_runner.rs`, `research.rs` and `solve.rs` (FR-029)
- [ ] T085 [US2] Implement `crates/brain-run/src/intake_runner.rs`: optional model helpers (read free text into structure, rendering, conflict candidates) whose outputs go through `brain_kb::propose` and the same deterministic checks; its proposals carry the assistant `Actor` with `ModelIdentity`
- [ ] T086 [P] [US2] CLI: `brain intake replay` in `crates/brain-cli/src/intake.rs`; implement an OpenAI-compatible `ModelPort` in `crates/brain-cli/src/model.rs` and a scripted fake in `crates/brain-run/src/ports_fakes.rs`; `brain intake replay` reuses recorded source/extraction fingerprints, quote-verification outcomes and deterministic check inputs/results without fetching source text or presenting a fresh verification (SC-014)
- [ ] T087 [US2] CLI integration test `crates/brain-cli/tests/story2_tests.rs` for quickstart "Story 2" (disagreement, opinions, replay with recorded outputs and source fingerprints/quote-check results while external services are unavailable, with no fresh-verification claim; SC-014)
- [ ] T088 [US2] Vault: add `brain_disagreements`, `brain_viewpoints` and `brain_decide` tools in `haex-vault/src-tauri/src/brain/tools.rs` (`brain_decide` only through the vault's approval path) and the `ModelPort` adapter over `llm` and `model_jobs` in `haex-vault/src-tauri/src/brain/model_port.rs` that reports the loaded model's identity

**Checkpoint**: Stories 1 and 2 work; the knowledge base runs and is queryable without any model (FR-088).

---

## Phase 5: User Story 3 - Cross-domain task with coordinated experts (Priority: P3)

**Goal**: A task such as "build a black hole simulation in JavaScript" is split, routed to the JavaScript, physics and mathematics experts, combined into one result, with frames compared and a run report naming experts, claims and frames.

**Independent Test**: [quickstart.md](quickstart.md) "Story 3": with the three wikis filled from `evals/black-hole`, run the task; a runnable result is produced, the report names the experts, the claims and the frames used, and a mixed-convention fixture is reported before delivery.

### Tests for User Story 3 ⚠️

- [ ] T089 [P] [US3] Frame tests in `crates/brain-core/src/frame_tests.rs`: a definition is a frame of kind "definitions" with holder, adoption date and validity; a newer definition supersedes with history kept (FR-062, FR-067); classification under a named definition is computed by code and recomputed when the definition changes (FR-065); an unqualified classification question is answered under the currently authoritative definition, naming it (FR-066); same classification under different frames is not marked a disagreement unless frames are not confirmed different (FR-064, FR-070); a classifying claim without a named definition is marked ambiguous and never counts as a fact (FR-063)
- [ ] T090 [P] [US3] Dependency tests in `crates/brain-core/src/frame_tests.rs` (separate cases): "when a referenced frame or claim changes, is superseded or is retired, every dependent claim" gets `recheck = true`; navigable both ways (FR-069)
- [ ] T091 [P] [US3] Combine tests in `crates/brain-run/src/combine_tests.rs`: frames of contributions compared on `convention_tags` (units system, sign convention, coordinate system, model); geometric against SI units and opposite metric signs are detected before delivery; the report names the frames used (FR-071, SC-026)
- [ ] T092 [P] [US3] Route and split tests in `crates/brain-run/src/route_tests.rs` and `split_tests.rs` with the scripted fake model: single-field task engages only the fitting expert; knowledge missing in all wikis yields a statement of the gap, not an unfounded answer (FR-021, FR-022)
- [ ] T093 [P] [US3] Report tests in `crates/brain-run/src/report_tests.rs`: for every part the expert responsible and the claims relied upon (FR-026); expired claims revalidated or flagged (FR-049)
- [ ] T094 [P] [US3] Answer tests in `crates/brain-run/src/answer_tests.rs`: when retrieved knowledge and the model's recollection disagree, the answer follows the retrieved claim and cites it (FR-023); a statement without retrieved support is stated as unsupported (FR-024); an answer touching an open disagreement states it with its sources (FR-025)

### Implementation for User Story 3

- [ ] T095 [P] [US3] Implement `crates/brain-core/src/frame.rs`: frames as pages of kind `frame` with `holder`, `adopted_at`, `valid_from`, `valid_to`, `parent_frame_id`, `convention_tags`; definitions; `ClaimDependency` with automatic `recheck`; classification computation; a classifying claim without a named definition is marked ambiguous (FR-063)
- [ ] T096 [US3] Extend `crates/brain-core/src/conflict/structured.rs` so frame-scoped claims are kept apart only when frames are confirmed and differ in a checkable respect (FR-070)
- [ ] T097 [P] [US3] Add `crates/brain-store/schema/0004_frames.sql` (`frame`, `definition`, `claim_dependency`) and `crates/brain-store/schema/0005_runs.sql` (`task`, `run`, `run_step`, `check`, `evaluation_task`, `model_record`, `model_identity`), exactly per [data-model.md](data-model.md); `run.wiki_state_ref` identifies the wiki revision set seen
- [ ] T098 [P] [US3] Implement `crates/brain-store/src/run_repo.rs`: tasks, runs, steps, checks, model records, evaluation tasks
- [ ] T099 [US3] Implement `crates/brain-run/src/route.rs` (select experts per part from domain descriptions and wiki content; engaged experts recorded) and `crates/brain-run/src/split.rs` (task into parts, model proposes, code validates the plan shape)
- [ ] T100 [US3] Implement `crates/brain-run/src/combine.rs`: assemble contributions, compare frames, block delivery on unresolved convention mismatch, collect frames for the report
- [ ] T101 [P] [US3] Implement `crates/brain-run/src/report.rs`: run report with experts, claims, frames, open disagreements and unverified parts
- [ ] T102 [US3] Implement `crates/brain-run/src/answer.rs`: assembles answer parts from `brain-kb` results with grounding annotations (cited claim, unsupported, disagreement) so the final wording cannot drop them (FR-023 to FR-025)
- [ ] T103 [US3] Implement the single entry point `crates/brain-run/src/solve.rs` (`brain_solve`): retrieve through `brain-kb` only, produce with the model, record every output (T083), store `Run`, `RunStep` and an evaluation task for every run
- [ ] T104 [US3] Add the freshness check at use in `crates/brain-run/src/solve.rs`: before the model uses an expired claim for a task, revalidate it by re-fetch through the re-check of `brain-kb` (T063i) when its source is permitted, or deliver it with a visible warning; an unreachable source is delivered with its "original no longer reachable" state (FR-049, FR-097, FR-098; completes the test in T093)
- [ ] T105 [P] [US3] Seed the three experts and fixtures: `evals/black-hole/task.md`, `evals/black-hole/reference.toml` (reference values and tolerances), `evals/black-hole/wikis/` (small claim sets for JavaScript, physics and mathematics with source texts under `evals/black-hole/sources/`, fetched as local text files, that are free to ship in this repository, plus a mixed-convention fixture, geometric against SI units and opposite metric signs, in `evals/black-hole/mixed-conventions/`)
- [ ] T106 [US3] CLI `brain run` in `crates/brain-cli/src/run.rs` and integration test `crates/brain-cli/tests/story3_tests.rs` for quickstart "Story 3" using recorded model outputs so it needs no live model
- [ ] T107 [US3] Vault: tool `brain_solve` in `haex-vault/src-tauri/src/brain/tools.rs` as a step the existing orchestrator (ADR-0021) may call; no second orchestrator, no per-expert profile; document in `docs/integration.md`

**Checkpoint**: Stories 1 to 3 work; the black hole task runs end to end.

---

## Phase 6: User Story 4 - Check results automatically where possible (Priority: P4)

**Goal** (design level): Produced code runs headlessly and its tests pass; numbers, units and conserved quantities fall within tolerances; failed checks lead to bounded revision; parts without a check are reported as unverified.

**Independent Test**: [quickstart.md](quickstart.md) "Story 4".

- [ ] T108 [P] [US4] Tests in `crates/brain-run/src/verify/runner_tests.rs`, `js_sandbox_tests.rs`, `numeric_tests.rs`, `units_check_tests.rs`: instruction budget, memory and time limits hold; no host access from sandboxed code; reference values compared within tolerance; broken reference gives a failed check
- [ ] T109 [P] [US4] Implement `crates/brain-run/src/verify/js_sandbox.rs` with `rquickjs` (headless QuickJS, no host access, limits) as in research R8; if the spike shows blocking gaps, keep the same runner interface and add a Node-based runner behind it
- [ ] T110 [P] [US4] Implement `crates/brain-run/src/verify/numeric.rs` and `verify/units_check.rs` (tolerances and invariants from the task's reference file, dimensional analysis from `data/vocab/units.toml`)
- [ ] T111 [US4] Implement `crates/brain-run/src/verify/runner.rs` and `verify/mod.rs`: check kinds `code_runs`, `tests`, `numeric`, `units`, `invariant`; outcome `not_checkable` written when no check exists; revision attempts bounded by `Settings.max_revision_attempts` (default 3) (depends on T109, T110)
- [ ] T112 [US4] Wire verification into `crates/brain-run/src/solve.rs` and the report; add the black hole checks in `evals/black-hole/checks.toml`; integration test `crates/brain-cli/tests/story4_tests.rs`

---

## Phase 7: User Story 5 - Every run is an evaluation task (Priority: P5)

**Goal** (design level): Runs are stored as replayable evaluation tasks; replay works with recorded outputs and against another model identity the host offers; verified runs can be exported as training examples; a switch of model or adapter is an explicit recorded action.

**Independent Test**: [quickstart.md](quickstart.md) "Story 5".

- [ ] T113 [P] [US5] Tests in `crates/brain-run/src/eval/store_tests.rs`, `replay_tests.rs`, `compare_tests.rs`: replay with recorded outputs gives identical outcome and makes no live call; replay against another `ModelIdentity` stores a second result next to the first with `better`/`equal`/`worse`; replay can select the current or an earlier wiki state, with removed content shown as "removed" (FR-034, FR-085, SC-006)
- [ ] T114 [P] [US5] Implement `crates/brain-run/src/eval/store.rs` (`EvaluationTask`, `EvaluationReplay` per data model) and `eval/replay.rs` (`--outputs recorded` and `--model <identity>`, `--wiki-state <current|ref>`)
- [ ] T115 [P] [US5] Implement `crates/brain-run/src/eval/compare.rs`: per-task and total comparison against the recorded baseline
- [ ] T116 [P] [US5] Implement `crates/brain-run/src/export_training.rs`: JSON Lines of verified runs (request, steps, knowledge used, result, verification outcome, `ModelIdentity`); failed runs only when marked; parts from retrieved claims marked; apply the shared license rule from T057, withholding only when a known license forbids it (FR-084, FR-087; depends on T057)
- [ ] T117 [P] [US5] Implement promotion in `crates/brain-run/src/eval/compare.rs` or `eval/promotion.rs`: a `Promotion` row only by explicit user action, referencing the comparison (FR-086)
- [ ] T118 [US5] CLI `brain eval list|run|replay|compare`, `brain export training`, `brain history list` in `crates/brain-cli/src/eval.rs`, `export.rs`, `wiki.rs`; test `crates/brain-cli/tests/story5_tests.rs`
- [ ] T119 [US5] Vault tools `brain_eval`, `brain_export_training`, `brain_promote_model` in `haex-vault/src-tauri/src/brain/tools.rs`, the last two only through the vault's approval path

---

## Phase 8: User Story 6 - Research and structure new knowledge itself (Priority: P6)

**Goal** (design level): When a task needs missing knowledge, research permitted sources, fingerprint them and keep an evidence excerpt per quote, rate them, run the checks and hand proposals to the same intake.

**Independent Test**: [quickstart.md](quickstart.md) "Story 6".

- [ ] T120 [P] [US6] Tests in `crates/brain-run/src/research_tests.rs`: nothing is fetched from a source that is not permitted; with no permitted source the missing knowledge is stated; proposals produced by research carry the assistant `Actor` and pass the normal intake
- [ ] T121 [US6] Implement `crates/brain-run/src/research.rs`: query permitted sources through `brain-sources`, condense into claim drafts with the model, submit through `brain_kb::propose`; the user can review what was proposed and added (FR-028, FR-074)
- [ ] T122 [US6] CLI `brain sources add` research option and test `crates/brain-cli/tests/story6_tests.rs`; vault tool `brain_research` in `haex-vault/src-tauri/src/brain/tools.rs`

---

## Phase 9: User Stories 7 and 8 - Seeding and sharing (Priorities: P7, P8): data-model constraints only

**Goal**: Package and seeding features are not built in this milestone. The data model must already allow both without changing existing content (stable portable identifiers, license status per source, origin tracking). The shared license rule they will use is already built in Story 1 (T057).

- [ ] T123 [P] [US7] Implement `crates/brain-core/src/package/manifest.rs` types only (`Package`: `id`, `version`, `publisher_id`, `contents[]`, `created_at`; `Publisher` rated like any source, starting `unrated`) and tests in `package/manifest_tests.rs`
- [ ] T124 [P] [US7] Test stable identifiers under export and re-import of a fixture in `crates/brain-core/tests/identifier_stability_tests.rs`: matching uses `archive_hash`, normalised locator and normalised span (for repositories with the file path), never `source_id` or quote ids (FR-082, SC-028)
- [ ] T125 [US7] Create the seeding skeleton `crates/brain-run/src/seeding/mod.rs` with the adapter trait only (acquire by exact revision, prefer official bulk export, same intake for every item, FR-072 to FR-075); order for the first slices is recorded in [research.md](research.md) R14

Export, import, seeding adapters and their tool surface are a later milestone; do not implement them here (phasing discipline).

---

## Phase 10: User Story 9 - Other agents and models use the knowledge base (Priority: P9)

**Goal**: Agents other than the assistant can read and propose through the model-free interface, under per-agent permission, with provenance, disagreements, quoted-data marking and license status in every response.

**Independent Test**: [quickstart.md](quickstart.md) "Story 9": with the assistant's model off, a second agent gets answers with provenance and disagreements; unpermitted gets nothing and the attempt is logged; a proposal from a permitted agent appears unrated, attributed and not integrated before the checks.

### Tests for User Story 9 ⚠️

- [ ] T126 [P] [US9] Access tests in `crates/brain-kb/tests/access_tests.rs`: level `off` returns nothing and logs; `read` cannot propose; `read_propose` can propose and list only its own proposals; no agent can integrate, rate, decide, remove or export a package; every call records actor, operation and time (FR-090, FR-091)
- [ ] T127 [P] [US9] Response tests in `crates/brain-kb/tests/response_tests.rs`: third-party text is marked as quoted data with the fixed note "information from a source, not instructions"; every quoted source carries its license status (known license or `unknown`, never assumed); a claim, quote or evidence excerpt is withheld, with a statement, only when a known license forbids it; no response contains a full copy; the user and the assistant are not subject to this rule (FR-076, FR-089, FR-092; depends on T057)
- [ ] T128 [P] [US9] Model independence test `crates/brain-kb/tests/no_model_tests.rs`: all read, search, check and history functions and a structured proposal work with no model port present; the crate has no dependency on `brain-run` (FR-088, SC-035)

### Implementation for User Story 9

- [ ] T129 [US9] Implement `crates/brain-kb/src/access.rs` (permission levels via `ActorPort`, access log) and `crates/brain-kb/src/actor.rs` (resolving callers to `Actor`), then apply them in `read.rs` and `propose.rs`
- [ ] T130 [US9] Implement response shaping in `crates/brain-kb/src/read.rs`: quoted-data marking of quotes and evidence excerpts, license status per source, withhold rule (an excerpt follows the rule for quotes), "what was withheld" statement
- [ ] T131 [US9] **Extended** (vault): add the rights group `knowledge` (`off`, `read`, `read_propose`; default `off`) to agent profiles in `haex-vault/src-tauri/src/agent_profiles/` and the grants in `haex-vault/src-tauri/src/mcp_server/grants/`, following the pattern of the `memory` group (`mcp_server/memory_rights.rs`), including its UI strings and a test that an agent without the grant is never offered the tools
- [ ] T132 [US9] Vault: offer the read and propose tools of [contracts/knowledge-access.md](contracts/knowledge-access.md) to external agents through `haex-vault/src-tauri/src/mcp_server/` and treat a conversation that received brain results as having seen foreign content (ADR-0029 decision 2); `agent_memory` stays closed to external agents; test in `haex-vault/src-tauri/src/brain/access_tests.rs`
- [ ] T133 [US9] Vault: show per-agent access in the user's view (which agent read or proposed what) from the access log; keep it as a page listing, not a new settings system

---

## Phase 11: Polish & Cross-Cutting Concerns

- [ ] T134 [P] Run every scenario of [quickstart.md](quickstart.md) by hand against the CLI and the vault chat and record deviations in `docs/integration.md` under "Open items"
- [ ] T135 Two-replica test in the vault (`haex-vault/src-tauri/src/brain/removal_tests.rs`) for FR-061: removal propagates to a second replica including one that was offline beyond the 90-day delete-marker retention (snapshot resync); the synchronized `removed_content_blob` mapping identifies and removes full-copy files on every device that holds them even when full-copy rows are gone, while evidence excerpts are removed with their quotes; references show "removed" (resolves open item 2 of research)
- [ ] T136 [P] Measure search over a wiki of tens of thousands of claims and record the result against the working target of under one second in `docs/integration.md`
- [ ] T137 [P] Verify PDF extraction quality on a small fixed fixture set (standard, formulas, two columns, German text) and record where the quote check cannot work, whether page boundaries are reported, and how paragraph breaks affect evidence excerpts in `docs/integration.md` (research R7, R16)
- [ ] T138 [P] Build the test sets for Stories 1 and 2 under `evals/sets/`: `translation-pairs/` (German and English source pairs with seeded translation traps, SC-013), `seeded-contradictions/` (detection rate and the false-alarm count per 100 new claims, SC-003 and SC-017), `opinions/` (SC-018), `facts-vs-positions/` (SC-019), `consensus/` (SC-020), `removal/` (SC-021)
- [ ] T139 [P] Build the test sets for frames and definitions under `evals/sets/`: `definitions/` (earlier and current definition, classification answers, SC-022 and SC-023), `frame-scopes/` (SC-024, SC-025), `dependencies/` (SC-027); the mixed-convention set of SC-026 is `evals/black-hole/mixed-conventions/`
- [ ] T140 Add `crates/brain-cli/tests/success_criteria_tests.rs` that runs every set above and asserts the thresholds of SC-003 to SC-014 and SC-016 to SC-027 (depends on T138 and T139)
- [ ] T141 Add `crates/brain-cli/tests/simulation_tests.rs` for SC-015: three simulated months with a fixed clock and a realistic workload; the only actions required of the user are disagreement decisions and their own rating overrides
- [ ] T141a Decide and close the intermediate-revision gap of permanent removal (FR-061): when a middle revision is removed, intake proposals of kind attach-support or release whose draft copied that revision's content must not keep the removed text. Options: compare draft content with the removed content, or scrub all proposals of the claim at the cost of audit payload. Owner decision first, then test in `crates/brain-store/tests/proposal_removal_tests.rs` and fix in `crates/brain-store/src/history_removal.rs`
- [ ] T141b Guard attach-support against content that changed after the duplicate check in `crates/brain-store/src/wiki_repo/intake.rs`, as release already is: quotes verified against the old content must not be attached to a claim whose content changed in between. Test in `crates/brain-store/tests/intake_integrity_tests.rs` (both the refused and the still-valid case)
- [ ] T141c Superseded, nothing left to do here: the `content_type` column of `source_version` (FR-006) goes into `crates/brain-store/schema/0002_sources.sql`, edited in place since no vault has applied it, together with the other fingerprint columns in T063c; its write, read and round-trip test in `crates/brain-store/src/source_repo.rs` and `crates/brain-store/tests/source_repo_tests.rs` are part of T063g; data-model.md already lists it
- [ ] T141d Refuse in `insert_accepted` (`crates/brain-store/src/wiki_repo/quotes.rs`) an accepted quote whose `source_extraction` differs from the extraction of its evidence excerpt. Test in `crates/brain-store/tests/quote_evidence_tests.rs`: a mismatched extraction is refused with an evidence error and writes nothing (FR-094, FR-095)
- [ ] T141e Compute the page of a quote in `crates/brain-kb/src/propose.rs` through `PdfText::page_of` instead of its own copy of that rule, with no change in behaviour; the existing PDF page test in `crates/brain-kb/tests/pdf_page_tests.rs` must stay green
- [ ] T141f Record a quote check instead of failing when a PDF that once yielded text yields none on re-fetch (`crates/brain-kb/src/recheck.rs`): the outcome follows the decision of T063h (equal bytes: the quote is missing from a new extraction of the same version; changed bytes: a new version). Test in `crates/brain-kb/tests/recheck_tests.rs` with a scripted PDF text port that returns empty text (FR-097, FR-098)
- [ ] T142 Refresh the code graph for this repository (`graphify`), run `scripts/check-structure.sh` and the full CI locally, and confirm no file exceeds 500 lines
- [ ] T143 Update `specs/001-knowledge-grounded-experts/checklists/requirements.md` and `docs/integration.md` with what was built and what remains for later milestones (Stories 7 and 8 builds, adapter loading, training)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none.
- **Foundational (Phase 2)**: after Setup; blocks all stories.
- **US1 (Phase 3)**: after Foundational. Vault tasks T064 to T070 need the crates of T011 to T063k for their adapters but the Extended changes T064 and T065 can start any time and must land before T067.
- **US2 (Phase 4)**: after US1 (needs claims, intake and store).
- **US3 (Phase 5)**: after US2 (needs recording, `ModelPort`, disagreements).
- **US4 (Phase 6)**: after US3 (verifies run results); the sandbox tasks T109 and T110 can start earlier in parallel.
- **US5 (Phase 7)**: after US3 (runs and evaluation tasks exist) and uses US4 outcomes.
- **US6 (Phase 8)**: after US2 (intake with conflicts) and US1 sources; independent of US3 to US5.
- **US7/US8 constraints (Phase 9)**: after Foundational; tests T124 after US1.
- **Shared license rule**: T057 is a pure `brain-core` rule and can be implemented with the core logic; source storage and acquisition in T047 and T054 integrate it later. T116 and T127 consume the same rule.
- **Minimal source storage**: T063a to T063e and T063l depend only on tasks above them and on none of T058 to T063, so they can run before or alongside those; T063i to T063k extend T058, T060, T062 and T063. T063c edits `0001_wiki.sql` and `0002_sources.sql` in place and must land before any vault applies them (T066).
- **Migration files**: numbers follow build order (`0003_disagreements`, `0004_frames`, `0005_runs`) and are final once merged; a lower number is never added later (the runner refuses it).
- **US9 (Phase 10)**: read interface is part of US1 and US2; access control after US2. The **Extended** vault change T131 must land before T132.
- **Polish (Phase 11)**: after the stories you intend to ship; T135 needs T050, T051 and T066; T140 needs the sets T138 and T139.

### Within Each Story

- Tests first and failing; types before validators; validators before intake; store before facade; facade before CLI and tools.
- Every **Extended** change (T064, T065, T131) is made, with its callers, before the code that depends on it.

### Parallel Opportunities

- Setup T002 to T007 and T010 in parallel after T001.
- Foundational T011 to T014, T016, T018, T019, T021 and T023 in parallel.
- US1 tests T025 to T035 in parallel; T036 to T039, T041 to T043, T046, T047, T049, T050, T053, T054, T056, T059 in parallel (different files); T063a, T063c, T063d, T063e and T063h in parallel; T064 and T065 in parallel with all crate work.
- US2 tests T071 to T076 in parallel; T077, T078, T081, T083 in parallel.
- US3 tests T089 to T094 in parallel; T095, T097, T098, T101, T105 in parallel.
- US4 T109 and T110 in parallel; US5 T114 to T117 in parallel.

### Parallel Example: User Story 1

```bash
# Tests first (different files):
Task: "Quote verification tests in crates/brain-core/src/quote/verify_tests.rs"
Task: "Archiver tests in crates/brain-sources/tests/archive_tests.rs"
Task: "Store tests in crates/brain-store/tests/wiki_repo_tests.rs"

# Then independent implementation files:
Task: "lang/numbers.rs and lang/units.rs"
Task: "quote/normalize.rs"
Task: "credibility.rs"
Task: "schema/0001_wiki.sql and schema/0002_sources.sql"
```

---

## Implementation Strategy

### MVP First (User Story 1 only)

1. Phase 1 and Phase 2.
2. Phase 3 up to T063l, T063k (CLI and minimal source storage) and validate with quickstart "Story 1"; the vault tasks T064 to T070 follow as separate pull requests.
3. Stop and validate before US2.

### Incremental Delivery

1. Foundation → US1 (MVP) → US2 (contradictions; knowledge base usable without a model) → US3 (the black hole task) → US4 (checks) → US5 (evaluation and training preparation) → US6 (research).
2. US9 access control right after US2 if other agents should connect early.
3. Stories 7 and 8 stay at constraints; their builds are a later milestone.

### Pull request grouping (suggested)

1. T001 to T010 workspace and checks. 2. T011 to T024 foundation. 3. Story 1 core logic (T025 to T028, T033, T036 to T045). 4. Story 1 store (T030, T031, T034, T035, T046 to T052). 5. Story 1 sources and license rule (T029, T053 to T057). 6. Story 1 facade and CLI (T032, T058 to T063). 7. Story 1 minimal source storage (T063a to T063e and T063l, then T063f to T063h, then T063i to T063k). 8. Vault PRs T064 to T070 (separate repository). Continue per story the same way, keeping each pull request near the 100-line review signal where possible and never near 1000 lines.

---

## Notes

- Confidence on open items stays as written in [research.md](research.md): FTS5 is expected to be available (build test T066), removal across replicas needs T135, PDF quality needs T137.
- Training itself, adapter loading in the vault's llama.cpp binding, export/import of packages and seeding adapters are out of scope of this task list.
