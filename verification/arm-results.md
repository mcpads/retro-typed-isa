# ARM products and Thumb branches

[API](../reference/analysis/guarded.md#arm-and-thumb-conditions) · [Operand restrictions](arm-multiply.md) · [Runnable example](../crates/program-analysis/examples/checked_thumb_guards.rs)

## Architectural rules

Use ARM DDI 0100I. Sources and the accumulator are read before writing
either half of the destination. For flag-setting forms, N is the sign
bit and Z tests the entire narrowed result. Without S the status survives.

| Operation | Result width | ARM7TDMI C, V with S | ARM946E-S C, V with S |
| --- | --- | --- | --- |
| [MUL](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=230), [MLA](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=217), [Thumb MUL](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=594) | 32 | Unknown C, preserve V | Preserve both |
| [SMULL](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=319), [SMLAL](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=297), [UMULL](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=402), [UMLAL](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=400) | 64 | Unknown C and V | Preserve both |

[Thumb B (1)](https://www.scs.stanford.edu/~zyedidia/docs/arm/armv6.pdf#page=535)
selects its destination from the incoming flags. Consider the halfwords
`2c01 4348 d200 601a` with r4=1. CMP sets C. MULS keeps V on both
profiles. On ARM7TDMI the clear-C outcome still reaches STR. On
ARM946E-S the branch always skips it. A certificate valid on the latter
can omit a required successor on the former.

## Independent models

* [ArmProduct](lean/Proofs/ArmProduct.lean) splits an unbounded integer
  sum into words after reduction and proves how the low carry enters
  the high word. It characterizes the complete set of allowed C,V pairs.
* [ThumbControl](lean/Proofs/ThumbControl.lean) partitions the incoming
  states and proves when the sequential store is unreachable. Its square
  theorem starts with [the register fields of both halfwords](lean/Proofs/ThumbMultiply.lean).
  For `0001 4348 d100 601a`, r0=65536 reaches the store and 65537 skips it.
* [ThumbCertificate](lean/Proofs/ThumbCertificate.lean) starts at BCS
  with the architectural product and flag set. Every accepted proposal
  on ARM7TDMI must include the clear-C store and its grant, for any
  product. The Rust check also covers the CMP and MULS prefix.
* [Scratch](lean/Proofs/Scratch.lean) assumes a finite graph per storage
  location, a write set and exact outputs. It rules out an undeclared
  write observable along any path before a definite replacement.
  Rust supplies the graph and effects from the typed instructions.

## Public comparisons

The [analysis stream](analysis.md) includes the following independent
schedules. The Rust side decodes placed bytes. It receives no proposed
branch decisions from the production analysis as expected answers.

| Schedule | Rows | What varies |
| --- | ---: | --- |
| [armProduct](lean/AnalysisInputs/ArmProduct.lean) | 1,008 | Two cores, six forms, S, AL/EQ, seven operand sets and three input comparisons. Check both words, execution and NZCV. |
| [thumbArms](lean/AnalysisInputs/ThumbControl.lean) | 3,264 | Two cores, all 16 ALU opcodes and 12 other forms, eight operand pairs, three seeds. CMP gets all 14 conditions. The other forms get NE and CS. Check both arms and separately protect the last byte of each store. |
| [thumbClaims](lean/AnalysisInputs/ThumbEvidence.lean) | 108 | Two cores, three products, two grants and nine proposals, including missing edges, extra states, wider cells and wrong values. |
| [thumbScratch](lean/AnalysisInputs/ThumbEvidence.lean) | 144 | BEQ/BCS, external demand, three uses of r1 on each arm and four output lists. Check a MOVS insertion against a permuted inventory. |

The [result receiver](compare/analysis/arm_results.rs) also checks
certificates produced from actual analysis. The [proposal receiver](compare/analysis/thumb_evidence.rs)
builds its own arrival tables. [Regression tests](../crates/program-analysis/tests/thumb_guards.rs)
remove a loop value and check a write whose last byte aliases code.

## Symbolic Rust checks

The [four harnesses](../crates/program-analysis/src/guarded/arm/proofs/arithmetic.rs)
run in the Kani analysis group. The arithmetic harnesses supply the
architectural flag write masks. The public cases check the actual profiles.

* `thumb_branch_edges` decodes an arbitrary Bcc with condition 0–13,
  signed byte offset and NZCV. It checks the condition pairs and both
  supplied edges, including the shared destination at offset −1.
* `thumb_carry_and_comparisons` checks ADC, SBC, NEG, CMP and CMN for
  arbitrary words and NZCV against two wider integer calculations.
* `thumb_product_flags` compares any two 32-bit factors, prior flags
  and revision with the narrowed unsigned product and its flag set.
* `long_product_accumulator` varies one factor and both accumulator
  halves freely. The other factor is 1, 65536 or `0xffffffff`. An
  independent 128-bit sum covers signed and unsigned interpretation,
  accumulation, S, revision and initial flags within this bound.

## Fault controls

In isolated copies, the final checks detected 16 individual errors.
Four changed signedness, carry between halves, the MLA addend or the
long zero test. Six changed branch sense, pre-v5 C, the source of Z,
unknown inputs, NEG order or shift counts. Two ignored a live flag or
external demand. Three removed register inclusion, the fallthrough
obligation or flag equality from certificate checking. Removing the
fallthrough obligation admitted a certificate for a denied store.

The last control substituted r1 for r8 in the high-register CMP.
Giving the two registers the same value hid the error in all 4,272
result cases. With complementary values the same fault fails at
`4540` with r0=r8=0. The incorrect read sends BNE down the wrong arm.

These checks cover normal execution under the declared inputs.
No run establishes hardware behavior for excluded encodings, interrupt
timing, the consumer's ABI or the contents of writable memory.
