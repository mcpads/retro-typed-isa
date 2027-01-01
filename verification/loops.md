# Cursor and counted-loop bounds

Run `verification/check.sh contracts` for the proofs and public comparisons,
and `verification/check.sh kani contracts` for the Rust implementation.
These checks use declared contracts and typed instructions. They require
the caller to justify ordinary memory, the selected mapping, separation
from the stack and the entry assumptions.

## PS1

[IDT R30xx Appendix A](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf)
describes ADDIU, SLTU, BNE and the byte, halfword and word stores.
[Cursor](lean/Proofs/Cursor.lean) treats both registers as 32-bit words.
An observed pair fixes the residue of `pointer - index * stride`. The proof
covers arbitrary signed changes of the same registers, equality at a join
and disagreement after one iteration with the wrong 32-bit stride. A bound
on the unsigned pointer requires a separate proof that the largest sum fits.
For positive counts and widths the least covering length is
`(count - 1) * stride + width`. It includes any holes.

- [Lean inputs](lean/ContractInputs/Cursor.lean) and the
  [PS1 checker](compare/contracts/cursor.rs) compare 756 loops. Use counts
  2, 3, 16, 63, 64, 65 and 255, widths 1, 2 and 4, and strides of 1, 4
  or 12 widths. The store starts at 0, 0x4000, 0xbffc or 0xffffff00.
  Test three distinct lengths around the required extent, shifting them
  down as needed at the address limit. BNE advances the pointer in its
  delay slot. Success requires an observed store and containment of its
  entire inferred byte span. The policy does not check alignment here.
- Another 24 cases vary three strides with a correct query, no query,
  wrong stride, unknown pointer or limit, a reset, zero stride or alias.
  A stride supplied by the caller cannot establish its own premise.
- [Kani](../crates/program-analysis/src/calls/cursor/proofs.rs) checks
  refinement for any ordered u32 interval, optional origin, initially
  unknown pointer and positive u32 stride against u64 arithmetic. Joining
  two optional origins and returning from a call vary preservation of
  both registers and independently optional constant outputs. The PS1
  step uses T0 and T1 with stride 12, arbitrary origin and signed ADDIU
  immediate, an unrelated source, a delayed LW and a NOP. No new constant
  pair is available at that step.

## SM83

See [RGBDS gbz80(7)](https://manpages.debian.org/unstable/rgbds/gbz80.7.en.html)
for LD through HLI and DE, INC DE, DEC B and the conditional jumps.
[Counted](lean/Proofs/Counted.lean) projects out padding and decrements,
then proves the effect of folding the original body in order. Iteration
gives an exact ordered list of destination addresses and byte values
for each prefix. Separate lemmas cover the first zero test, final cursor,
disjoint reads and writes, and consecutive source coverage. The byte
counter initially zero takes 256 iterations. The API requires an explicit
nonzero byte count and rejects that case.

[Generated cases](lean/ContractInputs/Counted.lean) call the
[public guards](compare/contracts/counted.rs) after successful frame
verification, even for negative cases.

| Rows | Domain |
| ---: | --- |
| 9,604 | All four-instruction words over seven operations, fill and copy, JR NZ and JP NZ. The alphabet includes INC C, which overwrites Z. |
| 6,144 | All 256 initial B values, four destinations including overlap with code and both sides of the final increment limit, six variants including wrong payload, length, condition and re-entry. |
| 576 | Two loops sharing HL. Vary both counts, source length, adjacent and overlapping extents, and source and destination wrap. |
| 16 | A predecessor targets each instruction boundary through the first instruction after the pair. Entry into either loop's interior must fail. |

[Kani](../crates/program-analysis/src/calls/sm83/counted/proofs.rs) checks
all u16 starts and lengths, including zero, and six one-byte instructions
over eight operations from the fill, copy and already-loaded states. The
expected order uses radix-8 digits after deleting NOP and DEC. Exactly one
decrement must supply the flag origin. The comparison covers back-edge
targets and encodings. The symbolic body starts after any mapping prefix
and ends before the branch. The assumed disjoint memory and the actual
execution of a device or a whole game remain outside these claims.

### Read-only scans

The [scan model](lean/Proofs/Scan.lean) uses INC HL, INC of the byte
index, DEC of the remaining count and NOP. The postcondition specifies
the cursor, index, remaining count and Z. The model proves that the
final iteration of a one-element buffer distinguishes all three-step
sequences in this alphabet that violate the postcondition for some input.
The iteration theorem relates Z to the last element for each positive
byte count and a nonwrapping cursor. Register assignments must be disjoint.

The [Lean inputs](lean/ContractInputs/Counted.lean) and [receiver](compare/contracts/counted.rs)
vary one group at a time in a D/E prefix scan. The 27 initialization
cases require all three destinations to be initialized. The 64 update
cases compare the observable transition with the public API decision.
All inputs must pass the frame check first. The word loop uses the same
groups. [Separate tests](../crates/program-analysis/tests/sm83_words.rs)
check its two predicates and the register supplying each word byte.

[Kani](../crates/program-analysis/src/routines/sm83/proofs.rs) checks
the two and four live roles against the [r8 selectors](https://github.com/gbdev/pandocs/blob/master/src/CPU_Instruction_Set.md)
and the capacity and exclusion of the rejection PC against wider
arithmetic. The model does not prove an arbitrary loop equivalent to
a scan, the memory mapping, or stability between the reads.
