# Specification Quality Checklist: Knowledge-Grounded Multi-Expert Assistant

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-12
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- "JavaScript", "physics" and "mathematics" name the domains of the experts the user asked for; they are scope, not an implementation choice.
- The language model is named only as an assumed external dependency; its selection is deferred to planning.
- Open decisions with defaults recorded in Assumptions: permitted sources are opt-in and empty by default, conflicts are decided by the user, confidence uses a coarse scale.
- Revision 2: the knowledge base was reframed as a curated wiki (provenance, archived source versions, credibility, intake contradiction check, user-decided disagreements); user stories and requirements were renumbered accordingly.
- Seeded-contradiction detection is set to 90% rather than 100% because semantic contradiction checks are not perfectly reliable; unsure cases are raised as possible disagreements (FR-019).
- Revision 3: added two claim classes (structured, free text), mechanical quote and value verification across languages, "model proposes, code decides" with stored model outputs for replay, claim types and validity, and a maintenance-by-exception rule (FR-036 to FR-050, SC-012 to SC-015). "Deterministic code" and "language model" appear as constraints the owner asked for, not as technology choices.
- Revision 4: clarified the user's explicit release of an otherwise unverifiable free-text claim, required type-specific checks that link quote evidence to claim fields, and aligned replay criteria with removed-history behavior and observable replay outcomes.
- Revision 5: owner decided that haex-brain is a core part of haex-vault (chat operation, vault storage, vault models); experts are domain areas of one assistant; added preparation for later training (FR-083 to FR-087, SC-033, SC-034). The host application is named as a product constraint, not as an implementation design.
- Revision 6: owner added independence of the knowledge base from any model and use by other agents (Story 9, FR-088 to FR-092, SC-035, SC-036) and device-local archives with claims usable everywhere (FR-093, SC-037).
- Revision 7: licenses are stated only where known; content is withheld from exports only when a known license forbids it (FR-076, FR-077, SC-030).
- Revision 8: owner decided minimal source storage: a fingerprint per source version and a synchronised evidence excerpt per quote instead of an archived copy; full copies only on explicit request; re-checks fetch the source again (FR-006, FR-007, FR-011, FR-037, FR-038, FR-049, FR-051 to FR-053, FR-061, FR-076 to FR-078, FR-093 revised; FR-094 to FR-098 and SC-038 to SC-040 added).
- Revision 9 (2026-12-22): owner added Story 10 (browse and edit the wiki like an encyclopedia; prose with claim references, fork detection, prose search marked as own text; FR-101 to FR-111, SC-041 to SC-045). The wiki is its own app in the vault launcher, built in the vault; this spec covers only the knowledge-base contract. Design record: docs/plans/2026-12-22-wiki-pages-prose-design.md.
- Revision 10 (2026-12-24): Story 10 is built in the brain crates up to the facade (pages with prose, graph queries, prose search); what stays for later is recorded in Session 2026-12-23 of the spec and in docs/integration.md. No checklist item changes state.
