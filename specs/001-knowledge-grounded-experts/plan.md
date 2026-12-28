# Implementation Plan: Knowledge-Grounded Multi-Expert Assistant

**Branch**: topic branches of feature `001-knowledge-grounded-experts`, one per pull request | **Date**: 2026-12-12 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/001-knowledge-grounded-experts/spec.md`

## Summary

haex-brain becomes a core part of haex-vault, but the knowledge base is deliberately independent of any language model: its crates never depend on a model, and other agents and models can read it and propose to it through the same interface the assistant's own model uses. The logic that decides things (quote verification, claim validation, conflict detection, credibility, intake, routing of results, verification, replay) is written as pure Rust in a workspace of small crates that know nothing about Tauri. haex-vault embeds those crates and supplies the ports they need: its encrypted CRDT-synchronised database for the wiki (including source fingerprints and evidence excerpts), its vault folder for the full copies a user explicitly asks for, its language models, its network access with per-source permission, and its chat as the way to operate everything. The vault is the only host (owner decision 2026-12-19); the crates' own tests run them without a vault.

The language model only proposes (structure of a claim, a rendering, a suspected conflict, a plan, code); deterministic code decides and every model output is recorded with the exact model and adapter identity. That record is also what a later training milestone consumes: verified runs can be exported as examples, and stored evaluation tasks replay against any model version, so a new adapter is promoted only on measured improvement.

Plan depth follows the earlier agreement: Stories 1 to 3 are designed in detail, Stories 4 to 6 at design level, Stories 7 and 8 only as constraints on the data model.

Story 10 (added 2026-12-22, design record [docs/plans/2026-12-22-wiki-pages-prose-design.md](../../docs/plans/2026-12-22-wiki-pages-prose-design.md)) gives a page a versioned prose text with references to claims, so the owner can read, link, tag and edit the wiki like an encyclopedia. The wiki app itself is a built-in app in the vault's launcher, specified and built in the vault; this plan covers only what the knowledge base offers it. Prose is never evidence: claims stay the only evidence, and every new claim enters through the existing intake (R18).

## Technical Context

**Language/Version**: Rust (stable, edition 2021 as in haex-vault). Repository checks use Python 3.11 or newer for standard-library TOML parsing (FR-100). The embedded libraries do not require Python.

**Primary Dependencies**: `rusqlite` (SQLite), `serde`/`serde_json`/`toml`, `uuid`, `sha2`, `unicode-normalization`, `regex`; HTTP and git through a port, with a native implementation using `reqwest` and `gix` (decision in [research.md](research.md) R6); PDF text through a port backed by `brain_sources::pdf_port::extract_pdf_text` using `pdf-extract` and `lopdf` (R7, T063n, T064); `pulldown-cmark` 0.13 without default features, in `brain-core` only, for reading page text (R18; its dependencies `bitflags` 2, `memchr` and `unicase` are already in the vault's `src-tauri/Cargo.lock`, checked 2026-12-22); `rquickjs` (QuickJS) as the headless JavaScript sandbox for checks (R8); `thiserror`. `brain-store` uses `haex-crdt` directly for host transactions (R17). In haex-vault: `llama-cpp-2` and the existing chat, `model_jobs`, `agent_profiles` and vault-folder modules, used through ports, never imported by the pure crates.

**Storage**: Tables in the vault database (SQLite, CRDT-tracked, synchronised across the user's own devices), created by migrations that ship in this repository as plain SQL. Sources are stored minimally (R16): each source version keeps a source fingerprint and each extraction keeps its text hash and extractor version; repository file extractions are separate by path. Each quote keeps an evidence excerpt of at most 1500 characters unless the quote itself is longer, when it is stored whole; both fingerprints and excerpts synchronise with the wiki. Fetched bytes and extracted text are held in memory only for the intake or re-check that fetched them. Only when the user asks to keep a full copy are the original file and all extracted text that differs from it stored, content-addressed, on the device that fetched them, in a `brain/` subfolder of the vault folder; which device holds which full copy, and the full-text index, are device-local `_no_sync` tables (ADR-0018 pattern). Users who want full copies on several devices create the vault's own sync rules. See R3, R4, R16.

**Testing**: `cargo test` per crate; test bodies in separate files (`*_tests.rs` or `tests/`), as the spaex constitution requires; fixtures for sources, quotes (German and English), validators and conflict pairs; a fake model port with recorded outputs so intake and runs are reproducible; evaluation tasks under `evals/` (the black hole task first).

**Target Platform**: Desktop first (Linux laptop with 8 GB GPU is the reference), inside haex-vault's Tauri process; the pure crates avoid platform-specific code so mobile targets of the vault stay possible.

**Project Type**: Rust workspace of library crates embedded in a desktop application as a core module; the vault is the only host.

**Performance Goals**: The quote check and structured validation of a claim run in milliseconds and never call a model; an intake of one claim is dominated by the model call. The spec sets no latency criterion; the working target is a search over a wiki of tens of thousands of claims in under one second on the reference laptop, to be confirmed by a benchmark in the evaluation set. No throughput targets beyond that for this milestone.

**Constraints**: No file above 500 lines; side effects only in ports and edges; identical inputs give identical outcomes except where a recorded model output is replayed (FR-042, FR-043); external fetching only from sources the project permitted (FR-028); the wiki, evidence excerpts and full copies of third-party sources never enter this public repository; stored source data does not grow with the size of a source unless the user keeps a full copy (FR-006, FR-096); hand-written code contains no absolute local paths; crate versions shared with haex-vault follow its `src-tauri/Cargo.lock`, and the brain crates add no second version of any crate to the vault's build (FR-100).

**Scale/Scope**: One user, three experts (JavaScript, physics, mathematics), wikis from hundreds to tens of thousands of claims, source and extraction fingerprints, and an excerpt of at most 1500 characters per quote unless the quote itself is longer; full copies only where the user asked for them.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

Two constitutions exist. The Spec Kit file `.specify/memory/constitution.md` is still the unfilled template, so it defines no gates; nothing to check there. The binding one is `.spaex/constitution.md`.

| Rule (source) | Result | How the plan meets it |
|---|---|---|
| Changes only in a repository-local worktree, reaching main through a pull request, merge commit, no squash (git-workflow, general coding) | Pass | Every change to this plan is made on a topic branch in a repository-local worktree under `.worktrees/` and delivered by pull request. Work on haex-vault is a separate series of pull requests in that repository. |
| 500 LoC as the upper boundary of hand-maintained files (general coding) | Pass | Structure below names one responsibility per file; the Reuse section lists the planned files. Generated artifacts (SQL migrations from schema, fixtures) are excluded from the assessment. |
| Tests in separate files from production code (general coding) | Pass | Every module has a `*_tests.rs` sibling registered by a `#[cfg(test)] mod` line, or lives under `tests/`. |
| Side effects at visible boundaries, pure decisions testable without database, network, filesystem or clock (general coding) | Pass | `brain-core` has no I/O dependencies; ports are traits; the clock is a port. A purity check in CI forbids I/O crates in `brain-core`. |
| Narrow public interfaces, directed dependencies, no circular imports (general coding) | Pass | Dependency direction `core ← store, sources ← kb ← run`; shared ports are declared in `brain-core`, while `ModelPort` belongs to `brain-run`. `brain-kb` has no dependency on `brain-run` or any model port, enforced by a check; the vault depends on these, never the reverse. |
| Do not abstract merely because things look similar (general coding) | Pass | Validators per claim type stay separate; shared parts are drawn out only where the rule is the same (for example the quote normaliser). |
| graphify-first authoring and reuse check (graphify, speckit-reuse-plan) | Pass | The reuse step ran before the plan; its result stands unchanged under `## Reuse`, with an addendum for what haex-vault already offers. The graph of this repository is empty until code exists and is refreshed per the principle. |
| Phasing discipline: later phases specified in advance but not implemented before their prerequisites are in use (spaex-constitution) | Pass | Stories 7 and 8 constrain the data model only; training is prepared by records and export, not implemented. |
| No secrets or absolute local paths in git (repo-safety) | Pass | Model credentials stay in the vault's own secret store; wiki, excerpts and full copies are outside the repository; paths come from the vault's path service. |
| No agent self-reference in artifacts, conventional commits (general coding, git-workflow) | Pass | Applied to every commit of this series. |
| Story 10 re-check (2026-12-22): file size, tests, purity, dependencies (general coding) | Pass | The new files are small and one responsibility each; `revisions.rs` (483 lines) and `wiki_repo.rs` (333) are not grown. Tests sit in sibling files. The parser is pure (`pulldown-cmark` does no I/O) and lives in `brain-core`, so the purity check still holds; the one new crate adds no second version of any crate to the vault tree (FR-100). |
| Constitution covers the chosen language | Gap, noted | The constitution has atoms for JavaScript, TypeScript and Python, none for Rust. The general rules above apply; adding a Rust atom is a candidate for the atoms repository, not a blocker. |

No violations; the Complexity Tracking table stays empty.

## Reuse

Reused: nothing.

Extended: nothing.

New:

- source fetcher and fingerprinter (web page, local text file, PDF, file of a code repository at an exact commit); full text held only in memory; full copy only on request
- evidence excerpt (paragraph around a quote, at most 1500 characters, cut at sentence boundaries from per-language data)
- re-check by re-fetch (same version, new version, unreachable)
- PDF text extraction
- quote normaliser and verifier
- per-language number, unit and term reader
- negation and hedge checker
- type validators (definition, formula, measured value, event, software behaviour, procedure, assessment, opinion)
- wiki store
- intake pipeline
- conflict detection
- credibility calculator and source rules
- model adapter with recording
- search (always returns both sides of a disagreement)
- orchestrator
- verification runner
- run report and evaluation store with replay
- package export and import, seeding adapters and license status
- text entry point

Candidates looked at and rejected: `normalize` (`.review-state/review_state.py:89`) and `fingerprint` (`.review-state/review_state.py:95`) serve review-state hashing, not quote or source text, and differ in invariants; `load` and `save` (`.review-state/review_state.py:130`, `:150`) only as a pattern template for atomic state files. No file grows past 500 lines; every new piece gets its own file as listed in Project Structure.

### Reuse addendum: what haex-vault already offers

The reuse step above searched this repository only. haex-vault was read afterwards; the addendum does not change the list above.

| Need | Existing in haex-vault | Decision |
|---|---|---|
| Model access, local engine | `llm` module with llama.cpp (ADR-0023), `chat` model loading, `model_jobs` (spec 055) | **Reused** through the model port; the vault stays the only place that loads models. Evaluation compares model identities the host can select in this milestone; adapter-version comparison is available only when the host already supports it. **Extended later** (training milestone): adapter loading in `llm/llamacpp`, which has no LoRA support today. |
| Chat as the way to operate | `chat/tools` (native actions, offer, domains), ADR-0006, ADR-0011 | **Extended**: register the brain tools of `contracts/chat-tools.md`; no new chat. |
| Task dispatch and parallel turns | Orchestrator of spec 068 / ADR-0021: dispatches tasks to executors, holds no power to change data | **Reused as is.** Our splitting by domain runs inside one tool call (`brain_solve`) of an executor; the vault orchestrator is not replaced and not duplicated. |
| Rights and approval of tools | `agent_profiles`, `permission::decide`, per-profile grants | **Reused**: one set of rights for the whole assistant, none per expert. Network research (FR-028) is a grant. |
| Database, CRDT, migrations | `haex-crdt` tables, device-scoped data (ADR-0001), migrations | **Reused**; wiki tables are CRDT-tracked tables added by migration. |
| Vault folder, encrypted subfolders | `instances::vault_paths::VaultPaths`, `files`, `file_sync` | **Extended**: one new subfolder `brain/` for full copies the user asks for, built only through `VaultPaths`. |
| Shared notes of agents | `agent_memory` (Markdown pages, `[[links]]`) | **Candidate, not the same thing** (owner approved keeping them separate): notes of agents versus claims with verified quotes. Only the `[[Title]]` link convention is adopted; no code is shared. |
| Network access | extension web bridge, `providers` | A core module may fetch directly (owner decision: only extensions need separate permissions). The per-source permission of FR-028 is our own rule and is enforced in `brain-sources`. |
| PDF text | `files/extract/pdf.rs` (`pdf-extract` 0.12 on `lopdf` 0.42, spec 044) | **Ported** (T063n): its per-page extraction with the spell-out of `'` and `"` lives in `brain_sources::pdf_port::extract_pdf_text`, which returns the full text, page starts and one extractor version for `SourceExtraction.extractor_version` (FR-037, FR-052). The vault's `PdfTextPort` (T064) calls it, so the vault and the crates' tests give identical text, offsets and extraction ids (R7). |
| Use by other agents and models | `mcp_server` (external agents, per-profile grants, ADR-0005), rights groups such as `memory` (ADR-0029) | **Extended**: a new rights group `knowledge` (read, propose; off by default) in `agent_profiles` and the tools of `contracts/knowledge-access.md` offered over the MCP server and to the vault's own agents. `agent_memory` stays closed to external agents; the brain's group is a separate decision. |
| Device-local data, files across devices | ADR-0018 (`*_no_sync` tables with `vault_device_uuid`), `file_sync` rules, ADR-0015 file access between devices | **Reused**: the location of full-copy files and the full-text index live in `_no_sync` tables; keeping full copies on several devices is the user's own sync rule. |

### Reuse addendum: minimal source storage (2026-12-13)

The owner's decision on source storage (spec Clarifications, Session 2026-12-13; R16) lands on code that already exists from Story 1. It is an extension of that code, not a parallel implementation.

| Need | Existing artifact | Decision |
|---|---|---|
| Fetch, extract, fingerprint | `crates/brain-sources/src/archive.rs` (`Archiver::store`), `web.rs`, `pdf_port.rs` | **Extended**: `store` keeps the fingerprint and returns the extracted text to the caller for the quote check and excerpt; it calls `BlobPort` only for a full copy. |
| Web page text | none (raw HTML was used as text); haex-vault already builds `html5ever` 0.39 | **New**: `crates/brain-sources/src/html.rs`, HTML-to-text with block elements as paragraph boundaries (FR-099), on the `html5ever` tokenizer at the version haex-vault builds, so the vault gains no new crate; no candidate existed in the workspace |
| Repositories | `crates/brain-sources/src/git.rs` (`snapshot`, `revisions`), `git_stall.rs`; timeout tests in `git_unit_tests.rs` | **Extended**: reads one file at the exact commit through `FetchPort`; the whole-tree snapshot, its serialisation format and its byte limit are removed. `revisions` stays. Remote fetches use a reqwest timeout to bound stalls and enforce a received-pack limit. |
| Ports | `crates/brain-core/src/ports.rs` (`FetchPort`, `PdfText`, `BlobPort`) | **Extended**: `FetchPort` gains reading a file of a repository at a revision; `PdfText` gains page boundaries where known; `BlobPort` serves full copies only. |
| Quote check | `crates/brain-core/src/quote/{normalize,verify}.rs` | **Extended**: excerpt generation receives extracted text with paragraph boundaries and the verified normalized span; it maps the chosen context to normalized offsets instead of trying to recover boundaries after whitespace normalization. |
| Quote ids | `crates/brain-core/src/ids.rs` | **Extended**: a quote derives its id from the source-extraction id and normalized span; repository extraction ids also include the file path. |
| Schema | `crates/brain-store/schema/0001_wiki.sql` (`quote`), `0002_sources.sql` (`source_version`, `blob`) | **Extended in place**: no vault has applied these files yet (vault task T066 is open), so they are edited rather than followed by a new migration. Once a vault applies them, changes need a new numbered file. |
| Persistence | `crates/brain-store/src/source_repo.rs`, `source_repo/locations.rs`, `wiki_repo/quotes.rs`, `history_removal.rs` | **Extended**; full-copy rows go to a new submodule `source_repo/full_copy.rs` so that `source_repo.rs` (409 lines) stays below 500. |
| Sentence rules, excerpt, re-check | none | **New**: `lang/sentences.rs` with `data/vocab/{de,en}/sentences.toml`, `quote/excerpt.rs` and `recheck.rs` in `brain-core`; `recheck.rs` and `full_copy.rs` in `brain-kb`. |

### Reuse addendum: wiki pages with prose (Story 10, 2026-12-22)

**Reused as it is**

- `Author` and `Author::of` (`crates/brain-store/src/wiki_repo/revisions.rs:40`, `:53`): who or what wrote a page version (FR-101).
- `exists`, `timestamp`, `uuid`, `parse_enum` (`crates/brain-store/src/codec.rs`): page saves use the host's `CrdtTransaction` (T063v), and write the version and derived rows atomically in that transaction (FR-107). Do not use `with_savepoint` or a raw connection; neither participates in the host's CRDT stamping and sync.
- The removed-content check in `append_revision` (`revisions.rs:171`) and `removal_marker`, `resolve` (`crates/brain-store/src/history_removal.rs:42`, `:99`): refuse writes to removed ids and show removed references (FR-106).
- `claim_view` (`crates/brain-kb/src/view.rs:94`) and `claim_json` (`crates/brain-kb/src/json.rs:186`): the claim behind a statement and the claim card, with quote, source, credibility, status and open disagreement (FR-103, FR-110). A retired, disputed or removed claim already shows through its status, warnings and `QuoteView::Removed`.
- `propose` and `ProposalInput` (`crates/brain-kb/src/propose.rs:74`): the editor's proposals. No second intake path (FR-104).
- `require_read`, `require_own`, `require_propose` (`crates/brain-kb/src/access.rs:16`, `:33`, `:24`): who may read prose, who may edit.
- `find_page`, `page`, `pages_of_wiki`, `claims_of_page` (`wiki_repo/browse.rs`), `links_from` (`wiki_repo.rs:137`) and the `page_link` table: structural links, unchanged and still append-only.
- `search_rank` (`crates/brain-core/src/search_rank.rs`): untouched; prose hits are a separate list (FR-105).

**Extended**

- `SentenceRules::sentence_spans` (`crates/brain-core/src/lang/sentences.rs`): gains a sibling `sentence_spans_around(text, protected)`, and `sentence_spans` calls it with no ranges, so its callers are unchanged. `boundaries` (its only other user of the ranges) looks a position up by bisection over joined ranges instead of a scan, so a text with thousands of links stays linear. The statement boundary for the verified/own-note mark protects link text, claim markers and code spans. `paragraphs` is not used: the Markdown parser already gives paragraphs and list items.
- `inbound_links` (`wiki_repo/browse.rs:105`): also counts links from the current versions of other pages. Its one caller is `upkeep.rs:58`, which feeds the unlinked-page rule (`maintenance.rs:143`); a page reached only from prose stops being reported as unlinked, which is the intended result. Existing tests stay valid; one test is added for a prose link.
- `RemovedKind` and `RemovalTarget` (`history_removal.rs:67`, `:163`) and `remove_permanently` (`:252`): a new `PageVersion` kind and target; the current head of a page cannot be removed, as for claim revisions (FR-061). Callers that match on the kind: `brain-kb/src/view.rs:186` compares the string only; the arms in `history_removal.rs` and its tests are the touched ones.
- `fts.rs`: `match_expression` and `require_device` become crate-visible so the prose index uses the same quoting and device check. No behaviour change.
- `ids/row_ids.rs`: derive functions for page versions and their derived rows, next to `derive_page_link_id`.
- `Cargo.toml` (workspace): `pulldown-cmark` joins the pure dependencies of `brain-core`. The vault's pull request adds the same version to its tree; no second version of any crate appears (FR-100).

**New**

- `crates/brain-core/src/page_text/` reads page text: Markdown events from `pulldown-cmark` with wiki links, GFM tables, task lists, footnotes and a metadata block; `#tags` and `{{claim:id}}` from text events (code is excluded by the parser); flat frontmatter (`key: value` and lists); embeds; statements for the mark; refusal of raw HTML and of text over 256 KiB. Candidates looked at and rejected: `lang/sentences.rs` finds boundaries but knows no Markdown; `quote/normalize.rs` normalises quotes, not documents; `brain-sources/src/html.rs` extracts text from fetched HTML in an I/O crate, a different job.
- `crates/brain-store/schema/<next free number>_page_text.sql`: page versions with parents, and the derived rows per version (links, claim references, tags, properties).
- `crates/brain-store/src/wiki_repo/page_text.rs` and `page_graph.rs`, and `crates/brain-store/src/page_fts.rs`. Candidate rejected for the version table: `claim_revision`, because it has one `parent_revision_id` (no merge) and `current_revision` silently picks the latest by time when edits forked (`revisions.rs:385`), which FR-109 forbids for pages; the page-version table follows the same pattern with a parent table. `revisions.rs` (483 lines) and `wiki_repo.rs` (333 lines) are close to the 500-line limit, so none of this grows them.
- `crates/brain-kb/src/page_text.rs`, `page_search.rs`, `json/page_text.rs`. `ask` and `search` in `read.rs` keep their signatures and results (many callers and fixtures); `page_search.rs` wraps them and adds the prose list and the "only prose matched" gap. The vault routes `brain_ask` and `brain_search` through these wrappers.
- In the vault, separate pull requests and a spec of its own: the built-in wiki app (a launcher entry like `system.passwords` in `src/lib/wm/apps.ts`), rendering with its existing `marked` plus sanitising, and the registration of the new chat tools.

Tasks make the extensions (`inbound_links`, `RemovedKind`, `fts.rs`, `row_ids.rs`) before the code that depends on them.

## Project Structure

### Documentation (this feature)

```text
specs/001-knowledge-grounded-experts/
├── plan.md              # This file
├── research.md          # Phase 0: decisions with rationale and alternatives
├── data-model.md        # Phase 1: entities, identifiers, state transitions
├── quickstart.md        # Phase 1: how to validate each story end to end
├── contracts/
│   ├── host-ports.md    # What the crates need from their host, the vault
│   ├── knowledge-access.md  # Model-free read/propose interface for any agent
│   └── chat-tools.md    # Tools exposed to the vault chat
└── tasks.md             # Phase 2 (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
Cargo.toml                         # workspace
crates/
├── brain-core/                    # pure logic, no I/O, no async, no Tauri
│   └── src/
│       ├── lib.rs
│       ├── ids.rs                 # stable portable identifiers (R4)
│       ├── model_identity.rs      # model + adapter identity (FR-083)
│       ├── claim/{mod,types,class}.rs   # claim, kind, class, status, evidence status
│       ├── ports.rs               # FetchPort (incl. file at a commit), BlobPort (full copies only), PdfTextPort, ClockPort, PermitPort, ActorPort
│       ├── ports_fakes.rs         # in-memory fakes of the ports for tests
│       ├── actor.rs               # Actor: user, assistant (model identity) or named agent (FR-091)
│       ├── error.rs               # typed errors
│       ├── settings.rs            # permitted sources, revision attempts, archive report age, freshness overrides
│       ├── freshness.rs           # validity period per claim type from data/freshness (FR-045)
│       ├── maintenance.rs         # pure upkeep decisions: expired, duplicate, unlinked, unsupported (FR-048)
│       ├── validate/              # one file per claim type (FR-039)
│       │   ├── mod.rs  definition.rs  formula.rs  measured.rs
│       │   ├── event.rs  software.rs  procedure.rs  assessment.rs  opinion.rs
│       ├── quote/{normalize,verify,excerpt}.rs  # quote in source language, location (FR-037); evidence excerpt (FR-094)
│       ├── recheck.rs             # re-check decision: same version, new version, unreachable (FR-097, FR-098)
│       ├── lang/{mod,numbers,units,terms,negation,hedge,sentences}.rs  # data-driven per language
│       ├── conflict/{mod,detect,structured,candidates,lifecycle}.rs  # detection; resolve, remind, scope (FR-016 to FR-019)
│       ├── credibility.rs         # source rating and claim credibility, explainable
│       ├── intake.rs              # proposed → checked → integrated state machine
│       ├── frame.rs               # frames, definitions, dependencies, convention comparison
│       ├── search_rank.rs         # deterministic order; both sides of a disagreement
│       ├── page_text/{mod,markers,frontmatter}.rs   # Story 10: reads page text with pulldown-cmark; links, embeds, tags, properties, claim references, statements; refuses raw HTML and oversized text (FR-108)
│       └── package/{manifest,license}.rs  # portable ids, license status (P7/P8 constraints)
├── brain-store/                   # SQLite repositories over the haex-crdt transaction or read view the host passes in
│   ├── schema/                    # shipped to the vault; numbers follow build order and are final once merged
│   │   ├── 0000_base.sql  0001_wiki.sql  0002_sources.sql
│   │   └── 0010_disagreements.sql  0011_model_records.sql  0012_model_record_removal.sql  0013_disagreement_model_record.sql  then frames and runs with the next free numbers
│   │   # as built, 0003 is `0003_page_link_immutability.sql`; Story 10 adds the next free number, `page_text` (page versions and their derived rows)
│   └── src/{lib,db,migrate,wiki_repo,disagreement_repo,source_repo,run_repo,fts,history_removal,archive_report}.rs   # wiki_repo: quotes with excerpts and checks; source_repo: fingerprints, full copies
│   # Story 10 additions: `wiki_repo/page_text.rs` (versions, heads, derived rows in one savepoint), `wiki_repo/page_graph.rs` (backlinks, unlinked mentions, tag and property filter, graph edges), `page_fts.rs` (device-local prose index beside `fts.rs`)
├── brain-sources/                 # I/O edge for sources
│   └── src/{lib,fetch,archive,web,git,git_stall,pdf_port,permit,license}.rs   # archive: fetch, transient text, fingerprint, full copy on request; git: file at exact commit; git_stall: remote timeout
├── brain-kb/                      # model-free facade: the knowledge base's own interface
│   └── src/{lib,env,error,read,view,pages,propose,sources,access,upkeep,recheck,full_copy}.rs   # host environment; ask, search, origin and their views; pages; propose; fetch and fingerprint; access checks; upkeep; re-check by re-fetch; full copy on request (actor.rs is planned by T129)
│   # Story 10 additions: `page_text.rs` (open, save, history, conflicts, merge, editor proposals), `page_search.rs` (prose hits beside claim hits; `ask` and `search` keep their signatures), `json/page_text.rs`
├── brain-run/                     # orchestration, verification, evaluation
│   └── src/
│       ├── lib.rs  ports.rs  ports_fakes.rs   # ModelPort and its scripted fake; shared ports are in brain-core
│       ├── recording.rs           # model output recording and replay (FR-043)
│       ├── intake_runner.rs       # wires model proposals into brain-core intake
│       ├── intake_replay.rs       # shows an intake again from its records (SC-014)
│       ├── untrusted.rs           # external text reaches a model only as framed data (FR-029)
│       ├── answer.rs              # answers follow retrieved knowledge, state gaps and disagreements (FR-023 to FR-025)
│       ├── solve.rs               # brain_solve entry point: retrieve, produce, record, store run
│       ├── route.rs  split.rs  combine.rs   # expert routing, task split, frame comparison
│       ├── verify/{mod,runner,js_sandbox,numeric,units_check}.rs
│       ├── report.rs              # run report: experts, claims, frames, unverified parts
│       ├── eval/{store,replay,compare,promotion}.rs   # evaluation tasks, replay across model versions, promotion
│       ├── export_training.rs     # verified runs as training examples (FR-084)
│       └── research.rs            # permitted-source research (Story 6); no seeding code in this milestone (design in research R14)
data/
├── vocab/{de,en}/*.toml           # controlled vocabularies, number/negation/hedge/sentence rules per language
└── freshness/policy.toml          # how long each claim type stays fresh; overridable in settings
evals/
├── black-hole/                    # task, reference values, tolerances, expected checks, mixed-convention fixture
└── sets/                          # test sets for the measurable success criteria (translation pairs, seeded contradictions, opinions, consensus statements, definitions, frame scopes, dependencies, removal)
docs/
└── integration.md                 # what the vault side adds (migrations, tools, ports)

```

Test files sit next to their module as `*_tests.rs` or under each crate's `tests/`.

The vault side (separate pull requests in haex-vault, tracked by `docs/integration.md`) adds a thin module `src-tauri/src/brain/` with: the migration that includes the SQL of `brain-store`, the port implementations over `llm`, `model_jobs`, the vault folder and the network, and the registration of the chat tools. It contains no domain logic.

**Structure Decision**: A five-crate Rust workspace with one pure crate at the centre and a model-free knowledge-base facade. Rationale: brain is the library core of haex-vault and the vault is its only host (owner decision 2026-12-19, research R17), but rules that decide truth must be testable without a vault and deterministic; `brain-kb`'s integration tests run the facade end to end on a haex-crdt database. Where evals and seeding (Stories 5 and 7) run is decided with their milestones. The crate boundaries follow the spec's boundary between deciding (core), remembering (store), reaching out (sources) and acting (run).

## Phases and Plan Depth

| Story | Depth | Main artifacts |
|---|---|---|
| 1 Curated wiki with provenance | Detailed | `brain-core` claim, quote, excerpt, re-check decision, validate, credibility; `brain-store`; `brain-sources` fetcher and fingerprinter; `brain-kb` re-check and full copy |
| 2 Contradictions at intake | Detailed | `brain-core` conflict, `brain-run` intake runner and recording |
| 3 Cross-domain task | Detailed | `brain-run` route, split, combine; frames; chat tools |
| 4 Automatic verification | Design level | `verify/*`, QuickJS sandbox, tolerances from reference tasks |
| 5 Evaluation tasks | Design level | `eval/*`, model identity, training export |
| 6 Research | Design level | `research.rs` over permitted sources |
| 7 Seeding | Data-model constraints only | stable ids, license status, origin tracking |
| 8 Sharing | Data-model constraints only | package manifest, redistribution rules |
| 9 Other agents use the knowledge base | Design level, built with Stories 1 and 2 | `brain-kb`, rights group `knowledge`, MCP and chat exposure |
| 10 Browse and edit the wiki like an encyclopedia | Detailed (added 2026-12-22), built after Stories 1 and 2 | `brain-core` `page_text`, `brain-store` page versions and derived rows, `brain-kb` page text and prose search, chat tools; the wiki app is a vault spec |

## Complexity Tracking

No constitution violations to justify.
