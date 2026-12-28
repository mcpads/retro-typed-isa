# Closed paths and approved exits

[The path API](../reference/analysis/paths.md) requires every supplied
instruction to be reachable and able to reach an approved exit. The exit
path is existential. Execution may loop indefinitely even after acceptance.

## Forward states

[Worklist](lean/Proofs/Worklist.lean) includes slot context in each vertex.
A pending vertex can receive more facts before its next visit. Processing it
offers new facts to each successor, including itself. Initially each vertex
omitted from the queue must already be closed under the seed facts. The
usual case has an entry seed and empty facts elsewhere with strict transfers.

- After any number of visits all seeds are covered and every vertex outside
  the queue is closed. Once the queue empties, induction over arbitrary
  finite concrete paths proves that every arrival is represented. This
  needs sound initial facts, edge coverage, sound transfers and weakening.
  It does not certify a caller's callback, call summary or refinement.
- A bounded natural rank increasing strictly on changed values gives a
  decreasing sum of twice the remaining ranks plus one unit per pending
  vertex. Every schedule terminates within the initial sum. This sufficient
  height assumption is stronger than merely forbidding infinite chains.
- If transfers are monotone and joins are least upper bounds, the answer
  lies below every closed solution covering the seed. A sole predecessor's
  new transfer covers its old one. The entry seed still needs a join.
  Failed or conflicting visits can stop before any fixed point is reached.

## Independent finite checks

Run `verification/check.sh analysis`. [Paths](lean/Proofs/Paths.lean)
derives bounded reachability from the finite liveness theorem, in each
orientation of a graph. [Inputs](lean/AnalysisInputs/Paths.lean) and the
[Rust comparison](compare/analysis/paths.rs) use these domains.

- Two Allegrex BEQ/BEQL blocks and JR ra with slots. Each branch chooses
  one of three targets and its slot keeps, clears, sets or flips a bit.
  The optional edge function flips the abstract bit on backedges. Both
  branch arms are possible. For all 1,152 inputs, compare the final incoming
  bit sets at all six words with concrete reachability over six
  (block, bit) pairs. Require exact joins to succeed precisely when no
  pair of arrivals disagrees. Rotate input order independently of the PCs.
- Three PS1 blocks with mandatory slots. The first two select return,
  three jumps, three conditional branches or a summarized external call.
  The last selects return or one of three jumps. For each of 256 inputs,
  check admission or the specific reason and original index of a rejected
  instruction against forward reachability and paths back from returns.

Run `verification/check.sh kani assembly` for the
[worklist harnesses](../crates/typed-isa-core/src/flow/paths/work/proofs.rs).
The Rust queue receives arbitrary byte sets, equal or conflicting facts,
two offers before a pop, a changed arrival after a pop, and refined vs
unrefined edges with arbitrary predecessor counts.

For reverse propagation Kani enumerates all 16 directed two-node graphs
(including self-edges) and all four exit sets. In [Paths](lean/Proofs/Paths.lean),
`two_vertices` derives the expected result from finite paths of arbitrary
length. A vertex can reach an exit exactly when it is an exit itself or
has an edge to the other vertex and that vertex is an exit. Enumerating
the 64 inputs keeps the vector lengths concrete during verification.

These bounded checks exercise private production code. They do not prove
that every Rust graph construction or policy implements the Lean hypotheses.
