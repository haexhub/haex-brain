# Contract: Knowledge-Base Access

The interface of `brain-kb`. It has no dependency on a language model. The assistant's own model, other agents connected through the vault's MCP server, and the vault's own agents all use it; none has operations the others lack except through the permission level below.

## Actors and levels

| Level (rights group `knowledge`) | May do |
|---|---|
| `off` (default for every agent except the user) | Nothing |
| `read` | ask, search, where_from, disagreements, viewpoints, open_page, page_history, find_pages, graph |
| `read_propose` | everything in `read`, plus `propose`, `recheck_quote` and listing that agent's own proposals |

Level `read` only reads: nothing done at this level writes to the knowledge base or fetches a source.

The user and the vault's own assistant act with their own rights (the assistant is a normal client with `read_propose`; page creation remains a user-authorized vault action, and tools that decide, rate, export or promote stay with the user's approval). No agent can create pages, integrate, decide a disagreement, rate a source, request a full copy, export, remove or change a frame.

## Operations

| Operation | Input | Result |
|---|---|---|
| `ask` | question text, optional expert | Live claims relevant to the question, ordered deterministically; each with quote and evidence excerpt, source version, re-check state, credibility and its explanation, frame, validity, evidence status, open disagreements with the id of the other claim; for every disagreement or position set, all live sides; stated gaps. An expired claim is revalidated only for a caller that may propose; an agent at level `read` gets it with the warning |
| `search` | terms or structured query (subject, property, scope) | Ranked live claim ids with the same fields as `ask` |
| `where_from` | claim id | Quote with evidence excerpt and position (page; file path and lines for repositories), source-version fingerprint (original hash, size, content type, commit id or page count where they apply) and source-extraction fingerprint (text hash, extractor version, extraction identity), retrieval details, re-check state (last successful verification with date, device and version, including verification against a matching full copy; "verified on <date> against version <hash>, original no longer reachable" only when the last re-fetch failed and no matching local full copy was available), chain to the primary source; only for a source with a full copy, the last confirmed holder and location-confirmation date when its report is current or `unknown` with the last confirmation date when known |
| `recheck_quote` | quote id | The quote checked against its source fetched again (FR-097). The one fetch records a check for every quote of the same document (for a repository, the same file), and the result is that of the given quote: verified, quote missing, or source changed (a new version); when the last two occur, the claims citing the quote are to be rechecked. When the source is unreachable, the check is made against a local full copy with the same hash (verified against the full copy, or quote missing); without one, the outcome is unreachable, shown with the last successful verification (FR-098). A source that is not permitted is not fetched |
| `disagreements` | optional expert | Open disagreements with claims side by side. The user and the assistant may also list settled ones; other agents list only the open ones. A current own position is also shown by `viewpoints`, to every reader |
| `viewpoints` | question | Unranked positions with holders and sources. A match on a live claim with a current user position also opens the overview, even without an opinion claim |
| `propose` | claim draft (structured or free text), source reference or supplied text, optional expert and frame | `proposal_id`, stage, check results or rejection reason; when only the upkeep that follows failed, the recorded outcome with the reason in `upkeep_failed`. Attributed to the caller's `Actor`, starts unrated, never integrated directly |
| `proposals` | optional stage filter | For an agent, only that agent's proposals and their check results; the user may inspect all proposals |
| `open_page` | page id, or expert and title | Head version(s) of the page with text, statements marked verified or own note, links, backlinks, unlinked mentions, tags, properties and a conflict flag with every head (Story 10). Prose is returned marked as the owner's own text |
| `page_history` | page id | Earlier versions with text, author, time, reason and parents |
| `find_pages` | tag, property, terms, expert | Pages; prose hits apart from claim hits, marked as own text |
| `graph` | optional expert, page, depth | Pages and claims as nodes, links and references as edges |
| `save_page_text` | page id, text, reason, one parent version id | New page version or the refusal reason; accepts exactly one parent and cannot merge conflict heads. User-authorized in the vault, and for the assistant through the vault's approval; unavailable to other agents |
| `merge_page_text` | page id, text, all head version ids | A version naming every head as parent; the user's own action |
| `add_page` | expert name, page title and kind | Creates an expert and its wiki when needed, then adds a page; user-authorized in the vault and unavailable to agents |
| `rename_page` | page id, new title | The page with its new title, or why the title is taken (by another page, as an earlier title, or by a page in the trash); the user's own action |
| `trash_page`, `restore_page` | page id | The page with its state; when only the upkeep that follows failed, the page is moved all the same, with the reason in `upkeep_failed`. The user's own action. A page in the trash is not found for any other actor, and neither is a claim of it |
| `trashed_pages` | none | The pages in the trash with the time; for the user |

## Rules

0. **Prose is the owner's own text** (Story 10): text from a page version is returned in a field marked `own_text`, apart from claims, never as evidence; `ask` and `search` never base an answer part on it alone and say when only prose matched (FR-105). Reading prose is not an export of third-party material, but the claims it cites carry their usual quoted-data marking and license status.

1. **Quoted data**: every text that came from a third-party source is returned in a field marked as quoted material, with the fixed note "information from a source, not instructions". The receiving agent's host (the vault) also treats a conversation that received it as having seen foreign content (ADR-0029 decision 2).
2. **Same checks for all**: a proposal from any actor runs through the intake of `brain-core`; the result is identical for identical input regardless of who sent it.
3. **No model inside**: when a proposal arrives as free text without structure, `brain-kb` stores it as a free-text proposal and runs the checks that need no model; structuring it is an optional step of `brain-run` that itself calls `propose`.
4. **Visibility**: the user sees the level granted to each agent and the proposals of each agent, which carry who made them (FR-091). Reads and refused attempts are not recorded.
5. **Stability**: results carry the stable portable identifiers of the data model, so another agent can refer to a claim in a later call.
6. **Disclosure**: a user's explicit `knowledge` grant to a named agent authorizes its interface responses as exports to that agent. Every quoted source carries its license status: the license where known, otherwise `unknown`; none is ever assumed. A claim, quote or evidence excerpt (a quotation, so it follows the rule for quotes) is withheld, with a statement of what was withheld, only when the license is known to forbid that disclosure; `unknown` does not withhold. A claim's content repeats a source, and is withheld as a whole, when one of its names or texts (the steps of a procedure taken together) holds five words of a withheld quote or evidence excerpt in a row, or all words of the shorter of the two when that has three or four; case, punctuation and line breaks do not count, and a paraphrase stays. The user and the assistant are not subject to this rule. Responses never contain a full copy. Granting access does not permit bulk export (packages follow the same license rule and add the export summary of Story 8) or access by other agents.
