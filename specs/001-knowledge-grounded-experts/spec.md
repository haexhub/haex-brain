# Feature Specification: Knowledge-Grounded Multi-Expert Assistant

**Feature Branch**: `001-knowledge-grounded-experts`

**Created**: 2026-12-12

**Status**: Draft

**Input**: User description: "Milestone 1 of haex-brain: a knowledge-grounded multi-expert assistant, without any model training. A user gives a task such as 'build a black hole simulation in JavaScript'. An orchestrator splits the task, picks the fitting domain experts (JavaScript, physics, mathematics), and coordinates them to produce a working result. Each expert has its own versioned knowledge base that can change at any time (what holds today may be wrong tomorrow). The knowledge base is a curated wiki, not a data lake: every piece of knowledge brings its origin, sources differ in credibility, the original source is always kept so that it can be questioned even when it is no longer reachable, everything is versioned, and every new piece of knowledge is checked for contradictions before it is integrated. Contradicting claims may coexist, attributed to their sources, but are always disclosed to the user, who decides whom to trust. Answers prefer retrieved knowledge over what the model remembers. The assistant researches and structures new knowledge itself. Results are checked automatically where possible (code runs, tests pass, numeric and unit checks for physics and maths) and every run is stored as an eval task so that later milestones (domain adapters, self-improvement) have an objective measure. Out of scope for this milestone: any weight training or fine-tuning, biology and chemistry experts, a user interface."

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Curated wiki where every claim carries its origin (Priority: P1)

A user or the assistant proposes a piece of knowledge for an expert's wiki. The knowledge is written as a clear, self-contained claim, attached to a wiki page for the concept it belongs to, and linked to the source it came from. The system keeps an archived copy of the source as it was when the claim was taken from it, together with where and when it was retrieved. The source has a credibility rating that the user can see and change, and the claim shows the credibility that follows from its sources. A person can at any time ask "where does this come from?" and get the original source, even if the original is no longer reachable or has been corrected since.

**Why this priority**: The whole project rests on knowledge that can be questioned. A wiki without provenance is the "dumb data lake" this project explicitly rejects, so this is the foundation for everything else.

**Independent Test**: Propose three claims from three sources of clearly different standing (for example a university publication, a reference work, a tabloid article). Check that each claim lands on the right wiki page, shows its source with credibility, and that the archived copy of each source can be opened with the original made unavailable.

**Acceptance Scenarios**:

1. **Given** a proposed claim with a source, **When** it is integrated, **Then** it appears on a fitting wiki page with its source, retrieval date, credibility and an archived copy of the source as it was read.
2. **Given** a claim whose original source is no longer reachable, **When** a person asks where it comes from, **Then** the archived copy and the retrieval details are shown.
3. **Given** a proposed claim without a traceable source, **When** it is submitted, **Then** it is rejected with a reason and nothing is added.
4. **Given** two sources of different credibility supporting similar claims, **When** the claims are shown, **Then** the difference in credibility is visible and the reasons for each rating can be read.
5. **Given** the same claim from a second source, **When** it is integrated, **Then** it is attached as additional support to the existing claim instead of creating a duplicate.
6. **Given** two sources where one merely repeats the other, **When** support for a claim is shown, **Then** they are not counted as independent confirmation.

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

When a task needs knowledge an expert does not hold, the assistant can look it up in permitted sources, condense it into claims, archive the sources, rate their credibility, run the contradiction check and hand the proposals to the same intake as any other knowledge. The user can review what was proposed and added.

**Why this priority**: This is the step towards a self-building knowledge base. It reuses everything above and is the most open-ended, so it comes last.

**Independent Test**: Give a task that needs a topic absent from all wikis and permit one defined source. New claims with archived source, credibility and contradiction check must appear in the right expert's wiki, and the task result must use them.

**Acceptance Scenarios**:

1. **Given** a knowledge gap and at least one permitted source, **When** the assistant researches, **Then** it proposes claims that go through the same intake, source archiving, rating and contradiction check as manual proposals.
2. **Given** no permitted source, **When** a gap is found, **Then** the assistant reports the gap and fetches from nothing.
3. **Given** a researched statement that contradicts an existing claim, **When** it is proposed, **Then** it is handled as in User Story 2.

---

### Edge Cases

- A source is corrected or removed after it was archived: the earlier archived copy stays; a newer copy is stored as a new version of the source, and claims that rest on the changed passage are flagged for review.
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

## Requirements *(mandatory)*

### Functional Requirements

**Wiki structure and curation**

- **FR-001**: Each expert MUST have its own wiki that is separate from the other experts' wikis.
- **FR-002**: Knowledge MUST be stored as self-contained claims organised on wiki pages by concept, with links between related pages; it MUST NOT be stored as unstructured bulk text.
- **FR-003**: Every new piece of knowledge MUST pass an intake with distinct stages (proposed, checked, integrated) so that nothing reaches the wiki without the checks below.
- **FR-004**: The system MUST detect when a proposed claim repeats an existing claim and MUST attach the new source as additional support instead of creating a duplicate.

**Provenance and sources**

- **FR-005**: Every claim MUST be linked to at least one source; a proposal without a traceable source MUST be rejected with a reason.
- **FR-006**: For every source the system MUST keep an archived copy of the content as it was when the claim was taken from it, plus where and when it was retrieved, so that the origin can be questioned even when the original is gone or has changed.
- **FR-007**: When a source is retrieved again and its content differs, the system MUST store the new content as a new version of the source and keep all earlier versions.
- **FR-008**: The system MUST record, where known, the chain from a secondary source to the primary source it relies on, and MUST NOT count sources that merely repeat one another as independent confirmation.
- **FR-009**: Every source MUST carry a credibility rating with stated reasons; ratings MUST be visible with every claim, MUST be changeable by the user, and MUST keep their history.
- **FR-010**: The credibility shown for a claim MUST follow from the credibility of its sources and the number of independent sources, and the way it follows MUST be explainable on request.
- **FR-011**: At any time, a person MUST be able to ask for any claim "where does this come from?" and receive the sources, their archived copies, retrieval details and credibility.

**Versioning**

- **FR-012**: Wikis MUST be versioned: every change (add, correct, retire, mark, resolve) creates a new state, earlier states remain retrievable, and each change records who or what made it, when and why.
- **FR-013**: A run MUST record which wiki state it used, and a replay MUST be possible against the current or any earlier state.

**Contradictions**

- **FR-014**: Before any claim is integrated, the system MUST check it against the existing claims of the wiki for contradictions.
- **FR-015**: A contradicting claim MAY be integrated alongside the existing one; the pair MUST then be marked as a disagreement, each claim MUST stay attributed to its own sources, and neither MUST be changed or removed by the system.
- **FR-016**: The system MUST tell the user about every disagreement, showing the claims, their sources, credibility and dates, and MUST keep reminding the user while it is unresolved and relevant to a task.
- **FR-017**: The user MUST be able to resolve a disagreement by trusting one claim, holding both open, or recording their own position; the decision MUST be stored with date and reason and MUST NOT alter the underlying claims or sources.
- **FR-018**: A claim that differs only by scope, time or definition MUST be proposed as a scoped claim rather than as a disagreement, and the user MUST be able to overrule that proposal.
- **FR-019**: When the contradiction check is unsure, it MUST raise a possible disagreement for the user rather than pass silently.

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
- **FR-029**: Content obtained from external sources MUST be treated as data and MUST NOT be able to give instructions to the system.

**Verification and evaluation**

- **FR-030**: The system MUST verify results automatically where a check exists: produced code is executed and its tests are run, and numeric values, units and conserved quantities are compared against defined tolerances.
- **FR-031**: When a check fails, the system MUST name the failed check, use it to revise the result, and stop after a bounded number of attempts.
- **FR-032**: The run report MUST label every part of the result as verified, failed or unverified.
- **FR-033**: Every run, successful or failed, MUST be stored as an evaluation task containing the request, the experts and wiki states used, the result, the verification outcome and the effort spent.
- **FR-034**: A stored evaluation task MUST be replayable, and the outcomes of replays MUST be stored next to each other.
- **FR-035**: This milestone MUST NOT change model weights in any way.

### Key Entities

- **Wiki**: The curated, versioned collection of pages belonging to one expert.
- **Wiki Page**: The home of one concept, holding its claims and links to related pages.
- **Claim**: One self-contained statement with its scope or period of validity, status (proposed, integrated, disagreeing, retired), supporting sources and history of changes.
- **Source**: A place knowledge came from (publication, page, document, person), with a kind (primary or secondary), a credibility rating and its history.
- **Source Version**: An archived copy of a source as retrieved at one point in time, with retrieval details and a content fingerprint.
- **Credibility Rating**: A coarse, human-readable level with stated reasons, set by the system's published criteria and changeable by the user.
- **Disagreement**: A marker linking two or more claims that contradict each other, with the reason, detection date and, once decided, the user's decision.
- **User Position**: A decision or own claim of the user, stored as the user's, never replacing source claims.
- **Proposal**: A claim waiting in intake, with the results of the source check, duplicate check and contradiction check.
- **Task / Run / Check / Evaluation Task**: A user's request; one execution of it with its plan and report; an automatic verification with its outcome; and a stored, replayable run.
- **Expert**: A domain specialist with a name, a domain description and exactly one wiki.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In 100% of integrated claims, a person can retrieve the source, its archived copy, retrieval date and credibility in one step, including when the original source is made unavailable.
- **SC-002**: In 100% of cases where a source is retrieved again with changed content, the earlier archived version remains retrievable next to the new one.
- **SC-003**: In a test set with seeded contradictions, at least 90% are detected at intake before integration, none is resolved without a user decision, and 100% of detected disagreements are shown to the user with both sources.
- **SC-004**: In a test set of claims that look contradictory only because of differing scope or time, at least 80% are proposed as scoped claims rather than as disagreements.
- **SC-005**: For a test set of sources of clearly different standing (for example reference works versus tabloid articles), the system's ratings agree in order with the project owner's own ranking in at least 85% of pairs, and every rating shows its reasons.
- **SC-006**: Replaying a task against an earlier wiki state reproduces the wiki content of that state exactly, and any change in a later state is traceable to who or what made it and why.
- **SC-007**: In 100% of runs, every factual statement the result depends on can be traced in the run report to a claim with source and date, or is labelled as ungrounded.
- **SC-008**: In a test set with seeded knowledge gaps, at least 95% of gaps are reported as gaps instead of being answered with unfounded statements.
- **SC-009**: For a defined set of at least 10 cross-domain reference tasks, including the black hole simulation, at least 70% yield a result that passes all of its automatic checks.
- **SC-010**: 100% of runs, including failed ones, produce a complete stored evaluation task, and a person who did not run it can replay it in a single step.
- **SC-011**: No run fetches from a source that the project has not permitted.

## Assumptions

- The primary user is the project owner, who interacts with the assistant through plain text requests; no graphical interface is part of this milestone.
- The three experts of this milestone are JavaScript, physics and mathematics; adding further experts later must not require changing the others.
- Credibility ratings use a coarse scale (for example low, medium, high, with reasons) and published criteria such as the type of publisher, review process and track record. A rating is a judgment, so the user can always override it.
- Permitted external sources are declared per project and empty by default; until a source is permitted, knowledge enters only through user-supplied material.
- Archived copies of third-party sources are kept for the owner's private use. The wiki content and the archived copies are not published together with the project's public source code by default; where they are stored is decided during planning.
- Where the system cannot decide how to resolve a disagreement, the decision belongs to the user.
- Automatic checks for physics and mathematics rely on known reference values, invariants and tolerances defined with each reference task; where none exist, the result is reported as unverified.
- The number of revision attempts after a failed check is a project setting with a small default.
- The assistant relies on an existing general-purpose language model supplied by the user; selecting, hosting and tuning that model is outside this milestone.
- Out of scope for this milestone: any training or fine-tuning of model weights, experts for biology and chemistry, and any user interface.
