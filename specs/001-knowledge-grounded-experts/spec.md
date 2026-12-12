# Feature Specification: Knowledge-Grounded Multi-Expert Assistant

**Feature Branch**: `001-knowledge-grounded-experts`

**Created**: 2026-12-12

**Status**: Draft

**Input**: User description: "Milestone 1 of haex-brain: a knowledge-grounded multi-expert assistant, without any model training. A user gives a task such as 'build a black hole simulation in JavaScript'. An orchestrator splits the task, picks the fitting domain experts (JavaScript, physics, mathematics), and coordinates them to produce a working result. Each expert has its own versioned knowledge base that can change at any time (what holds today may be wrong tomorrow): every entry carries source, date, confidence and a marker for contradictions with other entries, and answers must prefer retrieved knowledge over what the model remembers. The assistant researches and structures new knowledge into these knowledge bases itself. The result is checked automatically where possible (code runs, tests pass, numeric and unit checks for physics and maths) and every run is stored as an eval task so that later milestones (domain adapters, self-improvement) have an objective measure. Out of scope for this milestone: any weight training or fine-tuning, biology and chemistry experts, a user interface."

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Solve a cross-domain task with coordinated experts (Priority: P1)

A user submits a task that spans several fields, for example "build a black hole simulation in JavaScript". The assistant splits the task into parts, decides which domain experts are needed (here: JavaScript, physics and mathematics), lets each expert contribute from its own knowledge, and combines the contributions into one working result. The user sees which experts were used and which knowledge each contribution relied on.

**Why this priority**: This is the core promise of the project and the smallest slice that proves the idea. Without coordinated experts working from stored knowledge, nothing else in this milestone has a purpose.

**Independent Test**: With the three experts present and their knowledge bases pre-filled with a small set of entries, submit the black hole task. The test passes when a runnable result is produced and the run report names the experts involved and the knowledge entries each one used.

**Acceptance Scenarios**:

1. **Given** experts for JavaScript, physics and mathematics with filled knowledge bases, **When** the user submits the black hole simulation task, **Then** the assistant selects all three experts, produces a runnable result, and reports which expert contributed which part.
2. **Given** a task that needs only one field (for example a pure mathematics derivation), **When** the user submits it, **Then** only the fitting expert is engaged and no unrelated expert is invoked.
3. **Given** a task that needs knowledge no expert holds, **When** the user submits it, **Then** the assistant states which knowledge is missing instead of presenting an unfounded answer as fact.

---

### User Story 2 - Keep each expert's knowledge current, versioned and conflict-aware (Priority: P2)

A user or the assistant adds, corrects or retires knowledge entries in an expert's knowledge base. Every entry records where it came from, when it was recorded and how confident it is. When a new entry contradicts an existing one, both are marked as conflicting and stay visible. Earlier states of a knowledge base remain retrievable. When the assistant answers, it uses the current retrieved entries even if they differ from what the underlying model would say on its own.

**Why this priority**: The whole premise is that knowledge changes ("what holds today may be wrong tomorrow"). Grounding is only trustworthy if entries can change safely and traceably.

**Independent Test**: Add an entry, then add a contradicting entry, then retire the first. Check after each step that the knowledge base reflects it, that the conflict marker appears and clears as expected, and that a task answered afterwards uses the current state.

**Acceptance Scenarios**:

1. **Given** an entry stating a fact, **When** a contradicting entry is added, **Then** both entries are marked as conflicting and neither is silently dropped.
2. **Given** an entry that was used in an earlier run, **When** it is later corrected, **Then** the earlier state remains retrievable and the next run uses the corrected entry.
3. **Given** a retrieved entry that disagrees with the model's own recollection, **When** the assistant answers, **Then** the answer follows the retrieved entry and cites it.
4. **Given** an entry without source, date or confidence, **When** it is submitted, **Then** it is rejected with a reason.

---

### User Story 3 - Check results automatically where possible (Priority: P3)

After the experts have produced a result, the assistant verifies it with automatic checks that fit the domain: the produced code runs and its tests pass, and numeric values, units and conserved quantities for physics and mathematics fall within defined tolerances. If a check fails, the assistant uses the failure to revise the result within a bounded number of attempts. If no automatic check exists for a part of the result, the report says so explicitly.

**Why this priority**: Verification turns a plausible-looking answer into an evidenced one and supplies the objective signal that later milestones need. It builds on stories 1 and 2.

**Independent Test**: Submit a task whose correct result is known, and one where an injected defect makes the result wrong. The test passes when the first is reported as verified and the second is reported as failed with the failing check named.

**Acceptance Scenarios**:

1. **Given** a produced result with checks defined, **When** all checks pass, **Then** the report marks the result as verified and lists the checks.
2. **Given** a produced result that violates a check, **When** verification runs, **Then** the failing check is named, the assistant retries within the allowed number of attempts, and the final report states whether the result was fixed.
3. **Given** a part of the result for which no automatic check exists, **When** the report is written, **Then** that part is labelled as unverified.

---

### User Story 4 - Store every run as an evaluation task (Priority: P4)

Each run of the assistant is stored as an evaluation task: the original request, the experts and knowledge-base states used, the produced result, the verification outcome and the effort spent. A stored task can be replayed later, so results from different points in time can be compared on the same task.

**Why this priority**: Later milestones (domain adapters, self-improvement) need an objective measure of progress. Collecting it from the start costs little and cannot be recovered afterwards.

**Independent Test**: Run three tasks, then list the stored evaluation tasks and replay one. The test passes when all three runs appear with complete records and the replay yields a comparable pass/fail outcome.

**Acceptance Scenarios**:

1. **Given** any completed run, successful or not, **When** the run ends, **Then** an evaluation task with the full record exists.
2. **Given** a stored evaluation task and a changed knowledge base, **When** the task is replayed, **Then** the new outcome is stored next to the old one and both reference the knowledge-base state they used.

---

### User Story 5 - Research and structure new knowledge itself (Priority: P5)

When a task needs knowledge an expert does not hold, the assistant can look it up in permitted sources, condense it into structured entries with source, date and confidence, check them against existing entries for conflicts, and add them to the right expert's knowledge base. The user can review what was added.

**Why this priority**: This is the step towards the vision of a self-building knowledge base. It depends on all earlier stories and is the most open-ended, so it comes last.

**Independent Test**: Give a task that needs a topic absent from all knowledge bases and allow one defined source. The test passes when new entries with source, date and confidence appear in the correct expert's knowledge base and the task result uses them.

**Acceptance Scenarios**:

1. **Given** a knowledge gap and at least one permitted source, **When** the assistant researches, **Then** new entries are added to the fitting expert with source, date and confidence.
2. **Given** a researched statement that contradicts an existing entry, **When** it is added, **Then** it is marked as conflicting rather than overwriting.
3. **Given** no permitted source, **When** a gap is found, **Then** the assistant reports the gap and does not fetch from any source.

---

### Edge Cases

- A task falls only partly into the three covered domains: the assistant handles the covered parts and states which parts it cannot ground.
- Two experts supply incompatible parts (for example mismatched units or interfaces): the assistant detects the mismatch and resolves or reports it before delivering.
- A knowledge base contains entries that are old: the assistant shows each entry's age and prefers newer entries of equal confidence, without hiding the older ones.
- A permitted source is unreachable or returns unusable content: the run continues with what it has and reports the gap.
- A knowledge base changes while a run is in progress: the run uses one consistent state and records which one.
- Verification keeps failing: the assistant stops after the allowed number of attempts and returns the best result clearly marked as failed.
- A researched source contains instructions addressed to the assistant: the content is treated as data and never as instructions.
- A task is requested again after the knowledge changed: the new run is stored separately and does not overwrite the earlier one.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The system MUST accept a free-text task from a user and return a result together with a run report.
- **FR-002**: The system MUST split a task into parts and select, for each part, the expert or experts whose domain fits; at this milestone the experts are JavaScript, physics and mathematics.
- **FR-003**: The system MUST coordinate the selected experts so that their contributions are combined into one coherent result and inconsistencies between contributions (for example units) are detected.
- **FR-004**: Each expert MUST have its own knowledge base that is separate from the other experts' knowledge bases.
- **FR-005**: Each knowledge entry MUST record its source, the date it was recorded and a confidence level; entries missing any of these MUST be rejected with a reason.
- **FR-006**: The system MUST detect when a new entry contradicts an existing one, mark all involved entries as conflicting, and keep them visible until a person or a recorded decision resolves the conflict.
- **FR-007**: Knowledge bases MUST be versioned: every change creates a new state, earlier states remain retrievable, and a run records which state it used.
- **FR-008**: Knowledge MUST be changeable at any time (add, correct, retire) without losing the history of the entry.
- **FR-009**: When retrieved knowledge and the model's own recollection disagree, the answer MUST follow the retrieved knowledge and cite the entry.
- **FR-010**: When no retrieved knowledge supports a needed statement, the system MUST say so and MUST NOT present the statement as established fact.
- **FR-011**: The run report MUST list, for every part of the result, the expert responsible and the knowledge entries relied upon.
- **FR-012**: The system MUST be able to research missing knowledge from permitted sources, structure it into entries, check them for conflicts and add them to the fitting expert's knowledge base.
- **FR-013**: External sources MUST be opt-in per project: the system MUST NOT fetch from any source that the project has not explicitly permitted.
- **FR-014**: Content obtained from external sources MUST be treated as data and MUST NOT be able to give instructions to the system.
- **FR-015**: The system MUST verify results automatically where a check exists: produced code is executed and its tests are run, and numeric values, units and conserved quantities are compared against defined tolerances.
- **FR-016**: When a check fails, the system MUST name the failed check, use it to revise the result, and stop after a bounded number of attempts.
- **FR-017**: The run report MUST label every part of the result as verified, failed or unverified.
- **FR-018**: Every run, successful or failed, MUST be stored as an evaluation task containing the request, the experts and knowledge-base states used, the result, the verification outcome and the effort spent.
- **FR-019**: A stored evaluation task MUST be replayable against the current or any earlier knowledge-base state, and the outcomes of replays MUST be stored next to each other.
- **FR-020**: This milestone MUST NOT change model weights in any way.

### Key Entities

- **Task**: A free-text request from a user, with the parts it is split into.
- **Expert**: A domain specialist with a name, a domain description and exactly one knowledge base.
- **Knowledge Base**: The versioned collection of entries belonging to one expert; every change produces a new state.
- **Knowledge Entry**: One structured statement with its source, recording date, confidence, status (current, conflicting, retired) and history of changes.
- **Conflict Marker**: Links two or more entries that contradict each other, with the reason and, once resolved, the decision taken.
- **Source**: A place knowledge came from (a document, a page, a person's statement), with a permission status for the project.
- **Run**: One execution of a task: the plan, the experts and entries used, the produced result and the run report.
- **Check**: An automatic verification that fits a domain (execution, tests, numeric, unit or conservation checks), with its outcome.
- **Evaluation Task**: A stored Run that can be replayed and compared with later runs on the same request.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For a defined set of at least 10 cross-domain reference tasks, including the black hole simulation, at least 70% yield a result that passes all of its automatic checks.
- **SC-002**: In 100% of runs, every factual statement the result depends on can be traced in the run report to a knowledge entry with source and date, or is labelled as ungrounded.
- **SC-003**: After a knowledge entry is corrected, 100% of runs started afterwards use the corrected entry, and 0 runs use the superseded one except when a replay explicitly requests the earlier state.
- **SC-004**: In a test set with seeded contradictions, 100% of contradictions are marked as conflicts and none is resolved silently.
- **SC-005**: In a test set with seeded knowledge gaps, at least 95% of gaps are reported as gaps instead of being answered with unfounded statements.
- **SC-006**: 100% of runs, including failed ones, produce a complete stored evaluation task.
- **SC-007**: A stored evaluation task can be replayed by a person who did not run it, in a single step, and yields an outcome that is directly comparable with the original.
- **SC-008**: Given an empty knowledge base for a topic and one permitted source, the assistant adds usable entries (each with source, date and confidence) that a reviewer accepts in at least 80% of cases.
- **SC-009**: No run fetches from a source that the project has not permitted.

## Assumptions

- The primary user is the project owner, who interacts with the assistant through plain text requests; no graphical interface is part of this milestone.
- The three experts of this milestone are JavaScript, physics and mathematics; adding further experts later must not require changing the others.
- Permitted external sources are declared per project and are empty by default; until a source is permitted, knowledge enters only through user-supplied material.
- Where the assistant cannot decide how to resolve a conflict between entries, the decision belongs to the user; until then both entries remain visible and marked.
- The confidence level of an entry is a coarse, human-readable scale (for example low, medium, high) rather than a computed probability.
- Automatic checks for physics and mathematics rely on known reference values, invariants and tolerances defined with each reference task; where none exist, the result is reported as unverified.
- The number of revision attempts after a failed check is a project setting with a small default.
- The assistant relies on an existing general-purpose language model supplied by the user; selecting, hosting and tuning that model is outside this milestone.
- Out of scope for this milestone: any training or fine-tuning of model weights, experts for biology and chemistry, and any user interface.
