# Repeats inside a graph

## Specification

Use the [source-defined iteration and stop rules](repeats.md) before any
control-flow approximation. At a whole instruction boundary an arrival
comes from the independent entry or a different instruction. For a
recognized repeat, replace only its internal iterations with a trace of
one legal length. Every completed trace contributes an arrival at the
ordinary continuation. Preserve outer cycles. Nonrepeat edges, including
unrelated self-loops, keep their original meanings.

For each arrival the permission obligation is the union of events over
**all** legal lengths. For LDIR and LDDR, the source and destination move
even on the iteration that zeroes BC. For CPIR and CPDR a match can occur
at any read and the final possible read needs permission. DE is unchanged.
For MVN and MVP, C includes B even in M8. After completion C is 65535,
DBR names the destination and the indices wrap at their effective widths.

An unknown input cannot justify approving a repeat. Losing correlations
at a join can add obligations. It cannot remove any feasible arrival.
Any finite representation limit must widen or report an unresolved check,
never silently truncate the exits. Check ordinary successors against all
represented states, including a store immediately beyond the last write
of a copy. The caller establishes stable instructions and mapping,
uninterrupted execution and normal completion.

## Evidence and limits

- The [Lean model](lean/Proofs/RepeatGraph.lean) derives reachability from
  finite execution prefixes with concrete stopping comparisons. Closure
  under every legal length covers those prefixes. Concrete arrivals
  themselves satisfy closure. Checking the longest possible transfer
  covers every shorter one. A join which retains only agreeing constants
  covers both inputs. These are conditional results about graph facts.
- [Independent input listings](lean/AnalysisInputs/RepeatGraph.lean)
  use a one-step walk. The [Rust receiver](compare/analysis/repeat_graph.rs)
  decodes the opcodes. In 36 Z80 cases it challenges nine possible
  protected bytes around the source and queries the remaining count
  at a following store. Twelve W65C816 cases compare C, X, Y and DBR
  at the successor with two index widths, both directions and three
  counts. Run `verification/check.sh analysis`.
- [Kani](../crates/program-analysis/src/memory/block/graph/proofs.rs)
  checks a two-location join, the W65C816 byte and word projections and
  both Z80 search directions at arbitrary HL. It checks BC values 1–3
  and the widening cases 0 and 257–65535. Run
  `verification/check.sh kani analysis`.
- [Boundary tests](../crates/program-analysis/tests/repeat_graph.rs)
  exercise entry into a repeat, an outer backedge, a hidden B byte,
  the last permitted read, exactly 256 exits, a larger join and the
  first store after completion. The tests distinguish one final search
  exit from all legal exits and detect loss of the outer backedge,
  the last read or the high counter byte.

The proofs assume the supplied ordinary effects, continuation and
address projections. They do not prove the complete Rust worklist or
instruction stability. Widening can require a caller to resolve a
successor even when all concrete addresses would fit.
