# Nested stack bounds

## Specification

An observation consists of an active chain of declared calls and one
instruction in its last routine. Charge each suspended caller its live
bytes **at that call**, plus the hardware record placed by that transfer.
Charge the active routine its current local depth. Measure from the
first routine's entry SP, after any incoming record. A local peak already
includes outgoing records. Count each such record once.

For a closed acyclic collection require an upper bound on all these
observations and a chain attaining the bound in the structural path model.
A branch can contribute both arms. The witness need not be feasible for
particular data. A routine peaking at 32, calling at 8 with a four-byte
record into a routine peaking at 24, has bound 36. Adding the two local
maxima and the record would give 60. Dropping the record gives 32.

| Transfer | Extra bytes | Authority |
| --- | ---: | --- |
| ARM or Thumb BL, immediate BLX | 0 | [ARM DDI 0100I A4 and A7](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf#page=160), link in LR |
| MC68000 BSR, JSR | 4 | [M68000PRM BSR and JSR](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=163), long return PC |
| W65C816 JSR, JSL | 2, 3 | [W65C816S table 5-7](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf), PC versus bank and PC |
| Z80 CALL, RST | 2 | [UM008011-0816](https://www.shop-tes.com/content/Reference/Z80%20CPU%20User%20Manual%20%28UM008011-0816%29.pdf), call and return group |

Require disjoint code, exact entry including processor context, compatible
return rule and at least the promised preservation. For every allowed
caller SP, subtracting the live depth and record must meet the callee's
entry alignment. Check both addition overflow and each stack's architectural
limit. Missing bodies, cycles, incompatible contracts and unmatched records
must prevent certification. The existing [local proof obligations](../reference/analysis/frames.md)
and the consumer's stack placement and isolation responsibilities still apply.

## Evidence

- [NestedFrames](lean/Proofs/NestedFrames.lean) defines observations by
  descending a call chain. Local and edge inequalities cover every finite
  observation. A decreasing witness choice realizes the bound and proves
  it least under those hypotheses. The entry alignment equivalence
  quantifies over every permitted starting coordinate.
- [Lean listings](lean/AnalysisInputs/NestedFrames.lean) enumerate the
  structural chains in each of 144 Z80 cases. The [Rust comparison](compare/analysis/nested_frames.rs)
  builds three typed routines with PUSH, POP and CALL, permutes the
  declarations and checks each total and the returned chain against the
  hardware records. Run `verification/check.sh analysis`.
- The [Kani harness](../crates/program-analysis/src/frames/nested/proofs.rs)
  checks the production charge for arbitrary word-sized depths, record
  sizes, limits, child bounds and power-of-two alignments against 64-bit
  sums and low bits. Run `verification/check.sh kani analysis`.
- [Public tests](../crates/program-analysis/tests/nested_frames.rs)
  include a common callee, repeated calls, a cyclic dependency, a missing
  promise, MC68000 bus aliases, ARM banks and interworking, and the last
  permitted byte of a W65C816 emulation stack.

The local instruction checks supply the call facts. The Lean observation
theorem does not verify their extraction, the Rust queue or runtime
feasibility of the peak path.

## Counterexamples

A four-byte return record also affects alignment. Calling from a depth
of eight with an eight-byte entry promise leaves only four-byte alignment.
In emulation mode a long W65C816 call can push a chain past the page limit
even when each routine fits on its own. The focused tests reject omitting
the return record, charging the caller's independent local maximum,
checking only the entry promise or ignoring the combined stack limit.
