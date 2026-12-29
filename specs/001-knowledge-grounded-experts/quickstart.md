# Quickstart: Validating the Plan Story by Story

How to see each story work once the matching tasks are done. The vault is the only host (owner decision 2026-12-19), so each scenario is proven as an integration test of the crates on a haex-crdt test database (the test named with the story). Workflows with a planned vault interface are also run by hand through the chat tools of [contracts/chat-tools.md](contracts/chat-tools.md); other manual steps stay deferred until their host interface is planned. Nothing here is implementation; it is the order in which to prove the design.

## Prerequisites

- Rust toolchain and a clone of this repository for the integration tests; they open a temporary haex-crdt database with the test signer and use the fakes of `brain_core::ports_fakes` or recorded outputs from `evals/`, so they need no model endpoint and no network.
- For the vault steps: a haex-vault build with the brain tasks of its User Story 1 merged, a loaded model for the steps that call a model, and, for network steps, one permitted source in the vault-wide setting; otherwise knowledge enters only through supplied files.

## Story 1: a claim carries its origin

For the manual walkthrough of Stories 1 and 2, use the [German Vault pilot with two local sources](../../evals/vault-pilot/README.md).

Integration test: `crates/brain-kb/tests/story1_tests.rs`. In the vault: `brain_add_page`, `brain_propose`, `brain_where_from`, `brain_verify` and `brain_keep_full_copy`.

1. Create an expert and its first page through the user-authorized `brain_add_page` action. Add a small text file as a source and propose a structured, frame-independent claim with a quote from it.
2. Expect: stage `integrated`, quote verified against the source's extracted text, an evidence excerpt stored (the paragraph around the quote, at most 1500 characters, quote inside), credibility shown with the source marked `unrated`, and no file written under `brain/`.
3. Alter the quote by one word and propose again. Expect: rejection with the reason "quote not found".
4. Ask where the claim comes from (`where_from`). Expect: quote, evidence excerpt with its offsets, source-version fingerprint (original hash, size, content type), source-extraction fingerprint (text hash, extractor version), retrieval time.
5. Change the file and re-check the quote (`recheck_quote`, `brain_verify`). Expect: a second source version; the first keeps its fingerprint and the claim keeps its excerpt and is marked to be rechecked.
6. Remove the file and re-check the quote again. Expect: "verified on <date> against version <hash>, original no longer reachable", the excerpt still shown, no fresh verification.
7. Add another text file as a source and keep a full copy of it (`brain_keep_full_copy`). Expect: a full copy under `brain/` and an archive location report for this device; a source added without a full copy has neither.

## Story 2: contradictions are found at intake

Integration test: `crates/brain-run/tests/story2_tests.rs`. In the vault: `brain_propose`, `brain_disagreements` and `brain_ask`.

1. Integrate "boiling point of water at 1 atm is 100 degrees Celsius" with a source.
2. Propose a second claim with the same subject, property and scope but another value.
3. Expect: a Disagreement linking both; `ask` shows both sides with their sources.
4. Propose two opinions on one topic. Expect: a viewpoint overview, no decision requested.

## Story 3: coordinated task

Integration test: `crates/brain-run/tests/story3_tests.rs`, with recorded model outputs. In the vault: `brain_solve`.

1. Fill the three wikis from the fixtures in `evals/black-hole`.
2. Solve "build a black hole simulation in JavaScript".
3. Expect: a runnable result; the report names JavaScript, physics and mathematics, the claims each used and the frames; a mixed-convention fixture (geometric against SI units) is reported before delivery.

## Story 4: automatic checks

Integration test: `crates/brain-run/tests/story4_tests.rs`.

1. After the run in Story 3, inspect the `Check` entries: code runs headlessly, reference values match within tolerance, conserved quantity holds.
2. Break the reference value in the fixture. Expect: failed check, a bounded number of revision attempts, and an explicit report of any part without an automatic check.

## Story 5: evaluation tasks and replay

Integration test: `crates/brain-run/tests/story5_tests.rs`. Where evaluations run by hand is decided with the Story 5 milestone (owner decision 2026-12-19).

1. After any run, list the evaluation tasks. Expect one evaluation task per run, failures included.
2. Replay a task with its recorded outputs. Expect an identical outcome; no model is needed.
3. Replay with a named comparison model. Expect a stored second result next to the first and a better/equal/worse comparison. Select the current or an earlier wiki state for the replay.
4. Export the passed runs for training. Expect JSON Lines with model identity and marked wiki-claim parts, and no failed runs.

## Story 6: research

Integration test: `crates/brain-run/tests/story6_tests.rs`. In the vault: `brain_research`.

1. Ask for a topic absent from all wikis with one source permitted.
2. Expect: fingerprinted sources with an evidence excerpt per quote, proposals through the same intake, new claims in the right wiki, and a result that uses them. With no permitted source, expect a statement of the missing knowledge and no fetch.

## Story 9: other agents and models

1. Switch the assistant's own model off (in the tests, no `ModelPort` exists in `brain-kb` at all). In the integration test, ask, search, re-check a quote and read an earlier wiki state (the last arrives with T118 in Story 5). In the vault chat, ask, search and re-check; manual validation of earlier wiki-state reads is deferred until a vault interface is planned. Expect each available operation to work.
2. Propose a structured claim without a model. Expect the same pass or fail as with the model.
3. Connect a second agent through the vault's MCP server with the `knowledge` group set to read: it gets answers with provenance, disagreements and the "quoted data" marking; with the group off it gets nothing; with read and propose its proposal appears unrated, attributed to it, and is not integrated before the checks.

## Story 10: browse and edit the wiki

Integration tests: `crates/brain-kb/tests/story10_tests.rs` (and `crates/brain-store/tests/` for versions and derived rows). In the vault: the wiki app and `brain_page_*`.

Before step 1, create an expert and two pages (the source page and a link target). Add a source and integrate two claims through intake, then use the returned claim ids below.

1. Save text on the source page with references to both integrated claim ids, one unreferenced sentence, a `[[Target page title]]` link, a `#tag` and a property block. Expect: the referenced sentences verified with their claim cards, the other an own note; the target page lists the backlink; the tag and property filter find the source page.
2. Edit the text, remove the link, save. Expect: the earlier version still reads and still shows the link; the backlink is gone for the current version.
3. Retire a referenced claim, remove another from the history. Expect: both references shown as retired and removed, saving not blocked.
4. Propose a sentence with a source from the editor. Expect: an intake proposal, no claim and no reference until it is integrated.
5. Save text with raw HTML, a text over 256 KiB, and a nested property. Expect: refusal with a reason each time, the previous version still current.
6. Save two versions with the same parent on two replicas (haex-crdt test signer), then sync. Expect: both heads returned and a conflict flag, nothing lost; a merge version naming both clears it.
7. Search a word that is in a claim and in prose. Expect: two lists, the prose hit marked as own text; a word only in prose: the answer says only prose matched.
8. Run steps 1 to 7 with no `ModelPort` in the process. Expect: identical results (FR-111).

## Evidence and full copies on another device

On a second device without `brain/` files, open a claim. Expect quote, evidence excerpt, source reference, fingerprint, retrieval details and re-check state on every claim; for a source with a full copy, also the last confirmed location of the copy or "location unknown" when no current holder can be confirmed. Do not expect on-demand retrieval in this milestone, and do not show a local "verified" mark unless verification was recorded for this device.

## Stories 7 and 8 (data model only in this milestone)

Verify with unit tests that identifiers are stable under export and re-import of a fixture, that a known forbidding license blocks the full copy, or the quote and its excerpt, while an unknown license blocks nothing and is counted in the summary, and that history removal leaves a "removed" marker instead of a broken reference (two-replica test in the vault, research R5).
