# Quickstart: Validating the Plan Story by Story

How to see each story work once the matching tasks are done. All commands use the CLI contract in [contracts/cli.md](contracts/cli.md); the same flows run through the chat tools in the vault. Nothing here is implementation; it is the order in which to prove the design.

## Prerequisites

- Rust toolchain; clone of this repository; a scratch directory for `--data`.
- A model endpoint for the steps that call a model (any OpenAI-compatible local server), or recorded outputs from `evals/` for replay.
- For network steps, one permitted source in the config file; otherwise knowledge enters only through supplied files.

## Story 1: a claim carries its origin

1. Add a small text file as a source and propose a structured, frame-independent claim with a quote from it.
2. Expect: stage `integrated`, quote verified against the source's extracted text, an evidence excerpt stored (the paragraph around the quote, at most 1500 characters, quote inside), credibility shown with the source marked `unrated`, and no file written under `brain/`.
3. Alter the quote by one word and propose again. Expect: rejection with the reason "quote not found".
4. Run `brain wiki show` on the claim. Expect: quote, evidence excerpt with its offsets, source-version fingerprint (original hash, size, content type), source-extraction fingerprint (text hash, extractor version), retrieval time.
5. Change the file and run `brain sources verify <quote-id>`. Expect: a second source version; the first keeps its fingerprint and the claim keeps its excerpt and is marked to be rechecked.
6. Remove the file and run `brain sources verify <quote-id>` again. Expect: "verified on <date> against version <hash>, original no longer reachable", the excerpt still shown, no fresh verification.
7. Add another text file with `brain sources add <locator> --keep-full-copy`. Expect: a full copy under `brain/` and an archive location report for this device; a source added without the option has neither.

## Story 2: contradictions are found at intake

1. Integrate "boiling point of water at 1 atm is 100 degrees Celsius" with a source.
2. Propose a second claim with the same subject, property and scope but another value.
3. Expect: a Disagreement linking both; `brain ask` shows both sides with their sources.
4. Propose two opinions on one topic. Expect: a viewpoint overview, no decision requested.

## Story 3: coordinated task

1. Fill the three wikis from the fixtures in `evals/black-hole`.
2. `brain run "build a black hole simulation in JavaScript"`.
3. Expect: a runnable result; the report names JavaScript, physics and mathematics, the claims each used and the frames; a mixed-convention fixture (geometric against SI units) is reported before delivery.

## Story 4: automatic checks

1. After the run in Story 3, inspect the `Check` entries: code runs headlessly, reference values match within tolerance, conserved quantity holds.
2. Break the reference value in the fixture. Expect: failed check, a bounded number of revision attempts, and an explicit report of any part without an automatic check.

## Story 5: evaluation tasks and replay

1. After any run, use `brain eval list`. Expect one evaluation task per run, failures included.
2. `brain eval replay <task> --outputs recorded` with the recorded outputs. Expect an identical outcome; no model endpoint is needed.
3. Replay with `--model <identity>`. Expect a stored second result next to the first and a better/equal/worse comparison. Use `--wiki-state <current|ref>` to select the current or an earlier wiki state.
4. `brain export training` on the passed runs. Expect JSON Lines with model identity and marked wiki-claim parts, and no failed runs.

## Story 6: research

1. Ask for a topic absent from all wikis with one source permitted.
2. Expect: fingerprinted sources with an evidence excerpt per quote, proposals through the same intake, new claims in the right wiki, and a result that uses them. With no permitted source, expect a statement of the missing knowledge and no fetch.

## Story 9: other agents and models

1. Switch the assistant's own model off (CLI: no model endpoint configured). Run `brain ask`, `brain wiki search`, `brain sources verify` and `brain history list` (the last arrives with T118 in Story 5). Expect all to work.
2. Propose a structured claim without a model. Expect the same pass or fail as with the model.
3. Connect a second agent through the vault's MCP server with the `knowledge` group set to read: it gets answers with provenance, disagreements and the "quoted data" marking; with the group off it gets nothing and the attempt is logged; with read and propose its proposal appears unrated, attributed to it, and is not integrated before the checks.

## Evidence and full copies on another device

On a second device without `brain/` files, open a claim. Expect quote, evidence excerpt, source reference, fingerprint, retrieval details and re-check state on every claim; for a source with a full copy, also the last confirmed location of the copy or "location unknown" when no current holder can be confirmed. Do not expect on-demand retrieval in this milestone, and do not show a local "verified" mark unless verification was recorded for this device.

## Stories 7 and 8 (data model only in this milestone)

Verify with unit tests that identifiers are stable under export and re-import of a fixture, that a known forbidding license blocks the full copy, or the quote and its excerpt, while an unknown license blocks nothing and is counted in the summary, and that history removal leaves a "removed" marker instead of a broken reference (two-replica test in the vault, research R5).
