# Wiki pages with prose: browse and edit (design draft)

Status: all open questions decided (2026-12-22). Not yet merged into `specs/001-knowledge-grounded-experts/spec.md`.

## Problem

A user wants to build their own knowledge base and move through it like Wikipedia, with the power of an Obsidian vault: read pages, follow links, see backlinks, tag, embed, change things. Today a page has only a title and a kind; its content is its claims (FR-002). The spec excludes any wiki UI (spec.md, Assumptions) and no chat tool opens a page or follows a link. All changes go through intake (FR-003).

## Decisions (owner, 2026-12-22)

| # | Question | Decision |
|---|---|---|
| 1 | Page body | Prose with claim references. Claims stay the only evidence. |
| 2 | Editing | Prose is saved directly as a new page version. Claims enter only through intake, also when proposed from the editor. |
| 3 | Link storage | New table per revision, `page_revision_link`. `page_link` stays unchanged and append-only for structural links. Backlinks read both. |
| 4 | `page.current_revision_id` | Unused placeholder without foreign key (schema 0001, data-model.md). Free to use as the cached pointer to the current revision. |
| 5 | Format | CommonMark plus GFM (tables, task lists, footnotes), Obsidian syntax `[[Page]]`, `[[Page#Section\|Alias]]`, `#tags`, frontmatter properties, `![[embed]]`, and `{{claim:<id>}}`. No raw HTML. brain parses it without a model; the vault renders it safely. |
| 6 | Obsidian-like features in scope | Tags and properties; graph data and unlinked mentions; embeds and claim cards. Out for now: templates, nested folders. Out for good: canvas, plugins, files on disk (they contradict the synced database model). |
| 7 | Concurrent edits on two devices | Detect the fork and lose nothing. Each revision names its parent(s); the current revision is the one without a child. With two heads the page shows both versions as a conflict until the user saves a merge revision. |
| 8 | Search | Everything for everyone, prose marked. Agents' `brain_search` and `brain_ask` also find prose, always marked as the user's own text. |

Size default: at most 256 KiB of text per revision; each revision stores the whole text, not a diff.

## Rules the design must keep

- Prose is never evidence. A statement is shown as verified only if it references an integrated claim; other statements are shown as own notes.
- A reference to a claim that is retired, disputed or removed from history (FR-061) is shown with that state, never silently dropped.
- Prose works without any language model (FR-088).
- Every revision records who or what wrote it, when and why (FR-012).
- Prose reaching agents is marked as the user's own text, like third-party material is marked as quoted (knowledge-access.md).

### Risk from decision 8, with the mitigation I add (for review)

Agents will find unverified prose next to checked claims. To keep an assistant from treating a note as knowledge: prose hits come in their own list, after the claim hits, each marked `own_text`; an answer part in `brain_ask` MUST NOT rest on prose alone; and the answer says so when only prose matched. If you prefer the stricter variant (agents search claims only), only FR-105b changes.

## Data model sketch

All new tables are append-only and sync like the existing wiki rows (haex-crdt).

- `page_revision` (id, page, body, author actor, time, reason, size). Immutable.
- `page_revision_parent` (revision, parent). Zero parents for the first revision, one normally, two for a merge. Heads = revisions of a page with no child.
- `page_revision_link` (revision, to_page, heading, alias): derived from `[[...]]` on save.
- `page_claim_ref` (revision, claim): derived from `{{claim:id}}` and `![[claim:id]]`, so "which pages cite this claim" is a query.
- `page_revision_tag` (revision, tag) and `page_revision_property` (revision, key, value): derived from `#tags` and frontmatter.
- Derived rows are written in the same transaction as the revision, so index and text never disagree. The full-text index (`fts.rs`) gets the prose as a separate kind.
- Backlinks of a page: `page_link` rows plus `page_revision_link` rows of every current head that point to it. Unlinked mentions: a title search in the current prose that has no link row.
- Graph data: pages as nodes; edges from both link tables and from `page_claim_ref`.

## Story 10 (draft) - Browse and edit your wiki like an encyclopedia (Priority: P10)

A user opens a page of their wiki, reads its text, follows links to related pages, sees which pages link here, sees the claims behind each statement with their origin, credibility and open disagreements, filters by tag and property, looks at the link graph, and edits the text. A change to the text is saved as a new page version. A new statement that should count as knowledge is proposed as a claim from the editor and goes through intake like every other proposal.

**Why this priority**: It makes the wiki usable by the person who owns it. It needs the core (Stories 1 and 2) and adds no new knowledge handling.

**Independent Test**: Create a page, write text with two claim references and one unreferenced sentence, follow a link to a second page, and check the backlink on it. Edit the text and check that the earlier version stays retrievable. Add a sentence with a new source and check that it does not count as knowledge until intake integrates it. Edit one page on two devices offline, sync, and check that both versions are shown as a conflict and neither is lost.

**Acceptance Scenarios**

1. **Given** a page with text, **When** the user opens it, **Then** each referenced sentence shows its claim, quote with evidence excerpt, source, credibility and open disagreements, and each unreferenced sentence is marked as an own note.
2. **Given** a link in the text, **When** the user follows it, **Then** the target page opens, and its backlinks include the page the user came from.
3. **Given** a link removed in a later edit, **When** the user opens the target page, **Then** the backlink is gone, and the earlier revision still shows the link.
4. **Given** a saved edit, **When** the user views the history, **Then** every earlier version is retrievable with author, time and reason.
5. **Given** an editor statement meant to be knowledge, **When** the user submits it with a source, **Then** it enters intake as a proposal and appears as a claim reference only after integration.
6. **Given** a referenced claim that is later retired or removed from history, **When** the page is opened, **Then** the reference is shown as retired or removed.
7. **Given** a page text `![[claim:id]]`, **When** it is shown, **Then** a card shows the claim with source, quote, credibility and open disagreements.
8. **Given** tags and properties in pages, **When** the user filters by a tag or a property value, **Then** exactly the matching pages are listed.
9. **Given** a page title mentioned in another page's text without a link, **When** the user opens the title's page, **Then** the mention is listed as an unlinked mention.
10. **Given** the same page edited offline on two devices, **When** they sync, **Then** both versions are shown as a conflict, and saving a merge revision resolves it without losing either version.
11. **Given** the language model is off, **When** the user browses, searches and edits, **Then** everything above still works.
12. **Given** a search that matches claims and prose, **When** an agent or the user asks, **Then** claim hits and prose hits come in separate lists, prose marked as the user's own text.

## Requirements (draft, numbers continue after FR-100)

- **FR-101**: A page MUST be able to hold a versioned prose body, stored as an immutable revision on every change, with author, time, reason and its parent revision(s).
- **FR-102**: Prose MUST NOT be evidence. Only claims are.
- **FR-103**: A statement in prose MUST be shown as verified only if it references an integrated claim. Other statements MUST be shown as own notes.
- **FR-104**: Saving prose MUST NOT create or change a claim. A claim MUST enter only through intake (FR-003), also when proposed from the editor.
- **FR-105**: The system MUST search titles, prose, tags, properties and claims without a model. Prose hits MUST be returned apart from claim hits and marked as the user's own text (105b: an answer part MUST NOT rest on prose alone, and the answer MUST say when only prose matched).
- **FR-106**: A reference to a retired, disputed or removed claim MUST be shown with that state (FR-061), not dropped.
- **FR-107**: Links, claim references, tags and properties MUST be derived from the text on save, in the same transaction as the revision, per revision. Backlinks, unlinked mentions and graph data MUST be answerable from them for the current revisions, while earlier revisions keep their own.
- **FR-108**: The text format MUST be CommonMark with GFM extensions, wiki links, tags, frontmatter properties, embeds and claim references; raw HTML MUST be rejected or neutralised on save. A revision MUST NOT exceed 256 KiB of text.
- **FR-109**: When a page has more than one head revision after sync, the system MUST report a conflict, return all heads, and MUST NOT discard any. A merge revision MUST name all merged heads as parents.
- **FR-110**: A claim embed MUST show the claim with its provenance, credibility and open disagreements, never the bare text.

## Scope note

The graphical interface is its own app in haex-vault's launcher (owner, 2026-12-22), like the vault's built-in apps; it is specified and built in the vault, not here. brain provides the contract: page read, prose save, conflict report, the editor proposal path into intake, search, tag/property filter, backlinks and graph data, plus chat tools to open and follow pages. The spec line that excludes "any dedicated graphical interface for the wiki" stays true for brain and gets a sentence pointing to this story.

## Remaining details (not decisions, fixed during planning)

1. Exact grammar of `[[...]]`, embeds and frontmatter, and how a sentence is delimited for the "own note" mark.
2. Whether a merge needs a three-way helper or only shows both versions side by side (the vault's concern).
3. Migration: one new schema file after 0002, and the existing `page_link` functions and tests stay untouched.
