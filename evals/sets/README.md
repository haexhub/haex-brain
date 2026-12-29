# Knowledge evaluation sets

Run the eight tests over these nine sets from the workspace root with
`cargo test --workspace --test success_criteria_tests -- --nocapture`.
The cases are compiled into the tests. They use temporary databases, scripted inputs
and no network. Counts are regression checks on these fixtures only.

| Set | What the test checks | Limit |
| --- | --- | --- |
| translation-pairs (SC-013) | 12 pairs tested in both languages, each with a faulty proposal and an accepted control | Numbers, qualifiers and negation. Unsupported scale words can fail for lack of a numeric quantity. Controls use digits there. No translation model is scored. |
| seeded-contradictions (SC-003, SC-017) | Ten independent batches of ten mass claims. Each has one conflicting pair, one scoped pair and six unrelated claims. Count confirmed conflicts and false alarms per 100 additions. Check both citations. | Structured inputs with a shared property. |
| scoped-claims (SC-004) | Ten pairs in those same batches should yield scope differences. | Time and context are supplied as explicit scopes. |
| opinions (SC-018) | Three pairs of opinions retain attribution and quotes without a disagreement. | The input labels opinions. |
| facts-vs-positions (SC-019) | Ten free texts remain positions with a possible conflict against a fact. | Scripted model responses exercise candidate handling. They cannot measure model recall. |
| consensus (SC-020) | Three consensus statements retain the holder and year. | Attribution is supplied. |
| removal (SC-021) | Remove either source or both and check which claims lose their evidence. | Two sources and three claims. |
| credibility-ranking (SC-005) | Compare all 27 cross-tier publisher pairs and check for reasons. | The owner confirmed the suggested three tiers for equally relevant sources. This is neither a blind ranking nor a test of order within a tier. |
| knowledge-gaps (SC-008) | Twenty missing topics in German and English plus a known topic in a populated wiki. | Checks retrieval gaps only. |

The full cross-story evaluation (T140) still needs the remaining reference tasks and sets.
For the manual chat exercise see the [Vault pilot](../vault-pilot/README.md).
