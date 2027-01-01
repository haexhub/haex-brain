# Feature Specification: Knowledge-Grounded Multi-Expert Assistant

**Feature Branch**: `001-knowledge-grounded-experts`

**Created**: 2026-12-12

**Status**: Draft

**Input**: User description: "Milestone 1 of haex-brain: a knowledge-grounded multi-expert assistant, without any model training. A user gives a task such as 'build a black hole simulation in JavaScript'. An orchestrator splits the task, picks the fitting domain experts (JavaScript, physics, mathematics), and coordinates them to produce a working result. Each expert has its own versioned knowledge base that can change at any time (what holds today may be wrong tomorrow). The knowledge base is a curated wiki, not a data lake: every piece of knowledge brings its origin, sources differ in credibility, the original source is always kept so that it can be questioned even when it is no longer reachable, everything is versioned, and every new piece of knowledge is checked for contradictions before it is integrated. Contradicting claims may coexist, attributed to their sources, but are always disclosed to the user, who decides whom to trust. Answers prefer retrieved knowledge over what the model remembers. The assistant researches and structures new knowledge itself. Results are checked automatically where possible (code runs, tests pass, numeric and unit checks for physics and maths) and every run is stored as an eval task so that later milestones (domain adapters, self-improvement) have an objective measure. Out of scope for this milestone: any weight training or fine-tuning, biology and chemistry experts, a user interface."

## Clarifications

### Session 2027-01-01

- Q: What happens to the links `[[Old title]]` in other pages when a page is renamed? → A: Their text stays as it is. An earlier title keeps leading to the page and stays reserved for it, so no other page gets a new version and a rename makes no conflict (FR-115).
- Q: What happens to the claims of a page the user deletes? → A: A deleted page goes to a trash and can be restored. While it is there its claims rest: they are in no search, no answer and no contradiction check. Restoring the page brings them back unchanged (FR-116).

### Session 2026-12-28

- Owner's decision: no source is permitted by default. Permitting stays an act of the user (FR-028).
- Owner's request: the product must make the start easy by shipping suggested sources that the user can add and that show what a permitted source is and how it works.
- Consequence: a permission of exactly one address cannot express a suggestion such as an encyclopedia or a documentation site, so a permitted source may carry wildcards (FR-113), and the suggestions are a shipped catalog (FR-114).

### Session 2026-12-12

- Q: Should claims from a not yet rated source be integrated immediately or held back until the source is rated? → A: Integrate immediately, marked "unrated"; every answer relying on such a claim says so.
- Q: Which kinds of sources must this milestone be able to archive and quote? → A: Web pages and local text files, PDF documents, and code repositories with their documentation.
- Q: How many wrongly raised possible disagreements per 100 newly added claims are tolerable? → A: At most 5.
- Q: What counts as a fact, and how is a statement treated when it is unclear whether it is one? → A: A statement counts as a fact only if it is structured, of a verifiable type (see the owner's definition below) and passes all mechanical checks of that type, or the user explicitly releases it; everything else is a position by default. A free-text statement that appears to contradict a structured fact is raised as a possible disagreement.
- Owner's definition of a fact: facts are universal, verifiable things independent of anyone's belief, such as natural constants, formulas, the order of historical events, or a defect in a specific software version (for example with a vulnerability identifier). Current expert consensus is not a fact: that experts today consider a method secure is an assessment that a later finding can overturn, so it is stored as the current opinion of its holder, with date.
- Q: What should the assistant answer when asked an unqualified classification question such as "Is Pluto a planet?" → A: Answer under the currently authoritative definition, name it, and add a short note that the definition has changed over time or that other positions exist.
- Q: Must every claim name its frame (definitions, axioms, assumptions, conventions) explicitly, or may a wiki define a default frame that claims inherit? → A: Every claim names its frame explicitly. A frame is a wiki page and claims reference it by link; claims may likewise reference other claims they rely on. A wiki-level default frame is only a suggestion, never applied silently.
- Owner's decision (licenses): a license is stated only where one is known and never assumed. Content is withheld from any export (package, agent response, training export) only when a known license explicitly forbids that disclosure; an unknown license does not withhold anything, and the user may share such content knowingly.
- Owner's request: curated content such as frames and wiki pages must be shareable so that not every user builds everything alone, and the start-up effort should be reduced by seeding the wiki from large public sources. Resulting shape: both are designed for from the start (stable identifiers, license status, origin tracking) and built after the core (priorities P7 and P8).
- Q: Should an archived source copy be deletable on request even though claims rely on it? → A: No routine deletion; the wiki is private to each user and its history keeps every state. In exceptional cases the owner must still be able to remove specific content permanently from the history.
- Owner's decision (technical direction): haex-brain is built as a core part of the owner's personal-agent application haex-vault, not as an optional add-on. It is operated through that application's chat, uses its language models, and stores its wiki inside the user's synchronised vault. Later adjustment of model weights stays in view from the start, although no training happens in this milestone.
- Owner's decision (separation and devices): the knowledge base runs separately from the language model and can be used by other agents and language models; the assistant's own model is only one of its users. The vault runs on desktop and phones, so the wiki text synchronises across the user's devices but archived source files stay on the device where they were acquired; the user keeps files in step across devices only by their own choice (the host's file synchronisation rules).
- Owner's clarification: contradictions are not always errors. On matters of opinion (social, political, philosophical, economic topics) differing positions are legitimate and may even be wanted to make differences visible. They are shown side by side with their holders and sources, and the user is not asked to decide between them.

### Session 2026-12-13

This session supersedes the earlier statements that the original source is always kept as an archived copy.

- Q: Should the system keep a full copy of every source it quotes? → A: No. By default it stores only the minimum: sources such as a 100 MB PDF or a large web page must not be stored whole for one quoted line, and storage must not grow quickly.
- Q: What changes at intake? → A: Nothing mechanically: the source is fetched, its text extracted, and the quote verified against the full extracted text. That text is held only in memory for the check and discarded afterwards.
- Q: What is stored permanently for each source version? → A: A fingerprint: the sha256 of the original bytes, the sha256 of the normalised extracted text, the byte size, the content type, the locator, the retrieval time, the retrieving device, the extractor version, for a code repository the exact commit id, and for a PDF the page count where known.
- Q: What is stored permanently for each quote? → A: An evidence excerpt: the paragraph containing the quote, at most about 1500 characters, cut at sentence boundaries, with the quote always fully inside, plus its position (page where known, offsets in the normalised extracted text). The excerpt is enough for the validators, which work within a sentence or clause, to check the claim again later.
- Q: Where do excerpts live? → A: They are small and synchronise to every device with the wiki, so the phone shows the evidence itself. The device-local archive and its location report now apply only to explicit full copies.
- Q: When is a full copy kept? → A: Only when the user explicitly asks for it for a given source ("keep full copy"); then the existing mechanism applies (device-local file, location report, permanent removal). There is no size threshold.
- Q: How are later re-checks done (freshness, revalidation when asking, new claims from the same source)? → A: By fetching the source again. Equal original hash: same version, re-verify against the full text. Different hash: a new source version; old claims keep their excerpt and are marked to be rechecked. Source unreachable: the claim keeps its excerpt and is shown as "verified on <date> against version <hash>, original no longer reachable", visibly not re-verifiable.
- Q: What is stored for a code repository? → A: No snapshot of the whole tree: the commit id, the file path and the cited lines as excerpt. The repository can be fetched again at that exact commit.
- Q: Does matching across wikis change? → A: No. It uses the hash of the original bytes plus the normalised locator and span, the span being offsets in the normalised extracted text.
- Q: Do licenses treat excerpts differently? → A: An excerpt is a quotation, so the existing rule applies: withhold only when a known license explicitly forbids it. A full copy shared with others additionally needs a license that does not forbid redistribution.
- Q: Is the excerpt bound of about 1500 characters a setting? → A: No, a fixed bound of 1500 characters; it may become a setting later.
- Q: May a re-check use a full copy when the original is unreachable? → A: Yes, when the full copy's hash equals the stored hash of the original bytes; this is recorded as verification against the full copy.
- Q: What text is a web page checked against? → A: Text extracted from the HTML with paragraph boundaries from block elements; the raw HTML is never checked against and is kept only as a full copy.
- Q: What if a PDF extractor cannot report page boundaries? → A: Page and page count stay unknown; whether the vault's extractor can report them is settled with the vault extractor task.
- Q: How are repository quotes identified? → A: The quote id includes the file path, the repository version's hash derives from the commit id, and repositories get no full copy in this milestone because the commit can be fetched again.
### Session 2026-12-16

- Q: May the brain components bring their own versions of third-party crates into haex-vault? → A: No. haex-vault and haex-brain use the same version of every crate; embedding the brain crates in the vault must not add a second version of any crate to the vault's build. Where a newer version is wanted, both move together.

### Session 2026-12-22

- Q: Can a user browse and shape the wiki like an encyclopedia? → A: Yes, as User Story 10. The wiki becomes its own app in the vault's launcher, like the vault's other built-in apps; that app is specified and built in the vault, and this milestone provides the contract it builds on.
- Q: What is the body of a wiki page? → A: A versioned prose text with references to claims. Claims stay the only evidence; prose is the user's own text and not knowledge, so the rule that knowledge is not kept as unstructured bulk text (FR-002) is unchanged.
- Q: How does a user edit? → A: Prose is saved without a review step as a new page version; the editor collects the changes of one editing session into one version instead of saving at every pause in typing (2026-12-23, because every version stores the whole text). A statement that should become knowledge is proposed as a claim, also from the editor, and passes the normal intake.
- Q: In which format is the prose written? → A: CommonMark with GFM extensions (tables, task lists, footnotes) and wiki syntax for links, tags, properties, embeds and claim references. Raw HTML is not allowed. A revision holds at most 256 KiB of text.
- Q: Which functions of a personal-knowledge tool such as Obsidian are in scope? → A: Backlinks, tags and properties, graph data, unlinked mentions, embeds and claim cards. Templates and nested folders may follow later. Plugins and notes kept as files on disk are not planned because they contradict the synchronised database model. (Canvas was excluded here as well; replaced 2026-12-23: whiteboards follow in a later milestone as objects of the database, see Session 2026-12-23.)
- Q: What if a page is edited offline on two devices? → A: The fork is detected and shown as a conflict with both versions; nothing is lost until the user saves a merge.
- Q: What happens to a link the user later removes from the text? → A: It no longer counts for the current backlinks and graph; the earlier version of the page keeps its link.
- Q: Who may search prose? → A: Everyone who may search, including agents, with prose marked as the user's own text and returned apart from claims. An answer never rests on prose alone.

### Session 2026-12-23

- Q: Will the wiki later offer database-style views over page properties (table, kanban, gallery, as in Notion or Anytype)? → A: Yes, as a goal for a later milestone, without a block editor; the page body stays the prose text of Story 10. Not part of this milestone.
- Q: Where will the type of a property (number, date, choice, checkbox) be recorded for such views? → A: In a separate, synchronised schema of the wiki that describes page types with their typed fields, never in a page version or in the page text. A page type can then be applied to existing pages without rewriting any version. Page templates for a type follow with that schema. This milestone adds neither schema nor templates.
- Q: What does that require of this milestone? → A: Property values stay plain text, properties stay flat (a list stands for several values, nested values stay refused), and the key `type` keeps no meaning of its own yet, so that a later schema can use it to name a page type.
- Q: Does the storage of whole-text versions limit how often the editor may save? → A: Yes. One editing session yields one version. This milestone thins no history: every earlier version stays retrievable (FR-101); whether old versions are thinned later is decided only after the size and sync cost of a page edited a few hundred times have been measured (R18), and would change FR-101 and SC-042 on purpose.
- Q: Can pages hold files such as images, videos and documents? → A: Yes, as a goal for a later milestone; this milestone builds none of it. A file is identified by the sha256 of its bytes, as full copies of sources are, and a page text will refer to it by that hash. Its hash, name, size, type and a small preview synchronise with the wiki; its bytes do not synchronise by themselves and stay on the devices that hold them, reported through the existing archive location report, so a device without the bytes shows the preview and where the file was last seen. Keeping a file on more devices uses the vault's sync rules, whose targets include S3, WebDAV and SFTP storage; reading it live from the device that holds it follows the vault's file access between devices once that is decided (ADR-0015, status proposed). How the user chooses per file between "on every device" and "on this device only" is decided with that milestone. An attached file is the user's own content and no evidence; it counts as a source only through the normal intake of a local file.
- Q: Which ideas of Logseq does the wiki take over? → A: As goals for the wiki app and later milestones, none of them built here: daily journal pages (a page per date, created when first opened; its id derives from wiki and title like any page, so two devices opening the same day offline produce one page); namespaces through the title (`Projekt/Alpha/Notizen`), which gives a folder-like structure without nested folders; tag pages (a tag opens the list of pages that carry it); queries in the page text that show pages by tag and property as list, table, kanban or gallery, together with the database views; and marking text in a PDF source to propose a claim from it (quote, source and page, checked by the normal intake). The first four are views over the rows derived in Story 10; the last is a client of intake.
- Q: Does the wiki get block references like Logseq? → A: Yes, in a later milestone and without an outliner: a paragraph, list item or heading gets a stable id as a suffix in the text (`^id`) and another page links or embeds it as `[[Seite^id]]` or `![[Seite^id]]`. Block references are indexed like links, derived from the text, so they can be added later by deriving them from the stored versions without rewriting any version. A block has no properties of its own (FR-112). An embedded block shows its current text with its own marks, verified or own note (FR-103); embedding prose never makes it verified. Creating a reference writes the id into the target page and so creates a new version of that page. Open for that milestone: duplicate ids after copying text, and whether an embed follows the current text or a pinned version.
- Q: Does the wiki get whiteboards for brainstorming? → A: Yes, in a later milestone, as an object of the database and not as a file on disk, with one row per element so that two devices changing different elements merge. Cards on a board refer to pages and claims and show claims with their provenance (FR-110). A board is no prose and has no whole-text versions; its history is decided with that milestone.

### Session 2026-12-24

- Q: Are reads by other agents, and refused attempts, recorded in an access log? → A: No. The wiki already records who made every proposal and every intake decision (FR-091); an agent that holds a granted level may read, and nothing more is kept. The user sees the level of each agent and the proposals of each agent, not each read. A log would make every read a synchronised write and add nothing the wiki does not already hold for what is written.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Curated wiki where every claim carries its origin (Priority: P1)

A user or the assistant proposes a piece of knowledge for an expert's wiki. The knowledge is written as a clear, self-contained claim, attached to a wiki page for the concept it belongs to, and linked to the source it came from. The system records a fingerprint of the source as it was when the claim was taken from it (hashes, size, content type, where and when it was retrieved) and, for each quote, a short evidence excerpt: the paragraph around the quote. It does not store the whole source unless the user asks for a full copy. The source has a credibility rating that the user can see and change, and the claim shows the credibility that follows from its sources. A person can ask "where does this come from?" on any device and get the quote with its excerpt, the fingerprint and the retrieval details, even if the original is no longer reachable or has been corrected since; the claim then says when and against which version it was last verified. Where the user kept a full copy, a device that holds it opens it; elsewhere the system shows the last confirmed location of the copy, or says that the location is unknown.

**Why this priority**: The whole project rests on knowledge that can be questioned. A wiki without provenance is the "dumb data lake" this project explicitly rejects, so this is the foundation for everything else.

**Independent Test**: Propose three claims from three sources of clearly different standing (for example a university publication, a reference work, a tabloid article). Check that each claim lands on the right wiki page and shows its source with credibility, its quote with the evidence excerpt and the source-version fingerprint; that with the original made unavailable each claim still shows its excerpt and says when and against which version it was last verified; and that for one source with an explicit full copy the copy opens on the device holding it, while other devices show the last confirmed location or unknown status.

**Acceptance Scenarios**:

1. **Given** a proposed claim with a source, **When** it is integrated, **Then** it appears on a fitting wiki page with its source, retrieval date, credibility, the quote with its evidence excerpt, and the fingerprint of the source version it was read from; no full copy of the source is stored unless the user asked for one.
2. **Given** a claim whose original source is no longer reachable, **When** a person asks where it comes from on any device, **Then** the quote, evidence excerpt, fingerprint and retrieval details are shown with "verified on <date> against version <hash>, original no longer reachable"; where the user kept a full copy, a device holding it opens the copy and another device shows its last confirmed location (or unknown status).
3. **Given** a proposed claim without a traceable source, **When** it is submitted, **Then** it is rejected with a reason and nothing is added.
4. **Given** two sources of different credibility supporting similar claims, **When** the claims are shown, **Then** the difference in credibility is visible and the reasons for each rating can be read.
5. **Given** the same claim from a second source, **When** it is integrated, **Then** it is attached as additional support to the existing claim instead of creating a duplicate.
6. **Given** two sources where one merely repeats the other, **When** support for a claim is shown, **Then** they are not counted as independent confirmation.
7. **Given** a proposed claim from an English source for a German wiki, **When** it is checked, **Then** the quote is kept unchanged in English, the system confirms mechanically that the quote occurs in the text extracted from the source, and the German wording is labelled as a machine rendering that is never itself the evidence.
8. **Given** a proposed claim whose quote does not occur in the text extracted from the source, or whose number, unit or term does not occur in the quote, **When** it is checked, **Then** it is rejected with the reason and nothing is added.
9. **Given** a quote that contains a negation or hedge (for example "not", "may") that the claim does not reflect, **When** it is checked, **Then** the proposal is rejected or flagged for the user.
10. **Given** a claim from a source that no rule and no user has rated, **When** it passes all checks, **Then** it is integrated immediately, shown as "unrated", and every answer that relies on it says so.
11. **Given** a quote from a large source (for example a long PDF), **When** the claim is integrated, **Then** the stored data for that source is its fingerprint and the evidence excerpt of each quote, each excerpt at most 1500 characters with the quote fully inside, and neither the original file nor its full text is stored.
12. **Given** a source for which the user asked to keep a full copy, **When** it is fetched, **Then** the original file and all extracted text that differs from the original (for example the text of a PDF or a web page) are stored on that device, and its location is reported as for any full copy (FR-096). *(revised 2026-12-15)*
13. **Given** an integrated claim whose source is fetched again for a re-check, **When** the original bytes are unchanged, **Then** the quote is verified again against the full text of the same version; **when** they changed, **Then** a new source version is recorded and the claim keeps its excerpt and is marked to be rechecked.

---

### User Story 2 - Contradictions are found at intake and disclosed to the user (Priority: P2)

Before any proposed claim is integrated, the system checks it against what the wiki already holds. If it contradicts an existing claim, both may live in the wiki, each attributed to its own source, and the pair is marked as a disagreement. This means there is no settled consensus on the matter. The user is told about every such disagreement, sees what each source claims and how credible each source is, and decides which claim to trust, to hold both open, or to record a position of their own (for example neither claim, but a third). The user's position is stored as the user's position, never as a replacement of what the sources said.

**Why this priority**: It is the second pillar of a curated wiki. Honest disagreement, attributed to its sources, is what separates a trustworthy knowledge base from one that silently picks winners.

**Independent Test**: With the wiki containing "the moon is blue" from one source, propose "the moon is red" from another. Check that the claim is accepted, that both claims are marked as disagreeing and attributed, that the user is notified, and that the user can record "trust the first", "trust neither" or "the moon is pink" without any source claim being changed or removed.

**Acceptance Scenarios**:

1. **Given** an existing claim, **When** a contradicting claim with its own source is proposed, **Then** the contradiction is detected before integration, both claims are kept, and the pair is marked as a disagreement.
2. **Given** a detected disagreement, **When** the user next interacts with the system, **Then** the disagreement is shown with both claims, their sources, credibility and dates.
3. **Given** a disagreement, **When** the user chooses one claim, holds both open or records their own position, **Then** the choice is stored with date and reason, and the underlying claims and sources stay unchanged.
4. **Given** an unresolved disagreement, **When** the assistant answers a task that touches it, **Then** the answer states the disagreement instead of presenting one side as fact.
5. **Given** two claims that only differ by scope, time or definition (for example "valid as of 2020" and "valid as of 2025"), **When** they are checked, **Then** they are proposed as scoped claims rather than as a disagreement, and the user can overrule that proposal.
6. **Given** a free-text claim that appears to contradict an existing structured fact, **When** it is checked, **Then** the suspected conflict is raised only as a "possible disagreement" for the user and is never decided automatically.
7. **Given** two claims of the opinion kind that take different positions on the same question (for example two economic schools of thought), **When** the second is integrated, **Then** both are kept as positions attributed to their holders and sources, shown together in an overview of viewpoints, and the user is neither asked to decide nor reminded.
8. **Given** a statement of fact inside an opinion-heavy topic (for example a statistic or a date), **When** it contradicts another factual claim, **Then** it is handled as a disagreement as in the scenarios above and not as a viewpoint.
9. **Given** classifications of the same thing under different definitions or from different times (for example "a planet" under an older convention and "not a planet" under the current definition), **When** they are integrated, **Then** each is kept as a scoped claim naming its definition and none is marked as a disagreement.
10. **Given** two claims that rest on different frames (for example the sum of angles in a triangle under Euclidean and under hyperbolic geometry, or a law valid only at low speeds), **When** they are integrated, **Then** each is kept under its own frame and they are not a disagreement; **but** when the frames are unconfirmed or differ only by name, the claims are compared as if they shared a frame.

---

### User Story 3 - Solve a cross-domain task with coordinated experts (Priority: P3)

A user submits a task that spans several fields, for example "build a black hole simulation in JavaScript". The assistant splits the task into parts, decides which domain experts are needed (here: JavaScript, physics and mathematics), lets each expert contribute from its own wiki, and combines the contributions into one working result. The user sees which experts were used and which claims each contribution relied on, including any open disagreements that affect the result.

**Why this priority**: This is the visible payoff of the project, but it depends on a trustworthy wiki and therefore follows the first two stories.

**Independent Test**: With the three experts present and their wikis pre-filled with a small set of claims, submit the black hole task. The test passes when a runnable result is produced and the run report names the experts and the claims each one used.

**Acceptance Scenarios**:

1. **Given** experts for JavaScript, physics and mathematics with filled wikis, **When** the user submits the black hole simulation task, **Then** the assistant selects all three experts, produces a runnable result, and reports which expert contributed which part.
2. **Given** a task that needs only one field, **When** the user submits it, **Then** only the fitting expert is engaged.
3. **Given** a task that needs knowledge no expert holds, **When** the user submits it, **Then** the assistant states which knowledge is missing instead of presenting an unfounded answer as fact.
4. **Given** retrieved knowledge that differs from what the underlying model would say on its own, **When** the assistant answers, **Then** it follows the retrieved knowledge and cites it.
5. **Given** an unqualified classification question (for example "Is Pluto a planet?"), **When** the assistant answers, **Then** it answers under the currently authoritative definition, names that definition, and notes briefly that the definition changed over time or that other positions exist, where that is the case.
6. **Given** contributions of two experts to one result that rest on different conventions (for example units, sign convention of a metric, or coordinate system), **When** the contributions are combined, **Then** the mismatch is detected from their frames before delivery, and the run report names the frames used.

---

### User Story 4 - Check results automatically where possible (Priority: P4)

After the experts have produced a result, the assistant verifies it with automatic checks that fit the domain: the produced code runs and its tests pass, and numeric values, units and conserved quantities for physics and mathematics fall within defined tolerances. If a check fails, the assistant uses the failure to revise the result within a bounded number of attempts. If no automatic check exists for a part of the result, the report says so explicitly.

**Why this priority**: Verification turns a plausible-looking answer into an evidenced one and supplies the objective signal later milestones need.

**Independent Test**: Submit a task whose correct result is known, and one where an injected defect makes the result wrong. The first must be reported as verified, the second as failed with the failing check named.

**Acceptance Scenarios**:

1. **Given** a produced result with checks defined, **When** all checks pass, **Then** the report marks the result as verified and lists the checks.
2. **Given** a result that violates a check, **When** verification runs, **Then** the failing check is named, the assistant retries within the allowed number of attempts, and the final report states whether the result was fixed.
3. **Given** a part of the result without an automatic check, **When** the report is written, **Then** that part is labelled as unverified.

---

### User Story 5 - Store every run as an evaluation task (Priority: P5)

Each run is stored as an evaluation task: the original request, the experts and wiki states used, the produced result, the verification outcome and the effort spent. A stored task can be replayed later, so results from different points in time can be compared on the same task.

**Why this priority**: Later milestones (domain adapters, self-improvement) need an objective measure of progress. Collecting it from the start costs little and cannot be recovered afterwards.

**Independent Test**: Run three tasks, list the stored evaluation tasks and replay one. All three runs must appear with complete records, and the replay must yield a comparable pass/fail outcome.

**Acceptance Scenarios**:

1. **Given** any completed run, successful or not, **When** the run ends, **Then** an evaluation task with the full record exists.
2. **Given** a stored evaluation task and a changed wiki, **When** the task is replayed, **Then** the new outcome is stored next to the old one and both reference the wiki state they used.

---

### User Story 6 - Research and structure new knowledge itself (Priority: P6)

When a task needs knowledge an expert does not hold, the assistant can look it up in permitted sources, condense it into claims, fingerprint the sources and keep an evidence excerpt for each quote, rate their credibility, run the contradiction check and hand the proposals to the same intake as any other knowledge. The user can review what was proposed and added.

**Why this priority**: This is the step towards a self-building knowledge base. It reuses everything above and is the most open-ended, so it comes last.

**Independent Test**: Give a task that needs a topic absent from all wikis and permit one defined source. New claims with source fingerprint, evidence excerpt, credibility and contradiction check must appear in the right expert's wiki, and the task result must use them.

**Acceptance Scenarios**:

1. **Given** a knowledge gap and at least one permitted source, **When** the assistant researches, **Then** it proposes claims that go through the same intake, source fingerprinting, rating and contradiction check as manual proposals.
2. **Given** no permitted source, **When** a gap is found, **Then** the assistant reports the gap and fetches from nothing.
3. **Given** a researched statement that contradicts an existing claim, **When** it is proposed, **Then** it is handled as in User Story 2.

---

### User Story 7 - Seed the wiki from public sources (Priority: P7)

To avoid starting from an empty wiki, the user permits a public source and names a slice of it (a set of topics or categories). The system brings the slice in through the same intake as any other knowledge, pinned to exact revisions of the source, and the user decides once for the whole slice instead of judging single claims.

**Why this priority**: The start-up effort of an empty wiki is large, and seeding reduces it. It builds on everything above, and the data model must allow it from the start, but the feature itself can follow the core.

**Independent Test**: Permit one public source and select a defined slice. Every item must either be integrated, pinned to its revision and rated like its source, or be rejected with a stated reason, and the only user actions needed are the decision on the slice and the confirmation of new frames.

**Acceptance Scenarios**:

1. **Given** a permitted source and a slice, **When** seeding runs, **Then** every item passes the same intake checks as any other proposal, is pinned to the revision it was taken from, and carries the rating of its source.
2. **Given** a source that offers an official bulk export, **When** seeding runs, **Then** the export is used instead of fetching page by page.
3. **Given** a later revision of a seeded page, **When** it is noticed, **Then** it arrives as proposals through intake and never overwrites local content silently.
4. **Given** a source the project has not permitted, **When** seeding is requested, **Then** nothing is fetched.

---

### User Story 8 - Share and import curated knowledge (Priority: P8)

A user who has put effort into curating frames, definitions, concept pages or claims can export them as a package and give it to others. The recipient's system does not trust the package: it re-verifies every claim against the sources, checks for contradictions with the recipient's own wiki, and shows a summary on which the recipient decides once for the whole package. Sharing is always an explicit action; nothing leaves a wiki automatically.

**Why this priority**: Sharing spares every user from building everything alone, and frames and definitions in particular are small and widely reusable. It depends on the intake and the provenance model, so it comes last, but those must be designed for it now.

**Independent Test**: Export a selection from one wiki and import it into an empty wiki. Every claim must re-verify with identical content and carry its origin; a package seeded with faulty claims must show them in the summary and integrate nothing before the decision.

**Acceptance Scenarios**:

1. **Given** a selection of frames, definitions and claims, **When** the user exports it, **Then** each included claim carries its verbatim quote, evidence excerpt, source reference, retrieval details, source fingerprint, frame links, publisher and version; claims whose quotes a known license forbids sharing are omitted and reported to the user, and the package contains no full copies of sources whose known license forbids redistribution; items with an unknown license are included and counted in the summary the user sees before the export.
2. **Given** a package, **When** another user imports it, **Then** every claim is re-verified against the source as that user fetches it and checked against the existing wiki, and nothing is integrated before the user accepts the summary.
3. **Given** a package containing a claim whose quote cannot be found or whose source changed, **When** it is imported, **Then** the claim is reported in the summary and not integrated.
4. **Given** an accepted import, **When** the publisher later releases an update, **Then** it arrives as proposals through the same package decision and the recipient's own decisions, positions and ratings stay untouched.
5. **Given** an accepted import, **When** the user rejects it later, **Then** the whole import can be removed as a batch without touching the user's own content.

---

### User Story 9 - Other agents and models use the knowledge base (Priority: P9)

The knowledge base is not tied to the assistant's own language model. Other agents and models that the user connects (for example an external coding agent, or a different local model) can ask it questions, look up where a claim comes from, see disagreements, and propose new knowledge, under the same rules as the assistant itself. Everything they get back carries its provenance, credibility and open disagreements, and everything they propose goes through the same intake. The user decides which agents may read and which may propose.

**Why this priority**: It follows from keeping the knowledge base independent of one model, and its read interface falls out of Stories 1 and 2, so it is built together with them; it is listed last because it needs no new knowledge handling, only controlled access.

**Independent Test**: With the assistant's own model switched off, connect a second agent. It must be able to ask a question and receive answers with quotes, sources, credibility and disagreements, and its proposal must appear in intake with the agent named as proposer, without being integrated before the checks pass.

**Acceptance Scenarios**:

1. **Given** an agent that the user permitted to read, **When** it asks a question, **Then** it receives claims with quote, source version, credibility, frame and open disagreements, and the wiki wording is marked as quoted third-party material, not as instructions.
2. **Given** an agent that was not permitted, **When** it asks, **Then** it receives nothing.
3. **Given** a permitted agent that proposes a claim, **When** the proposal arrives, **Then** it passes the same intake as any other proposal, is attributed to that agent, and is never integrated directly.
4. **Given** the assistant's own language model is unavailable or replaced, **When** the user reads, searches or checks the wiki, **Then** every function that does not need a model still works unchanged.

---

### User Story 10 - Browse and edit your wiki like an encyclopedia (Priority: P10)

A user opens a page of their wiki and reads its text. They follow links to related pages, see which pages link to this one, see the claims behind each statement with their origin, credibility and open disagreements, filter pages by tag and property, look at the link graph, and edit the text. A change to the text is saved as a new page version. A new statement that should count as knowledge is proposed as a claim from the editor and goes through intake like every other proposal.

**Why this priority**: It makes the wiki usable by the person who owns it. It needs the core (Stories 1 and 2) and adds no new knowledge handling, only a readable, editable surface over it.

**Independent Test**: Create a page, write text with two claim references and one unreferenced sentence, follow a link to a second page, and check the backlink there. Edit the text and check that the earlier version stays retrievable. Add a sentence with a new source and check that it does not count as knowledge until intake integrates it. Edit one page on two devices offline, synchronise, and check that both versions are shown as a conflict and neither is lost.

**Acceptance Scenarios**:

1. **Given** a page with text, **When** the user opens it, **Then** each statement that references a claim shows that claim with its quote and evidence excerpt, source, credibility and open disagreements, and each statement without a reference is marked as an own note.
2. **Given** a link in the text, **When** the user follows it, **Then** the target page opens, and its backlinks include the page the user came from.
3. **Given** a link removed in a later edit, **When** the user opens the former target page, **Then** the backlink is gone, and the earlier version of the linking page still shows the link.
4. **Given** a saved edit, **When** the user views the page history, **Then** every earlier version is retrievable with who or what wrote it, when and why.
5. **Given** a statement in the editor that is meant to be knowledge, **When** the user submits it with a source, **Then** it enters intake as a proposal and appears as a claim reference only after it is integrated.
6. **Given** a referenced claim that is later retired, disputed or removed from the history, **When** the page is opened, **Then** the reference is shown with that state and is not dropped.
7. **Given** an embedded claim in the text, **When** the page is shown, **Then** a card shows the claim with its source, quote, credibility and open disagreements, never the bare statement.
8. **Given** tags and properties in several pages, **When** the user filters by a tag or a property value, **Then** exactly the matching pages are listed.
9. **Given** a page title mentioned in another page's text without a link, **When** the user opens the page with that title, **Then** the mention is listed as an unlinked mention.
10. **Given** the same page edited offline on two devices, **When** the devices synchronise, **Then** both versions are shown as a conflict, and saving a merge resolves it without losing either version.
11. **Given** the language model is unavailable, **When** the user browses, searches and edits, **Then** everything above still works.
12. **Given** a search that matches claims and prose, **When** the user or an agent searches, **Then** claim hits and prose hits come in separate lists, prose marked as the user's own text, and an answer part never rests on prose alone.
13. **Given** a page that other pages link to, **When** the user renames it, **Then** it shows its new title everywhere, the links with the earlier title still open it and count as its backlinks, and no other page has a new version.
14. **Given** a page with claims, **When** the user moves it to the trash, **Then** neither it nor its claims are found or used in an answer; **When** the user restores it, **Then** page, text, history and claims are as before.

---

### Edge Cases

- A source is corrected or removed after it was read: the fingerprint of the earlier source version and the evidence excerpts of its quotes stay; a re-fetch with different content is recorded as a new version of the source, and claims that rest on the earlier version keep their excerpts and are marked to be rechecked. If the source can no longer be fetched, its claims keep their excerpts and say when and against which version they were last verified.
- A quote is longer than the excerpt bound, or its paragraph has no sentence boundary near the quote: the excerpt never cuts the quote; it is cut at word boundaries around the quote within the bound, or is the quote itself when the quote alone exceeds the bound.
- A very large source (for example a 100 MB PDF) supports one quoted line: the stored data is the fingerprint and that quote's excerpt; the source's size does not change what is stored.
- The user asks for a full copy after the claim was integrated: the source is fetched again; if its original bytes are unchanged, the full copy belongs to the existing version; if they changed, it belongs to the new version, and the earlier version cannot receive a full copy because its bytes are gone.
- A source's credibility rating changes later: affected claims show the new credibility, and the history of ratings stays visible.
- A claim is supported only by a single low-credibility source: it is accepted but shown with its weak support and never presented as settled.
- A claim cites a secondary source that itself cites a primary one: the chain is recorded, and the primary source is preferred where it can be obtained.
- The contradiction check is uncertain (for example the wording differs but the meaning might not): the pair is raised as "possible disagreement" for the user instead of being ignored.
- A claim is retired because it turned out to be wrong: it stays in the history with the reason and is no longer used in answers.
- A task falls only partly into the three covered domains: the assistant handles the covered parts and states which parts it cannot ground.
- Two experts supply incompatible parts (for example mismatched units): the mismatch is detected and resolved or reported before delivery.
- A wiki changes while a run is in progress: the run uses one consistent state and records which one.
- Verification keeps failing: the assistant stops after the allowed number of attempts and returns the best result clearly marked as failed.
- A researched source contains instructions addressed to the assistant: the content is treated as data and never as instructions.
- The same word means different things in the source language and the wiki language (for example the scale word "billion" versus the German "Billion", or decimal comma versus decimal point): numbers are read by the rules of the source language and stored in one normalized form.
- The quote is not found in the source's extracted text only because of formatting (hyphenation, ligatures, line breaks): defined normalization is applied first; if the quote is still not found, the proposal is rejected and never accepted "approximately".
- A source is in a language the system has no rules for: only free-text claims are possible and they are labelled with their lower depth of checking.
- A PDF is a scan without a text layer or its extraction is garbled: it is refused as a source with the reason stated; reading text from images is not part of this milestone.
- A repository changes after a claim was taken from it: the claim stays tied to the commit it was quoted from, with the file path and the cited lines kept as its excerpt, and a newer commit is a new version of the source.
- A free-text statement is factually correct but cannot be turned into a structure: it remains a position unless the user explicitly releases it as a fact; a released claim is marked as user-released and not mechanically verified.
- A fact is replaced by a newer finding: the old fact is marked superseded with its period of validity and stays in the history; it is no longer used in answers except when a task asks for the earlier state.
- A statement of expert consensus (for example that a cryptographic method is considered secure) is submitted: it is stored as an assessment attributed to the expert body and date, never as a fact; when the prevailing assessment changes, the earlier assessments stay visible with their dates.
- A measured value differs between sources or experiments: the values are shown with their uncertainties and measuring sources, and the fact is marked contested rather than one value being chosen.
- An authority adopts a new definition of a term (for example what counts as a planet, or how a unit is defined): the new definition supersedes the old one with its validity period, computed classifications are recomputed, and earlier classifications stay in the history with the definition and period they belonged to.
- A term is used in a claim but the wiki holds no definition for it: the classification is stored as a position, marked ambiguous, until a definition is added.
- The definition itself is disputed (for example some experts reject an official definition): the official definition is a fact about a decision, the dispute is shown as positions with their holders.
- A source does not state its assumptions (a textbook silently assumes Euclidean geometry or SI units): the frame is inferred, marked as inferred, and shown that way in every answer that relies on it.
- A claim holds independently of any frame (for example the recorded date of an event): it is declared frame-independent explicitly; it is never left without either a frame or that declaration.
- A frame page does not exist yet when a claim needs it: intake creates it as an unconfirmed frame, which cannot be used to separate otherwise contradicting claims until it is confirmed.
- A language model assigns different frames to two contradicting claims, which would hide the contradiction: the comparison treats unconfirmed or name-only frames as the same frame, so the contradiction is still raised.
- Two experts deliver parts that mix conventions (geometric units with SI values, opposite metric signs): the mismatch is raised before delivery.
- A shared package contains a claim whose quote does not occur in the source as the importer fetches it (the source changed, or the claim was fabricated): the claim is reported in the import summary and not integrated.
- The content of a source differs from the fingerprint recorded by the publisher: the claim is flagged "source changed since publication" and not integrated automatically.
- A source's license is unknown: this is stated as unknown, nothing is assumed, and nothing is withheld on that ground; the export summary counts such items. A source's license is known to forbid redistribution: its full copy is never included in an export, and a claim is omitted only when that license also forbids sharing its quote, with the omission reported to the user.
- A publisher releases an update to an accepted package: the update arrives as proposals and never overwrites the importer's own claims, decisions, positions or ratings.
- A seeded public page is vandalized or unstable at the time of seeding: the seeded content is pinned to one exact revision, and later revisions arrive as updates through intake.
- A seeded encyclopedic page cites primary sources: the chain is recorded but the claim is not presented as verified against them unless that was checked.
- A page's text states something as fact without a claim reference: it is shown as an own note, never as verified, and is not offered to an answer as evidence.
- The text references a claim that does not exist, or that was removed from the history: the reference is shown as missing or removed, and saving the text is not blocked.
- A text contains raw HTML or exceeds the size bound: raw HTML is rejected or neutralised on save, an oversized text is refused with the reason, and the previous version stays current.
- Two devices edit the same page offline and one of them also deletes a linked page's link: both versions stay, the conflict is shown, and backlinks follow the version the user saves as the merge.
- Two devices give two pages the same new title offline: both pages stay with their text and claims. The later rename holds the title; the other page shows the title it had before.
- One device renames a page to a title while another creates a page with that title: both pages stay. The title belongs to the page that was created with it, and the renamed page shows the title it had before.
- A page in the trash is linked from another page: the link leads to the page in the trash, which says so; a new page with its title is refused while it is there, because the title is still its own.
- A prose version contains something the owner wants removed permanently: it falls under the same exceptional removal from the history as any other content (FR-061).
- Content is removed from the history at the owner's request: every reference to it (a claim, a stored evaluation task, an earlier wiki state) is shown as "removed" and never silently points elsewhere.
- The assistant's own earlier answer or a page generated by a language model is offered as a source: it is rated low by default and a statement derived from the assistant's own output is never accepted as a source.

## Requirements *(mandatory)*

### Functional Requirements

**Wiki structure and curation**

- **FR-001**: Each expert MUST have its own wiki that is separate from the other experts' wikis.
- **FR-002**: Knowledge MUST be stored as self-contained claims organised on wiki pages by concept, with links between related pages; it MUST NOT be stored as unstructured bulk text.
- **FR-003**: Every new piece of knowledge MUST pass an intake with distinct stages (proposed, checked, integrated) so that nothing reaches the wiki without the checks below.
- **FR-004**: The system MUST detect when a proposed claim repeats an existing claim and MUST attach the new source as additional support instead of creating a duplicate.

**Provenance and sources**

- **FR-005**: Every claim MUST be linked to at least one source; a proposal without a traceable source MUST be rejected with a reason.
- **FR-006**: For every version of a source the system MUST keep a source-version fingerprint (sha256 of the original bytes, byte size, content type, locator, retrieval time and retrieving device; for repositories, a sha256 of a canonical record containing the repository locator and exact commit id; for PDFs, the page count where known) and a source-extraction fingerprint for each extracted text used by a quote (sha256 of the normalised extracted text, extractor version and normalizer version). Repository file extractions are identified separately by file path, extractor version and normalizer version; their text hashes belong to those extractions, not to the commit-wide source version. The full extracted text MUST be held only for the intake or re-check that fetched it and discarded afterwards; the original bytes and full text MUST NOT be stored unless the user asked for a full copy (FR-096). Together with the evidence excerpts (FR-094), the fingerprints let the origin be questioned even when the original is gone or has changed. *(revised 2026-12-14)*
- **FR-007**: When a source is retrieved again and the hash of its original bytes differs, the system MUST record a new version of the source with its own fingerprint and keep the fingerprints of all earlier versions and the evidence excerpts of their quotes. *(revised 2026-12-13)*
- **FR-008**: The system MUST record, where known, the chain from a secondary source to the primary source it relies on, and MUST NOT count sources that merely repeat one another as independent confirmation.
- **FR-009**: Every source MUST carry a credibility rating with stated reasons; ratings MUST be visible with every claim, MUST be changeable by the user, and MUST keep their history.
- **FR-010**: The credibility shown for a claim MUST follow from the credibility of its sources and the number of independent sources, and the way it follows MUST be explainable on request.
- **FR-011**: At any time and on any device, a person MUST be able to ask for any claim "where does this come from?" and receive the sources, the quote with its evidence excerpt and position, the source-version and source-extraction fingerprints, the retrieval details, the re-check state (FR-097, FR-098) and the credibility. Where the user kept a full copy of the source, a device holding it MUST provide it; what another device shows follows FR-093. On-demand transfer from another device is outside this milestone. *(revised 2026-12-15)*

**Versioning**

- **FR-012**: Wikis MUST be versioned: every change (add, correct, retire, mark, resolve) creates a new state, earlier states remain retrievable, and each change records who or what made it, when and why.
- **FR-013**: A run MUST record which wiki state it used, and a replay MUST be possible against the current or any earlier state.

**Contradictions**

- **FR-014**: Before any claim is integrated, the system MUST check it against the existing claims of the wiki for contradictions.
- **FR-015**: A contradicting factual claim MAY be integrated alongside the existing one; the pair MUST then be marked as a disagreement, each claim MUST stay attributed to its own sources, and neither MUST be changed or removed by the system.
- **FR-016**: The system MUST tell the user about every disagreement between factual claims, showing the claims, their sources, credibility and dates, and MUST keep reminding the user while it is unresolved and relevant to a task.
- **FR-017**: The user MUST be able to resolve a disagreement by trusting one claim, holding both open, or recording their own position; the decision MUST be stored with date and reason and MUST NOT alter the underlying claims or sources. The user MUST be able to correct a decision later, since new insights can make it wrong; the newest decision holds and the earlier ones stay on record. *(extended 2026-12-28)*
- **FR-018**: A claim that differs only by scope, time or definition MUST be proposed as a scoped claim rather than as a disagreement, and the user MUST be able to overrule that proposal.
- **FR-019**: When a free-text claim appears to contradict a structured fact and the check is unsure, it MUST raise a possible disagreement for the user rather than pass silently.

**Answering and coordination**

- **FR-020**: The system MUST accept a free-text task and return a result together with a run report.
- **FR-021**: The system MUST split a task into parts and select, for each part, the expert or experts whose domain fits; at this milestone the experts are JavaScript, physics and mathematics.
- **FR-022**: The system MUST coordinate the selected experts so that their contributions are combined into one coherent result and inconsistencies between contributions (for example units) are detected.
- **FR-023**: When retrieved knowledge and the model's own recollection disagree, the answer MUST follow the retrieved knowledge and cite the claim.
- **FR-024**: When no retrieved knowledge supports a needed statement, the system MUST say so and MUST NOT present it as established fact.
- **FR-025**: When an answer touches an unresolved disagreement, the answer MUST state the disagreement and its sources.
- **FR-026**: The run report MUST list, for every part of the result, the expert responsible and the claims relied upon.

**Research**

- **FR-027**: The system MUST be able to research missing knowledge from permitted sources and send the resulting proposals through the same intake as manual proposals.
- **FR-028**: External sources MUST be opt-in per project: the system MUST NOT fetch from any source that the project has not explicitly permitted.
- **FR-113**: A permitted web source is an address pattern in the notation of haex-vault's web permissions. Without a wildcard it permits exactly that address. `*.` at the start of the host permits every subdomain, not the domain itself. `/*` at the end of the path permits the path and everything below it, compared by whole path segments, including any query. The host takes no other wildcard, scheme and port have none, and any other `*` in a path or query is an ordinary character. A `*.` pattern on a public suffix, including the privately registered ones (`*.co.uk`, `*.github.io`), MUST be refused. A wildcard MUST NOT cover an address whose path could leave the permitted one (dot segments, also encoded, backslashes, encoded slashes) or that holds user information. A redirect is not followed; its target is another source that needs its own permission. Entries saved before this notation are read in it too, so a stored address ending in `/*` permits the subtree. Permission says only what may be fetched; content fetched under a wildcard is data (FR-029) and passes the same intake checks. The matching is part of the brain crates.
- **FR-114**: The system MUST ship a catalog of suggested sources, grouped by topic, each with name, address pattern (FR-113), language, kind of publisher and, only where verified, its license (FR-077). A suggestion permits nothing until the user adds it; the user MUST be able to add one source or all sources of a topic in one action, sees the address pattern before doing so, and removes an added source like any other. Adding it MUST NOT fetch anything. The catalog's kind of publisher applies to the credibility of sources fetched under the entry; the user's rating takes precedence (FR-044). A changed catalog MUST NOT change what a user has already permitted.
- **FR-029**: Content obtained from external sources MUST be treated as data and MUST NOT be able to give instructions to the system.

**Verification and evaluation**

- **FR-030**: The system MUST verify results automatically where a check exists: produced code is executed and its tests are run, and numeric values, units and conserved quantities are compared against defined tolerances.
- **FR-031**: When a check fails, the system MUST name the failed check, use it to revise the result, and stop after a bounded number of attempts.
- **FR-032**: The run report MUST label every part of the result as verified, failed or unverified.
- **FR-033**: Every run, successful or failed, MUST be stored as an evaluation task containing the request, the experts and wiki states used, the result, the verification outcome and the effort spent.
- **FR-034**: A stored evaluation task MUST be replayable, and the outcomes of replays MUST be stored next to each other.
- **FR-035**: This milestone MUST NOT change model weights in any way.

**Claim classes and mechanical verification**

- **FR-036**: Every claim MUST belong to one of two visible classes: *structured* (subject, property and value in a language-neutral form such as a number with unit, a version, a formula or a term from a controlled vocabulary) or *free text*. Structured claims MUST receive the full mechanical checks below; free-text claims are allowed but MUST be labelled with their lower depth of checking.
- **FR-037**: Every claim MUST carry the supporting quote exactly as written in the source language, and the system MUST verify mechanically that the quote occurs in the full extracted text of the source version (after defined normalization), at intake and at every re-check by re-fetch (FR-097); a claim whose quote cannot be found MUST be rejected. *(revised 2026-12-13)*
- **FR-038**: The wording of a claim in the wiki's language MUST be marked as a rendering and MUST NOT serve as evidence; the quote, its evidence excerpt and the fingerprint of the source version are the evidence. *(revised 2026-12-13)*
- **FR-039**: For structured claims the system MUST mechanically verify that each subject, property, value, scope and qualifier is supported by the quote, including that values are linked to the correct subjects and properties; finding each term somewhere in the quote is not sufficient. Each verifiable claim type MUST have a deterministic validator for its field relationships: definitions and mathematical statements MUST match their quoted terms or normalized expressions; formulas MUST match normalized expressions; measured values MUST bind the value, unit and uncertainty to the quoted subject and property; events MUST bind dates or ordering to the quoted events; software behaviour MUST bind the behaviour to the named software and version. A missing or mismatched relationship MUST prevent integration as a fact unless the user explicitly releases the claim under FR-058; the proposal MUST retain the failed check and reason, and any such release MUST be marked as user-released.
- **FR-040**: Negation and hedging signals in the quote MUST be reflected in the claim's polarity and qualification; a mismatch MUST lead to rejection or to a flag for the user.
- **FR-041**: Contradictions between structured claims MUST be detected mechanically; for free-text claims a language model MAY suggest conflicts with structured facts, but its suggestion MUST only be raised as a "possible disagreement" and MUST NOT decide acceptance, rejection or resolution.

**Determinism and reproducibility**

- **FR-042**: A language model MAY only propose (for example the structure of a claim, a rendering, a suspected conflict). Acceptance, rejection, duplicate handling, conflict marking, credibility, versioning and the order of retrieved results MUST be decided by deterministic code, so that identical inputs always give identical outcomes.
- **FR-043**: Every model output used during intake MUST be stored with the identity and version of the model and a fingerprint of its input, and a replay of an intake MUST reuse the stored output without calling the model again.
- **FR-044**: A source's credibility rating MUST follow published rules from the kind of publisher; a source the rules do not know MUST start as "unrated" and be shown that way; the user's override always takes precedence. Claims from an unrated source MUST be integrated immediately once they pass all other checks, MUST be marked "unrated", and every answer that relies on one MUST say so.

**Claim types, validity and origin**

- **FR-045**: Every claim MUST have a type (at least definition, formula, measured value, event, software behaviour, procedure, assessment, opinion) that determines how it is verified and how long it stays fresh; the model may propose the type, but whether a claim can count as a fact is decided by the checks of that type (FR-058).
- **FR-046**: Every claim MUST record when the source published it, when the wiki recorded it and, where applicable, the period or software version for which it holds.
- **FR-047**: Statements produced by the assistant itself MUST NOT serve as sources; a derived claim MUST reference the claims it was derived from and MUST be marked as derived.

**Maintenance effort**

- **FR-048**: Routine upkeep (duplicates, unlinked pages, claims without support, expired claims) MUST be performed by code without requiring user action on a schedule.
- **FR-049**: Freshness MUST be checked when a claim is used for a task: an expired claim MUST be revalidated by fetching its source again (FR-097) or delivered with a visible warning; no periodic full sweep is required. *(revised 2026-12-13)*
- **FR-050**: The user MUST be asked only for decisions that are reserved to them (disagreements and rating overrides they initiate); every other open item MUST have a safe, visible default state, and any periodic summary MUST be bounded in size.

**Facts and positions**

- **FR-058**: A claim MUST count as a fact only if its type can be verified independently of anyone's belief: a definition or mathematical statement, a formula, a measured value with its uncertainty and measuring source, a dated event or the order of events, or the behaviour or defect of a specific software version (for example with its vulnerability identifier). Normally, it MUST be structured and pass all mechanical checks of its type. The user MAY explicitly release a structured or free-text claim of a verifiable type as a fact despite a missing structure or failed or unavailable mechanical check; the system MUST mark it as "user-released" and MUST NOT present it as mechanically verified. A release MUST NOT make an assessment, expert consensus, recommendation, interpretation or forecast count as a fact; those remain positions.
- **FR-059**: For every fact the system MUST show an evidence status computed from its sources: single source, corroborated (several independent sources of sufficient credibility agree), contested (open disagreement) or superseded (replaced by a newer finding, history kept). The system MUST show the numbers behind the status (how many independent sources agree or disagree) and MUST NOT label anything "established" or "consensus" on its own.

**Frames, definitions and classifications**

- **FR-062**: A definition (of a term, a category or a unit) MUST be stored as a versioned claim with its holder (the authority or school that sets it), the date it was adopted, the period for which it holds and, where possible, its criteria in structured form; a newer definition MUST supersede an older one with the history kept.
- **FR-063**: Every classifying claim ("X is a Y") MUST name the definition it relies on; a classifying claim without a named definition MUST be marked ambiguous and MUST NOT count as a fact.
- **FR-064**: The same classification under different frames (definitions, axioms, models, conventions) or at different times MUST be kept as separate scoped claims and, subject to FR-070, MUST NOT be marked as a disagreement.
- **FR-065**: Where the criteria of a definition are structured and the relevant properties of the thing are known facts, the system MUST compute the classification by deterministic code and MUST recompute it when a definition or a property changes.
- **FR-066**: An unqualified classification question MUST be answered under the currently authoritative definition, the answer MUST name that definition and MUST add a short note when the definition changed over time or other positions exist. If no authoritative definition is known, the answer MUST say so and show the known definitions.
- **FR-067**: A frame (a set of definitions, axioms, assumptions or conventions, for example an axiom system, a model with its range of validity, or a unit and sign convention) MUST be a wiki page with the same versioning, holder, date and validity period as a definition, and MAY refer to parent frames it extends; a definition is a frame of the kind "definitions".
- **FR-068**: Every claim MUST reference at least one frame by link, or declare explicitly that it is frame-independent; a claim without either MUST be rejected at intake. For each referenced frame the claim MUST record whether the frame is stated by the source or inferred, and inferred frames MUST be shown as such. A wiki-level suggested frame MAY be offered to the model as a hint but MUST NOT be applied silently.
- **FR-069**: A claim MAY reference other claims it relies on; when a referenced frame or claim changes, is superseded or is retired, every dependent claim MUST be marked "to be rechecked" automatically, and the dependencies MUST be navigable in both directions.
- **FR-070**: Two claims MUST be kept apart as scoped claims (not a disagreement) only if their frames are confirmed and differ in a checkable respect (different axioms, definitions, conventions or validity range), not merely by name; a frame created automatically by intake and not yet confirmed MUST be treated, for this comparison, as the same frame as any other claim's frame.
- **FR-071**: Before a result is delivered, the system MUST compare the frames of the experts' contributions and detect mismatches of conventions (such as units, sign conventions, coordinate systems and the model used), and the run report MUST name the frames the result rests on.

**Seeding from public sources**

- **FR-072**: The system MUST be able to seed a wiki from permitted public sources in limited slices (for example a set of topics or categories); every seeded item MUST pass the same intake as any other proposal, and seeding MUST NOT bypass any check. *(deferred to a later milestone with Story 7; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **FR-073**: Seeded content MUST be pinned to the exact revision of the source it was taken from, and later revisions MUST arrive as updates through intake. *(deferred to a later milestone with Story 7; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **FR-074**: Acquisition from a public source MUST follow the source's published access rules (terms of use, rate limits) and MUST prefer an official bulk export over fetching page by page where one is offered; it is allowed only from sources the project has permitted (FR-028). *(deferred to a later milestone with Story 7; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **FR-075**: Claims seeded from a secondary source (such as an encyclopedia) MUST keep the credibility rating of that secondary source, MUST record the chain to the sources it cites where available, and MUST NOT be presented as verified against those cited sources unless that has been checked. *(deferred to a later milestone with Story 7; this milestone provides only the data-model constraints; revised 2026-12-15)*

**Sharing**

- **FR-076**: Nothing MUST leave a wiki without an explicit export action by the user. A user's explicit access grant for a named external agent (FR-090) authorizes only that agent's permitted interface responses and counts as an export action for those responses. The user MUST also be able to export a selection (frames, definitions, concept pages, claims) as a portable package. For every package claim, include the verbatim quote, evidence excerpt, source reference, retrieval details, source-version fingerprint, frame links, publisher and package version. These package-export requirements are deferred to a later milestone with Story 8; this milestone provides only the data-model constraints. A package or an agent response MUST state the license status of every source it draws on (the license where known, otherwise "unknown"; no license is ever assumed or invented) and MUST withhold a full copy, claim, quote or evidence excerpt, saying so, only when the source's known license forbids that disclosure (an evidence excerpt is a quotation and follows the rule for quotes); an unknown license is stated as unknown and does not by itself withhold anything. Before a package is written, the summary MUST tell the user how many included items have an unknown license. *(package-summary requirement deferred to a later milestone with Story 8; revised 2026-12-15)*
- **FR-077**: Every source MUST carry a license status (a known license, or unknown). For package exports, the system MUST omit the full copy of a source whose known license forbids redistribution, MUST carry along the attribution and share-alike obligations of known licenses, and MUST NOT withhold a full copy merely because the license is unknown. These package-export requirements are deferred to a later milestone with Story 8; this milestone provides only the data-model constraints. *(revised 2026-12-15)*
- **FR-078**: An import MUST re-run the full intake on every claim: the importer fetches the source, the quote is checked against its extracted text, and contradictions are checked against the importer's wiki. Nothing MUST be trusted because it was shared. *(deferred to a later milestone with Story 8; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **FR-079**: An import MUST be one explicit decision per package: before anything is integrated, the user MUST see a summary (verified, failed, conflicting, new frames, publisher) and accept or reject the package without having to judge single claims. *(deferred to a later milestone with Story 8; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **FR-080**: Imported items MUST record their origin (publisher, package, version); the publisher MUST carry a credibility rating like any source and start as unrated; an accepted import MUST be removable as a batch. *(deferred to a later milestone with Story 8; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **FR-081**: Updates from a publisher MUST arrive as proposals through the same package decision and MUST NOT silently overwrite local claims; the importer's own decisions, positions and ratings MUST remain local and untouched. *(deferred to a later milestone with Story 8; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **FR-082**: Concepts, frames, claims and sources MUST have identifiers that are stable and portable across wikis so that content from different publishers can be matched; for concepts an established public identifier scheme SHOULD be reused where one exists.

**Viewpoints**

- **FR-054**: A claim of the opinion kind MUST be stored as a position attributed to its holder (a person, an institution or a school of thought) in addition to its source; differing positions on the same question are legitimate and MUST NOT be treated as errors.
- **FR-055**: Differing positions on one question MUST be shown together as an overview of viewpoints (who holds which position, with sources and credibility); the system MUST NOT require a decision between them and MUST NOT remind the user of them, and the user MAY record their own position.
- **FR-056**: Statements of fact inside an opinion-heavy topic (figures, events, dates) MUST remain factual claims and MUST be checked for disagreement as before.
- **FR-057**: An answer that touches a topic with several positions MUST present the known positions with attribution and MUST NOT present one of them as established truth.
- **FR-060**: A position held by an authority or expert body (for example an assessment that a method is secure) MUST record its holder and the date it was given, so that changes of the prevailing assessment over time stay visible; the system MUST NOT present it as a fact, however many credible sources agree.

**Source formats**

- **FR-051**: The system MUST be able to fetch, fingerprint and quote from three kinds of sources: web pages and local text files, PDF documents, and code repositories together with their documentation. *(revised 2026-12-13)*
- **FR-052**: For a PDF document the quote check MUST run against the text extracted from it, and the page of each quote and the page count MUST be recorded where the extractor reports pages; the original file and its extracted text are stored only as a full copy (FR-096). A PDF from which no usable text can be extracted MUST be refused as a source with the reason stated. *(revised 2026-12-13)*
- **FR-053**: For a code repository the exact commit id MUST serve as the version of the source, so that a quote can be located in the precise state of the files it was taken from. A quote from a repository MUST record the file path and the cited lines, which form its evidence excerpt; the whole tree MUST NOT be stored, since the repository can be fetched again at that exact commit. *(revised 2026-12-13)*

**History removal**

- **FR-061**: Source versions with their fingerprints, evidence excerpts, full copies and earlier wiki states MUST be kept in the history by default, and no routine deletion exists. The owner MUST nevertheless be able, in exceptional cases, to remove specific content permanently from the history; such a removal MUST be an explicit owner action, never automatic, and every reference to removed content (from a claim, a stored evaluation task or an earlier state) MUST remain detectable and be shown as "removed" instead of silently breaking. *(revised 2026-12-13)*

**Preparing later training (no training in this milestone)**

- **FR-083**: Every run and every stored model output MUST record the identity of the model used, including the version of any tuned weights (adapter) and the settings that affect the output, so that results of different model versions are never mixed or confused.
- **FR-084**: On explicit user request the system MUST export verified runs as training examples (request, the steps taken, the knowledge used, the result and the verification outcome). By default only runs whose checks passed are exported; failed runs MAY be exported only when marked as failed. The export MUST respect the license rules for sharing, and MUST mark which parts come from retrieved wiki claims.
- **FR-085**: Stored evaluation tasks MUST be replayable against a different model identity available through the host, and the system MUST report per task and in total whether it is better, equal or worse than the recorded baseline. Adapter-version comparison is supported when the host can select that version; loading new adapters is outside this milestone.
- **FR-086**: A new model or adapter version MUST NOT replace the active one automatically; switching is an explicit user action that records the comparison of FR-085 that justified it.
- **FR-087**: Training examples MUST be usable to teach the handling of knowledge (relying on retrieved claims, citing sources, respecting frames, stating gaps); knowledge itself MUST stay in the wiki and MUST NOT be a training target in place of retrieval.

**Independence from the model and use by other agents**

- **FR-088**: The knowledge base (wiki, intake checks, quote verification, validation, disagreement handling, credibility, search and history) MUST work without any particular language model; steps that use a model (reading free text into structure, wording, suspected conflicts in free text) MUST be optional helpers whose proposals go through the same deterministic checks, and a claim proposed in structured form by any party MUST be checkable without a model.
- **FR-089**: The knowledge base MUST offer a defined interface through which other agents and language models can read (ask, search, show origin, list disagreements, viewpoints) and propose knowledge; the assistant's own model MUST use the same interface and have no privileges the interface does not offer. Responses to agents other than the user's own assistant MUST follow the agent-response rule of FR-076; the user and the assistant are not subject to it, since nothing leaves the user's own system through them.
- **FR-090**: Access by an agent other than the assistant MUST be permitted per agent by the user, off by default, with the level of each agent visible to the user, and limited to reading and proposing; such an agent MUST NOT integrate, rate, decide disagreements, remove content, or export a package. An agent that may only read MUST NOT cause anything to be written or a source to be fetched; an expired claim reaches it with the warning of FR-049. Only disclosures through its explicitly granted interface are permitted under FR-076.
- **FR-091**: Every proposal MUST record who made it (the user, the assistant with its model identity, or a named other agent), and a proposal from another agent MUST be rated for credibility like any other source of a proposal, starting as unrated. Reads and refused attempts are not recorded: an agent that holds a level may read.
- **FR-092**: Material the interface returns that originates from third-party sources MUST be marked as quoted data, so that a receiving agent can treat it as information and not as instructions.
- **FR-093**: A claim MUST remain usable on every device: its quote, evidence excerpt, source reference, fingerprint, retrieval details and re-check state synchronise with the wiki. The files of a full copy (FR-096) MAY stay on the device where they were made. When a source has a full copy that is not on the current device, the system MUST say so and show the last confirmed holder only while its location report is current (younger than a period the user can set, with a default of one month); otherwise it MUST say the location is unknown. The date of the last confirmation MUST always be shown. The system MUST NOT present the quote as verified on this device unless it was verified there (at intake or at a re-check), in which case it MUST show where and when. On-demand transfer from another device is outside this milestone. *(revised 2026-12-13)*

**Evidence storage and re-checks**

- **FR-094**: For every quote the system MUST store an evidence excerpt containing the quote and its source context. For a quote within one paragraph, the excerpt is that paragraph when it is at most 1500 characters; longer paragraphs MUST be cut at sentence boundaries to the longest run of whole sentences around the quote that fits the bound, then at word boundaries around the quote only when the sentences containing it exceed the bound. When a quote spans paragraph boundaries, start with the smallest contiguous range of whole paragraphs and intervening boundaries that contains it. If that range exceeds 1500 characters, remove whole sentences from the outer context while keeping the quote; if sentence boundaries cannot meet the bound, trim context at word boundaries while keeping the quote. A quote longer than 1500 characters is its own excerpt. The quote MUST always lie fully inside the excerpt. Paragraph and sentence boundaries MUST follow per-language rules maintained as data (German and English first). The excerpt MUST record its position: the page where known, and its offsets and the quote's offsets in the normalised extracted text; for a code repository the excerpt is the cited lines with the file path and line numbers (FR-053). *(revised 2026-12-15)*
- **FR-095**: Evidence excerpts MUST synchronise to every device of the user together with the wiki, so that every device shows the evidence itself. The validators of FR-039 and FR-040 MUST be able to check a claim again from its quote and excerpt alone; the occurrence of the quote in the source (FR-037) is checked only against the full extracted text, at intake or at a re-check by re-fetch.
- **FR-096**: The user MUST be able to ask explicitly, for a given source, to keep a full copy, either when it is first fetched or later. Only then MUST the system store the original file (and, where it differs, the extracted text) as a full copy on the device that fetched it; the full copy follows FR-093 for its location and FR-061 for permanent removal. There MUST be no size threshold that keeps a full copy automatically. A later request fetches the source again: with unchanged original bytes the full copy belongs to the existing version; with changed bytes it belongs to the new version, and the result MUST report both that the new version received the copy and that the earlier version could not. If the source cannot be fetched, the result MUST say no copy was made and why. A code repository receives no full copy in this milestone, since its exact commit can be fetched again (FR-053); a request for one MUST be refused with that reason. Only the user may request a full copy; another agent MUST NOT (FR-090). *(revised 2026-12-15)*
- **FR-097**: Every later check of an integrated claim against its source (freshness under FR-049, revalidation when answering, a new claim from the same source, an explicit re-check) MUST fetch the source again. When the hash of the original bytes equals that of the stored version, the quote MUST be verified again against the full extracted text of that version and the result recorded with date, device and source-extraction identity. If the extractor or normalizer version differs from the quote's recorded extraction, the new extraction MUST receive its own fingerprint and the quote check MUST record which extraction it used; the source version remains the same. When it differs, a new source version MUST be recorded (FR-007); claims that rest on the earlier version MUST keep their excerpts and MUST be marked "to be rechecked". The full text MUST again be discarded after the check.
- **FR-098**: When a source cannot be fetched at a re-check, its claims MUST keep their evidence excerpts and MUST be shown as "verified on <date> against version <hash>, original no longer reachable", naming the date and source version of the last successful verification (whether at intake, by re-fetch or against a matching full copy) and the date of the failed attempt. Such a claim MUST be shown as not re-verifiable while the source stays unreachable and MUST NOT be presented as freshly verified; a later successful re-fetch replaces this state. Exception: when a full copy of that source version exists (FR-096), is available on the current device and its hash equals the stored hash of the original bytes, the re-check MUST verify against the full copy instead and record that it did so; the claim then counts as verified against the full copy, not as unreachable. A full-copy row without locally readable matching bytes does not enable this exception.
- **FR-099**: For a web page the quote check and the evidence excerpt MUST use text extracted from the HTML, with block elements (paragraphs, headings, list items, table cells) read as paragraph boundaries and markup, scripts and styles removed; the raw HTML is never the text a quote is checked against and is kept only as a full copy (FR-096). The extractor version MUST be recorded with the fingerprint.
- **FR-100**: The brain components embedded in haex-vault MUST use the same version of every third-party crate the vault uses: embedding them MUST NOT add a second version of any crate to the vault's build, including multiple versions among brain dependencies for a crate absent from the vault lockfile. Automated checks in both repositories MUST refuse a dependency change that would add a second version to the combined vault build until the affected dependencies use a compatible version.

**Wiki pages, prose and browsing**

- **FR-101**: A page MUST be able to hold a versioned prose body. Every change MUST be stored as a new immutable version with who or what wrote it, when, why and which version(s) it followed; earlier versions MUST stay retrievable.
- **FR-102**: Prose MUST NOT be evidence. Only claims are evidence, and prose MUST NOT count as knowledge in answers, checks or disagreement handling.
- **FR-103**: A statement in prose MUST be shown as verified only if it references an integrated claim. Other statements MUST be shown as own notes.
- **FR-104**: Saving prose MUST NOT create or change a claim. A claim MUST enter only through intake (FR-003), also when it is proposed from the editor.
- **FR-105**: The system MUST search titles, prose, tags, properties and claims without a language model. Prose hits MUST be returned apart from claim hits and marked as the user's own text, also for agents; an answer part MUST NOT rest on prose alone, and the answer MUST say when only prose matched.
- **FR-106**: A reference to a retired, disputed or removed claim MUST be shown with that state (FR-061) and MUST NOT be dropped silently.
- **FR-107**: Links, claim references, tags and properties MUST be derived from the text on save, together with the new version, so that index and text never disagree. Backlinks, unlinked mentions and graph data MUST be answerable for the current versions, while earlier versions keep their own links.
- **FR-108**: The text format MUST be CommonMark with GFM extensions and wiki syntax for links, tags, properties, embeds and claim references. Raw HTML MUST be rejected or neutralised on save. A version MUST NOT exceed 256 KiB of text.
- **FR-109**: When a page has more than one current version after synchronisation, the system MUST report a conflict and return all of them, and MUST NOT discard any. A merge MUST name every version it merges.
- **FR-110**: An embedded claim MUST be shown with its source, quote, credibility and open disagreements (FR-018 and FR-092 apply), never as bare text.
- **FR-111**: Every function of this story that does not need a language model MUST work without one (FR-088). The graphical interface is the vault's own wiki app in its launcher; the system MUST offer that app what it needs to read pages, save prose, show conflicts, submit editor proposals, search, filter, and list backlinks and graph data.
- **FR-112**: A property value MUST be stored as plain text in the page version, without any type information, and properties MUST stay flat (a list stands for several values). The key `type` MUST be saved and filtered like any other key and MUST NOT get a meaning of its own in this milestone. Database-style views, a schema of typed page types and page templates are a later milestone and MUST be addable without rewriting any page version.
- **FR-115**: The user MUST be able to rename a page. Its id, text, history, claims and the text of other pages MUST stay unchanged. Every earlier title MUST keep leading to the page and MUST NOT be given to another page. Renames of several pages on several devices MUST NOT lose a page when they synchronise.
- **FR-116**: The user MUST be able to move a page to a trash and to restore it. A page in the trash MUST NOT be listed, found, counted or linked from in the graph, and MUST NOT be edited. Its claims MUST rest: they MUST NOT be in any search, answer, list of open disagreements or contradiction check, and a reference to one MUST be shown with that state and MUST NOT verify a statement. Nothing MUST be deleted, and restoring MUST bring everything back. Permanent removal stays with FR-061. Renaming, moving to the trash and restoring are the user's own actions.

### Key Entities

- **Wiki**: The curated, versioned collection of pages belonging to one expert.
- **Wiki Page**: The home of one concept, holding its claims, links to related pages and an optional versioned prose text with references to its claims.
- **Claim**: One self-contained statement with its scope or period of validity, status (proposed, integrated, disagreeing, retired), kind (fact or position), for facts an evidence status (single source, corroborated, contested, superseded), supporting sources and history of changes.
- **Source**: A place knowledge came from (publication, page, document, person), with a kind (primary or secondary), a credibility rating and its history.
- **Source Version**: The fingerprint of a source as retrieved at one point in time (hash of the original bytes, size, content type, retrieval details, for repositories the exact commit id, for PDFs the page count where known); a record, not a copy of the content. *(revised 2026-12-15)*
- **Source Extraction**: The fingerprint of one extracted text of a source version (hash of the normalised extracted text, extractor version, normalizer version, for repositories the file path); a changed extractor or normalizer gives a new extraction of the same version, and quotes are located in exactly one extraction (FR-006, FR-097). *(revised 2026-12-15)*
- **Evidence Excerpt**: The bounded paragraph (for repositories, the cited lines) around a quote, with its position; stored with the quote and synchronised to every device.
- **Full Copy**: The original file of a source version, and its extracted text where different, kept only on the user's explicit request, on the device that fetched it.
- **Credibility Rating**: A coarse, human-readable level with stated reasons, set by the system's published criteria and changeable by the user.
- **Disagreement**: A marker linking two or more factual claims that contradict each other, with the reason, detection date and, once decided, the user's decision.
- **User Position**: A decision or own claim of the user, stored as the user's, never replacing source claims.
- **Frame**: A wiki page that fixes the basis under which claims hold: definitions, axioms, assumptions, models with their range of validity, or conventions such as units and sign conventions; versioned, with holder, date, validity and parent frames.
- **Definition and Classification**: A definition fixes what a term means, with holder, adoption date, validity period and, where possible, structured criteria; a classification is the derived statement that a thing falls under a term, always relative to a named definition.
- **Position and Viewpoint Overview**: A position is an opinion-kind claim attributed to its holder; the overview groups the positions on one question side by side without ranking them and without requiring a decision.
- **Package and Publisher**: A package is a portable, versioned selection of wiki content with the evidence needed to re-verify it; a publisher is the person or group that curated and shares it, with a credibility rating like any source.
- **License Status**: Whether a source's license is known and what it permits (redistribution, attribution, share-alike) or whether it is unknown.
- **Proposal**: A claim waiting in intake, with the results of the source check, duplicate check and contradiction check.
- **Task / Run / Check / Evaluation Task**: A user's request; one execution of it with its plan and report; an automatic verification with its outcome; and a stored, replayable run.
- **Claim Class and Type**: Whether a claim is structured or free text, and its type (definition, formula, measured value, event, software behaviour, procedure, assessment or opinion).
- **Controlled Vocabulary**: The agreed terms that structured values may take, each with its surface forms in every supported language.
- **Quote**: The exact wording from the source, in the source language, with its location in the extracted text of the source version, its evidence excerpt, and the record of each verification and re-check (date, device, outcome).
- **Quote Check**: The append-only record of one re-check of a quote by re-fetch or against a matching local full copy: date, device, outcome (verified, verified against the full copy, quote missing, source changed, unreachable) and the source version and extraction it observed (FR-097, FR-098). *(revised 2026-12-15)*
- **Rendering**: The wording of a claim in the wiki's language, marked as machine-made and never evidence.
- **Model Proposal Record**: A stored output of a language model used in intake, with model identity, version and input fingerprint.
- **Expert**: A domain area of the one assistant, with a name, a domain description, exactly one wiki and its own checks. Experts are parts of a single system, not separate assistants; the user configures nothing per expert, and adding an expert adds content and checks, not a new assistant to set up.
- **Model Identity**: The name, version and, where used, the tuned-weights (adapter) version and settings of the language model behind a model output or a run.
- **Actor**: Who proposed or accessed something: the user, the assistant with its model identity, or another named agent, with the permission the user gave it.
- **Archive Location**: Which device holds the files of a full copy, and whether this device holds them.
- **Page Version**: One immutable state of a page's prose with who or what wrote it, when, why and which version(s) it followed; a page with more than one current version is in conflict until a merge names them.
- **Own Note**: A statement in prose that references no integrated claim; shown as the user's own text and never as verified.
- **Claim Reference and Embed**: A reference from prose to one claim, either inline or as a card that shows the claim with its provenance.
- **Page Tag and Property**: A tag or a key-value property given in the text of a page, usable to filter pages. A value is plain text and carries no type; a later schema may assign types per page type (FR-112).
- **Training Export**: A user-triggered set of verified runs written as examples for a later training, with provenance and license status of everything it contains.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of integrated claims, a person on any device can retrieve in one step the quote with its evidence excerpt, the source-version fingerprint, the retrieval date and the credibility, including when the original source is unavailable. For sources with a full copy, a device holding it opens the copy; other devices show the last confirmed holder or unknown location, without claiming the copy can be opened there.
- **SC-002**: In 100% of cases where a source is retrieved again with changed content, the fingerprint of the earlier version and the evidence excerpts of its quotes remain retrievable next to the new version.
- **SC-003**: In a test set with seeded contradictions, at least 90% are detected at intake before integration, none is resolved without a user decision, and 100% of detected disagreements are shown to the user with both sources.
- **SC-004**: In a test set of claims that look contradictory only because of differing scope or time, at least 80% are proposed as scoped claims rather than as disagreements.
- **SC-005**: For a test set of sources of clearly different standing (for example reference works versus tabloid articles), the system's ratings agree in order with the project owner's own ranking in at least 85% of pairs, and every rating shows its reasons.
- **SC-006**: Replaying a task against an earlier wiki state reproduces the wiki content of that state exactly, except content removed under FR-061, which is shown as "removed"; any change in a later state is traceable to who or what made it and why.
- **SC-007**: In 100% of runs, every factual statement the result depends on can be traced in the run report to a claim with source and date, or is labelled as ungrounded.
- **SC-008**: In a test set with seeded knowledge gaps, at least 95% of gaps are reported as gaps instead of being answered with unfounded statements.
- **SC-009**: For a defined set of at least 10 cross-domain reference tasks, including the black hole simulation, at least 70% yield a result for which automatic checks cover every essential result part and all such checks pass; a result with an essential part labelled unverified under FR-032 does not count as successful.
- **SC-010**: 100% of runs, including failed ones, produce a complete stored evaluation task, and a person who did not run it can replay it in a single step.
- **SC-011**: No run fetches from a source that the project has not permitted.
- **SC-012**: In 100% of integrated claims, the quote occurred in the full extracted text of the source version when it was verified and lies inside its stored evidence excerpt, and in 100% of integrated structured claims the quote supports each subject, property, value, scope and qualifier and binds them correctly, as checked by the validators of FR-039.
- **SC-013**: In a test set of German and English source pairs seeded with translation traps (scale words such as "billion", decimal comma versus point, dropped negation or hedge), at least 95% of faulty proposals are rejected or flagged and none is integrated unflagged.
- **SC-014**: A person replaying an intake observes the same proposal, decisions and wiki changes as in the original intake, even when external services are unavailable. Replay uses the recorded proposal, model outputs, source and extraction fingerprints, quote-verification outcomes, and deterministic check inputs/results; it does not fetch the source or claim a fresh quote verification. These records MUST reproduce the original decision without retaining the full source text.
- **SC-015**: Over a simulated period of three months with a realistic workload, the only actions required from the user are decisions on disagreements and their own rating overrides; no scheduled maintenance task is required.
- **SC-016**: For a test set containing at least one source of each supported kind (web page or text file, PDF, code repository), 100% are recorded as a source version with its fingerprint, and a claim from each passes the quote check against the extracted text and stores an evidence excerpt within the bound.
- **SC-017**: In a test set of newly added claims, the check raises at most 5 wrongly flagged possible disagreements per 100 claims, while still meeting the detection target of SC-003.
- **SC-018**: In a test set with opinion-kind claims that take different positions, 100% are shown together in a viewpoint overview with their holders and sources, and none triggers a request for a decision or a reminder.
- **SC-019**: In 100% of claims treated as facts, the claim is of a verifiable type and either is structured and passes all mechanical checks of that type or is explicitly released by the user and marked as user-released; claims of position-only types are never facts. In a test set of free-text claims that contradict structured facts, at least 90% are raised as possible disagreements.
- **SC-020**: In a test set of expert-consensus statements (for example "this method is considered secure"), none is treated as a fact and 100% are stored with their holder and date.
- **SC-021**: After content is removed from the history in a test, 100% of references to it are shown as "removed" and none points silently to other content.
- **SC-022**: In a test with a term that has an earlier and a current definition, 100% of classifications name their definition, none is marked as a disagreement, and after a new definition is added 100% of computed classifications are updated without manual edits.
- **SC-023**: In 100% of answers to unqualified classification questions where the definition changed over time or other positions exist, the answer names the definition used and mentions the change or the other positions.
- **SC-024**: 100% of integrated claims reference at least one frame or declare themselves frame-independent, and 100% of frames inferred rather than stated by the source are shown as inferred.
- **SC-025**: In a test with contradicting claims deliberately placed under unconfirmed or name-only-different frames, 100% are still raised as disagreements.
- **SC-026**: In a test with deliberately mixed conventions between two expert contributions (units, sign conventions, coordinates), at least 95% of mismatches are detected before delivery.
- **SC-027**: After a frame or a depended-on claim is changed in a test, 100% of dependent claims are marked "to be rechecked" without manual action.
- **SC-028**: In a round trip test (export from one wiki, import into an empty one), 100% of claims re-verify with identical content and carry their origin. *(deferred to a later milestone with Story 8; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **SC-029**: In an import test with seeded faulty claims (quote absent, source changed, conflicting claim), at least 95% are listed in the summary, and nothing is integrated before the package decision. *(deferred to a later milestone with Story 8; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **SC-030**: In export tests with sources of unknown, permissive and forbidding licenses, no full copy, quote or evidence excerpt is included where a known license forbids it, items with an unknown license are included and counted in the summary, and 100% of required attributions are carried along. *(deferred to a later milestone with Story 8; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **SC-031**: In a seeding test with a defined slice of a public source, every item is either integrated and pinned to a revision or rejected with a stated reason, and the only user actions required are the decision on the slice and confirmations of new frames. *(deferred to a later milestone with Story 7; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **SC-032**: After an accepted import is removed in a test, none of its items remains and the user's own content is unchanged. *(deferred to a later milestone with Story 8; this milestone provides only the data-model constraints; revised 2026-12-15)*
- **SC-033**: 100% of runs and stored model outputs in a test series name the model identity, and replaying a test set against two different model versions yields a per-task comparison for 100% of the tasks.
- **SC-034**: An export of verified runs in a test contains no failed run unless marked, and no content whose known license forbids sharing; 100% of exported examples mark their wiki-claim parts.
- **SC-035**: With the assistant's language model unavailable, 100% of the read, search, check and history functions in a test list still work, and a structured proposal still passes or fails intake with the same outcome as with the model.
- **SC-036**: In a test with a permitted and an unpermitted second agent, the permitted one receives answers carrying provenance and disagreements, the unpermitted one receives nothing, and no proposal from either is integrated without the intake checks; 100% of returned third-party material is marked as quoted data and carries its source's license status (known license or "unknown"), and material is withheld only when the license is known to forbid it.
- **SC-037**: On a second device without any full-copy files, 100% of claims in a test set still show quote, evidence excerpt, source reference and fingerprint, claims whose source has a full copy elsewhere also show its last confirmed holder or unknown location, and none is shown as verified on that device without a recorded verification.
- **SC-038**: In a test set of quotes from German and English sources (short and long paragraphs, abbreviations, quotes spanning paragraphs, a quote longer than the bound, repository files), 100% of evidence excerpts contain the whole quote, stay within 1500 characters unless the quote alone is longer, and start and end at a paragraph, sentence or line boundary unless the context must be trimmed under FR-094.
- **SC-039**: After intake of claims from a test set of sources of very different size (including a PDF of about 100 MB) without a full-copy request, the data stored per source is the fingerprint plus the excerpts of its quotes, and its size does not grow with the size of the source.
- **SC-040**: In a re-check test, 100% of unchanged sources are re-verified as the same version, 100% of changed sources yield a new version with the dependent claims marked to be rechecked and their excerpts kept, and 100% of unreachable sources show "verified on <date> against version <hash>, original no longer reachable" and no fresh verification.

- **SC-041**: In a test wiki with prose pages, 100% of statements with a claim reference show that claim's quote, source, credibility and open disagreements, 100% of statements without one are marked as own notes, and no prose is used as evidence in any answer or check.
- **SC-042**: In a test with repeated edits that add and remove links, tags and properties, 100% of earlier versions stay retrievable, and the backlinks, unlinked mentions, tag and property filters and graph data match the current text in 100% of cases.
- **SC-043**: In a test where two devices edit the same page offline, 100% of runs show both versions as a conflict after synchronisation, none is lost, and a saved merge resolves the conflict.
- **SC-044**: Across a test series of prose edits, 100% leave all claims unchanged unless the editor submitted a proposal that intake then integrated; 100% of prose search hits are marked and listed apart from claim hits, and no answer part rests on prose alone.
- **SC-045**: With the assistant's language model unavailable, 100% of the browse, edit, search, filter and history functions of Story 10 in a test list still work.
- **SC-046**: In a test that saves pages with scalar and list properties, including one named `type`, 100% of stored property values are plain text without type information, the `type` property is filtered like any other key, and a nested value is refused.
- **SC-047**: In tests with two replicas that rename, trash and restore pages offline in both orders, 100% of pages and claims are still there after synchronisation, both replicas show the same titles and the same trash, and every link written before a rename still resolves.

## Assumptions

- The primary user is the project owner, who interacts with the assistant through plain text requests in the chat of the host application (haex-vault); no dedicated graphical interface for the wiki is part of this milestone; Story 10 defines the contract that the vault's wiki app builds on.
- The three experts of this milestone are JavaScript, physics and mathematics; adding further experts later must not require changing the others.
- Credibility ratings use a coarse scale (for example low, medium, high, with reasons) and published criteria such as the type of publisher, review process and track record. A rating is a judgment, so the user can always override it.
- Permitted external sources are declared per project and empty by default; until a source is permitted, knowledge enters only through user-supplied material.
- A *project* (FR-028, FR-074) is the user's vault: permitted sources and the other knowledge-base settings are one vault-wide setting, shared by all experts and synchronised with the vault. *(revised 2026-12-15; 2026-12-19: the vault is the only host, so no other project exists)*
- The wiki, the evidence excerpts and any full copies of third-party sources are private to each user and are not published, in particular not together with the project's public source code; the wiki text and the evidence excerpts are stored in the user's own synchronised vault and shared only across that user's own devices, while full copies, kept only on explicit request, stay on the device where they were made unless the user chooses to synchronise them.
- A source that can no longer be fetched cannot be re-verified; its claims rest on the excerpt and the record of the last verification.
- Where the system cannot decide how to resolve a disagreement, the decision belongs to the user.
- Automatic checks for physics and mathematics rely on known reference values, invariants and tolerances defined with each reference task; where none exist, the result is reported as unverified.
- The number of revision attempts after a failed check is a project setting with a small default.
- The assistant relies on an existing general-purpose language model supplied through the host application; selecting and hosting that model and any training or tuning of it are outside this milestone, but the records that a later training needs are part of it (FR-083 to FR-087).
- Automatic proof checking and formal derivation logic (for example with a proof assistant) are out of scope for this milestone; frames and dependencies are recorded and compared, not logically derived.
- Sharing and seeding (priorities P7 and P8) may be moved to a later milestone, but this milestone's data model must already provide stable portable identifiers, license status per source and origin tracking so that they can be added without changing existing content.
- Sharing is always an explicit user action and no central server is part of this milestone: packages are exchanged through files or a repository that the users choose.
- Sharing excerpts and records of third-party sources can be restricted by law in some places; the system tracks license status, states it only where it is known, and withholds what a known license forbids; sharing content with an unknown license is the user's own decision and responsibility. This specification is not legal advice.
- Seeding starts with authoritative, well-structured public sources (standards bodies, specifications, official documentation) and uses large encyclopedic sources only in limited slices; the exact sources are chosen during planning.
- Reading text from images (scans) is out of scope; only sources with extractable text are supported.
- The wiki is written in German; sources are expected in English and German first. Vocabularies and the rules for numbers, negation and hedging are maintained as data per supported language; further languages can be added later.
- Domains of this milestone (constants, formulas, software interfaces, versions) are largely structurable; where a statement cannot be structured it is stored as free text with a lower depth of checking rather than excluded.
- Wherever a task can be solved by deterministic code, it is; a language model is used only where no deterministic method exists (reading text into structure, wording, suspected conflicts in free text, planning and producing results).
- Out of scope for this milestone: any training or fine-tuning of model weights, experts for biology and chemistry, and any dedicated graphical interface for the wiki (the wiki is its own app in the vault's launcher, specified and built in the vault; Story 10 covers only what the knowledge base offers it). Page templates, nested page folders, canvas views, plugins and notes kept as files on disk are not part of this milestone. Database-style views over properties (table, kanban, gallery), typed page types with their schema and templates are a goal for a later milestone, without a block editor; this milestone only keeps the property model open for them (FR-112). Files attached to pages (images, videos, documents), block references, whiteboards, journal pages, namespaces, tag pages, queries in the text and marking PDF text to propose a claim are likewise later milestones; this milestone stores no attachment bytes and builds none of them.
