# Comparing complete analysis results

Run `verification/check.sh analysis` from the repository root. It runs the
[Lean audit](lean/Audit.lean) and pipes [these cases](lean/AnalysisCases.lean)
to the [Rust receiver](compare/analysis/main.rs). The receiver enumerates
the inputs independently, checks the tag and all input and result fields,
then requires end of input. Each line has the form
`tag input ... | result ...`. Both the basic and analysis streams use
the [documented limit of 256](../reference/analysis/registers.md#finite-alternatives)
directly in [Lean](lean/Proofs/Choices.lean). The fixtures currently give 242,040 comparisons.
See [Kani domains](analysis-kani.md) for checks on symbolic Rust inputs.
[Contract comparisons](contracts.md) extend this work to register joins,
write obligations, function interfaces, dispatch and image resizing.

A theorem applies to its mathematical definitions under its hypotheses.
A comparison also exercises decoding, profile selection and public APIs on
specific inputs. Neither establishes an ISA manual's completeness or the
contents of a running machine.

[Branch conditions](branch-conditions.md) add 4,512 comparisons of branch
decisions and permitted memory accesses at their destinations.
[Entry assignments](guarded-coverage.md#entry-assignments) add 31 unconstrained
and 88 partially bound cases for the masks, solver and certificate checker.
[Six opt-in CPU packages](operand-profiles.md) contribute 2,192 cases
for register views, access order, permissions and image placement.
[Guarded paths](guarded-paths.md) add 60 cases for conditional base
updates, permissions and decisions across delay slots.
[Nested frames](nested-frames.md) add 144 cases for the stack cost of active call chains.
[Repeat graphs](repeat-graphs.md) add 48 cases for search exits and copy continuations.
[Mapped transfers](mapped-transfers.md) add 150 cases for aliases and temporary saves.
[Guarded images](guarded-image.md) add 48 cases for conditional swaps through split storage windows.
[Stack reservations](stack-storage.md) add 41 cases for concrete pointers and aliases.
[V30 and V30MZ segments and HuC6280 pages](banked-memory.md) add 1,234
cases for bus bytes, transfer windows, fetch stability and data permissions.
[Transfers and page certificates](page-transfers.md) add 204 cases.
[Page and register correlations](page-transfers.md#guarded-pages) add 52 cases.
[Segmented strings](segmented-strings.md) add 1,068 cases for REP,
continuations and comparison flags. Another [167 proposals](segmented-strings.md#arrival-certificates) check closure and permissions.
[PSX jump table paths](dispatch-paths.md) add 611 cases for successors,
register demand, memory checks and return conditions.
[Counted branches](counted-branches.md) add 136 cases for branch outcomes and updated counters.
[Independent entry checks](entry-checks.md) add 84 cases for whole repeats, conditional memory and exact exit declarations.
[Call certificates](call-certificates.md) add 45 cases for independent peak and rank proposals.
[Graph certificates](graph-certificates.md) add 32 cases for independent search stops and register pairings.
[Guarded certificates](guard-certificates.md) add 54 cases for loop invariants and a final store.
[ARM products and Thumb branches](arm-results.md) add 4,524 cases for results, permissions, scratch use and proposed invariants.

[MIPS guards](mips-guards.md) add 384 Allegrex and 74 PSX cases for delay slots, delayed words and certificate claims.
[Guarded repeats](guarded-repeats.md) add 80 cases for Z80 and W65C816 memory, flags and correlated exits.

## Conditions after comparison

[Partial flags](lean/Proofs/PartialFlags.lean) relates a signed difference
and unsigned borrow to [integer order](lean/Proofs/Comparison.lean).
A result is known exactly when every completion of the missing flag bits
agrees. Otherwise there is a witness for each decision. Adding consistent
facts cannot reverse a known answer.

The [producer cases](lean/AnalysisInputs/Conditions.lean) use
[MC68000 CMPI and table 3-19](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=183)
and [Zilog CP and JP](https://www.zilog.com/docs/z80/um0080.pdf).
The [receiver](compare/analysis/conditions.rs) decodes
`MOVEQ / CMPI.B / NOP` and `LD A,n / CP n / NOP` and queries the incoming
facts at the NOP. Each row checks preservation of the accumulator or D0
and all 16 MC68000 and eight Z80 decisions. All 65,536 byte pairs use
full observations. Another 375 rows use both operands from 0, 1, 127,
128 and 255 with every proper subset of the four flags. These queries
do not prune paths or infer correlations at joins.

[SuperH and 6502 comparisons](compare-flags.md) add 79,588 rows with
the actual branch at the consumer, including SH slot effects.

The [ARM guard cases](arm-guard.md) add 56,403 rows, including
[carry and shift cases](arm-carry.md). Each one checks
both ARM7TDMI and ARM946E-S, including the final protected-byte decision.

## Delayed transfers

[Slots and calls](paths.md#slot-effects-and-call-summaries) add 8,192 graphs
with 81,920 caller obligations, including loops and coincident targets.

## Complete repeat operations

[Repeat operations](repeats.md) add 5,951 comparisons covering entry
registers, wrapped addresses, search lengths, byte order and stack phases.

## Address choices and storage

- [Assignments](lean/Proofs/Assignments.lean) models the reader as a
  finite tree of nonempty splits. The budget counts assignments, including
  equal results. A repeated source shares one binding. Independent sources
  contribute a product. The worklist returns all leaves exactly when they
  fit. [Compression](lean/Proofs/Compression.lean) proves that regular
  differences after sorting and deduplication preserve the starts and the
  authorization decision for one source, direction and width.
- [450 products](compare/analysis/alternatives.rs) use two immediate ANDs
  and an IRQ-mode `STRBNE` with an index scaled by two. Check the multiset
  of starts, including duplicates, every compressed element, the original
  predicate and direction, and nine protection probes. An over-budget
  product must remain unresolved and fail verification.
- [Transfers](lean/Proofs/Transfers.lean) uses widened addresses and
  distinguishes checked storage from a wrapping register update. It proves
  the byte coverage of all four ARM block modes, the selected byte after
  rotation, and the adjacent spans of a same-register MAC.
  [2,528 cases](compare/analysis/transfers.rs) include ARM7TDMI and
  ARM946E-S scalar and block transfers, IRQ versus user SP, Thumb stack
  transfers, loads of PC, ARM946E-S doublewords and SH-2/SH-4 predecrement,
  postincrement, MAC and R0 indexing. SH-4 uses PR=0, SZ=0 and both
  general banks. The conditional path still fails `verify_arm_offset`.
- [Lanes](lean/Proofs/Lanes.lean) proves the two-part byte projection
  within one wrap period, the union and intersection of complementary
  merge lanes, sparse MOVEP membership and the A7 byte step.
  [2,994 cases](compare/analysis/lanes.rs) check PS1 and Allegrex word
  merges, Allegrex vector stores, MC68000 MOVE.B, MOVEM and MOVEP, SM83
  and Z80 stack words, RP2A03 stack, index and indirect page behavior,
  and W65C816 direct page, data bank and stack boundaries.

The [memory reference](../reference/analysis/memory.md) records the manuals
and the distinction between architectural wrap, access alignment and
the caller's layout policy.

## Paths, calls and installation

- [Joined and exact paths](paths.md) add 1,152 Allegrex state comparisons
  and 256 PS1 exit and reachability checks.
- [Liveness](lean/Proofs/Liveness.lean) is a finite path to a local use or
  live boundary without an intervening definite write. Every iteration
  from the empty set is sound. On a finite graph the iteration reaches
  the least solution within the number of nodes. Each changing round
  must add at least one live point. The [branch model](lean/Proofs/Flow.lean)
  proves that five rounds suffice here and gives a case requiring all five.
  The [1,024 Allegrex cases](compare/analysis/flow.rs) check stationarity
  on four words plus an external exit, including loops, conditional writes,
  BEQ/BEQL and equal destinations. They check successor identities, slot
  owners and `live_in` for V0. Pending loads have a separate forward rule.
  The 218 PS1 cases exercise both successors, all producing loads at a
  join, use as an address base and pending results at calls and returns.
  See [flow](../reference/analysis/flow.md) and [paths](../reference/analysis/paths.md).
- [Calls](lean/Proofs/Calls.lean) follows one saved identity across
  overlapping writes, releases, reallocation, calls and joins. A new save
  can establish a new fact. Allocation alone cannot recover one.
  [256 routines](compare/analysis/calls.rs) compare maximum depth, calls,
  returns and rejection reasons. They exercise ARM7TDMI and ARM946E-S
  link recovery, Z80 and MC68000 consecutive summaries, and W65C816
  short and long records in all five entry modes. The [frame
  contract](../reference/analysis/frames.md) assumes valid private storage
  and independently justified callee guarantees.
- [Installation](lean/Proofs/Installation.lean) proves the first physical
  overlap of two translations, coverage and absence of distinct protected
  aliases after logical permission, and exact, injective file placement
  of the supplied byte list. [1,054 cases](compare/analysis/installation.rs)
  check split windows, gaps, mirrors, whole-write exceptions, a conditional
  store, unreachable code, an unused literal, equal bytes sharing an offset,
  and Allegrex exit declarations. `check_output` additionally re-decodes
  each instruction. The [image contract](../reference/analysis/image.md)
  relies on the caller's mapping and snapshot. No runtime bank selection
  or device behavior is inferred.
