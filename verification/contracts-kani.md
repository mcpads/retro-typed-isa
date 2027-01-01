# Symbolic checks of register and write contracts

Run `verification/check.sh kani contracts` after [setup](README.md#run-the-checks).
The command runs 53 harnesses in `program-analysis` with default profiles,
then three in `expected-write`. These checks exercise Rust implementation
functions. The [Lean comparisons](contracts.md) cover separate end-to-end
examples. Each bound below is part of the corresponding claim.

The optional [VR4300 and R5900 call checks](wide-calls.md#symbolic-rust-checks)
run with `verification/check.sh kani profiles`.

## Register facts

- [Masked results](../crates/program-analysis/src/values/proofs.rs)
  compare three arbitrary u32 values after masking and check an
  arbitrary nonempty inclusive interval against the next change in
  the least significant selected bit. The same file checks which
  extra bits the return iterator forwards from two arrivals. Vary
  the source preservation, old destination and result displacement.
  The iterator check excludes allocation. The numeric transfer and
  full calls have separate checks below and in the Lean comparisons.

- [Register projections](../crates/program-analysis/src/proofs/registers.rs)
  use arbitrary old AX and a new AL or AH byte, the AL/AH exchange,
  any old D0 with an immediate byte or word, and M8/X16 TAX with a
  known A and optional B. For SM83 and Z80, INC BC takes independently
  optional high and low bytes. These checks call the profile transfer
  functions with the specified inputs.
- The same file checks all unsigned bounds, signed displacements and
  access widths against widened endpoints. Register addition permits
  wrapping constants, drops unrepresentable signed offsets and loses
  unsigned bounds on overflow. A symbolic member checks retention.
- `retained_predecessors` uses the same shared-cell update as the
  worklist. Two arbitrary eight-bit sets encode possible origins.
  Check the unchanged predecessor sets, membership at the destination
  and the change flag, including a repeated arrival. Kani models the
  atomic operations sequentially. This isolates the storage update.
  The [graph comparisons](contracts.md#register-facts) exercise the
  actual definition sets and value alternatives.
- [Join](../crates/program-analysis/src/values/proofs.rs) uses two ordered
  registers on each incoming path. Each fact may be unknown, an exact
  word, an entry-relative offset or a nonempty unsigned interval.
  A symbolic entry file and word check preservation of either witness.

## Obligations and calls

- [Store aliases](call-aliases.md) checks word merge lanes and union
  membership for two observations at a store site. The [code overlap
  harness](../crates/program-analysis/src/calls/aliases.rs) compares an
  arbitrary inclusive store interval with each byte of zero to three
  sorted, aligned instructions of width two or four.
- [Index and lane checks](../crates/program-analysis/src/calls/architecture/proofs.rs)
  exercise a byte from any two bounded u32 addends, including a wrapped
  sum, SH-2 and SH-4 pre-decrement from an arbitrary base and both Allegrex
  partial-word stores. The indexed check requires containment. A wrapping
  interval may widen to the whole space.
- [SuperH frame words](../crates/program-analysis/src/calls/architecture/proofs.rs)
  project a symbolic R14-based four-byte operand on SH-2 and primary SH-4
  through the actual memory classifiers and slot checker. Vary the aligned
  live SP, signed R14 offset, four-bit field, argument size and one output
  slot. Check entry-relative byte ownership, signed displacement limits and
  saved-value eligibility. The [raw comparisons](contracts.md) start at
  instruction words and also exercise SP as a base.

See [stack and word contracts](call-obligations.md#symbolic-rust-checks)
for repeated calls, stack reservations, overlapping word grants and the
SH-4 callback predicate.

See [slots and calls](paths.md#slot-effects-and-call-summaries) for the
XORI, opaque resume and explicit summary checks.

- [RequiredWrites](../crates/program-analysis/src/writes/proofs.rs)
  uses two arbitrary u16 keys and u32 values for duplicate declarations
  and the first write. With two distinct keys, vary which stores have
  happened on each of two arrivals, merge and attempt another store
  with any value. A separate harness checks that a prior write on either
  path gives a repeat diagnostic even for a different value.
- [Contract](../crates/program-analysis/src/calls/contract/proofs.rs)
  checks two nonempty u32 intervals with an arbitrary member. For PS1
  it checks two arbitrary words, a signed offset and an optional preserved
  register. Both return computations must see the pre-call state.
- [Stack inputs](../crates/program-analysis/src/calls/arguments.rs)
  compares the public query's alignment and extent check with a widened
  last-byte address for arbitrary 32-bit offsets and lengths.
- [Stack use](../crates/program-analysis/src/calls/dependencies/proofs.rs)
  checks one child at a depth within the parent's local allocation.
  Local usage cannot exceed the checked peak. Vary both openness flags.
  Overflow must fail without changing the parent.
- [Loop bounds](loops.md) covers three cursor checks and two SM83 checks.

## Dispatch and image ownership

- [PSX paths](dispatch-paths.md) covers paired paths with slots and the
  register changes spanning a load, jump and jump slot.
- [PS1 and Z80](../crates/program-analysis/src/dispatch/proofs.rs) use
  an arbitrary u32 selector with three destinations and a fallback, and
  every pair of bytes for CP carry and zero. The [PS1 guard](conditions.md#ps1-dispatch)
  checks all four register operands and the signed comparison immediate.
- [SH-2](../crates/program-analysis/src/dispatch/choice.rs) checks a
  sample, key and both BT/BF destinations, then checks placement against
  one halfword-aligned text span and one aligned literal word.
- [MC68000](../crates/program-analysis/src/dispatch/mc68000.rs) checks
  all table bases and counts against the signed word index and the
  remaining room in one 24-bit address window. It also checks the
  displacement and final byte of any admitted ID.
- [Closed dispatch](dispatch-calls.md) adds five checks. With two
  arbitrary argument facts, require a unique known value in the requested
  interval. Compare two MC68000 register effects against forward reads
  before overwrites, and every smaller private depth against the same
  incoming four-byte return record. For SuperH check the last byte for
  arbitrary table bases and lengths. For PS1 compare demand through
  two continuations and an optional external return against forward
  observations of one selected GPR.
- [Expected writes](../crates/expected-write/src/proofs.rs) covers the
  checked end of a nonempty write over all host-sized offsets and
  lengths, and input overlap on any prefix of five arbitrary bytes.
  The gap iterator uses two sorted disjoint ranges and arbitrary
  bounds, including reversed and empty bounds. Compare membership
  at an arbitrary byte. The map that orders and admits the ranges is
  exercised separately by the public image comparisons.

## Installation

The [call address check](../crates/program-analysis/src/calls/installation/proofs.rs)
compares 16-, 32- and 64-bit instruction byte positions against one
128-bit sum, including a carry beyond the largest VR4300 address.
[The snapshot check](analysis-kani.md#snapshot-positions) covers the next
step. Neither harness checks an entire hash map or graph.
