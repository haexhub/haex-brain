# Data Model: Knowledge-Grounded Multi-Expert Assistant

Entities, identifiers, relations and state transitions. Names follow the spec's Key Entities. Column details are fixed in `crates/brain-store/schema/*.sql` at implementation; this file fixes what must exist and what must hold.

## Conventions

- **Identifiers** (R4 of [research.md](research.md)): `id` is a UUID for claims, pages, frames, sources, disagreements and runs; a source-version id is derived from its `source_id` and `archive_hash`, the sha256 of the original bytes (kept as part of the fingerprint although the bytes are not stored, R16; for a repository, the hash of a canonical record of the exact commit id), while a hash alone identifies a deduplicated blob of a full copy. A quote id is derived from its source-version id and normalized span; for a repository the span is qualified by the file path. `source_id` and the ids derived from it are local to a wiki; matching across wikis (FR-082, Stories 7 and 8) uses `archive_hash`, the normalised locator and the normalised span, never these ids. Every shareable entity also has `origin_id` (the id in the package it came from, equal to `id` for own content) so that import and re-import are idempotent.
- **Shared SQL in every host**: the schema files are identical in the vault and the CLI. Device-scoped tables carry a foreign key to `known_devices` in both; the CLI supplies a minimal stub of that table. Migration numbers follow build order (`0000_base`, `0001_wiki`, `0002_sources`, `0003_disagreements`, `0004_frames`, `0005_runs`) and are final once merged; a lower number is never added later.
- **Append-only history**: changes are new revision rows pointing to `parent_revision_id`. Only the status columns named below change in place.
- **Provenance of change**: every revision records `author_kind` (`user`, `code`, `model`), `author_ref` (user, rule name or `ModelIdentity` id) and `reason`.
- **Removal** (FR-061): removed content leaves a synchronized `removed_content` row (`id`, `kind`, `removed_at`, `reason`) and a `removed_content_blob` mapping (`removed_content_id`, `sha256`) for the files of full copies that must be deleted on each device. The mapping retains hashes, never file contents, so replicas can remove local files even after snapshot resync removes full-copy rows; references to the content resolve to "removed".
- **Synchronised vs local**: all tables below are synchronised across the user's devices (text and metadata only), including source-version fingerprints, quotes with their evidence excerpts and quote checks (FR-095), except the device-local `_no_sync` tables, which carry `vault_device_uuid`: `blob_location_no_sync` (which full-copy files this device holds) and `claim_fts_no_sync` (rebuildable full-text index). Full-copy files never synchronise by themselves (FR-093).
- **Transient text**: fetched bytes and extracted text exist only in memory during the intake or re-check that fetched them; no table holds them except as a full copy (FR-006, FR-096).
- **Actor**: every proposal, access, intake decision and run records an `Actor` (`user`, `assistant` with `model_identity_id`, or `agent` with a name and the permission granted), so other agents can be told apart (FR-091).
- **Language**: wiki text in German; every `quote` stays in the source language; `rendering` is marked machine-made.

## Wiki structure (Story 1)

| Entity | Key fields | Relations and rules |
|---|---|---|
| **Expert** | `id`, `name`, `domain_description` | Exactly one wiki. Adding one changes no other expert (assumption in spec). Seeded: JavaScript, physics, mathematics. |
| **Wiki** | `id`, `expert_id` | One per expert (FR-001). |
| **Page** | `id`, `wiki_id`, `title`, `kind` (`concept`, `frame`, `definition`, `overview`), `current_revision_id` | `[[Title]]`-style links stored as `page_link(from_page, to_page)`. |
| **Claim** | `id`, `page_id`, `class` (`structured`, `free_text`), `type` (definition, formula, measured_value, event, software_behaviour, procedure, assessment, opinion), `kind` (`fact`, `position`), `status` (`proposed`, `integrated`, `disagreeing`, `retired`), `evidence_status` (facts only: `single_source`, `corroborated`, `contested`, `superseded`), `fact_release` (`none`, `user_released`), `frame_independent` (bool), `recheck` (bool), `valid_from`, `valid_to`, `published_at`, `recorded_at`, `derived` (bool) | Every claim has at least one row in `claim_frame(claim_id, frame_id, basis)` with `basis` = `stated_by_source` or `inferred` (inferred frames are shown as such), or `frame_independent = true`; otherwise intake rejects it (FR-068). A wiki-level suggested frame is only offered to the model as a hint, never stored as applied. A derived claim lists `claim_derivation(claim_id, from_claim_id)` and is never a source (FR-047). Kind `fact` requires `class = structured` or `fact_release = user_released` and never type `assessment` or `opinion` (FR-058). |
| **ClaimRevision** | `id`, `claim_id`, `parent_revision_id`, content columns, `author_kind`, `author_ref`, `reason`, `at` | Immutable. |
| **StructuredValue** | `claim_revision_id`, `subject`, `property`, `value` (number, unit, version, formula or controlled term), `scope`, `qualifiers` | Language-neutral; controlled terms come from the vocabulary data files. |
| **Quote** | `id`, `source_version_id`, `text`, `language`, `span_start`, `span_end`, `normalized_start`, `normalized_end`, `excerpt_text`, `excerpt_start`, `excerpt_end`, `excerpt_cut` (`paragraph`, `sentences`, `words`, `quote_only`, `lines`), `page`, `path`, `line_start`, `line_end`, `verified_at`, `verified_on_device`, `verifier_version` | Text exactly as in the source; `span_*` are offsets in the extracted text of that version, `normalized_*` and `excerpt_*` offsets in its normalised extracted text, which is reproducible by fetching the source again with the same extractor. The **evidence excerpt** (FR-094) lives on the quote, since it belongs to exactly one quote and the quote id stays derived from source version and normalised span: the paragraph containing the quote, at most 1500 characters, cut at sentence boundaries, else at word boundaries, with the quote fully inside; `excerpt_cut` says which rule applied. `page` is set where the extractor reports pages; `path`, `line_start` and `line_end` are set for repository sources only, whose excerpt is the cited lines (FR-053). Immutable and synchronised (FR-095). `verified_at` and `verified_on_device` record the verification at intake and are set only by code (FR-037); later verifications are QuoteChecks. A device shows recorded verifications, never its own unless one was recorded there (FR-093). |
| **QuoteCheck** | `id`, `quote_id`, `checked_at`, `checked_on_device`, `outcome` (`verified`, `verified_against_full_copy`, `quote_missing`, `source_changed`, `unreachable`), `observed_source_version_id`, `verifier_version` | Append-only record of each re-check by re-fetch (FR-097). `source_changed` names the new version in `observed_source_version_id` and marks the claims citing the quote `recheck = true`. The re-check state shown for a quote is computed by code from the intake verification and its checks: while the latest check is `unreachable`, it reads "verified on <date> against version <hash>, original no longer reachable" with the date and version of the last `verified` result (FR-098). |
| **ClaimQuote** | `claim_id`, `quote_id` | Many-to-many relation: a claim can cite several quotes and the same verified quote span can support several claims. |
| **Rendering** | `claim_revision_id`, `text`, `language`, `machine_made = true`, `model_record_id` | Never evidence (FR-038). |
| **Frame** (a Page of kind `frame`) | `page_id`, `holder`, `adopted_at`, `valid_from`, `valid_to`, `parent_frame_id`, `convention_tags` (units system, sign convention, coordinate system, model) | Versioned like any page. `convention_tags` are what `combine` compares (FR-071). |
| **Definition** | `page_id`, `term`, `holder`, `adopted_at`, `valid_from`, `valid_to`, `criteria` (structured where possible), `authoritative` (bool) | A definition is a frame of the kind "definitions" with the same versioning (FR-062, FR-067); a newer one supersedes an older one with history kept. Classifying claims name their definition (FR-063); classification by structured criteria is computed by code and recomputed when the definition changes (FR-065); unqualified questions use the authoritative definition (FR-066). |
| **ClaimDependency** | `claim_id`, `depends_on_claim_id` or `depends_on_frame_id`, `kind` | When the target changes, is superseded or retired, dependants get `recheck = true` automatically; navigable in both directions (FR-069). |

State transitions of a claim: `proposed → integrated` (all intake checks passed, FR-003); `integrated → disagreeing` (a Disagreement links it, reversible when resolved or when the user dismisses it); `integrated | disagreeing → retired` (expired, superseded, or removed by the user; the revision stays); a fact's `evidence_status` is recomputed by code from its supporting sources and disagreements, never set by a model.

## Sources and provenance (Story 1)

| Entity | Key fields | Relations and rules |
|---|---|---|
| **Source** | `id`, `locator` (normalised URL, path, repository URL), `kind` (`primary`, `secondary`), `type` (`web`, `text_file`, `pdf`, `repository`), `publisher_id`, `license_status`, `license_text_ref`, `keep_full_copy` (bool, default false) | `relies_on(source_id, primary_source_id)` records chains; sources that repeat each other count as one for independence (FR-008). `keep_full_copy` is set only by an explicit user action (FR-096) and, like the license, may change in place; while it is set, every newly fetched version of the source gets a FullCopy. |
| **SourceVersion** (the fingerprint, FR-006) | `id` (derived from `source_id` + `archive_hash`), `source_id`, `archive_hash` (sha256 of the original bytes; no reference to `blob`), `text_hash` (sha256 of the normalised extracted text), `byte_size`, `content_type` (reported at retrieval), `retrieved_at`, `retrieved_from`, `acquired_on_device`, `revision` (repositories: exact commit id, FR-053), `page_count` (PDFs, where known), `extractor_version` | A record, not a copy: no column holds content. A re-fetch with a different `archive_hash` creates a new version; earlier ones stay with the excerpts of their quotes (FR-007). An equal `archive_hash` is the same version (FR-097); a different `text_hash` under an equal `archive_hash` can only come from another extractor or normaliser version and is treated by the re-check as a changed text. Identical bytes from different sources remain distinct source versions. `acquired_on_device` records provenance, not current presence. For a repository, `text_hash` and `page_count` are empty: the commit id fixes every file. |
| **FullCopy** | `source_version_id`, `original_blob`, `text_blob` (where the extracted text differs from the original, as for PDFs), `requested_at`, `made_on_device` | Exists only on the user's explicit request (FR-096); at most one per source version, created when that version's bytes are at hand (at fetch, or at a later re-fetch with an equal `archive_hash`). Append-only; leaves only through permanent removal, which first records its blob hashes in `removed_content_blob` (FR-061). A repository version has no full copy in this milestone, since the commit can be fetched again. |
| **Blob** (metadata synchronised: `sha256`, `size`), **BlobLocation** (`_no_sync`: `sha256`, `vault_device_uuid`, `path_under_brain_folder`, `present`) and **ArchiveLocationReport** (synchronised: `sha256`, `vault_device_uuid`, `present`, `checked_at`) | | Used only for full copies. Blob files are content-addressed. Each device checks its local `BlobLocation` and synchronises a report, refreshed whenever the vault opens and whenever a file is added or removed; only a fresh positive report identifies a current holder. A report is fresh when `checked_at` is younger than the setting `archive_report_max_age_days` (default 30); the date of `checked_at` is always shown. If reports are absent or stale, the claim says the location of the full copy is unknown rather than using `acquired_on_device` as proof. Removal under FR-061 deletes the file on each device that holds it and updates its report. |
| **CredibilityRating** | `id`, `source_id`, `level` (`unrated`, `low`, `medium`, `high`), `reasons`, `set_by` (`rule`, `user`), `rule_id`, `at` | History kept (FR-009). The claim-level credibility is computed, not stored; `credibility.rs` returns the value and its explanation. |
| **LicenseStatus** | value on Source: `known(permits: redistribution, quotation, attribution, share_alike)`, `unknown` | A known license that forbids redistribution blocks the full copy in an export (and a quote or evidence excerpt, which is a quotation, only if it forbids quotation too); `unknown` blocks nothing and is stated as unknown, never replaced by an assumed license (FR-076, FR-077). |

## Disagreements and positions (Story 2)

| Entity | Key fields | Rules |
|---|---|---|
| **Disagreement** | `id`, `claim_ids[]`, `reason`, `detected_at`, `detector` (`structured_rule`, `candidate_model`), `status` (`open`, `decided`, `dismissed_as_false_alarm`), `decision`, `decided_at` | Raised for factual claims; for the opinion kind no decision is requested (FR-054). A model-suggested conflict is a candidate; code confirms or marks it "possible". |
| **UserPosition** | `id`, `text`, `holder = user`, `at`, `about_claim_ids[]` | Never replaces source claims. |
| **ViewpointOverview** | `page_id`, `question`, `positions[]` | Groups positions side by side without ranking; holder and date stay visible (FR-060). |

## Intake (Stories 1, 2, 6)

| Entity | Key fields | Rules |
|---|---|---|
| **Proposal** | `id`, `actor`, `claim_draft`, `source_ref`, `stage` (`proposed`, `checked`, `integrated`, `rejected`), `check_results` (source, quote, type validation, duplicate, contradiction), `rejection_reason` | Stage changes only in `brain-core::intake`. Rejection always has a reason (FR-005). |
| **ModelRecord** | `id`, `actor`, `purpose`, `model_identity_id`, `settings`, `input_fingerprint`, `output`, `at` | One per model call used in intake or runs (FR-043). Replay reads these instead of calling the model. |
| **ModelIdentity** | `id`, `name`, `version`, `adapter_name`, `adapter_version`, `weights_fingerprint`, `settings_hash` | Referenced by every ModelRecord and Run (FR-083); `adapter_*` empty until a later milestone. |

## Runs and evaluation (Stories 3, 4, 5)

| Entity | Key fields | Rules |
|---|---|---|
| **Task** | `id`, `text`, `created_at` | The user's request. |
| **Run** | `id`, `task_id`, `model_identity_id`, `wiki_state_ref`, `plan`, `result_ref`, `outcome` (`passed`, `failed`, `unverified_parts`), `effort` (tokens, seconds, attempts) | `wiki_state_ref` identifies the wiki revision set the run saw, so a replay can reconstruct it except removed content. |
| **RunStep** | `id`, `run_id`, `part`, `expert_id`, `claim_ids_used[]`, `frame_ids_used[]`, `model_record_id`, `produced_ref` | Source of the report: which expert contributed what from which claims (FR-026). |
| **Check** | `id`, `run_id`, `kind` (`code_runs`, `tests`, `numeric`, `units`, `invariant`), `reference`, `tolerance`, `outcome`, `detail` | Where no check exists for a part, a `Check` with outcome `not_checkable` is written, never left out. |
| **EvaluationTask** | `id`, `source_run_id`, `request`, `expert_ids`, `wiki_state_ref`, `result_ref`, `outcome`, `effort`, `reference_checks` | Created from every run, success or failure (FR-033); captures the run's result, verification outcome and effort as well as its request, experts and wiki state. |
| **EvaluationReplay** | `id`, `evaluation_task_id`, `run_id`, `wiki_state_ref`, `model_identity_id`, `model_record_ids[]`, `result_ref`, `outcome`, `comparison` (`better`, `equal`, `worse`) | This is the replay result record, stored next to its baseline. It identifies the wiki state and model used, recorded or live outputs, run result, outcome and comparison (FR-013, FR-034, FR-085). |
| **Promotion** | `id`, `model_identity_id`, `previous_model_identity_id`, `comparison_ref`, `at` | Written only by a user action (FR-086). |
| **TrainingExport** | `id`, `at`, `selection`, `file_ref`, `run_ids[]`, `license_filter_applied` | Export content marks parts that came from retrieved claims (FR-084, FR-087). |

## Packaging constraints for Stories 7 and 8

Not built in this milestone; the above already provides what they need:

- stable `id` and `origin_id` on pages, claims, frames, sources, definitions;
- per-source `license_status` and a per-claim derived "may share excerpt" that is false only when a quote's source has a known license forbidding it (it governs the quote and its evidence excerpt alike), plus a count of items with unknown license for the export summary;
- `SourceVersion` fingerprints, `extractor_version` and the evidence excerpts so an importer can fetch the source and re-verify quotes instead of trusting the package;
- a `Package` manifest (`id`, `version`, `publisher_id`, `contents[]`, `created_at`) and `Publisher` with a rating like any source, kept in `brain-core::package`.

## Validation rules carried by the model

1. A claim without at least one Quote linked to a SourceVersion cannot leave stage `proposed` (FR-005, FR-037).
2. A Quote whose text cannot be found in its SourceVersion's full extracted text after normalisation fails, at intake or at a re-check; the reason is stored.
2a. A Quote's evidence excerpt contains the whole quote and holds at most 1500 characters unless the quote alone is longer (FR-094). The validators of rule 3 can run on the quote and excerpt alone; rule 2 needs the full text, which only a fetch provides (FR-095).
3. A structured claim whose subject, property, value, scope or qualifier is not supported by its quote fails type validation (FR-039).
4. A `fact` of type `assessment` or `opinion` is rejected at the model level.
5. A claim cannot reference a frame, claim or source that is `removed` without showing the "removed" marker.
6. Two integrated factual claims with the same subject, property and scope but different values under the same frame must yield a Disagreement.
