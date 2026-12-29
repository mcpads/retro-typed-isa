# Guards and whole repeat exits

[Public API](../reference/analysis/guarded-repeats.md) · [Unconditional repeat graphs](repeat-graphs.md) · [Analysis stream](analysis.md)

## Independent observations

Use [Zilog UM008011-0816 pp. 48 and 132–143](https://www.shop-tes.com/content/Reference/Z80%20CPU%20User%20Manual%20%28UM008011-0816%29.pdf#page=154)
for the Z80 copy and search groups. LDDR's flag list omits carry.
The comparison uses the stated direction difference from LDIR and
the LDIR carry rule. For MVN and MVP use the
[W65C816S data sheet](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=33)
and [Programming the 65816 pp. 367–368](https://wiki.superfamicom.org/uploads/assembly-programming-manual-for-w65c816.pdf#page=367).
The counter includes the hidden accumulator byte under M8.

[GuardedRepeat](lean/Proofs/GuardedRepeat.lean) starts with a finite
list of possible entries at a Z branch. It relates each enumerated
search length to the existence of a sequence of matches. An early
match and an exhausted count can lead to different continuation
addresses. The model requires every byte of each possible payload,
the following store, and the result of a carry test. It proves coverage
and omission laws for a proposed table, including forgetting the
count after the body. This projection does not prove the Rust worklist
or every status flag. It assumes valid entry widths, stable mapping,
unknown search data and uninterrupted normal completion.

## Public comparisons

[Lean inputs](lean/AnalysisInputs/GuardedRepeat.lean) and the
[Rust receiver](compare/analysis/guarded_repeat.rs) independently
choose the programs, seed values and four address probes. The addresses
are compared alongside the answers so that a shifted bank cannot move
both an access and its permission test silently.

| Cases | Instructions and dimensions |
| ---: | --- |
| 48 | CP, JR Z, LDIR/LDDR/CPIR/CPDR, a byte store, JR C and NOP. Cross BC=1, 2, 4 with three known A values or unknown A. |
| 32 | CMP or NOP, BEQ, MVN/MVP, STA, BCS and NOP. Cross M8 with 8- or 16-bit indices, full accumulator values of 1 or 257, and four flag sources. |

Each case checks seven memory policies twice, directly and against
the proposed arrivals. It also deletes all body or store rows and
widens the count either after or before the repeat. The observations
include the branch decisions, the store's carry/register tuples and
the projections of each register. A permission rejection must identify
the expected access. A missing successor cannot stand in for it.

[Additional direct proposals](../crates/program-analysis/tests/guarded_repeat_certificates.rs)
exercise unknown counters, extra rows, crossed search pairs, loop edges
and conditional stack writes. [Width checks](../crates/program-analysis/tests/certificate_widths.rs)
reject unrepresentable values before address arithmetic in ordinary,
whole-repeat and combined certificates. [Image cases](../crates/program-analysis/tests/guarded_repeat_images.rs)
include independently seeded entries, split mirrors, M8 with a full
index wrap, an alias in the last distinct destination and structural
exit approval on the bypassed path.

## Symbolic Rust checks

* [Z80 exit flags](../crates/program-analysis/src/memory/block/graph/guarded/proofs.rs)
  vary every 16-bit BC, input flag assignment, legal search length,
  accumulator and last byte. Compare the final subtraction and remaining
  length to the admitted assignments. Supply witnesses for each sign
  and equality. Check the union used for more than 256 lengths.
* [Certificate stop coverage](../crates/program-analysis/src/memory/block/graph/guarded/certificate.rs)
  derives possible final S, Z, C and P/V from the stop length and
  initial count. The harness checks proposed assignment membership
  against a separate remaining-counter calculation.
* [Certificate widths](../crates/program-analysis/src/guarded/proofs.rs)
  compare the W65C816 byte and word register views with lossless
  conversion through their specified widths for arbitrary u32 inputs.
  This concerns storage width only. It establishes no register alias,
  entry-mode or device assumption.

These harnesses check the local rules. None establishes graph closure,
the absence of interrupts, timing or a physical device's behavior.
See [paired errors detected in the comparison](guarded-coverage.md#shared-errors).
