# Closed PSX jump table paths

[Public rules](../reference/analysis/dispatch.md#psx-return-paths) · [Guard](conditions.md#ps1-dispatch) · [Analysis comparisons](analysis.md)

## Forward specification

[DispatchPaths](lean/Proofs/DispatchPaths.lean) uses the
[IDT R30xx manual, Appendix A](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=216).
The model assumes a verified guard, schedule, disjoint placements,
immutable table bytes and accurate instruction facts. It constructs
forward traces from selector to completed JR ra slot. Consecutive
events determine edges. Uses before a definite write, including a
possible caller read, determine register demand. The model distinguishes
the visible input from the pending load at an instruction occurrence.

The guard covers every 32-bit selector. The executable trace model
uses a fixed prefix, a0, t0 and t1, and straight-line arms. It proves
coverage, exact adjacency, readiness and final definitions for those
paths. General loops, arbitrary instruction decoding, devices and
termination remain outside this proof.

## Comparisons and controls

[Lean inputs](lean/AnalysisInputs/DispatchPaths.lean) and the
[Rust receiver](compare/analysis/dispatch_paths.rs) supply independent
tables, instructions and policies. There are 576 demand rows, 23
structural and permission cases and 12 return cases. Keep repeated
table rows distinct while checking that the JR slot has a unique
edge to each destination. Swapping two words changes the mapping
even if the set of reachable arms stays identical.

At PC 16 the NOP after LW still sees the old t1. At PC 20 JR needs
the newly loaded target. With no demand from the caller only the
second PC needs its visible t1. Checking ordinary suffix demand alone
adds the gap incorrectly. The 576 rows include both t1 and t2 masks.

[Integration tests](../crates/program-analysis/tests/dispatch_paths.rs)
also check a partial alias, different writes through a shared arm, a
role change at a slot, mixed pending arrivals, a loop with an exit and
a closed cycle. [One Kani harness](../crates/program-analysis/src/dispatch/paths/graph.rs)
compares backward GPR demand through two slot paths to forward
read-before-write witnesses. [Another](../crates/program-analysis/src/dispatch/paths/prefix.rs)
checks the visible value across LW, NOP, JR and an ADDIU slot for
arbitrary old words, targets and signed immediates.
