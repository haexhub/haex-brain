# Contract: Chat Tools

The chat of haex-vault is the way to operate brain. The vault's agent sees these tools, registered through the chat tool offer. All results are structured and carry record ids so that every statement in an answer can be traced. Rights are checked by the vault's profile grants (one set for the whole assistant); there is nothing to configure per expert. The read and propose tools (`brain_ask`, `brain_search`, `brain_where_from`, `brain_disagreements`, `brain_viewpoints`, `brain_propose`, `brain_proposals`) are the knowledge-base interface of [knowledge-access.md](knowledge-access.md) and are also offered to other agents; `brain_add_page` is a user-authorized vault action and is never offered to agents.

| Tool | Purpose | Input | Result |
|---|---|---|---|
| `brain_solve` | Solve a task with the fitting experts (Story 3) | `task` text | `run_id`, result reference, report (experts, claims used, frames used, open disagreements, unverified parts), `outcome` |
| `brain_ask` | Answer a question from the wiki (Stories 1, 2, 10) | `question`, optional `expert` | Answer parts, each with claim ids, quote with evidence excerpt, source version, re-check state, credibility; disagreements and positions shown side by side; prose hits marked as own text and separate from claims; gaps stated, including when only prose matched |
| `brain_search` | Search the wiki without a model (Stories 9, 10) | terms or structured query | Ranked claims with the same evidence fields as `brain_ask`, plus prose hits marked as own text and separate from claims |
| `brain_viewpoints` | Read positions on a question without a model | `question` | Positions with holders and sources, unranked |
| `brain_add_page` | Create an expert and its first page, or add a page to an existing expert | expert name, page title, page kind | Created page; user-authorized vault action, never offered to agents |
| `brain_page_open` | Read a page with its text (Story 10) | `expert` and `title`, or `page_id` | The head version(s) with text, author, time; statements marked verified or own note, each with claim ids; links, backlinks, unlinked mentions, tags, properties; `conflict: true` with every head when edits forked. Prose is marked as the owner's own text |
| `brain_page_history` | Earlier versions of a page | `page_id` | Earlier versions with text, author, time, reason and parents |
| `brain_page_find` | Filter and search pages | optional `tag`, property `key`/`value`, `terms`, `expert` | Pages; text hits marked as own text and listed apart from claim hits |
| `brain_graph` | Graph data of a wiki | optional `expert`, optional `page_id` and depth | Pages as nodes; page-to-page and page-to-claim edges |
| `brain_page_save` | Save the text of a page as a new version | `page_id`, `text`, `reason`, one parent version id | New version, or the refusal reason (raw HTML, size, nested property); accepts one parent and cannot merge conflict heads; never creates a claim. User and assistant only; the assistant's call goes through the vault's approval path |
| `brain_propose` | Offer knowledge for intake (Story 1) | claim text, source (locator or text), optional expert and frame | `proposal_id`, stage, check results or rejection reason |
| `brain_proposals` | List and inspect proposals | optional stage filter | For an agent, only its own proposals; for the user, all proposals with check results |
| `brain_disagreements` | List disagreements | optional expert; optional `settled` to include decided ones (user and assistant only) | Disagreements with claims side by side, and the decisions a later one replaced |
| `brain_decide` | Record the user's decision on a disagreement, or correct an earlier one | `disagreement_id`, decision, optional note | Updated disagreement. Offered only through the vault's approval path, since the decision is the user's |
| `brain_rate_source` | Override a source credibility | `source_id`, level, reasons | New rating with history |
| `brain_where_from` | Show where a claim comes from | `claim_id` | Quote with evidence excerpt and position, source-version and source-extraction fingerprints, retrieval details, re-check state including the last successful verification (also when verified against a matching full copy), chain to primary source; the full-copy location and its last-confirmed date only when a full copy exists |
| `brain_verify` | Re-check a quote against its source (FR-097); an agent needs `read_propose` | `quote_id` | The source is fetched again (permitted sources only, FR-028); the re-check state: same version verified, quote missing, new version with dependent claims marked to be rechecked, or "verified on <date> against version <hash>, original no longer reachable" (FR-098), with the quote check recorded. Calls `brain_kb::recheck::recheck_quote` |
| `brain_keep_full_copy` | Keep a full copy of a source (FR-096) | `source_id` | The source is fetched again; the full copy and the version it belongs to, or both the outcome for the newly fetched version and why the earlier version could not receive a copy (source unreachable, earlier version's bytes gone). A repository source is refused: its exact commit can be fetched again. Explicit user action |
| `brain_research` | Research a missing topic in permitted sources (Story 6) | topic, optional expert | Proposals created, sources fingerprinted with evidence excerpts, claims integrated or held |
| `brain_eval` | Replay evaluation tasks (Story 5) | selection, optional model identity | Per-task and total comparison against the baseline |
| `brain_export_training` | Export verified runs (FR-084) | selection | Export id and file reference; explicit user action |
| `brain_promote_model` | Record a switch to a new model or adapter version (FR-086) | `model_identity_id`, `comparison_ref` | Promotion record; explicit user action |

## Rules

1. Tools never bypass intake: `brain_propose` and `brain_research` end in the same checks as anything else.
2. A tool that changes user-owned decisions (`brain_decide`, `brain_add_page`, `brain_page_save` for the assistant, `brain_rate_source`, `brain_keep_full_copy`, `brain_promote_model`, `brain_export_training`) goes through the vault's approval, not auto-approval; the vault orchestrator of ADR-0021 may relay but not approve.
3. Answers shown in chat are produced from tool results; the wording of an answer is the model's, the evidence in it is only what the result carries.
4. Package tools for Stories 7 and 8 (`brain_seed`, `brain_export_package`, `brain_import_package`) are added with those stories and follow rule 2.
5. Permanent removal from the history (FR-061) is never a chat tool and never callable by an agent; the owner removes content only through an explicit owner action in the vault, with confirmation (task T068a).
