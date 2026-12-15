# Contract: Command-Line Tool

`brain` is the native tool over the same crates, for development, evaluation and seeding. It uses the CLI implementations of the host ports. Every command accepts `--data <dir>` (database, `brain/` full copies) and `--config <file>` (permitted sources, model endpoint, revision limit); no path is baked in.

| Command | Purpose |
|---|---|
| `brain wiki add-page`, `brain wiki show <id>` | Create and read pages and claims with provenance |
| `brain wiki search <query>` | Search claims without a model |
| `brain intake propose <file>` | Offer a claim and source for intake; prints stage and check results |
| `brain intake replay <proposal>` | Re-run intake using recorded model outputs only |
| `brain sources add <locator> [--keep-full-copy]` | Fetch a source (only when permitted) and record its fingerprint; with `--keep-full-copy` also keep a full copy (FR-096), refused for a repository source because its exact commit can be fetched again |
| `brain sources keep-full-copy <source-id>` | Keep a full copy of an existing source: fetches it again and reports the version the copy belongs to, or why none could be made; a repository source is refused because its exact commit can be fetched again |
| `brain sources rate <source-id> --level <level> --reason <text>` | Record the user's credibility rating of a source (FR-009); added to the rating history, never replacing it |
| `brain sources verify <quote-id>` | Re-run the mechanical quote check by fetching the source again (FR-097); prints the re-check state, including "original no longer reachable" (FR-098) |
| `brain ask <question>` | Answer from the wiki, same output structure as `brain_ask` |
| `brain run <task>` | Solve a task; prints the run report |
| `brain eval run <suite>` | Run evaluation tasks (for example `evals/black-hole`) |
| `brain eval list` | List every stored evaluation task, including failed runs |
| `brain eval replay <task> --outputs recorded [--wiki-state <current|ref>]` | Replay with the task's recorded model outputs and the selected current or earlier wiki state; makes no live model calls |
| `brain eval replay <task> --model <identity> [--wiki-state <current|ref>]` | Replay with a live comparison model available through the host and store its result next to the baseline |
| `brain eval compare <baseline> <candidate>` | Per-task and total comparison |
| `brain export training <selection>` | Export verified runs as JSON Lines (FR-084) |
| `brain history list [--wiki-state <current|ref>]` | Read the current or an earlier wiki history state |
| `brain history remove <id> --reason <text>` | Permanent removal under FR-061, with explicit confirmation |

Exit codes: `0` success, `1` check or validation failed, `2` usage error, `3` a permission or port failure. Output is plain text by default and JSON with `--json`.
